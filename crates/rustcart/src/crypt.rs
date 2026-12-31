//! Encryption of backups as a stream: chunks are sealed one by one, so any size takes a constant amount
//! of memory. A missing, repeated or swapped chunk is noticed, and so is a cut-off end.

use chacha20poly1305::aead::stream::{DecryptorBE32, EncryptorBE32};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use rc_infra::Keyring;
use std::io::{Error, ErrorKind, Read, Result, Write};

const MAGIC: &[u8; 10] = b"RUSTCARTB1";
const PURPOSE: &str = "backup";
const CHUNK: usize = 64 << 10;
const TAG: usize = 16;

pub struct Sealer<W: Write> {
    out: W,
    // Taken by the last chunk.
    enc: Option<EncryptorBE32<XChaCha20Poly1305>>,
    buf: Vec<u8>,
}
impl<W: Write> Sealer<W> {
    pub fn new(mut out: W, keys: &Keyring) -> Result<Self> {
        let (id, key) = keys.derive(PURPOSE).swap_remove(0);
        // 24 bytes of the cipher minus 5 that the stream uses for the counter and the "last" mark.
        let nonce: [u8; 19] = rand::random();
        out.write_all(MAGIC)?;
        out.write_all(&[id.len() as u8])?;
        out.write_all(id.as_bytes())?;
        out.write_all(&nonce)?;
        Ok(Sealer {
            out,
            enc: Some(EncryptorBE32::from_aead(XChaCha20Poly1305::new(&key.into()), &nonce.into())),
            buf: Vec::with_capacity(CHUNK),
        })
    }
    pub fn finish(mut self) -> Result<W> {
        let last = self.enc.take().ok_or(ErrorKind::BrokenPipe)?.encrypt_last(&self.buf[..]).map_err(|_| ErrorKind::InvalidData)?;
        self.out.write_all(&last)?;
        self.out.flush()?;
        Ok(self.out)
    }
}
impl<W: Write> Write for Sealer<W> {
    fn write(&mut self, data: &[u8]) -> Result<usize> {
        if self.buf.len() == CHUNK {
            let sealed = self.enc.as_mut().ok_or(ErrorKind::BrokenPipe)?.encrypt_next(&self.buf[..]).map_err(|_| ErrorKind::InvalidData)?;
            self.out.write_all(&sealed)?;
            self.buf.clear();
        }
        let n = data.len().min(CHUNK - self.buf.len());
        self.buf.extend_from_slice(&data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

pub struct Opener<R: Read> {
    input: R,
    dec: Option<DecryptorBE32<XChaCha20Poly1305>>,
    /// One chunk ahead: only so do we know which one is the last.
    next: Vec<u8>,
    plain: Vec<u8>,
    at: usize,
}
fn bad(text: &str) -> Error {
    Error::new(ErrorKind::InvalidData, text.to_string())
}
impl<R: Read> Opener<R> {
    pub fn new(mut input: R, keys: &Keyring) -> Result<Self> {
        let mut magic = [0u8; 10];
        input.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(bad("this is not a RustCart backup"));
        }
        let mut len = [0u8; 1];
        input.read_exact(&mut len)?;
        let mut id = vec![0u8; len[0].into()];
        input.read_exact(&mut id)?;
        let mut nonce = [0u8; 19];
        input.read_exact(&mut nonce)?;
        let id = String::from_utf8_lossy(&id).into_owned();
        let key = keys.derive(PURPOSE).into_iter().find(|k| k.0 == id).map(|k| k.1);
        let key = key.ok_or_else(|| bad(&format!("the backup is encrypted with master key '{id}', which is not in the key file")))?;
        let mut o = Opener {
            input,
            dec: Some(DecryptorBE32::from_aead(XChaCha20Poly1305::new(&key.into()), &nonce.into())),
            next: Vec::new(),
            plain: Vec::new(),
            at: 0,
        };
        o.next = o.chunk()?;
        Ok(o)
    }
    fn chunk(&mut self) -> Result<Vec<u8>> {
        let mut c = Vec::with_capacity(CHUNK + TAG);
        (&mut self.input).take((CHUNK + TAG) as u64).read_to_end(&mut c)?;
        Ok(c)
    }
}
impl<R: Read> Read for Opener<R> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        while self.at == self.plain.len() {
            if self.dec.is_none() {
                return Ok(0);
            }
            let after = self.chunk()?;
            let current = std::mem::replace(&mut self.next, after);
            let damaged = || bad("the backup is damaged or cut off");
            self.plain = if self.next.is_empty() {
                self.dec.take().ok_or_else(damaged)?.decrypt_last(&current[..]).map_err(|_| damaged())?
            } else {
                self.dec.as_mut().ok_or_else(damaged)?.decrypt_next(&current[..]).map_err(|_| damaged())?
            };
            self.at = 0;
        }
        let n = out.len().min(self.plain.len() - self.at);
        out[..n].copy_from_slice(&self.plain[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damage() {
        let keys = Keyring::generate();
        for size in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK, 3 * CHUNK + 77] {
            let data: Vec<u8> = (0..size).map(|i| (i * 7 % 251) as u8).collect();
            let mut s = Sealer::new(Vec::new(), &keys).unwrap();
            s.write_all(&data).unwrap();
            let sealed = s.finish().unwrap();
            let open = |bytes: &[u8]| -> Result<Vec<u8>> {
                let mut v = Vec::new();
                Opener::new(bytes, &keys)?.read_to_end(&mut v)?;
                Ok(v)
            };
            assert_eq!(open(&sealed).unwrap(), data, "{size}");
            assert!(open(&sealed[..sealed.len() - 1]).is_err(), "{size}: one byte is missing");
            for at in [0, 12, sealed.len() / 2, sealed.len() - 1] {
                let mut b = sealed.clone();
                b[at] ^= 1;
                assert!(open(&b).is_err(), "{size}: byte {at} is changed");
            }
            if size > 2 * CHUNK {
                // Cut exactly between chunks: every remaining chunk is genuine, but the last one is not last.
                let header = sealed.len() - (size + size.div_ceil(CHUNK) * TAG);
                assert!(open(&sealed[..header + 2 * (CHUNK + TAG)]).is_err());
            }
            assert!(Opener::new(&sealed[..], &Keyring::generate()).err().unwrap().to_string().contains("master key"));
        }
    }
}

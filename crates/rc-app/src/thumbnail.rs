//! Small copies of pictures. Made when somebody asks for the first time and kept next to the originals.

use crate::error::{AppError, Result};
use crate::exec::App;
use crate::media::MediaFile;
use bytes::Bytes;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Limits};
use std::io::Cursor;
use tokio::sync::Semaphore;

/// Other sizes are not made, or a stranger could fill the disk with thousands of them.
pub const WIDTHS: [u32; 4] = [160, 480, 960, 1600];
/// Prefix of their keys. Backups skip them: they can be made again.
pub const FOLDER: &str = "thumbs/";
/// Memory for unpacked pictures, in megabytes, for all requests together. Small pictures are made side by side, a
/// huge one alone. A picture that does not fit at all is not touched: a file of 3 MB may unpack into 3 GB.
const ROOM: u32 = 300;
static MEMORY: Semaphore = Semaphore::const_new(ROOM as usize);

fn key(original: &str, width: u32) -> String {
    format!("{FOLDER}{width}/{original}")
}
/// What was made earlier. `Some(None)`: it is known that a copy cannot be made.
async fn ready(app: &App, original: &MediaFile, width: u32) -> Result<Option<Option<MediaFile>>> {
    for mime in ["image/jpeg", "image/png"] {
        let key = format!("{}.{}", key(&original.key, width), &mime[6..]);
        if app.files.exists(&key).await? {
            return Ok(Some(Some(MediaFile { key, mime: mime.into(), name: original.name.clone() })));
        }
    }
    let never = app.files.exists(&format!("{}.none", key(&original.key, width))).await?;
    Ok(never.then_some(None))
}

/// The small copy, or the original if a copy cannot be made: some formats we store but do not read.
pub async fn get(app: &App, original: MediaFile, width: u32) -> Result<MediaFile> {
    if !WIDTHS.contains(&width) {
        return Err(AppError::invalid("bad_value", "w", format!("{WIDTHS:?}")));
    }
    if !original.mime.starts_with("image/") {
        return Ok(original);
    }
    if let Some(known) = ready(app, &original, width).await? {
        return Ok(known.unwrap_or(original));
    }
    let data = app.files.get(&original.key).await?;
    let room = weigh(&data).unwrap_or(ROOM + 1);
    if room <= ROOM {
        let _taken = MEMORY.acquire_many(room).await.map_err(AppError::internal)?;
        // Twenty people open the same page: while this one waited, another has done the work.
        if let Some(known) = ready(app, &original, width).await? {
            return Ok(known.unwrap_or(original));
        }
        let made = tokio::task::spawn_blocking(move || shrink(&data, width)).await.map_err(AppError::internal)?;
        match made {
            Ok((small, mime)) => {
                let key = format!("{}.{}", key(&original.key, width), &mime[6..]);
                app.files.put(&key, small).await?;
                return Ok(MediaFile { key, mime: mime.into(), name: original.name });
            }
            Err(e) => tracing::debug!(file = original.key, error = %e, "no small copy, the original is used"),
        }
    }
    app.files.put(&format!("{}.none", key(&original.key, width)), Bytes::from_static(b"-")).await?;
    Ok(original)
}

fn decoder(data: &[u8]) -> ImageResult<impl ImageDecoder + '_> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(u64::from(ROOM) << 20);
    reader.limits(limits);
    reader.into_decoder()
}
/// Megabytes that the picture takes when unpacked: twice its pixels, because some formats keep a second copy.
/// Limits of the library itself do not cover the result, so it has to be asked.
fn weigh(data: &[u8]) -> Option<u32> {
    u32::try_from((decoder(data).ok()?.total_bytes().checked_mul(2)? >> 20) + 1).ok()
}

fn shrink(data: &[u8], width: u32) -> ImageResult<(Bytes, &'static str)> {
    let mut decoder = decoder(data)?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    if picture.width() > width * 4 || picture.height() > width * 4 {
        // Fast and rough first, careful after: the careful way alone takes seconds on a photo from a phone.
        picture = picture.thumbnail(width * 2, width * 2);
    }
    if picture.width() > width || picture.height() > width {
        picture = picture.resize(width, width, FilterType::CatmullRom);
    }
    picture.apply_orientation(orientation);
    let mut out = Vec::new();
    if picture.color().has_alpha() {
        picture.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
        Ok((out.into(), "image/png"))
    } else {
        JpegEncoder::new_with_quality(&mut out, 82).encode_image(&picture.to_rgb8())?;
        Ok((out.into(), "image/jpeg"))
    }
}

/// Size in pixels, if the beginning of the file says it.
pub fn size(data: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// Goes together with the original.
pub async fn delete(app: &App, original: &str) -> Result<()> {
    for width in WIDTHS {
        for kind in ["jpeg", "png", "none"] {
            app.files.delete(&format!("{}.{kind}", key(original, width))).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn encode(p: DynamicImage, f: ImageFormat) -> Vec<u8> {
        let mut out = Vec::new();
        p.write_to(&mut Cursor::new(&mut out), f).unwrap();
        out
    }

    #[test]
    fn pictures_become_small_and_keep_their_shape() {
        let photo = encode(RgbImage::from_pixel(3000, 1500, Rgb([200, 30, 30])).into(), ImageFormat::Jpeg);
        assert_eq!(size(&photo), Some((3000, 1500)));
        let (small, mime) = shrink(&photo, 480).unwrap();
        assert_eq!((size(&small), mime), (Some((480, 240)), "image/jpeg"));
        assert!(small.len() < photo.len());
        let logo = encode(RgbaImage::from_pixel(100, 60, Rgba([0, 0, 0, 0])).into(), ImageFormat::Png);
        let (small, mime) = shrink(&logo, 160).unwrap();
        assert_eq!((size(&small), mime), (Some((100, 60)), "image/png"), "small ones are not blown up, glass stays glass");
    }

    /// Nothing but a header: how much memory it is going to take is known before a single pixel is read.
    fn header(width: u32, height: u32, depth: u8, color: u8) -> Vec<u8> {
        let mut png = encode(RgbImage::new(1, 1).into(), ImageFormat::Png);
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        (png[24], png[25]) = (depth, color);
        let mut c = !0u32;
        for b in &png[12..29] {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
            }
        }
        png[29..33].copy_from_slice(&(!c).to_be_bytes());
        png
    }

    #[test]
    fn a_bomb_does_not_go_off() {
        assert!(weigh(&header(8000, 6000, 8, 2)).unwrap() <= ROOM, "a photo of 48 megapixels is an ordinary photo");
        for (width, height, depth, color) in
            [(12_000, 12_000, 8, 2), (9_000, 9_000, 16, 6), (20_000, 20_000, 16, 6), (60_000, 60_000, 8, 2)]
        {
            assert!(weigh(&header(width, height, depth, color)).is_none_or(|w| w > ROOM), "{width}×{height}, {depth} bits");
        }
        assert!(weigh(b"\x89PNG\r\n\x1a\nrest is garbage").is_none());
    }
}

//! Sending letters to a mail server of the owner.

use lettre::address::AddressError;
use lettre::message::{Mailbox, Mailboxes, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A server that does not answer must not hold a worker.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// Encrypted from the first byte, usually port 465.
    #[default]
    Tls,
    /// Begins in the open and then is encrypted, usually port 587. If the server does not want to, nothing is sent.
    Starttls,
    /// Only for a server on the same machine or in the same private network.
    None,
}
#[derive(Clone)]
pub struct MailServer {
    pub host: String,
    pub port: u16,
    pub security: Security,
    /// A server of one's own may ask for nothing.
    pub login: Option<(String, String)>,
}
/// Passwords do not get into logs.
impl std::fmt::Debug for MailServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{} {:?}", self.host, self.port, self.security)
    }
}
#[derive(Clone, Debug)]
pub struct Letter {
    /// The same letter has the same id, so a mailbox can notice that it has come twice.
    pub id: String,
    pub from: (String, String),
    pub reply_to: Option<String>,
    /// One or several addresses.
    pub to: Vec<String>,
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Debug, thiserror::Error)]
pub enum MailTrouble {
    /// The server will not take it however many times it is asked.
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Later(String),
}

/// An address that letters can be sent to. Nothing says that somebody reads them.
pub fn good_address(text: &str) -> bool {
    text.parse::<lettre::Address>().is_ok()
}

pub async fn send(server: &MailServer, letter: Letter) -> Result<(), MailTrouble> {
    let refused = |e: AddressError| MailTrouble::Refused(format!("a wrong address: {e}"));
    let (name, from) = &letter.from;
    let from = Mailbox::new(Some(name.clone()).filter(|n| !n.is_empty()), from.parse().map_err(refused)?);
    let mut to = Mailboxes::new();
    for one in &letter.to {
        to.push(Mailbox::new(None, one.parse().map_err(refused)?));
    }
    let domain = from.email.domain().to_string();
    let mut m = Message::builder().from(from).message_id(Some(format!("<{}@{domain}>", letter.id))).subject(letter.subject);
    m = m.mailbox(lettre::message::header::To::from(to));
    // Programs that answer "I am on holiday" leave such letters alone.
    m = m.header(AutoSubmitted);
    // An answer that goes to a wrong address is a smaller trouble than a letter that does not go at all.
    if let Some(r) = letter.reply_to.and_then(|r| r.parse().ok()) {
        m = m.reply_to(Mailbox::new(None, r));
    }
    let m = m.multipart(MultiPart::alternative_plain_html(letter.text, letter.html)).map_err(|e| MailTrouble::Refused(e.to_string()))?;
    let sent = transport(server)?.send(m).await;
    match sent {
        Ok(_) => Ok(()),
        Err(e) if e.is_permanent() && no_such_mailbox(&told(&e)) => Err(MailTrouble::Refused(told(&e))),
        Err(e) => Err(MailTrouble::Later(told(&e))),
    }
}
/// Only what the server says about the mailbox of the customer is for ever. A wrong password, a sender that is not ours or
/// «relay not permitted» are permanent to it too, and with the same 550, but the owner will correct them, and the letters
/// have to wait for that. They are told apart by the second number (RFC 3463); without it, it is better to try again.
fn no_such_mailbox(answer: &str) -> bool {
    const GONE: [&str; 7] = ["5.1.1", "5.1.2", "5.1.3", "5.1.4", "5.1.6", "5.1.10", "5.2.1"];
    answer.split(|c: char| !c.is_ascii_digit() && c != '.').any(|w| GONE.contains(&w.trim_matches('.')))
}
/// With the reason of the reason: "connection error" alone helps nobody.
fn told(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut next = e.source();
    while let Some(e) = next {
        let more = e.to_string();
        if !text.contains(&more) {
            text.push_str(": ");
            text.push_str(&more);
        }
        next = e.source();
    }
    text
}
fn transport(s: &MailServer) -> Result<AsyncSmtpTransport<Tokio1Executor>, MailTrouble> {
    let tls = || TlsParameters::new(s.host.clone()).map_err(|e| MailTrouble::Later(e.to_string()));
    let tls = match s.security {
        Security::Tls => Tls::Wrapper(tls()?),
        Security::Starttls => Tls::Required(tls()?),
        Security::None => Tls::None,
    };
    let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host).port(s.port).tls(tls).timeout(Some(PATIENCE));
    if let Some((user, password)) = &s.login {
        b = b.credentials(Credentials::new(user.clone(), password.clone()));
    }
    Ok(b.build())
}

#[derive(Clone)]
struct AutoSubmitted;
impl lettre::message::header::Header for AutoSubmitted {
    fn name() -> lettre::message::header::HeaderName {
        lettre::message::header::HeaderName::new_from_ascii_str("Auto-Submitted")
    }
    fn parse(_: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(AutoSubmitted)
    }
    fn display(&self) -> lettre::message::header::HeaderValue {
        lettre::message::header::HeaderValue::new(Self::name(), "auto-generated".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// Says yes to everything but `no@` and `far@`, and gives back what it has heard.
    async fn server() -> (u16, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            let mut lines = BufReader::new(read).lines();
            let (mut heard, mut data) = (String::new(), false);
            write.write_all(b"220 test\r\n").await.unwrap();
            while let Ok(Some(line)) = lines.next_line().await {
                heard.push_str(&line);
                heard.push('\n');
                let answer = match () {
                    () if data && line == "." => {
                        data = false;
                        "250 kept"
                    }
                    () if data => continue,
                    () if line.starts_with("RCPT") && line.contains("no@") => "550 5.1.1 nobody here",
                    () if line.starts_with("RCPT") && line.contains("far@") => "550 5.7.1 relay not permitted, authentication required",
                    () if line.starts_with("RCPT") && line.contains("old@") => "550 relay not permitted",
                    () if line.starts_with("MAIL") && line.contains("alien@") => "553 5.1.8 Sender address rejected",
                    () if line == "DATA" => {
                        data = true;
                        "354 go on"
                    }
                    () if line == "QUIT" => break,
                    () => "250 ok",
                };
                write.write_all(format!("{answer}\r\n").as_bytes()).await.unwrap();
            }
            heard
        });
        (port, heard)
    }
    fn letter(to: &str) -> Letter {
        Letter {
            id: "1".into(),
            from: ("Дім\r\nBcc: everybody@example.com".into(), "shop@example.com".into()),
            reply_to: None,
            to: vec![to.into()],
            subject: "Замовлення 1001\r\nBcc: everybody@example.com".into(),
            html: "<p>Дякуємо</p>".into(),
            text: "Дякуємо".into(),
        }
    }
    fn local(port: u16) -> MailServer {
        MailServer { host: "127.0.0.1".into(), port, security: Security::None, login: None }
    }

    #[tokio::test]
    async fn a_letter_arrives_and_names_do_not_add_recipients() {
        let (port, heard) = server().await;
        send(&local(port), letter("olena@example.com")).await.unwrap();
        let heard = heard.await.unwrap();
        assert!(heard.contains("RCPT TO:<olena@example.com>") && heard.contains("Message-ID: <1@example.com>"), "{heard}");
        assert_eq!(heard.matches("RCPT").count(), 1);
        assert!(!heard.lines().any(|l| l.starts_with("Bcc")), "{heard}");
        assert!(heard.contains("text/plain") && heard.contains("text/html") && heard.contains("Auto-Submitted: auto-generated"));
    }

    #[tokio::test]
    async fn refusals_are_told_apart() {
        let (port, _heard) = server().await;
        assert!(matches!(send(&local(port), letter("no@example.com")).await, Err(MailTrouble::Refused(e)) if e.contains("nobody here")));
        assert!(matches!(send(&local(port), letter("nowhere")).await, Err(MailTrouble::Refused(_))));
        // The owner will correct these, and the letters wait.
        for to in ["far@example.com", "old@example.com"] {
            let (port, _heard) = server().await;
            assert!(matches!(send(&local(port), letter(to)).await, Err(MailTrouble::Later(e)) if e.contains("relay")), "{to}");
        }
        let (port, _heard) = server().await;
        let alien = Letter { from: (String::new(), "alien@example.com".into()), ..letter("olena@example.com") };
        assert!(matches!(send(&local(port), alien).await, Err(MailTrouble::Later(e)) if e.contains("Sender")));
        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        assert!(matches!(send(&local(closed), letter("olena@example.com")).await, Err(MailTrouble::Later(_))));
        // Nothing is sent in the open when it should not be.
        let (port, _heard) = server().await;
        let strict = MailServer { security: Security::Starttls, ..local(port) };
        assert!(send(&strict, letter("olena@example.com")).await.is_err());
    }

    #[test]
    fn a_password_is_not_printed() {
        let s = MailServer { login: Some(("me".into(), "hunter2".into())), ..local(25) };
        assert_eq!(format!("{s:?}"), "127.0.0.1:25 None");
    }
}

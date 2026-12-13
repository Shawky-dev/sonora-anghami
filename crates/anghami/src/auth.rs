//! Sign-in credentials for Anghami: the `appsidsave` session cookie and the `fingerprint`
//! device id from a browser, kept in the provider's own accounts folder.

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use music::credentials;
use serde::{Deserialize, Serialize};

/// The cookie that proves a signed-in Anghami session. A signed-out visitor has a fingerprint
/// but never this one, so the sign-in window waits for it alone.
pub(crate) const PROOF: &[&str] = &["appsidsave"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Credentials {
    /// The session id. `authenticate` rotates it, and the newest one is stored.
    pub session: String,
    /// The browser's device id. Every key the gateway uses is derived from it, so it travels
    /// with the session.
    pub fingerprint: String,
}

fn path() -> PathBuf {
    credentials::dir("anghami").join(credentials::FILE)
}

/// Reads the session and the fingerprint out of what the user pastes or the sign-in window
/// captures: a whole `Cookie` header. Refuses one missing either.
pub fn parse(input: &str) -> Result<Credentials> {
    let mut session = None;
    let mut fingerprint = None;
    for pair in input.trim().split(';') {
        let Some((name, value)) = pair.trim().split_once('=') else {
            continue;
        };
        let value = value.trim();
        match name.trim() {
            "appsidsave" => session = Some(value),
            "fingerprint" => fingerprint = Some(value),
            _ => {}
        }
    }
    let session = session
        .filter(|value| valid(value))
        .context("the cookies carry no appsidsave; sign in to play.anghami.com first")?;
    let Some(fingerprint) = fingerprint.filter(|value| valid(value)) else {
        bail!("the cookies carry no fingerprint; copy the whole Cookie header");
    };
    Ok(Credentials {
        session: unescape(session),
        fingerprint: unescape(fingerprint),
    })
}

/// Both cookies are long opaque tokens; a short one is a paste gone wrong.
fn valid(value: &str) -> bool {
    value.len() >= 16 && !value.contains(char::is_whitespace)
}

/// Browsers keep these cookies percent-encoded; the gateway wants the plain text.
fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_owned())
}

pub(crate) fn load() -> Option<Credentials> {
    let bytes = std::fs::read(path()).ok()?;
    let credentials: Credentials = serde_json::from_slice(&bytes).ok()?;
    (valid(&credentials.session) && valid(&credentials.fingerprint)).then_some(credentials)
}

pub(crate) fn store(credentials: &Credentials) -> Result<()> {
    let bytes =
        serde_json::to_vec_pretty(credentials).context("cannot serialize anghami credentials")?;
    credentials::write(&path(), &bytes).context("cannot store anghami credentials")
}

pub(crate) fn forget() {
    credentials::remove(&path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_cookies_from_a_header() {
        let header =
            "_ga=GA1; appsidsave=abc%3Ddef0123456789xyz; fingerprint=0123456789abcdef-ff; x=1";
        let credentials = parse(header).unwrap();
        assert_eq!(credentials.session, "abc=def0123456789xyz");
        assert_eq!(credentials.fingerprint, "0123456789abcdef-ff");
    }

    #[test]
    fn refuses_a_header_without_the_session() {
        assert!(parse("fingerprint=0123456789abcdef-ff; language=en").is_err());
        assert!(parse("appsidsave=0123456789abcdef0123").is_err());
    }
}

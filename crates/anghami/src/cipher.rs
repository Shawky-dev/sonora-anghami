//! The envelope of Anghami's encrypted gateway calls (`authenticate`, `download`): gzip inside
//! libsodium's original ChaCha20-Poly1305 (8-byte nonce), framed as `##` + nonce + additional
//! data + ciphertext, and base64 on the way back. `API_NOTES.md` has where each piece comes from.

use std::io::{Read as _, Write as _};

use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chacha20::ChaCha20Legacy;
use chacha20::cipher::{KeyIvInit as _, StreamCipher as _, StreamCipherSeek as _};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use md5::{Digest as _, Md5};
use poly1305::Poly1305;
use poly1305::universal_hash::KeyInit as _;

/// What every key derivation starts from, as the web player has it.
const SALT: &str = "-Jlfi6:CFND;bpKs;svX]dj@";
/// The frame's lead-in, before the nonce.
const MARK: &[u8] = b"##";
const NONCE: usize = 8;
/// The random additional data each frame carries after the nonce.
const EXTRA: usize = 12;
const TAG: usize = 16;

/// Which way a call's derived key is for. The two directions take a different number of rounds.
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Request,
    Reply,
}

/// The key a call encrypts with before the session hands out its own, derived from the device
/// fingerprint and the call's `X-ANGH-TS` seconds.
pub(crate) fn derived(fingerprint: &str, ts: u64, direction: Direction) -> String {
    let fingerprint = fingerprint.to_lowercase();
    let sum: u32 = fingerprint.chars().map(u32::from).sum();
    let rounds = sum
        % match direction {
            Direction::Request => 7,
            Direction::Reply => 13,
        };
    let mut key = SALT.to_owned();
    for _ in 0..=rounds {
        key = md5_hex(&format!("{key}{fingerprint}{ts}"));
    }
    key
}

/// The signature `download` carries over its millisecond timestamp, tied to the user agent the
/// request goes out with.
pub(crate) fn ts_hashed(ts_ms: u64, agent: &str, signing_key: &str) -> String {
    md5_hex(&format!("{ts_ms}{}{signing_key}", STANDARD.encode(agent)))
}

/// Encrypts a call's parameters, joined as `k=v&k=v` without escaping as the web player does.
pub(crate) fn seal(params: &[(&str, String)], key: &str) -> Result<Vec<u8>> {
    let joined = params
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(joined.as_bytes())
        .context("cannot compress an anghami request")?;
    let plain = gzip
        .finish()
        .context("cannot compress an anghami request")?;
    let nonce: [u8; NONCE] = std::array::from_fn(|_| fastrand::u8(..));
    let extra: [u8; EXTRA] = std::array::from_fn(|_| fastrand::u8(..));
    let mut frame = Vec::with_capacity(MARK.len() + NONCE + EXTRA + plain.len() + TAG);
    frame.extend_from_slice(MARK);
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&extra);
    frame.extend_from_slice(&encrypt(key.as_bytes(), &nonce, &extra, plain)?);
    Ok(frame)
}

/// Decrypts a reply's base64 frame into its text, JSON on success and a short message such as
/// `bad request` otherwise.
pub(crate) fn open(reply: &str, key: &str) -> Result<String> {
    let raw = STANDARD
        .decode(reply.trim())
        .context("the anghami reply is not base64")?;
    let start = raw
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'#')
        .nth(1)
        .map(|(at, _)| at + 1)
        .context("the anghami reply has no frame")?;
    let body = &raw[start..];
    if body.len() < NONCE + EXTRA + TAG {
        bail!("the anghami reply is too short");
    }
    let (nonce, rest) = body.split_at(NONCE);
    let (extra, sealed) = rest.split_at(EXTRA);
    let plain = decrypt(key.as_bytes(), nonce, extra, sealed)?;
    let mut text = String::new();
    GzDecoder::new(plain.as_slice())
        .read_to_string(&mut text)
        .context("cannot decompress the anghami reply")?;
    Ok(text)
}

fn md5_hex(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// libsodium's `crypto_aead_chacha20poly1305_encrypt`: ciphertext then tag.
fn encrypt(key: &[u8], nonce: &[u8], extra: &[u8], mut plain: Vec<u8>) -> Result<Vec<u8>> {
    let (mut stream, mac_key) = keystream(key, nonce)?;
    stream.apply_keystream(&mut plain);
    let tag = tag(&mac_key, extra, &plain);
    plain.extend_from_slice(&tag);
    Ok(plain)
}

/// The reverse of [`encrypt`], refusing a frame whose tag does not match.
fn decrypt(key: &[u8], nonce: &[u8], extra: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    let (cipher, expected) = sealed.split_at(sealed.len() - TAG);
    let (mut stream, mac_key) = keystream(key, nonce)?;
    let actual = tag(&mac_key, extra, cipher);
    let differs = actual
        .iter()
        .zip(expected)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    if differs != 0 {
        bail!("the anghami reply does not match its key");
    }
    let mut plain = cipher.to_vec();
    stream.apply_keystream(&mut plain);
    Ok(plain)
}

/// The cipher placed at block 1, and the one-time Poly1305 key block 0 gives.
fn keystream(key: &[u8], nonce: &[u8]) -> Result<(ChaCha20Legacy, [u8; 32])> {
    let mut stream = ChaCha20Legacy::new_from_slices(key, nonce)
        .map_err(|_| anyhow::anyhow!("an anghami key is not 32 bytes"))?;
    let mut block = [0u8; 64];
    stream.apply_keystream(&mut block);
    stream.seek(64u64);
    let mut mac_key = [0u8; 32];
    mac_key.copy_from_slice(&block[..32]);
    Ok((stream, mac_key))
}

/// The original construction's tag: additional data, its length, ciphertext, its length, with
/// no padding between them.
fn tag(mac_key: &[u8; 32], extra: &[u8], cipher: &[u8]) -> [u8; TAG] {
    let mut message = Vec::with_capacity(extra.len() + cipher.len() + 16);
    message.extend_from_slice(extra);
    message.extend_from_slice(&(extra.len() as u64).to_le_bytes());
    message.extend_from_slice(cipher);
    message.extend_from_slice(&(cipher.len() as u64).to_le_bytes());
    let tag = Poly1305::new(mac_key.into()).compute_unpadded(&message);
    tag.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";
    const NONCE_BYTES: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Vectors from libsodium (through PyNaCl), so the hand-built construction matches it.
    #[test]
    fn matches_libsodium() {
        let extra: Vec<u8> = (100..112).collect();
        let sealed = encrypt(
            KEY,
            &NONCE_BYTES,
            &extra,
            b"type=authenticate&output=jsonhp".to_vec(),
        )
        .unwrap();
        assert_eq!(
            hex(&sealed),
            "0863537f9ccb3b57c51e96573a07195d62461245c1addb294f9b5d06643f70bd42d8ff090de16f1cd36cfade3dbef6"
        );
        let sealed = encrypt(KEY, &NONCE_BYTES, &[], b"hello".to_vec()).unwrap();
        assert_eq!(hex(&sealed), "147f4f76cefb1ce9bcdc354eda471cc96074fad5b2");
    }

    #[test]
    fn refuses_a_tampered_tag() {
        let mut sealed = encrypt(KEY, &NONCE_BYTES, b"ad", b"hello".to_vec()).unwrap();
        *sealed.last_mut().unwrap() ^= 1;
        assert!(decrypt(KEY, &NONCE_BYTES, b"ad", &sealed).is_err());
    }

    /// The derivation and the signature against values the web player's code gives.
    #[test]
    fn derives_keys_like_the_web_player() {
        let fingerprint = "Test-Fingerprint-0001";
        assert_eq!(
            derived(fingerprint, 1_797_173_072, Direction::Request),
            "0c9ec2cc3680440581693c762d5d70e8"
        );
        assert_eq!(
            derived(fingerprint, 1_797_173_072, Direction::Reply),
            "a5888f273506ec983e81396386622496"
        );
        assert_eq!(
            ts_hashed(1_797_173_148_076, "Sonora/1", "signing-key"),
            "522cfd0c6b18bdb2ee31726aa7f57345"
        );
    }

    /// A sealed request opens again once framed the way a reply is.
    #[test]
    fn a_sealed_frame_opens() {
        let key = derived("abc", 1, Direction::Request);
        let frame = seal(
            &[("fileid", "42".to_owned()), ("HQ", "196".to_owned())],
            &key,
        )
        .unwrap();
        assert_eq!(
            open(&STANDARD.encode(frame), &key).unwrap(),
            "fileid=42&HQ=196"
        );
    }
}

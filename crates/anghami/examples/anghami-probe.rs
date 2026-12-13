//! Read-only check of the Anghami gateway with a real account: sign-in, the profile, a stream
//! url, and the first bytes of the audio, which must open with an MP4 `ftyp` box. It prints the
//! stream's host and path only, never the token that unlocks it.
//!
//! Run with `ANGHAMI_COOKIES='<Cookie header from play.anghami.com>' cargo run --example
//! anghami-probe --package anghami`. Set `ANGHAMI_SONG=<id>` to try another song.

use anghami::{AnghamiClient, cookies};
use anyhow::{Context as _, Result, bail};
use music::MusicApi as _;

/// A song from Anghami's public catalog.
const SONG: &str = "1269651946";

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    let header = std::env::var("ANGHAMI_COOKIES").context("ANGHAMI_COOKIES is not set")?;
    let song = std::env::var("ANGHAMI_SONG").unwrap_or_else(|_| SONG.to_owned());
    let client = AnghamiClient::connect(&cookies(&header)?).await?;

    let profile = client.profile().await?;
    println!(
        "profile: {} ({}), picture: {}",
        profile.display_name,
        profile.id,
        profile.avatar.is_some()
    );

    let url = client.stream_url(&song).await?;
    let (place, _token) = url.split_once('?').unwrap_or((&url, ""));
    println!("stream: {place}");

    // `without_url` keeps the token out of any error this prints
    let head = client
        .http()
        .get(&url)
        .header("Range", "bytes=0-31")
        .send()
        .await
        .map_err(reqwest::Error::without_url)?
        .error_for_status()
        .map_err(reqwest::Error::without_url)?
        .bytes()
        .await
        .map_err(reqwest::Error::without_url)?;
    match head.get(4..8) {
        Some(b"ftyp") => println!("head: mp4 ({})", String::from_utf8_lossy(&head[8..12])),
        other => bail!("unexpected stream head: {other:02x?}"),
    }
    Ok(())
}

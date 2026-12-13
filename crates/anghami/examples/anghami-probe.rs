//! Read-only check of the Anghami gateway with a real account: sign-in, the profile, the
//! catalog calls, a stream url, and one second of audio decoded after a seek to 60 seconds,
//! the way playback decodes it. It prints the
//! stream's host and path only, never the token that unlocks it.
//!
//! Run with `ANGHAMI_COOKIES='<Cookie header from play.anghami.com>' cargo run --example
//! anghami-probe --package anghami`. Set `ANGHAMI_SONG=<id>` to try another song.

use std::time::Duration;

use anghami::{AnghamiClient, cookies};
use anyhow::{Context as _, Result, bail};
use music::MusicApi as _;
use music::vault::Recording;
use rodio::Source as _;
use sound::aac::Aac;
use sound::decode::Media;
use sound::stream::{Plain, Stream};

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

    let found = client.search("daft punk").await?;
    println!(
        "search songs: {} (first: {:?})",
        found.len(),
        found.first().map(|t| &t.name)
    );
    let albums = client.search_albums("daft punk").await?;
    println!("search albums: {}", albums.len());
    let artists = client.search_artists("daft punk").await?;
    let wegz = client.search_artists("wegz").await?;
    println!(
        "search wegz artists: {:?}",
        wegz.iter()
            .map(|a| (&a.name, a.id.as_str()))
            .collect::<Vec<_>>()
    );
    println!(
        "search artists: {} (first: {:?})",
        artists.len(),
        artists.first().map(|a| &a.name)
    );
    let playlists = client.search_playlists("daft punk").await?;
    println!("search playlists: {}", playlists.len());

    let track = client.track(&song).await?;
    println!(
        "track: {} by {} on {}, {:?}",
        track.name, track.artists, track.album, track.duration
    );
    let album_id = track.album_id.clone().context("the song names no album")?;
    let album = client.album(album_id.as_str()).await?;
    println!(
        "album: {} ({} songs, {:?})",
        album.album.name,
        album.tracks.len(),
        album.album.release_type
    );
    let artist_id = track.artist_refs[0]
        .id
        .clone()
        .context("the song names no artist")?;
    let artist = client.artist(artist_id.as_str()).await?;
    println!(
        "artist: {} ({} top songs, {} releases, bio: {}, followers: {:?})",
        artist.name,
        artist.top_tracks.len(),
        artist.albums.len(),
        artist.biography.is_some(),
        artist.followers
    );
    if let Some(list) = playlists.first() {
        let id = list.id.as_str();
        let detail = client.playlist(id).await?;
        println!(
            "playlist: {} ({} of {} songs)",
            detail.playlist.name,
            detail.tracks.len(),
            detail.playlist.track_count
        );
    }

    let url = client.stream_url(&song).await?;
    let (place, _token) = url.split_once('?').unwrap_or((&url, ""));
    println!("stream: {place}");

    // `without_url` keeps the token out of any error this prints
    let response = client
        .http()
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    let total = response.content_length();
    let stream = Stream::pulling(Recording::through(response), total, Plain)
        .primed()
        .await?;
    // decode the way playback does, on a blocking thread since the reader waits for bytes
    let (rate, channels, length, heard) = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut builder = rodio::Decoder::builder()
            .with_symphonia_decoder::<Aac>()
            .with_data(Media::new(stream.reader()))
            .with_seekable(true);
        if let Some(total) = total {
            builder = builder.with_byte_len(total);
        }
        let mut decoder = builder.build()?;
        decoder.try_seek(Duration::from_secs(60))?;
        let (rate, channels) = (decoder.sample_rate(), decoder.channels());
        let length = decoder.total_duration();
        let wanted = rate.get() as usize * channels.get() as usize;
        let heard = decoder
            .by_ref()
            .take(wanted)
            .filter(|sample| *sample != 0.)
            .count();
        Ok((rate, channels, length, heard))
    })
    .await??;
    println!(
        "decoded: {rate} Hz, {channels} channels, {length:?} long, {heard} non-silent samples in 1s after a seek to 60s"
    );
    if heard == 0 {
        bail!("the decoded audio is silent");
    }
    Ok(())
}

//! Playback for Anghami: what [`engine`] needs that is Anghami's own.
//!
//! Each song is one AAC file in MP4 on Anghami's CDN, in the clear, so the stream takes the bytes
//! as they come and rodio decodes them. The threads, the queue, the preload and the gapless join
//! are the engine's. Played songs go to the vault sealed, never as plain files, so a kept copy
//! plays in Sonora alone.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use engine::Fetch;
use music::vault::{Recording, Shelf};
use music::{Ask, PlaybackFactory, TrackId};
use reqwest::header::HeaderMap;
use sound::aac::Aac;
use sound::decode::{Decoded, Media};
use sound::ranged::{self, Address, Resuming};
use sound::stream::{Plain, Stream};

use crate::client::AnghamiClient;

/// Starts the playback engine for a session.
pub(crate) fn factory(client: AnghamiClient) -> Arc<dyn PlaybackFactory> {
    engine::factory(move |config| Anghami {
        client: client.clone(),
        shelf: config.vault.as_ref().map(|vault| vault.shelf("anghami")),
    })
}

struct Anghami {
    client: AnghamiClient,
    /// Where played songs are kept, sealed, so playing one again needs no download.
    shelf: Option<Shelf>,
}

/// Asks for a fresh url once the CDN refuses the one a download holds, as it does once the
/// url's token expires.
struct Renewal {
    client: AnghamiClient,
    song: String,
}

#[async_trait]
impl ranged::Renew for Renewal {
    async fn url(&self) -> Result<(String, HeaderMap)> {
        Ok((self.client.stream_url(&self.song).await?, HeaderMap::new()))
    }
}

impl Anghami {
    /// The song from the vault, when it was kept at the level the plan streams at now.
    async fn recall(&self, id: &str, level: &str) -> Option<Stream> {
        let kept = self.shelf.as_ref()?.find(id, level).await?;
        let stream = Stream::pulling(kept.source, Some(kept.length), Plain)
            .primed()
            .await
            .inspect_err(|error| log::warn!("playback: the kept copy of {id} broke: {error:#}"))
            .ok()?;
        log::debug!("playback: {id} started from the vault");
        Some(stream)
    }
}

#[async_trait]
impl Fetch for Anghami {
    type Loaded = Stream;

    fn name(&self) -> &'static str {
        "anghami"
    }

    fn shelf(&self) -> Option<&Shelf> {
        self.shelf.as_ref()
    }

    /// Plays a kept copy, or asks for a fresh stream url at the level the plan allows and opens
    /// it. The url is signed for the client's user agent, so the download goes through the same
    /// client, and asks for a new url if the old one is refused partway.
    async fn load(&self, track: &TrackId, _ask: Ask) -> Result<Stream> {
        let id = track.require_provider()?;
        let level = self.client.level().await;
        if let Some(stream) = self.recall(id, &level).await {
            return Ok(stream);
        }
        let url = self.client.stream_url(id).await?;
        let renewal = Arc::new(Renewal {
            client: self.client.clone(),
            song: id.to_owned(),
        });
        let address = Address::new("anghami", self.client.http().clone(), url).renewed(renewal);
        let file = Resuming::open(address).await?;
        let total = file.total();
        let body = match &self.shelf {
            // the vault asks once the whole file arrived; Anghami has no facts to keep beside it
            Some(shelf) => shelf.keep(id, &level, || Some(Vec::new()), file),
            None => Recording::through(file),
        };
        Stream::pulling(body, total, Plain).primed().await
    }

    async fn downloaded(&self, stream: &Stream) {
        stream.finished().await;
    }

    fn progress(&self, stream: &Stream) -> Option<f32> {
        let total = stream.total().filter(|total| *total > 0)?;
        Some(stream.arrived() as f32 / total as f32)
    }

    /// Builds a decoder over the stream and places it at `at`. A seek past what has arrived
    /// waits for the download to get there.
    fn open(&self, track: &TrackId, stream: &Stream, at: Duration) -> Option<Decoded> {
        let id = track.provider()?;
        let total = stream.total();
        let mut builder = rodio::Decoder::builder()
            .with_symphonia_decoder::<Aac>()
            .with_data(Media::new(stream.reader()))
            .with_seekable(total.is_some());
        if let Some(total) = total {
            builder = builder.with_byte_len(total);
        }
        let mut decoder = builder
            .build()
            .inspect_err(|error| {
                log::warn!("playback: cannot decode the anghami song {id}: {error}")
            })
            .ok()?;
        if !at.is_zero()
            && let Err(error) = rodio::Source::try_seek(&mut decoder, at)
        {
            log::warn!(
                "playback: cannot start the anghami song {id} at {}s: {error}",
                at.as_secs()
            );
        }
        Some(Decoded::new(decoder))
    }
}

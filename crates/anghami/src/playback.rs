//! Playback for Anghami: what [`engine`] needs that is Anghami's own.
//!
//! Each song is one AAC file in MP4 on Anghami's CDN, in the clear, so the stream takes the bytes
//! as they come and rodio decodes them. The threads, the queue, the preload and the gapless join
//! are the engine's. Nothing is kept on disk: Anghami has no vault shelf.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use engine::Fetch;
use music::vault::Recording;
use music::{Ask, PlaybackFactory, TrackId};
use sound::aac::Aac;
use sound::decode::{Decoded, Media};
use sound::stream::{Plain, Stream};

use crate::client::AnghamiClient;

/// Starts the playback engine for a session.
pub(crate) fn factory(client: AnghamiClient) -> Arc<dyn PlaybackFactory> {
    engine::factory(move |_config| Anghami {
        client: client.clone(),
    })
}

struct Anghami {
    client: AnghamiClient,
}

#[async_trait]
impl Fetch for Anghami {
    type Loaded = Stream;

    fn name(&self) -> &'static str {
        "anghami"
    }

    /// Asks for a fresh stream url, at the level the plan allows, and opens it. The url is
    /// signed for the client's user agent, so the download goes through the same client.
    async fn load(&self, track: &TrackId, _ask: Ask) -> Result<Stream> {
        let id = track.require_provider()?;
        let url = self.client.stream_url(id).await?;
        let response = self
            .client
            .http()
            .get(&url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(reqwest::Error::without_url)?;
        let total = response.content_length();
        Stream::pulling(Recording::through(response), total, Plain)
            .primed()
            .await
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

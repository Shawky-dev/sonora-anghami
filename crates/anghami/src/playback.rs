//! Playback for Anghami: what [`engine`] needs that is Anghami's own.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use engine::Fetch;
use music::{Ask, PlaybackFactory, TrackId};
use sound::decode::Decoded;

use crate::client::AnghamiClient;

/// Starts the playback engine for a session.
pub(crate) fn factory(client: AnghamiClient) -> Arc<dyn PlaybackFactory> {
    engine::factory(move |_config| Anghami {
        _client: client.clone(),
    })
}

struct Anghami {
    _client: AnghamiClient,
}

#[async_trait]
impl Fetch for Anghami {
    type Loaded = ();

    fn name(&self) -> &'static str {
        "anghami"
    }

    async fn load(&self, _track: &TrackId, _ask: Ask) -> Result<()> {
        anyhow::bail!("anghami playback is not in sonora yet")
    }

    fn open(&self, _track: &TrackId, _loaded: &(), _at: Duration) -> Option<Decoded> {
        None
    }
}

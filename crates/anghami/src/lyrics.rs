//! Anghami's own lyrics for its songs: timed line by line where Anghami has them, plain text
//! otherwise.

use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use music::{Lyrics, LyricsHit, LyricsLine, LyricsProvider, LyricsQuery};
use serde_json::Value;

use crate::auth::{self, Credentials};
use crate::client::{AnghamiClient, text};

/// The name the source goes by in the lyrics settings and in the saved source order.
pub const SOURCE: &str = "Anghami";
/// The kind Sonora gives the keys of Anghami's songs.
const KIND: &str = "anghami";

/// Asks Anghami for the lyrics of one of its own songs. Any other song, or no stored sign-in,
/// gets no answer. The lyrics call needs the session id alone, so the client is built from the
/// stored sign-in without opening a session of its own.
pub struct AnghamiLyrics {
    /// The client last made, with the sign-in it was made from.
    client: Mutex<Option<(Credentials, AnghamiClient)>>,
}

impl AnghamiLyrics {
    pub fn new() -> Self {
        Self {
            client: Mutex::new(None),
        }
    }

    /// A client for the stored sign-in, kept until the sign-in changes.
    fn client(&self) -> Option<AnghamiClient> {
        let stored = auth::load()?;
        let mut held = self
            .client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((known, client)) = held.as_ref()
            && *known == stored
        {
            return Some(client.clone());
        }
        let client = AnghamiClient::offline(&stored)
            .inspect_err(|error| log::warn!("anghami: cannot build the lyrics client: {error:#}"))
            .ok()?;
        *held = Some((stored, client.clone()));
        Some(client)
    }
}

impl Default for AnghamiLyrics {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LyricsProvider for AnghamiLyrics {
    fn name(&self) -> &'static str {
        SOURCE
    }

    async fn search(&self, query: &LyricsQuery) -> Result<Vec<LyricsHit>> {
        let Some(track) = query.key_for(KIND) else {
            return Ok(Vec::new());
        };
        let Some(client) = self.client() else {
            return Ok(Vec::new());
        };
        let reply = match client.rest("lyrics", &[("songid", &track.id)]).await {
            Ok(reply) => reply,
            // a song without lyrics is answered with 404
            Err(error) if not_found(&error) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        Ok(sheet(&reply)
            .map(|lyrics| lyrics::catalog::hit(SOURCE, query, lyrics))
            .into_iter()
            .collect())
    }
}

/// The lyrics in a reply: the timed lines when Anghami marks the song synced, the text
/// otherwise. A free plan's cut-short text (`truncated`) counts as none, since part of a song's
/// words would pass for all of them.
fn sheet(reply: &Value) -> Option<Lyrics> {
    if text(&reply["truncated"]) == "1" {
        return None;
    }
    let lines: Vec<LyricsLine> = reply["lyricssynced"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|line| {
            let start = line["milliseconds"].as_u64()?;
            let text = text(&line["line"]);
            // the list opens with an empty line at zero, which only marks the start
            (start > 0 || !text.is_empty()).then(|| LyricsLine {
                start: Duration::from_millis(start),
                text,
                ..LyricsLine::default()
            })
        })
        .collect();
    if reply["sync"].as_bool() == Some(true) && !lines.is_empty() {
        return Some(Lyrics::Synced {
            lines: lines.into(),
        });
    }
    ["lyricsunsynced", "lyrics"]
        .into_iter()
        .map(|key| text(&reply[key]))
        .find(|words| !words.trim().is_empty())
        .map(lyrics::plain)
}

fn not_found(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<reqwest::Error>())
        .any(|cause| cause.status() == Some(reqwest::StatusCode::NOT_FOUND))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_timed_lines_and_drops_the_opening_marker() {
        let reply = json!({"sync": true, "lyrics": "a\nb", "lyricssynced": [
            {"line": "", "milliseconds": 0},
            {"line": "I was wondering", "milliseconds": 11610},
            {"line": "", "milliseconds": 15000}
        ]});
        let Some(Lyrics::Synced { lines }) = sheet(&reply) else {
            panic!("expected timed lyrics");
        };
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start, Duration::from_millis(11_610));
        assert_eq!(lines[0].text, "I was wondering");
    }

    #[test]
    fn falls_back_to_text_and_skips_cut_short_lyrics() {
        let plain = json!({"sync": false, "lyrics": "إيه؟ إيه؟\nيا اللي ناسيني"});
        assert!(matches!(sheet(&plain), Some(Lyrics::Plain { .. })));
        let cut = json!({"sync": false, "truncated": 1, "lyrics": "the first lines"});
        assert!(sheet(&cut).is_none());
        assert!(sheet(&json!({"sync": false, "lyrics": ""})).is_none());
    }
}

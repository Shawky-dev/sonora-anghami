//! What Sonora asks of a provider, answered from Anghami's gateway.

use std::collections::HashMap;

use anyhow::Result;
use async_trait::async_trait;
use music::{
    Album, AlbumDetail, Artist, ArtistProfile, Credit, MediaKind, MusicApi, Playlist,
    PlaylistDetail, SavedArtist, Track, UserProfile,
};

use crate::client::AnghamiClient;

const SHARE: &str = "https://play.anghami.com";

#[async_trait]
impl MusicApi for AnghamiClient {
    fn share_url(&self, kind: MediaKind, id: &str) -> Option<String> {
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let kind = match kind {
            MediaKind::Track => "song",
            MediaKind::Album => "album",
            MediaKind::Artist => "artist",
            MediaKind::Playlist => "playlist",
        };
        Some(format!("{SHARE}/{kind}/{id}"))
    }

    async fn profile(&self) -> Result<UserProfile> {
        Ok(AnghamiClient::profile(self).await)
    }

    async fn artist(&self, _artist_id: &str) -> Result<Artist> {
        Err(not_yet())
    }

    async fn artist_profile(&self, _artist_id: &str) -> Result<ArtistProfile> {
        Err(not_yet())
    }

    async fn artist_images(&self, _ids: Vec<String>) -> Result<HashMap<String, String>> {
        Ok(HashMap::new())
    }

    async fn saved_tracks(&self) -> Result<Vec<Track>> {
        Err(not_yet())
    }

    async fn set_track_saved(&self, _track_id: &str, _saved: bool) -> Result<()> {
        Err(not_yet())
    }

    async fn track(&self, _track_id: &str) -> Result<Track> {
        Err(not_yet())
    }

    async fn credits(&self, _track_id: &str) -> Result<Vec<Credit>> {
        Ok(Vec::new())
    }

    async fn playlists(&self) -> Result<Vec<Playlist>> {
        Err(not_yet())
    }

    async fn create_playlist(&self, _name: &str) -> Result<String> {
        Err(not_yet())
    }

    async fn rename_playlist(&self, _playlist_id: &str, _name: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn delete_playlist(&self, _playlist_id: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn remove_playlist_from_library(&self, _playlist_id: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn add_playlist_to_library(&self, _playlist_id: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn add_track_to_playlist(&self, _playlist_id: &str, _track_id: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn remove_track_from_playlist(&self, _playlist_id: &str, _track_id: &str) -> Result<()> {
        Err(not_yet())
    }

    async fn saved_albums(&self) -> Result<Vec<Album>> {
        Err(not_yet())
    }

    async fn set_album_saved(&self, _album_id: &str, _saved: bool) -> Result<()> {
        Err(not_yet())
    }

    async fn saved_artists(&self) -> Result<Vec<SavedArtist>> {
        Err(not_yet())
    }

    async fn set_artist_saved(&self, _artist_id: &str, _saved: bool) -> Result<()> {
        Err(not_yet())
    }

    async fn album(&self, _album_id: &str) -> Result<AlbumDetail> {
        Err(not_yet())
    }

    async fn album_tracks(&self, _album_id: &str) -> Result<Vec<Track>> {
        Err(not_yet())
    }

    async fn playlist(&self, _playlist_id: &str) -> Result<PlaylistDetail> {
        Err(not_yet())
    }

    async fn playlist_tracks(&self, _playlist_id: &str) -> Result<Vec<Track>> {
        Err(not_yet())
    }

    async fn playlist_covers(&self, _playlist_id: &str, _wanted: usize) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn search(&self, _query: &str) -> Result<Vec<Track>> {
        Err(not_yet())
    }
}

/// What a call the provider does not answer yet says.
fn not_yet() -> anyhow::Error {
    anyhow::anyhow!("anghami does not offer this in sonora yet")
}

//! What Sonora asks of a provider, answered from Anghami's gateway.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use futures::StreamExt as _;
use music::{
    Album, AlbumDetail, Artist, ArtistProfile, CoverSize, Credit, MediaKind, MusicApi, Playlist,
    PlaylistDetail, SavedArtist, Stream, Track, UserProfile,
};
use serde_json::Value;

use crate::client::{AnghamiClient, Signed, is_refused, text};
use crate::wire;

const SHARE: &str = "https://play.anghami.com";
const SEARCH: &str = "rest/v2/GETSearchResults.view";
/// The name the account's liked songs playlist goes by in `GETplaylists` and `PUTplaylist`.
const LIKES: &str = "$1234567890LIKED#";
/// What the names of the account's built-in lists start with.
const SPECIAL: &str = "$1234567890";
/// How many songs one page of a playlist holds.
const PLAYLIST_PAGE: usize = 200;
/// A bound on the pages a playlist is read in, far above the 5000 songs Anghami allows.
const MOST_PAGES: usize = 40;
/// The artist page sections that are the artist's own releases, newest kinds first.
const RELEASES: &[&str] = &["albums_new", "singles_new", "live_albums"];
/// How many artist pages `artist_images` reads at once.
const AT_ONCE: usize = 4;

#[async_trait]
impl MusicApi for AnghamiClient {
    fn cover_at(&self, cover: &str, size: CoverSize) -> Option<String> {
        let edge = match size {
            CoverSize::Large => wire::LARGE,
            CoverSize::Full => wire::LARGEST,
        };
        wire::thumbnail_at(cover, edge)
    }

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

    async fn artist(&self, artist_id: &str) -> Result<Artist> {
        let (first, second) = self.artist_pages(artist_id).await?;
        let cover = text(&first["ArtistArt"]);
        let mut albums: Vec<Album> = [&first, &second]
            .into_iter()
            .flat_map(|page| wire::grouped(page, RELEASES))
            .filter_map(wire::album)
            .collect();
        albums.sort_by_key(|album| std::cmp::Reverse(album.release_date));
        Ok(Artist {
            name: text(&first["name"]),
            cover_large: wire::cover_at(&cover, wire::LARGE),
            biography: wire::section_text(&second, "bio"),
            followers: text(&first["numFollowers"]).parse().ok(),
            top_tracks: wire::grouped(&first, &["trending"])
                .into_iter()
                .filter_map(wire::track)
                .collect(),
            albums,
            ..Artist::default()
        })
    }

    async fn artist_profile(&self, artist_id: &str) -> Result<ArtistProfile> {
        let page = self.artist_page(artist_id, "1").await?;
        Ok(ArtistProfile {
            name: text(&page["name"]),
            cover_large: wire::cover_at(&text(&page["ArtistArt"]), wire::LARGE),
            biography: wire::section_text(&page, "bio"),
        })
    }

    async fn artist_images(&self, ids: Vec<String>) -> Result<HashMap<String, String>> {
        let found = futures::stream::iter(ids)
            .map(|id| async move {
                let page = self.artist_page(&id, "1").await.ok()?;
                let cover = wire::cover_at(&text(&page["ArtistArt"]), wire::LARGE)?;
                Some((id, cover))
            })
            .buffer_unordered(AT_ONCE)
            .filter_map(|found| async move { found })
            .collect()
            .await;
        Ok(found)
    }

    async fn saved_tracks(&self) -> Result<Vec<Track>> {
        let mine = self.gateway("GETplaylists", &[], Signed::Yes).await?;
        let likes = wire::items(&mine, "playlist")
            .into_iter()
            .find(|list| text(&list["name"]) == LIKES)
            .context("anghami lists no liked songs playlist")?;
        Ok(self.playlist_pages(&text(&likes["id"])).await?.1)
    }

    async fn set_track_saved(&self, track_id: &str, saved: bool) -> Result<()> {
        let action = if saved { "append" } else { "delete" };
        let form = [
            ("type", "PUTplaylist"),
            ("name", LIKES),
            ("songid", track_id),
            ("action", action),
            ("extras", ""),
        ];
        self.gateway_post("PUTplaylist", &form).await?;
        Ok(())
    }

    async fn track(&self, track_id: &str) -> Result<Track> {
        let reply = self
            .gateway(
                "GETsongdata",
                &[("songid", track_id), ("extras", "")],
                Signed::No,
            )
            .await?;
        wire::track(&reply).with_context(|| format!("anghami has no song {track_id}"))
    }

    /// Counts the play on Anghami's side, as the web player does for every song it leaves,
    /// however short.
    async fn streamed(&self, stream: Stream) -> Result<()> {
        let length = self.track(&stream.track_id).await?.duration.as_secs_f64();
        let played = stream.played.as_secs_f64();
        let share = match length > 0. {
            true => (played / length).min(1.),
            false => 0.,
        };
        let at = stream
            .started
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .to_string();
        let (played, share) = (played.to_string(), share.to_string());
        self.gateway(
            "REGISTERwebplay",
            &[
                ("songid", &stream.track_id),
                ("playsecs", &played),
                ("playper", &share),
                ("localtimestamp", &at),
                ("RetrievalMode", "Streamed"),
                ("is_SPQ_broadcaster", "false"),
            ],
            Signed::Yes,
        )
        .await?;
        Ok(())
    }

    async fn credits(&self, _track_id: &str) -> Result<Vec<Credit>> {
        Ok(Vec::new())
    }

    async fn playlists(&self) -> Result<Vec<Playlist>> {
        let mine = self.gateway("GETplaylists", &[], Signed::Yes).await?;
        let me = AnghamiClient::profile(self).await.id;
        Ok(wire::items(&mine, "playlist")
            .into_iter()
            // `$1234567890LIKED#` and its kin are the likes, downloads and podcasts lists
            .filter(|list| !text(&list["name"]).starts_with(SPECIAL))
            .filter_map(wire::playlist)
            .map(|list| Playlist {
                owned: list.owner_id == me,
                ..list
            })
            .collect())
    }

    async fn create_playlist(&self, name: &str) -> Result<String> {
        let form = [("type", "PUTplaylist"), ("name", name), ("public", "false")];
        let reply = self.gateway_post("PUTplaylist", &form).await?;
        Some(text(&reply["playlist"]["id"]))
            .filter(|id| !id.is_empty())
            .context("anghami made the playlist but named no id for it")
    }

    async fn rename_playlist(&self, playlist_id: &str, name: &str) -> Result<()> {
        self.edit_playlist(playlist_id, &[("action", "update"), ("newname", name)])
            .await
    }

    async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        self.edit_playlist(playlist_id, &[("action", "delete")])
            .await
    }

    async fn remove_playlist_from_library(&self, playlist_id: &str) -> Result<()> {
        self.edit_playlist(playlist_id, &[("action", "unsubscribe")])
            .await
    }

    async fn add_playlist_to_library(&self, playlist_id: &str) -> Result<()> {
        self.edit_playlist(playlist_id, &[("action", "subscribe")])
            .await
    }

    async fn add_track_to_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        self.add_tracks_to_playlist(playlist_id, &[track_id.to_owned()])
            .await
    }

    /// Anghami takes every song of one add in a single call, comma separated.
    async fn add_tracks_to_playlist(&self, playlist_id: &str, track_ids: &[String]) -> Result<()> {
        let songs = track_ids.join(",");
        self.edit_songs(playlist_id, &[("action", "append"), ("songID", &songs)])
            .await
    }

    async fn remove_track_from_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        self.edit_songs(playlist_id, &[("action", "delete"), ("songid", track_id)])
            .await
    }

    async fn saved_albums(&self) -> Result<Vec<Album>> {
        let reply = self.gateway("GETlikedalbums", &[], Signed::Yes).await?;
        Ok(wire::items(&reply, "album")
            .into_iter()
            .filter_map(wire::album)
            .collect())
    }

    async fn set_album_saved(&self, album_id: &str, saved: bool) -> Result<()> {
        let action = if saved { "like" } else { "unlike" };
        let form = [
            ("type", "LIKEalbum"),
            ("action", action),
            ("albumid", album_id),
        ];
        self.gateway_post("LIKEalbum", &form).await?;
        Ok(())
    }

    async fn saved_artists(&self) -> Result<Vec<SavedArtist>> {
        let reply = self
            .gateway("GETfollowArtistList", &[], Signed::Yes)
            .await?;
        Ok(wire::items(&reply, "artist")
            .into_iter()
            .filter_map(wire::artist)
            .collect())
    }

    async fn set_artist_saved(&self, artist_id: &str, saved: bool) -> Result<()> {
        let action = if saved { "follow" } else { "unfollow" };
        let form = [
            ("type", "followARTIST"),
            ("action", action),
            ("artistid", artist_id),
        ];
        self.gateway_post("followARTIST", &form).await?;
        Ok(())
    }

    async fn album(&self, album_id: &str) -> Result<AlbumDetail> {
        let reply = self
            .gateway("GETalbumdata", &[("albumId", album_id)], Signed::Yes)
            .await?;
        let album =
            wire::album(&reply).with_context(|| format!("anghami has no album {album_id}"))?;
        let tracks = wire::items(&reply, "song")
            .into_iter()
            .filter_map(wire::track)
            .collect();
        Ok(AlbumDetail {
            album,
            tracks,
            release_at: None,
        })
    }

    async fn album_tracks(&self, album_id: &str) -> Result<Vec<Track>> {
        Ok(self.album(album_id).await?.tracks)
    }

    async fn playlist(&self, playlist_id: &str) -> Result<PlaylistDetail> {
        let (header, tracks) = self.playlist_pages(playlist_id).await?;
        let playlist = wire::playlist(&header)
            .with_context(|| format!("anghami has no playlist {playlist_id}"))?;
        Ok(PlaylistDetail {
            playlist,
            tracks,
            continuation: None,
        })
    }

    async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>> {
        Ok(self.playlist_pages(playlist_id).await?.1)
    }

    async fn playlist_covers(&self, _playlist_id: &str, _wanted: usize) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn search(&self, query: &str) -> Result<Vec<Track>> {
        let reply = self.search_for(query, "song").await?;
        Ok(wire::items(&reply, "song")
            .into_iter()
            .filter_map(wire::track)
            .collect())
    }

    async fn search_albums(&self, query: &str) -> Result<Vec<Album>> {
        let reply = self.search_for(query, "album").await?;
        Ok(wire::items(&reply, "album")
            .into_iter()
            .filter_map(wire::album)
            .collect())
    }

    async fn search_playlists(&self, query: &str) -> Result<Vec<Playlist>> {
        let reply = self.search_for(query, "playlist").await?;
        Ok(wire::items(&reply, "playlist")
            .into_iter()
            .filter_map(wire::playlist)
            .collect())
    }

    /// The `artist` filter answers nothing, so artists come from the mixed top results. Search
    /// also lists artists whose page Anghami refuses in the listener's country, with nothing to
    /// tell them apart, so each one's page is asked for and the refused ones are left out.
    async fn search_artists(&self, query: &str) -> Result<Vec<SavedArtist>> {
        let reply = self.search_for(query, "top").await?;
        let artists: Vec<SavedArtist> = wire::items(&reply, "artist")
            .into_iter()
            .filter_map(wire::artist)
            .collect();
        let pages = futures::future::join_all(
            artists
                .iter()
                .map(|artist| self.artist_page(artist.id.as_str(), "0")),
        )
        .await;
        Ok(artists
            .into_iter()
            .zip(pages)
            .filter(|(_, page)| !page.as_ref().is_err_and(is_refused))
            .map(|(artist, _)| artist)
            .collect())
    }
}

impl AnghamiClient {
    /// An `UPDATEplaylist` call on one playlist: rename, delete, follow or unfollow.
    async fn edit_playlist(&self, playlist_id: &str, params: &[(&str, &str)]) -> Result<()> {
        let mut form = vec![("type", "UPDATEplaylist"), ("playlistid", playlist_id)];
        form.extend_from_slice(params);
        self.gateway_post("UPDATEplaylist", &form).await?;
        Ok(())
    }

    /// A `PUTplaylist` call on the songs of one playlist.
    async fn edit_songs(&self, playlist_id: &str, params: &[(&str, &str)]) -> Result<()> {
        let mut form = vec![("type", "PUTplaylist"), ("playlistid", playlist_id)];
        form.extend_from_slice(params);
        self.gateway_post("PUTplaylist", &form).await?;
        Ok(())
    }

    /// One page of search results of `filter` (`song`, `album`, `playlist` or `top`).
    async fn search_for(&self, query: &str, filter: &str) -> Result<Value> {
        self.rest(
            SEARCH,
            &[
                ("query", query),
                ("page", "0"),
                ("filter_type", filter),
                ("simple_results", "true"),
            ],
        )
        .await
    }

    /// One page of an artist: 0 holds the top songs and albums, 1 the singles and the biography.
    async fn artist_page(&self, artist_id: &str, page: &str) -> Result<Value> {
        self.gateway(
            "GETartistprofile",
            &[("artistId", artist_id), ("page", page)],
            Signed::Yes,
        )
        .await
    }

    async fn artist_pages(&self, artist_id: &str) -> Result<(Value, Value)> {
        let (first, second) = futures::join!(
            self.artist_page(artist_id, "0"),
            self.artist_page(artist_id, "1")
        );
        Ok((first?, second.unwrap_or(Value::Null)))
    }

    /// A playlist's header and every song, read 200 at a time until a page comes up short.
    async fn playlist_pages(&self, playlist_id: &str) -> Result<(Value, Vec<Track>)> {
        let mut header = Value::Null;
        let mut tracks = Vec::new();
        for page in 0..MOST_PAGES {
            let page = page.to_string();
            let reply = self
                .gateway(
                    "GETplaylistdata",
                    &[("playlistid", playlist_id), ("page", &page)],
                    Signed::Yes,
                )
                .await?;
            let songs = wire::items(&reply, "song");
            let full = songs.len() >= PLAYLIST_PAGE;
            tracks.extend(songs.into_iter().filter_map(wire::track));
            if header.is_null() {
                header = reply;
            }
            if !full {
                break;
            }
        }
        Ok((header, tracks))
    }
}

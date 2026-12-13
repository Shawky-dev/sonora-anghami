//! Anghami's replies read into Sonora's models, and the urls built from their ids. The gateway
//! sends most numbers and flags as text (`"208.00"`, `"True"`, `"1"`), so every field is read
//! through the lenient helpers at the bottom.

use std::time::Duration;

use music::{
    Album, ArtistRef, ItemId, Playlist, ReleaseDate, ReleaseType, SavedArtist, Track, TrackId,
    TrackMeta,
};
use serde_json::Value;

use crate::client::text;

/// Anghami's image server. It sizes any cover id to the pixels asked for, up to [`LARGEST`].
const ARTWORK: &str = "https://artwork.anghcdn.co/webp/?id=";
/// The biggest edge the image server hands out; it answers a larger ask with this one.
pub(crate) const LARGEST: u32 = 1024;
/// The edge of the covers lists and pages show.
const LISTED: u32 = 300;
/// The edge of the cover a header shows.
pub(crate) const LARGE: u32 = 640;

/// A cover id as an image url `edge` pixels square.
pub(crate) fn cover_at(id: &str, edge: u32) -> Option<String> {
    let id = id.trim();
    if id.is_empty() || id == "0" || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("{ARTWORK}{id}&size={}", edge.clamp(1, LARGEST)))
}

/// A cover url this provider made, asked for again at `edge` pixels.
pub(crate) fn thumbnail_at(cover: &str, edge: u32) -> Option<String> {
    let rest = cover.strip_prefix(ARTWORK)?;
    let id = rest.split('&').next()?;
    cover_at(id, edge)
}

/// A song, from any reply that lists one: search, album, artist, playlist or `GETsongdata`.
pub(crate) fn track(value: &Value) -> Option<Track> {
    let song = id(&value["id"])?;
    let artist = text(&value["artist"]);
    let artist_refs = vec![ArtistRef {
        name: artist.clone(),
        id: id(&value["artistID"]).map(ItemId::provider),
        channel: false,
    }];
    let cover = first(value, &["coverArt", "AlbumArt"]).and_then(|cover| cover_at(&cover, LISTED));
    Some(Track {
        id: Some(TrackId::Provider(song)),
        name: text(&value["title"]),
        playable: true,
        artists: artist.into(),
        artist_refs: artist_refs.into(),
        album: text(&value["album"]).into(),
        album_id: id(&value["albumID"]).map(ItemId::provider),
        cover: cover.map(Into::into),
        duration: Duration::from_secs_f64(number(&value["duration"]).unwrap_or(0.).max(0.)),
        release_date: released(value),
        explicit: flag(&value["explicit"]),
        track_number: number(&value["track"]).unwrap_or(0.) as u32,
        disc_number: 1,
        genres: Some(text(&value["genre"]))
            .filter(|genre| !genre.is_empty())
            .into_iter()
            .collect(),
        meta: TrackMeta {
            playcount: number(&value["plays"]).map(|plays| plays as u64),
            ..TrackMeta::default()
        }
        .into(),
        ..Track::default()
    })
}

/// An album, from an album page's header or from a list of them.
pub(crate) fn album(value: &Value) -> Option<Album> {
    let id = id(&value["id"])?;
    let artist = first(value, &["artistname", "artist"]).unwrap_or_default();
    let cover = text(&value["coverArt"]);
    Some(Album {
        id: ItemId::provider(id),
        name: text(&value["title"]),
        artist_refs: vec![ArtistRef {
            name: artist.clone(),
            id: first(value, &["artistID", "artistid"])
                .as_deref()
                .and_then(|artist| self::id(&Value::from(artist)))
                .map(ItemId::provider),
            channel: false,
        }],
        artists: artist,
        cover: cover_at(&cover, LISTED),
        cover_large: cover_at(&cover, LARGE),
        release_type: match text(&value["album_release_type"]).as_str() {
            "2" => ReleaseType::Single,
            "3" => ReleaseType::Ep,
            _ => ReleaseType::Album,
        },
        year: number(&value["year"]).unwrap_or(0.) as i32,
        track_count: number(&value["nbrsongs"]).unwrap_or(0.) as u32,
        release_date: released(value),
        ..Album::default()
    })
}

/// A playlist, from a playlist page's header, a search or the account's list.
pub(crate) fn playlist(value: &Value) -> Option<Playlist> {
    let id = first(value, &["id", "playlistid"]).and_then(|id| self::id(&Value::from(id)))?;
    Some(Playlist {
        id: ItemId::provider(id),
        name: first(value, &["title", "name", "PlaylistName"]).unwrap_or_default(),
        owner: first(value, &["OwnerName", "ownerName"]).unwrap_or_default(),
        owner_id: first(value, &["OwnerID", "UserID"]).unwrap_or_default(),
        owned: flag(&value["canedit"]),
        public: flag(&value["public"]),
        cover: first(value, &["coverArt", "coverArtID"]).and_then(|cover| cover_at(&cover, LISTED)),
        track_count: first(value, &["PlaylistCount", "count"])
            .and_then(|count| count.parse().ok())
            .unwrap_or(0),
        modified_at: first(value, &["modified_timestamp", "timestamp"])
            .and_then(|at| at.parse().ok())
            .filter(|at| *at > 0),
        ..Playlist::default()
    })
}

/// An artist from a search or a list of followed artists.
pub(crate) fn artist(value: &Value) -> Option<SavedArtist> {
    Some(SavedArtist {
        id: ItemId::provider(id(&value["id"])?),
        name: first(value, &["name", "title"]).unwrap_or_default(),
        // search sends `ArtistArt`, the followed artists list `coverArt`
        cover: first(value, &["ArtistArt", "coverArt"]).and_then(|cover| cover_at(&cover, LISTED)),
        added_at: None,
    })
}

/// The items of every section of a reply whose `type` (or, in mixed search results,
/// `generictype`) is `kind`, in page order. The songs Anghami suggests adding to a playlist of
/// the listener's own come as a second song section, marked `suggestionstoadd`, and are left out.
pub(crate) fn items<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|section| section.get("suggestionstoadd").is_none())
        .flat_map(|section| {
            let mixed = text(&section["type"]) == "genericitem";
            let typed = text(&section["type"]) == kind;
            section["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(move |item| typed || (mixed && text(&item["generictype"]) == kind))
        })
        .collect()
}

/// The sections of a reply whose `group` is one of `groups`, their items in page order.
pub(crate) fn grouped<'a>(reply: &'a Value, groups: &[&str]) -> Vec<&'a Value> {
    reply["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|section| groups.contains(&text(&section["group"]).as_str()))
        .flat_map(|section| section["data"].as_array().into_iter().flatten())
        .collect()
}

/// The text of the first section whose `type` is `kind`, as a biography section carries it.
pub(crate) fn section_text(reply: &Value, kind: &str) -> Option<String> {
    reply["sections"]
        .as_array()?
        .iter()
        .find(|section| text(&section["type"]) == kind)
        .map(|section| text(&section["text"]))
        .filter(|text| !text.trim().is_empty())
}

/// An id is digits; anything else (empty, `0`, a `local:` upload) names nothing playable.
fn id(value: &Value) -> Option<String> {
    let id = text(value);
    (!id.is_empty() && id != "0" && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

/// The first of `keys` that holds non-empty text.
fn first(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .map(|key| text(&value[*key]))
        .find(|found| !found.trim().is_empty() && found != "None")
}

/// A number the gateway sent as a number or as text.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A flag the gateway sent as a bool, a number or text.
fn flag(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.),
        Value::String(text) => matches!(text.trim(), "1" | "true" | "True"),
        _ => false,
    }
}

/// The release date, falling back to the year alone.
fn released(value: &Value) -> Option<ReleaseDate> {
    first(value, &["releasedate", "release_date"])
        .and_then(|date| ReleaseDate::parse(&date))
        .or_else(|| ReleaseDate::parse(&text(&value["year"])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resizes_only_its_own_covers() {
        let cover = cover_at("257835068", 296).unwrap();
        assert_eq!(
            thumbnail_at(&cover, 64).as_deref(),
            Some("https://artwork.anghcdn.co/webp/?id=257835068&size=64")
        );
        assert_eq!(
            thumbnail_at(&cover, 4000).as_deref(),
            Some("https://artwork.anghcdn.co/webp/?id=257835068&size=1024")
        );
        assert_eq!(thumbnail_at("https://example.com/a.jpg", 64), None);
        assert_eq!(cover_at("", 64), None);
    }

    /// Search sends numbers as text and a date with a time and zone after it.
    #[test]
    fn reads_a_song_sent_as_text() {
        let song = json!({
            "id": "18301355", "title": "Starboy", "artist": "The Weeknd", "artistID": "54561",
            "album": "Starboy", "albumID": "1897356", "duration": "231.50", "track": "1",
            "coverArt": "2290982", "explicit": "1", "plays": "19144421",
            "releasedate": "2016-09-22 00:00:00 +0000 UTC", "genre": "Pop"
        });
        let track = track(&song).unwrap();
        assert_eq!(track.provider_id(), Some("18301355"));
        assert_eq!(track.duration, Duration::from_millis(231_500));
        assert!(track.explicit);
        assert_eq!(track.release_date.map(ReleaseDate::year), Some(2016));
        assert_eq!(track.artist_refs[0].id, Some(ItemId::provider("54561")));
    }

    /// A song uploaded from a computer has a `local:` id and no catalog entry.
    #[test]
    fn skips_an_uploaded_song() {
        assert!(track(&json!({"id": "local:1116849", "title": "x"})).is_none());
    }

    #[test]
    fn leaves_out_suggested_songs() {
        let reply = json!({"sections": [
            {"type": "song", "data": [{"id": "1"}]},
            {"type": "song", "suggestionstoadd": 1, "data": [{"id": "2"}]}
        ]});
        let songs: Vec<_> = items(&reply, "song")
            .iter()
            .map(|item| text(&item["id"]))
            .collect();
        assert_eq!(songs, ["1"]);
    }

    #[test]
    fn reads_release_types() {
        let single = json!({"id": "1", "title": "a", "album_release_type": "2"});
        assert_eq!(album(&single).unwrap().release_type, ReleaseType::Single);
        let ep = json!({"id": "1", "title": "a", "album_release_type": 3});
        assert_eq!(album(&ep).unwrap().release_type, ReleaseType::Ep);
    }

    /// Mixed search results keep only the kind asked for.
    #[test]
    fn picks_items_of_one_kind() {
        let reply = json!({"sections": [{"type": "genericitem", "data": [
            {"id": "1", "generictype": "artist"},
            {"id": "2", "generictype": "song"}
        ]}, {"type": "video", "data": [{"id": "3"}]}]});
        let songs: Vec<_> = items(&reply, "song")
            .iter()
            .map(|item| text(&item["id"]))
            .collect();
        assert_eq!(songs, ["2"]);
    }
}

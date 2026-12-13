# Anghami web API notes

Written from one HAR capture of play.anghami.com (Firefox, signed in, 2026-12-13). The capture
itself is never committed. No cookie, session or token value appears here, and the ids below are
public catalog ids, not account ids.

## Hosts

| Host | What |
|---|---|
| `coussa.anghami.com` | the whole JSON API: `/gateway.php?type=…` plus newer REST paths |
| `silo.anghami.com/events` | analytics, protobuf. Ignore. |
| `artwork.anghcdn.co` | cover art |
| `play.anghami.com` | the web player itself and share links |
| `play.anghami.com/_fs-ch-…/check-detection` | bot detection: a libsodium/BLAKE2b proof-of-work WASM module ships inline |

## Session

- **Proof cookie: `appsidsave`** (about 143 characters, set on `.anghami.com`). It plays the part
  of Deezer's `arl`. Its value is the session id the client sends everywhere else:
  - `sid=` and `appsid=` query parameters on every `coussa` call;
  - the `X-Angh-Session` header on encrypted calls.
- Other cookies the player keeps: `fingerprint` (also sent as the `fingerprint` and `udid`
  parameters and the `X-Angh-UDID` header), `anlastuid` (the user id), `sss`, `ssss`, `resss`,
  `junid` and `logouttime`. Plus analytics cookies (`_ga`, `_fbp`, amplitude).
- **The session rotates.** Each page load calls `POST /gateway.php?type=authenticate&reauthenticate=true`
  with a ~2.3 KB `re_token` parameter (reCAPTCHA by its name, with `disableCaptcha=false` next
  to it) and an **encrypted** body. The reply sets a new `appsidsave` and the `sss`, `ssss` and
  `resss` cookies. Three different `sid` values appear in one two-minute capture.
- Plain GET calls carry no special header: `sid` and `fingerprint` in the query, plus an
  `Origin`/`Referer` of `https://play.anghami.com/`.

**Open question 1:** how long does a pasted `appsidsave` keep working without calling
`authenticate` again? If it expires quickly, cookie sign-in alone won't hold a session, because
`authenticate` needs a reCAPTCHA token and the encrypted payload.

## Common query parameters

`lang=en&language=en&output=jsonhp&web2=true&sid=…&fingerprint=…`, plus
`angh_type=<same as type>` on `gateway.php`. The REST paths add `appsid=…&userlanguageprod=en`.

Every reply carries `status: "ok"`, `angtime`, `version` and `webplayer`.

## Catalog

All are `GET https://coussa.anghami.com/…`.

| Call | Path and params | Reply |
|---|---|---|
| Search | `/rest/v2/GETSearchResults.view?query=…&page=0&filter_type=top&simple_results=true` | `sections[0].data[]` of mixed items told apart by `generictype` (`song`, `album`, `artist`). `filters[]` lists the other `filter_type` values: `song`, `songs_by_lyrics`, `album`, `artist`, `playlist`, `podcast`, `profile`. `results_count` gives the size. |
| Album | `/gateway.php?type=GETalbumdata&albumId=…` | album fields at the top (`id`, `title`, `coverArt`, `artistID`, `artistname`, `year`, `releasedate`, `nbrsongs`, `songids[]`, `liked`), songs in `sections[type=song].data[]` |
| Artist | `/gateway.php?type=GETartistprofile&artistId=…` | `name`, `ArtistArt`, `numFollowers`, `following`, `sections[]`: `latestsong`, `trending` (songs, `alltitle: "More"`), `albums_new`, …; `moreSections=1` and `page=0` suggest the paging is `&page=N` |
| Playlist | `/gateway.php?type=GETplaylistdata&playlistid=…&buffered=1` | header fields (`title`, `coverArt`, `OwnerName`, `PlaylistCount`, `canedit`, `followers`), the full id order in `songorder` (comma-separated), songs in **`songbuffers[]`** (see below) |
| Lyrics | `/lyrics?songid=…` | captured but not needed yet |

### Song JSON (album and artist pages)

`id`, `title`, `album`, `albumID`, `artist`, `artistID`, `track`, `year`, `duration` (seconds
as a string, `"208.00"`), `coverArt`, `ArtistArt`, `genre`, `explicit` (`"0"`/`"1"`),
`bitrates` (`"64"` or `"24,128,256"`), `bitrate`, `size` (bytes at that bitrate), `releasedate`,
`lyrics`, `plays`, `likes`.

### Song protobuf (`songbuffers`)

Playlists send their songs as base64 protobuf. Unnamed schema; this is from `protoc --decode_raw`:

```
message Buffer { repeated Entry entry = 2; }
message Entry  { string id = 1; Song song = 2; }
message Song {
  string id = 1;  string title = 2;  string album = 3;  string album_id = 4;
  string artist = 5;  string artist_id = 6;  int32 track = 7;  string year = 8;
  float duration = 9;   // seconds
  string cover_art = 10;  string genre = 12;  string album_art = 13;
  repeated string keywords = 14;  string bitrates = 16;  string hexcolor = 21;
}
```

`songorder` can hold `local:<n>` ids for files uploaded from a computer. Skip those.

**Pagination:** a playlist returns every id in `songorder` and its songs split across one or more
`songbuffers` entries (one for 14 songs, seven for 584). It looks like one call returns
everything. **Open question 2:** whether very large playlists need a second page.

The protobuf has no dependency in the workspace. The fields are flat, so a ~60-line hand-written
varint/length-delimited reader in `wire.rs` will do, with no new dependency.

## Library

| Call | Request | Notes |
|---|---|---|
| My playlists | `GET /gateway.php?type=GETplaylists` | `sections[0].data[]`: `id`, `name`, `count`, `coverArt`, `OwnerID`, `public` |
| Liked songs | the playlist named `$1234567890LIKED#` in that list (shown as "My Likes"), read with `GETplaylistdata` | special names to hide from the playlist list: `$1234567890LIKED#`, `$1234567890DOWNLOADED#`, `$1234567890PODCASTS#` |
| Like / unlike | `POST /gateway.php?…&angh_type=PUTplaylist`, form body `type=PUTplaylist&name=$1234567890LIKED#&songid=<id>&action=append` (`action=delete` to unlike), `extras=` | reply `status: ok`. Not encrypted. |
| Liked albums | `GET /liked-albums` | |
| Followed artists | `GET /gateway.php?type=GETfollowArtistList`; ids only via `GETuserrelations` (`following[]`) | |

**Profile:** no plain-JSON call returns the user's display name. `GETplaylists` has
`OwnerName` and `OwnerID` on the user's own playlists, and the `anlastuid` cookie holds the user
id. The `authenticate` reply probably carries the profile, but it is encrypted. **Open question
3:** use `OwnerName` from the liked playlist as the profile name. It's simple, it works today, and
I suggest it.

## Covers

`https://artwork.anghcdn.co/webp/?id=<coverArt>&size=<px>`. The player asks for `size=296`. Without
`/webp/` you get the default format: `https://artwork.anghcdn.co/?id=<coverArt>`. `thumbnail_at` and
`cover_at` swap `size`. Artist pictures use the same URL with `ArtistArt`.

## Share links

`https://play.anghami.com/song/<id>`, `/album/<id>`, `/artist/<id>`, `/playlist/<id>`. The album
and artist forms appear in the capture. The song and playlist forms follow the same pattern and
still need a check. `open.anghami.com/…` short links are Branch.io redirects; `link()` can leave
them out at first.

## Playback: audio delivery

This is the one blocking finding.

1. **Stream URL call is encrypted.** Each play makes
   `POST https://coussa.anghami.com/download?fileid=<song id>&HQ=<quality>&ts=<ms>&ts_hashed=<hash>&ae_v=…&ae_w=…&ae_p=…&ae_r=load&…`
   with headers `X-Angh-Session`, `X-Angh-UDID`, `X-Angh-TS` and **`X-Angh-EncPayload: 5`**.
   The form body is binary ciphertext, and the reply is ciphertext too: a 1.5 KB non-JSON body,
   even though it's labelled `application/json`. `authenticate` uses the same scheme (`EncPayload: 3`).
   - `ts_hashed` is a signature over the timestamp.
   - `ae_v`, `ae_w` and `ae_p` look like the versions and id of the client's "audio engine".
2. **The audio fetch itself is missing from the HAR.** No audio, HLS, DASH or CDN request shows
   up, even though four songs played. Most likely a Web Worker or the Angular service worker
   (`ngsw`) fetched it, and Firefox leaves those out of the export.
3. **Hints at the format:** songs list `bitrates` (`64`, or `24,128,256`, i.e. kbps), and `size`
   matches one file at that bitrate (1.70 MB for 208 s at 64 kbps). So it's most likely one
   progressive file per quality (AAC or MP3), not HLS. Whether the file itself is encrypted is
   still unknown.
4. Around playback the player also calls `playqueue/create|modify|fetch`, `now-playing`,
   `song-claimer` and `REGISTERwebplay` (play reporting, with `playsecs`). Sonora only needs
   `REGISTERwebplay`, so plays count. The rest is remote-queue sync.

So playback needs one of these:

- **(a) Reproduce the `/download` encryption.** That means reading the public web player bundle
  (`play.anghami.com/main.*.js`) to learn the `EncPayload` cipher and the `ts_hashed`
  signature. It's the same kind of work as Deezer's Blowfish key in `crates/deezer/src/decrypt.rs`:
  it reproduces what the official client does for a signed-in, entitled account. It's also the
  most fragile part: Anghami can change the cipher in any web release.
- **(b) Wait for the official SDK** (`POST /v1/streaming/music`, HLS/DASH plus DRM through
  `music::drm`).

**Open question 4 (needs you):** a second capture focused only on playback. Play one song in
**Chrome** (its Network panel also lists worker and service-worker requests). That shows the audio host, container and whether the bytes are encrypted.

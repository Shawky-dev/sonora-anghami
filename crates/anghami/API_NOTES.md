# Anghami web API notes

Written from one HAR capture of play.anghami.com (Firefox, signed in, 2026-12-13), then confirmed
in a live signed-in browser session and a standalone script the same day. Captures are never
committed. No cookie, session or token value appears here, and the ids below are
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
- **The session rotates, and Sonora can rotate it itself.** Each page load calls
  `POST /gateway.php?type=authenticate&reauthenticate=true`. The web player adds a reCAPTCHA token
  (`re_token`), but **the server doesn't require one**. A standalone script holding only `appsidsave` and
  `fingerprint` got a full session back with `disableCaptcha=true` and no `re_token`, three times
  in a row from the same stored `appsidsave`. So the stored cookie survives rotation.
- The `authenticate` reply (encrypted, see below) holds:
  - `socketsessionid`: the session id for this run, sent as `sid`, `appsid` and `X-ANGH-SESSION`;
  - `reqkey`, `reskey`: the cipher keys for every later encrypted call;
  - `signingkey`: for `ts_hashed`;
  - `plantype` (`3` = paid), `audioQuality.streamOptions` (`24,64,128,196`) and `selectedStreamValue`;
  - the profile: `fname`, `lname`, `fullname`, `picture`, `anid` (user id), `usercountry`.
- Plain GET calls carry no special header: `sid` and `fingerprint` in the query, plus an
  `Origin`/`Referer` of `https://play.anghami.com/`.
- **Credentials to store:** `appsidsave` *and* `fingerprint`. Both are needed, because every key
  derivation mixes in the fingerprint.

**Still open:** how many days a stored `appsidsave` keeps working. The probe binary will tell, and
when it stops working Sonora asks the user to sign in again, the way Deezer does for an expired `arl`.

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

### Playlist pages: classic mode, not the protobuf

With `buffered=1` (what the web player sends) a playlist's songs come as base64 protobuf in
`songbuffers`. **Leave `buffered` out** and the reply is `responsemode: classic`, with the songs as
plain song JSON in `sections[type=song].data`. The provider uses classic mode and needs no
protobuf reader.

**Pagination:** classic mode returns 200 songs a page. Add `page=1`, `page=2`, … and stop at the
first page with fewer than 200. A 515-song playlist came back as 200 + 200 + 115, all distinct.
`songorder` is cut to the page too.

`songorder` can hold `local:<n>` ids for files uploaded from a computer. Those have no catalog
entry and are skipped.

### Search quirks

- `filter_type=artist` (even though `filters[]` lists it) answers **0 results**, and
  `filter_type=artists` falls back to songs. Artists come from `filter_type=top`, which mixes
  songs, albums and artists told apart by `generictype`.
- `filter_type=playlist` can answer with popular playlists that don't match the query well.

### Single song: `GETsongdata` only without a session

`GET /gateway.php?type=GETsongdata&songid=<id>&extras=` answers the song JSON at the top level.
**With `sid` filled in it fails with error code 90**; with `sid` and `appsid` empty it answers. The
browser sends it without a readable session too. `GETsong&songId=` behaves the same way.

### Artist pages

`GETartistprofile&artistId=…&page=N`:
- page 0: `trending` (20 songs), `albums_new` (albums);
- page 1: `singles_new` (singles and EPs), `live_albums`, `appears_in_albums`, `playlists`,
  `similarartists`, and a `bio` section whose biography is in its `text` field.
Each section with `moreData: 1` has more behind it; the provider reads the first page of each.

`album_release_type`: `2` single, `3` EP, `4` and others album (from a handful of samples).

## Library

| Call | Request | Notes |
|---|---|---|
| My playlists | `GET /gateway.php?type=GETplaylists` | `sections[0].data[]`: `id`, `name`, `count`, `coverArt`, `OwnerID`, `public` |
| Liked songs | the playlist named `$1234567890LIKED#` in that list (shown as "My Likes"), read with `GETplaylistdata` | special names to hide from the playlist list: `$1234567890LIKED#`, `$1234567890DOWNLOADED#`, `$1234567890PODCASTS#` |
| Like / unlike | `POST /gateway.php?…&angh_type=PUTplaylist`, form body `type=PUTplaylist&name=$1234567890LIKED#&songid=<id>&action=append` (`action=delete` to unlike), `extras=` | reply `status: ok`. Not encrypted. |
| Liked albums | `GET /liked-albums` | |
| Followed artists | `GET /gateway.php?type=GETfollowArtistList`; ids only via `GETuserrelations` (`following[]`) | |

**Profile:** from the `authenticate` reply: `fullname` (or `fname` + `lname`) and `picture`.

## Covers

`https://artwork.anghcdn.co/webp/?id=<coverArt>&size=<px>`. The player asks for `size=296`. Without
`/webp/` you get the default format: `https://artwork.anghcdn.co/?id=<coverArt>`. `thumbnail_at` and
`cover_at` swap `size`. Artist pictures use the same URL with `ArtistArt`.

## Share links

`https://play.anghami.com/song/<id>`, `/album/<id>`, `/artist/<id>`, `/playlist/<id>`. All four
were checked in the browser. Plain `curl` gets HTTP 406 (bot filter), which doesn't matter for
building links. `open.anghami.com/…` short links are Branch.io redirects; `link()` can leave
them out at first.

## The encrypted gateway

Used by `authenticate` (`X-ANGH-ENCPAYLOAD: 5`) and `/download`, both on `coussa.anghami.com`. The
web player's code lives in public bundles on `cdnweb.anghami.com/web/` (the `NeoGateway` class).

**Cipher:** libsodium's original `crypto_aead_chacha20poly1305` (8-byte nonce, *not* the IETF
variant), with gzip inside.

- **Request body:** `"##"` + nonce (8 random bytes) + additional data (12 random bytes) +
  `encrypt(gzip(plain), ad, nonce, key)`. `plain` is `k=v&k=v` with **no URL encoding**. The
  Content-Type is `application/x-www-form-urlencoded` for `/download`. `authenticate` also accepts
  `application/octet-stream`.
- **Reply:** JSON `{"reply": "<base64>"}`; an error comes as bare base64 with HTTP 400. Decode it,
  skip past the second `#`, then read nonce (8) + ad (12) + ciphertext. Decrypt, gunzip, and you
  have UTF-8 JSON, or plain text such as `bad request`.
- **Headers:** `X-ANGH-SESSION: <sid>`, `X-ANGH-ENCPAYLOAD: 5`, `X-ANGH-TS: <unix seconds>`,
  `x-angh-udid: <fingerprint, lowercase>`, plus `Origin` and `Referer`.
- **Keys:**
  - `authenticate`: derived locally. `n = fingerprint.lowercase()`,
    `rounds = (sum of n's char codes) % 7` for the request (`% 13` for the reply),
    `s = "-Jlfi6:CFND;bpKs;svX]dj@"`, then `rounds + 1` times `s = md5_hex(s + n + ts_seconds)`.
    The 32-character hex string, as bytes, is the key. `ts` is the same value as `X-ANGH-TS`.
  - every later call: `reqkey` for the request and `reskey` for the reply, used as raw string bytes.
- **`ts_hashed`** = `md5_hex(ts_ms + base64(User-Agent) + signingkey)`. The User-Agent must be
  the one the client sends.

## Playback: audio delivery

**Solved: one plain progressive AAC file per quality, no DRM and no encryption of the audio.**

1. `POST /download`, encrypted with `reqkey`/`reskey`.
   - Body, in this order: `HQ, fileid, output=jsonhp, retry=0, abortControllerKey=<fileid>,
     ae_v, ae_w, ae_p, ae_r=load, abortSignal=[object AbortSignal], ts=<ms>, ts_hashed`.
   - The query repeats these plus `language, appsid, web2, lang, userlanguageprod, ngsw-bypass,
     fingerprint, sid`.
   - The `ae_*` fields are telemetry: engine version `1.4.282`, app version, a random 8-character
     page id, and the reason (`load`/`preload`).
   - `HQ` is `audioQuality.selectedStreamValue` (`196`) on a paid plan (`plantype == 3`) and `64`
     otherwise. That is how the web player decides, so the provider keeps the subscription rule.
2. The reply holds `location`:
   `https://faudio.anghcdn.co/mp43/<kbps>/<…>_ISRC_<isrc>_MD5_<md5>.m4a?token=<~230 chars>`.
   It also holds a full `song` object (same fields as the song JSON above, plus `location`).
   `HQ=196` gave the `mp43/256/` path.
3. That URL plays **without cookies**: HTTP 206 on `Range`, `audio/mp4`, a fast-start `mp42` file
   (`moov` before `mdat`) with a plain `mp4a`/`esds` AAC track. No `enca`, `sinf`, `tenc` or
   `pssh`. Symphonia's `isomp4` and `aac` decoders, already in `sound`, play it.
4. The token is `<expiry unix seconds>_<signature>_<base64 client IP>_<base64 User-Agent>_<user id>_<song id>`.
   The CDN checks both: a fetch with any other User-Agent than the one `/download` went out
   with gets **HTTP 403**. So the audio is fetched through the same HTTP client (one `AGENT`
   constant). The expiry was about 2.5 hours ahead. When the CDN refuses the token, call
   `/download` again, the way Deezer re-fetches an expired media URL.
5. Play reporting: `GET /gateway.php?type=REGISTERwebplay&songid=…&playlistid=…&playsecs=…&playper=…&localtimestamp=<ms>&RetrievalMode=Streamed&is_SPQ_broadcaster=false`
   (plain, not encrypted). `playper` is the share played, 0 to 1. The web player sends one for
   every song it leaves, even after 6 seconds. It is accepted without `playlistid`. The rest (`playqueue/*`, `now-playing`, `sod/set`, `song-claimer`) is
   the web player's remote-queue sync and can be ignored. One catch: `sod/set` is how a web client
   takes over with "play here". Whether an open web player stops or keeps going while Sonora
   streams the same account still needs a check.

### Implementation notes

- **Dependencies.** `md-5`, `flate2` and `base64` are already workspace dependencies. The
  original-variant ChaCha20-Poly1305 has none:
  - `chacha20` (already in `Cargo.lock` through `rand`) has `ChaCha20Legacy`;
  - `poly1305` would be new.
  The construction is small: the Poly1305 key is keystream block 0, the cipher starts at block 1,
  and the MAC runs over `ad ‖ le64(len ad) ‖ ct ‖ le64(len ct)` with no padding. Pin it with a
  test vector from libsodium. This is the one new workspace dependency the provider needs.
- **Fragility.** The salt, the derivation and the `ae_v` version all live in the web player's
  JavaScript. Anghami can change them in any web release, and then playback and sign-in refresh
  break until the fork is updated. Catalog GETs keep working without the cipher.

## Library writes and the session

All writes are plain `POST gateway.php` form bodies (`angh_type` in the query), as the web player
sends them:

| What | Form |
|---|---|
| create playlist | `type=PUTplaylist&name=…&public=false`: the reply's `playlist.id` is the new id. Creating one with the name of a deleted playlist brings back that id |
| rename | `type=UPDATEplaylist&playlistid=…&action=update&newname=…` |
| delete | `type=UPDATEplaylist&playlistid=…&action=delete` |
| follow / unfollow a playlist | `type=UPDATEplaylist&playlistid=…&action=subscribe\|unsubscribe` (following your own is refused) |
| add songs | `type=PUTplaylist&playlistid=…&action=append&songID=<id,id,…>` |
| remove a song | `type=PUTplaylist&playlistid=…&action=delete&songid=…` |
| like / unlike album | `type=LIKEalbum&action=like\|unlike&albumid=…` |
| follow / unfollow artist | `type=followARTIST&action=follow\|unfollow&artistid=…` |

Reads: `GETlikedalbums` (albums in `sections[type=album]`) and `GETfollowArtistList` (artists in
`sections[type=artist]`, picture in `coverArt` rather than `ArtistArt`).

A playlist of the listener's own carries a second `type=song` section of about 20 suggested
songs, marked `suggestionstoadd`. It is not part of the playlist.

The web player re-runs `authenticate` with `reauthenticate=true` every hour (`reauthInterval`,
3,600,000 ms) rather than waiting for an error, and the provider does the same.

Covers: `artwork.anghcdn.co` answers 403 to a request with no User-Agent and only serves WebP.

## Lyrics

`GET /lyrics?songid=…` (a REST path on the gateway, with the common query parameters) answers:
- `sync` (bool): when true, `lyricssynced` is a list of `{line, milliseconds}`, which opens with
  an empty line at 0 that only marks the start;
- `lyrics` and `lyricsunsynced`: the plain text;
- `truncated` (0 or 1) and `freebutton` ("Unlock full lyrics"): a free plan gets part of the text.
A song without lyrics is answered with 404. `gateway.php?type=GETlyrics` answers the same text
but without `lyricssynced`.


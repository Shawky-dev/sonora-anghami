# Anghami fork

A personal fork of [Sonora](https://github.com/sonorahq/sonora) that adds Anghami as a music
provider. Almost all of it lives in `crates/anghami`. Shared files are touched only at the
hook-in points below, and every line added there carries an `// anghami-fork` comment (or
`# anghami-fork` in TOML, `.gitignore` and `.ftl` files), so a merge can find them with:

```sh
grep -rn anghami-fork --exclude-dir=target .
```

The `upstream` remote is `https://github.com/sonorahq/sonora`. The fork's work lives on the
`anghami` branch.

## Hook-in points

| File | What the fork adds |
|---|---|
| `.gitignore` | `*.har`: traffic captures hold session cookies |
| `Cargo.toml` (workspace) | `anghami = { path = "crates/anghami" }`, plus `chacha20` (`legacy` feature) and `poly1305` for the gateway cipher (members are picked up by `crates/*`) |
| `crates/sonora/Cargo.toml` | `anghami.workspace = true` |
| `crates/sonora/src/main.rs` | `anghami::AnghamiProvider::thumbnail_at` in `THUMBNAILS` (whose length goes from 8 to 9, the one changed upstream line), `Arc::new(anghami::AnghamiProvider::new())` in the provider list, and `Arc::new(anghami::AnghamiLyrics::new())` in the lyrics sources |
| `crates/state/src/settings.rs` | `"Anghami"` in `LYRICS_SOURCES` after YouTube Music (length 10 to 11), the default enabled slice `[..8]` to `[..9]` so LrcLib stays on, and the same name in the test that pins the default order. A source missing from that list is never asked |
| `crates/sonora/src/logging.rs` | `anghami=debug` in the `DISK` filter (a changed upstream line, marked by the comment above it) |
| `crates/views/src/shared/marks.rs` | the `Anghami` variant: slug, icon path, brand colour |
| `crates/views/src/shared/popups/cookie.rs` | the Anghami `Guide` (Apple's whole-header steps, so no new strings), plus its `guide()` and `named()` entries |
| `crates/state/src/remote/mod.rs` | a `sonora` User-Agent on the cover download for the system media widget (MPRIS): Anghami's image CDN answers a request with no agent with 403, so the widget, and bars that read `mpris:artUrl`, got no cover. Worth sending upstream |
| `assets/icons/common/anghami.svg` | Anghami's own mark, from the web player's `anghami-logo-white-notext.svg`, drawn tinted like the other providers' marks (Simple Icons has no Anghami icon) |

Not touched, though the original plan listed them:

- `crates/music/src/credentials.rs`: its list only moves files providers kept in the cache folder
  before; Anghami never did, and `credentials::dir("anghami")` works without an entry.
- `assets/i18n/*.ftl`: the cookie guide reuses existing parameterised strings.

When a merge brings a new list or match that names every provider (grep for `deezer` in
`crates/sonora` and `crates/views`), add Anghami there too.

Everything else, `ANGHAMI_FORK.md` and `crates/anghami/` included, is fork-only and never
conflicts.

## What the provider does

- Sign-in from the `appsidsave` and `fingerprint` cookies of play.anghami.com, renewed every hour
  as the web player does, and stored again whenever it changes.
- Search (songs, albums, playlists, artists), song, album, artist and playlist pages, share links.
- Library: liked songs, liked albums, followed artists and the account's playlists, with liking,
  following, playlist create, rename, delete and song add and remove.
- Lyrics from Anghami for its own songs, timed line by line where Anghami has them. Existing
  installs keep their saved list of enabled sources, so Anghami is switched on once in
  Settings → Lyrics.
- Playback through the shared engine: Anghami's own AAC files at the level the plan allows,
  with expired links renewed partway, played songs kept sealed in the vault (never as plain
  files), and every play reported to Anghami the way the web player reports it.

Not done: radio, editors' picks, playlist covers and folders, reordering a playlist's songs,
credits, multiple accounts.

`crates/anghami/API_NOTES.md` records the web API, and `cargo run --example anghami-probe -p
anghami` (with `ANGHAMI_COOKIES` set to the cookie header) checks it read-only against a real
account.

## Updating from upstream

Update only to **release tags** (for example `v0.54.0`) or the `stable` branch, never `main`.
Main gets many commits a day, and the provider interface changes often between releases.

```sh
git fetch upstream --tags
git checkout anghami
git merge v0.X.Y                    # the new release tag
RUSTFLAGS="" cargo build --locked -p sonora   # RUSTFLAGS="" only when mold is not installed
```

If it no longer compiles:

1. Fix conflicts first. They should only be at `anghami-fork` lines.
2. If the `MusicApi`/`MusicProvider` traits or engine types changed, see how upstream changed
   Deezer between the old and new tag, then make the same change in `crates/anghami`. Deezer is
   the closest twin, so this solves almost every break:

   ```sh
   git diff vOLD vNEW -- crates/deezer crates/music/src crates/engine/src
   ```

3. Run the build, `cargo clippy -p anghami --all-targets` and `cargo test -p anghami` again,
   then commit as `anghami: update to vX.Y.Z`.

## Rules the fork keeps

- Sonora's non-piracy policy applies: no exported audio, keys or licenses, no saving streams to
  files, no getting around subscriptions.
- No Widevine CDM in the repo. Protected playback goes through `music::drm` only.
- No reformatting or refactoring of shared code, and no repo-wide `cargo fmt`. Format with
  `cargo fmt -p anghami` only.
- `*.har` captures stay out of git, and real cookie values never go into notes or code.

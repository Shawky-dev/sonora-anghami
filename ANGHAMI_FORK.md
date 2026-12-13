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
| `Cargo.toml` (workspace) | `anghami = { path = "crates/anghami" }` in `[workspace.dependencies]` (members are picked up by `crates/*`) |
| `crates/sonora/Cargo.toml` | `anghami.workspace = true` |
| `crates/sonora/src/main.rs` | `anghami::AnghamiProvider::thumbnail_at` in the thumbnail list, `Arc::new(anghami::AnghamiProvider::new())` in the provider list |
| `crates/sonora/src/logging.rs` | `anghami=debug` in the `DISK` filter |
| `crates/music/src/credentials.rs` | `("anghami", &[FILE])` |
| `crates/views/src/shared/marks.rs` | the `Anghami` variant: slug, icon path, brand colour |
| `crates/views/src/shared/popups/cookie.rs` | the Anghami `Guide`, plus its `guide()` and `named()` entries |
| `assets/icons/common/anghami.svg` | an original monochrome mark (not Anghami's logo) |
| `assets/i18n/en-US/*.ftl` | only the keys the Anghami UI needs |

Everything else, `ANGHAMI_FORK.md` and `crates/anghami/` included, is fork-only and never
conflicts.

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

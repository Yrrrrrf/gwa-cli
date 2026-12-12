# Native · removal record

`web/native/` (Tauri host, Rust runner, Nix platform shells) was removed from the web client. This file records what was cut, what the web client still guarantees to any future native layer, and what is left outside the tree, so the removal breaks nothing and can be undone.

Last commit with native: `bf247df` (also on `main`). Full design: `git show bf247df:src/client/web/native/ARCHITECTURE.md`.

## Status after removal

| Check                                                                         | Result                          |
| ----------------------------------------------------------------------------- | ------------------------------- |
| `just types` / `test` / `build` / `lint`                                      | ✅ 7/7 · 7/7 · 3/3 · 0 findings |
| `nix flake show`                                                              | ✅ only `devShells.default`     |
| `just --list`                                                                 | ✅ parses; no `release` recipe  |
| References to `native/`, `release`, `try-deb`, `gwa-native` in the web client | none left                       |

## What was removed

| Path                                         | Was                                                                                                                                                             |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `native/host/`                               | Shared Tauri 2 app template (`Cargo.toml` pinned `tauri =2.12.2`, `tauri-build =2.7.1`; `tauri.conf.json` with CSP for `*.yrrrrrf.dev`; `bundle.active: false`) |
| `native/runner/`                             | Rust CLI `gwa-native-runner`: discovery, materialization, icons, build, publication; 14 tests                                                                   |
| `native/nix.nix`                             | Shells `linux`, `android`, `windows`, `macos`, `ios`; apps `try-deb`, `try-rpm`                                                                                 |
| `native/README.md`, `native/ARCHITECTURE.md` | Usage and full contracts                                                                                                                                        |
| `native/projects/<app>/`                     | Generated per-app Tauri projects (git-ignored; Android/Xcode `gen/`, local signing)                                                                             |

Cut points outside `native/` (edited by the removal):

| File                   | Removed                                                                           |
| ---------------------- | --------------------------------------------------------------------------------- |
| `flake.nix`            | `import ./native/nix.nix`; `devShells = native.shells // …`; `apps = native.apps` |
| `scripts/deploy.just`  | `NATIVE` variable and `release <app>` recipe                                      |
| `config/app.config.ts` | comment pointing at `native/runner` (`App::artifact`)                             |

## Contracts the web client still keeps (a native layer depends on these)

Changing any of these breaks a reintroduced runner. Its drift test checked the first one literally.

1. **Web output path**: `outputDir(app)` in `config/app.config.ts` = `` `../../build/${app.name.split("/").pop()}/${app.version}/spa` `` (relative to `apps/<folder>`), used by Vite `build.outDir` (React, Vue) and adapter-static `pages`/`assets` (Svelte, `fallback: "index.html"`). Output must contain `index.html`.
2. **App identity**: `apps/<folder>/deno.json` `name` (last segment = app name, e.g. `@apps/svelte` → `svelte`) and `version` (semver) are the only sources of name and version.
3. **Release layout**: `build/<app>/<version>/` holds `spa/`; native outputs went next to it as `<app>.exe|dmg|deb|rpm|apk|ipa` and the raw Linux `<app>`. `build/` is git-ignored and pruned by `just prune`.
4. **App icon**: each app's logo at `apps/<app>/src/lib/assets/<app>.svg` (Vite `publicDir` = `ASSETS_DIR`, also the favicon via `setFavicon`). The runner used it as the native icon source.
5. **Static SPA**: no SSR (`ssr = false`), so the same `spa/` works as a Tauri `frontendDist`.
6. **Env**: `config/.env.production` origins are `https`/`wss` and public (`VITE_*`), so a packaged app can call the API.

## Left outside the tree (decide or clean)

| Item                             | Where                                                                                                                                                                    | Note                                                                            |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| Server CORS allows Tauri origins | `src/server/config/server.toml`, `profiles/prod.toml`, `env.example` (`tauri://localhost`, `http(s)://tauri.localhost`); `engine/src/shared/config.rs` `is_tauri_origin` | Harmless without a Tauri client; remove to tighten CORS, keep if native returns |
| `.gitignore` comment             | `web/.gitignore`: `build/<app>/<version>/{spa/,<app>.<kind>}`                                                                                                            | Mentions native kinds; `spa/` part still accurate                               |
| Published native files           | `build/svelte/0.0.1/{svelte,svelte.deb,svelte.rpm,svelte.exe,svelte.apk}`                                                                                                | Git-ignored; removed by `just prune`                                            |
| Cargo caches                     | `~/.cache/gwa-native/`, `~/.cache/tauri/`                                                                                                                                | `rm -r`                                                                         |
| Rust targets                     | `x86_64-pc-windows-gnu`, `aarch64-linux-android`, `armv7-linux-androideabi`, `i686-linux-android`, `x86_64-linux-android` (rustup)                                       | `rustup target remove …`                                                        |
| Linux builder (if built)         | podman image `localhost/gwa-linux-builder`, volumes `gwa-linux-cache`, `gwa-linux-cargo`                                                                                 | `podman rmi` / `podman volume rm`                                               |
| Nix store paths                  | Android SDK, MinGW, NSIS, WebKitGTK shells                                                                                                                               | `nix-collect-garbage`                                                           |

## Restore

```sh
# from the repo root
git checkout bf247df -- src/client/web/native src/client/web/flake.nix src/client/web/scripts/deploy.just
```

Then rerun `cargo test --manifest-path src/client/web/native/runner/Cargo.toml` (the layout drift test confirms contract 1 still holds).

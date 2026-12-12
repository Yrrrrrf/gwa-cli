# Native · Architecture

Dense reference for how `src/client/web` turns one web app into every release output, and every contract that makes it work. Paths are relative to `src/client/web` unless absolute.

## 1. Model

```
apps/<folder>/deno.json ──(name, version, native?)──┐
                                                    ▼
vite build ─────────────► build/<app>/<version>/spa/          (web; also the native frontend)
gwa-native (Rust) ───► build/<app>/<version>/<app>[.ext]   (one file per platform)
        │  materializes
        ▼
host (template) ─► <state-project>/src-tauri     (generated Tauri project per app)
        │  cargo tauri (CARGO_TARGET_DIR outside the repo)
        ▼
$XDG_CACHE_HOME/gwa-native/<hash>/<app>/target/[<triple>/]<profile>/[bundle/<format>/]
```

- **One template, N apps.** `host` is the only Tauri app in the repo (`tauri::Builder::default()`, no plugins, no commands). Each app gets a generated copy in `<state-project>/` with its own identity, version and icon.
- **The runner is the only orchestrator.** Tauri's `beforeBuildCommand`/`beforeDevCommand` call back into the runner (`frontend <app> --mode build|dev`); builds override `beforeBuildCommand` to `null` because the runner already built the frontend.
- **Nix provides the toolchains**, one shell per platform (§8). Linux desktop builds inherit the build machine's linking: made in a Nix shell they only run where Nix is; portable Linux packages need a regular distro (§12).

## 2. Single sources of truth

| Value             | Source                                                                                          | Read by                                                                                                      |
| ----------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| App name `<app>`  | last segment of `deno.json` `name` (`@apps/svelte` → `svelte`); folder name if `name` is absent | `config/app.config.ts` (`outputDir`), runner (`registry`)                                                    |
| Version           | `deno.json` `version` (semver, **required**)                                                    | Vite output path, runner output path, generated `Cargo.toml`/`Cargo.lock`, `tauri.conf.json` `version`       |
| Web output path   | `outputDir(app)` = `../../build/<app>/<version>/spa` (relative to `apps/<folder>`)              | Vite `build.outDir` (React/Vue), adapter-static `pages`/`assets` (Svelte), runner `artifact_name(Kind::Spa)` |
| Native file names | runner `artifact_name`: `spa/`, `<app>.<ext>`, raw Linux `<app>`                                | `publish`, `published`, `paths`                                                                              |
| Platform table    | runner `Kind::spec()`: (label, extension, Tauri bundle)                                         | build args, artifact lookup, publication                                                                     |
| Base Tauri config | `host/tauri.conf.json`                                                                   | merged into every generated project                                                                          |
| Toolchains        | `nix.nix` (shells)                                                                       | developers, `gwa-native build`                                                                                  |

The runner verifies the SPA by checking for `index.html` at the expected output path.

## 3. Output layout (contract)

```
build/<app>/<version>/
├── spa/          web           Vite / SvelteKit adapter-static
├── <app>.exe     Windows       Tauri nsis installer (contains <program>.exe + WebView2Loader.dll)
├── <app>.dmg     macOS         Tauri dmg bundle
├── <app>         Linux raw     the compiled program (no extension), build machine's glibc
├── <app>.deb     Debian/Ubuntu Tauri deb bundle
├── <app>.rpm     Fedora/SUSE   Tauri rpm bundle
├── <app>.apk     Android       universal APK (debug unless --release)
└── <app>.ipa     iOS           Xcode export
```

- One folder per version; a new version never touches older folders.
- Same-version rebuild of one target replaces only that target's files; other platforms' files stay.
- `build/` is git-ignored (`/build/`) and removed by `just prune`.
- `Kind::ALL` order = summary order: SPA, Windows, macOS, Linux, Debian, Fedora, Android, iOS.

| Kind    | ext    | Tauri bundle    | Produced by target                                | Host           |
| ------- | ------ | --------------- | ------------------------------------------------- | -------------- |
| Spa     | `spa/` | –               | every build (frontend step)                       | any            |
| Windows | `exe`  | `nsis`          | `desktop` on Windows · `windows` on Linux (cross) | Windows, Linux |
| Macos   | `dmg`  | `dmg`           | `desktop`                                         | macOS          |
| Linux   | (none) | – (raw program) | `desktop`                                         | Linux          |
| Deb     | `deb`  | `deb`           | `desktop`                                         | Linux          |
| Rpm     | `rpm`  | `rpm`           | `desktop`                                         | Linux          |
| Android | `apk`  | –               | `android`                                         | Linux, macOS   |
| Ios     | `ipa`  | –               | `ios`                                             | macOS          |

`Kind::DESKTOP` (compile-time by host OS): Windows → `[Windows]` · macOS → `[Macos]` · Linux → `[Linux, Deb, Rpm]`. One `cargo tauri build` produces all desktop kinds of the host.

## 4. App discovery & validation (`project.rs::registry`)

The runner discovers `src/apps/<folder>/deno.json` in the current workspace and `apps/<folder>/deno.json` in older workspaces.

- `deno.json` parses; `version` is semver; optional `authors[]`, `license` (default `MIT`), `tasks{}`.
- `<app>` matches `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`; unique across apps.
- `native` (optional) accepts only `identifier`, `productName`, `icon`, `port`, `tauri` (`deny_unknown_fields`; `slug`/`frontendDist` are refused).
  - `identifier`: default `dev.yrrrrrf.gwa.<app>` (`notes-2` becomes `dev.yrrrrrf.gwa.notes.app2`), unique across apps.
  - `productName`: default `GWA <App Words>`; non-empty.
  - `port`: default `1420`; `1024..=65534`.
  - `tauri`: object with keys only `app` | `bundle` | `plugins`, each an object; `bundle.icon` forbidden (use `native.icon`).
- App directory must resolve inside `apps/` (symlink escape check).

## 5. Commands (`gwa-native` or `gwa native`)

| Command                                                                                    | Does                                                                                              |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| `list`                                                                                     | `<app> <identifier> build/<app>/` per app                                                         |
| `build <app> [--target T] [--arch A] [--release\|--debug] [--export-method M] [--dry-run]` | frontend → materialize → init → icons → compile → publish                                         |
| `cycle <app> …`                                                                            | `just cycle` (web quality gate + build), then `build` using that frontend |
| `dev <app> [--target desktop\|android\|ios]`                                               | Tauri dev with hot reload (default `android`)                                                     |
| `init <app> [--target …]`                                                                  | materialize + init mobile project + icons, no build                                               |
| `info <app>` · `paths <app>` · `fmt`                                                       | `cargo tauri info` · list published files · source checkout formatting checks for runner and host                     |
| `frontend <app> --mode build\|dev`                                                         | hidden; Tauri's hook back into the runner                                                         |

Targets: `desktop`, `windows` (Linux only), `android`, `ios` (macOS only), `both` = desktop + android, `all` = desktop + android + ios. Default: `all` on macOS, `both` elsewhere. `--arch` (android: `aarch64` default, `armv7`, `i686`, `x86_64`; ios: `aarch64` only; refused for desktop/windows). `--export-method` (ios: `debugging` default, `release-testing`, `app-store-connect`) requires an iOS target. `init`/`dev` accept only one of desktop/android/ios. `--dry-run` prints the resolved JSON (targets, paths, merged Tauri config) and touches nothing.

Exit status: a failing child command's exit code is propagated (`ProcessError`); other errors exit 1. Ctrl-C reaches the children from the terminal; the runner records it and stops instead of continuing.

Use `--project-dir` from outside the web client directory. The GWA CLI forwards arguments and the exit status to the standalone executable.

## 6. Build pipeline (`main.rs::build`)

1. **Resolve** targets; validate `--arch`/`--export-method`; `--dry-run` stops here.
2. **Verify Tauri CLI**: `cargo tauri --version` ≥ `2.12.1` (`process::TAURI_VERSION`).
3. **Lock** `<state-project>/.runner-lock` (non-blocking `flock`): a second operation on the same app fails with `A native operation is already running…`. Different apps build in parallel.
4. **Cargo cache**: `prepare_cache` migrates a legacy `src-tauri/target` into the cache once.
5. **cycle only**: run `just cycle` in the web client.
6. **Materialize** the project (§7).
7. **Frontend** (`prepare_frontend`) runs the app's `deno task build` when defined and otherwise runs Vite from the app directory using the workspace's `deno.json`. With `cycle` it reuses the web pipeline's output. It checks for `build/<app>/<version>/spa/index.html` and mirrors `spa/` into `<state-project>/frontend/`, preserving unchanged files.
8. **Migrate callbacks** (mobile targets): rewrite legacy `deno task tauri …` callbacks in generated Gradle (`BuildTask.kt`, searched anywhere under `buildSrc/src`) and Xcode (`project.pbxproj`, `project.yml`) to `cargo tauri …`; unknown custom callbacks are a hard error; delete the obsolete `<state-project>/deno.json` bridge when nothing legacy remains.
9. **Initialize** each target:
   - desktop: nothing.
   - windows: require `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER` (non-empty) → else "enter nix develop path:/path/to/gwa-native#windows"; `rustup target add x86_64-pc-windows-gnu`.
   - android: `rustup target add` (selected arch; all four for `dev`); `cargo tauri android init --ci --skip-targets-install` if `gen/android/gradlew` is missing.
   - ios: `rustup target add aarch64-apple-ios` (+ simulators for `dev`); `cargo tauri ios init --ci --skip-targets-install` if no `gen/apple/*.xcodeproj`.
10. **Icons** (`prepare_icons`, after init so mobile resource folders exist): `cargo tauri icon <source> --fit contain` into a temp dir. Full set (Android mipmaps, iOS AppIcon, `.ico`, `.icns`) when a mobile target or a Windows output is selected; otherwise only a 512 px PNG. Writes `src-tauri/icons/icon.png` (+ `icon.ico` for Windows outputs); touches `tauri.conf.json` mtime on change so `tauri-build` re-embeds.
11. **Compile + bundle** each target (§9), collecting `(Kind, path)` artifacts.
12. **Publish** (§10) only after **every** target succeeded, then print the summary.

## 7. Materialization (`App::materialize`)

Generated into `<state-project>/` outside the client checkout:

- `src-tauri/Cargo.toml` from the embedded `host/Cargo.toml.in`: `package.name = gwa-<app>`, `version`, `license`, `authors` from `deno.json`. If a previous generated manifest had a different `[lib] name`, that name is kept and `main.rs` is rewritten to call it (mobile projects reference the lib name).
- `src-tauri/Cargo.lock` from the host lockfile with the root package renamed/re-versioned (keeps dependency versions locked).
- `src-tauri/{build.rs, src/lib.rs, src/main.rs}` copied from the host.
- `src-tauri/tauri.conf.json` = host config ⊕ `native.tauri` overrides ⊕ runner keys:
  `identifier`, `productName`, `version`, `build.beforeBuildCommand`/`beforeDevCommand` (runner `frontend` hook, `cwd` = client root), `build.devUrl = http://localhost:<port>`, `build.frontendDist = <state-project>/frontend`, `bundle.icon = ["icons/icon.png"]`; first window `title` = productName unless overridden.
- `identity.json` = `{identifier, productName}`. **Identity is immutable**: if it differs from the stored one, materialize fails ("Migrate the existing project"); generated mobile projects, signing and store listings depend on it.
- Everything else under `src-tauri/gen/` (Android/Xcode projects, signing config) is generated once and preserved.
- All writes are write-if-changed (atomic temp + rename, permissions kept).

## 8. Toolchains

### Nix shells (`nix.nix`, `nix develop path:/path/to/gwa-native#<platform>`)

All = `default` shell (deno, nushell, just, node, podman) + `rustup` + `cargo-tauri`, plus:

| Shell     | Adds                                                                                                                                                                                                                                  | Systems      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ |
| `linux`   | `pkg-config`, GTK3, gdk-pixbuf, cairo, glib, dbus, WebKitGTK 4.1, libsoup 3, openssl, librsvg, glib-networking, gsettings schemas; `NIX_LD_LIBRARY_PATH` (runs the portable raw program under nix-ld); GIO/XDG env                    | Linux        |
| `android` | Android SDK (platforms 36 + 37, build-tools 36.0.0 + 37.0.0, cmdline-tools 22.0, platform-tools 37.0.1, NDK 29.0.14206865; `android-37` symlink), JDK 21, `JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME`, `ANDROID_NDK_ROOT`, AAPT2 override | Linux, macOS |
| `windows` | MinGW (`pkgsCross.mingw-msvcrt-x86_64`), NSIS; `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`, `…_RUSTFLAGS = -L native=<pthreads>/lib`; `unset RUSTFLAGS` (a global one overrides per-target flags)                                     | Linux        |
| `macos`   | nothing extra (Apple tools from Xcode)                                                                                                                                                                                                | macOS        |
| `ios`     | cocoapods (Xcode + signing from the system)                                                                                                                                                                                           | macOS        |

Each platform is declared once (`platform = name: extra: mkShell (base // extra)`); `available` picks those valid for the host.

### Try apps (`nix run path:/path/to/gwa-native#try-{deb,rpm} -- <app>`, Linux)

From anywhere inside the client root (walks up to the folder with `apps/` and `deno.json`): newest `build/<app>/<version>/<app>.{deb,rpm}` → distrobox `gwa-deb` (Debian 12) / `gwa-rpm` (Fedora latest), created once → `apt-get install --reinstall` / `dnf reinstall|install` → launches `gwa-<app>`. Needs system podman; distrobox comes from Nix. Boxes share `$HOME`.

## 9. Per-target compile contracts (`platform.rs`)

Common: `cargo tauri <args> --config '{"build":{"beforeBuildCommand":null}[,"bundle":{"active":true,"targets":[…]}]}'`, cwd `<state-project>`, `CARGO_TARGET_DIR` = cache. `bundle.active` stays `false` in the host config; bundling is enabled per build only for the formats being published. Bundle folders are emptied first so exactly one fresh file per format is found (`one_artifact`: recursive, exactly one match by extension, else error).

| Target            | Args                                                  | Profile                    | Artifacts taken from `<cache>/…`                                                                       |
| ----------------- | ----------------------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------ |
| desktop (Linux)   | `build`, bundles `deb,rpm`                            | release (`--debug` opt-in) | `release/gwa-<app>` → Linux · `release/bundle/deb/*.deb` · `release/bundle/rpm/*.rpm`                  |
| desktop (macOS)   | `build`, bundle `dmg`                                 | release                    | `release/bundle/dmg/*.dmg`                                                                             |
| desktop (Windows) | `build`, bundle `nsis`                                | release                    | `release/bundle/nsis/*.exe`                                                                            |
| windows (Linux)   | `build --target x86_64-pc-windows-gnu`, bundle `nsis` | release                    | `x86_64-pc-windows-gnu/release/bundle/nsis/*-setup.exe`                                                |
| android           | `android build --apk --target <arch>`                 | debug unless `--release`   | `src-tauri/gen/android/app/build/outputs/apk/universal/<profile>/*.apk`                                |
| ios               | `ios build --target aarch64 --export-method <m>`      | debug unless `--release`   | `src-tauri/gen/apple/build/arm64/*.ipa`; must be newer than the previous one ("Xcode did not replace") |

Notes:

- Windows/GNU links `WebView2Loader.dll` dynamically; the NSIS installer ships it, so `<app>.exe` is self-contained. Signing is not configured.
- Linux raw program needs WebKitGTK 4.1 + GTK 3 on the target system (`.deb`/`.rpm` declare them; NixOS: `nix develop path:/path/to/gwa-native#linux` or `programs.nix-ld.libraries`).
- Android `--release` APKs are unsigned unless signing is set up in the generated Gradle project.
- iOS requires Xcode, a team/signing config in `gen/apple`, and is only offered on macOS.

## 10. Publication (`files::publish`)

- Runs once, after all selected targets compiled. A failure in any target (e.g. Android after desktop) publishes nothing native; previously published files stay. The web `spa/` is written by the frontend step before compiling (like `just build`) and is not rolled back.
- Each artifact is copied to a temp file inside `build/<app>/<version>/`, then renamed over `artifact_name(kind)` (never half-written; executable bits preserved by copy).
- Returns `published()`: the `Kind::ALL` entries present for this version (`spa/` counts only with `index.html`).

## 11. Caches & paths

| Path                                                                                                                                 | Content                                                              | Lifetime                                       |
| ------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------- | ---------------------------------------------- |
| `build/<app>/<version>/`                                                                                                             | release outputs                                                      | until `just prune`                             |
| `<state-project>/` under `$GWA_NATIVE_STATE_DIR`, `$XDG_STATE_HOME`, `%LOCALAPPDATA%`, or `~/.local/state`, with suffix `/gwa-native/<client-key>/<app>/project` | generated Tauri project, `frontend/` snapshot, `identity.json`, lock | persistent state (signing, gen/)              |
| `$GWA_NATIVE_CACHE_DIR` › `$XDG_CACHE_HOME` › `%LOCALAPPDATA%` › `~/.cache` + `/gwa-native/<sha256(client root)[..20]>/<app>/target` | Cargo target per app                                                 | must resolve outside the client tree (checked) |
| `target/`                                                                                                               | runner build                                                         |                                                |
| `~/.cache/tauri`                                                                                                                     | Tauri bundler tools                                                  | Tauri-managed                                  |
| distrobox `gwa-deb`, `gwa-rpm` (podman containers)                                                                                   | try boxes                                                            | manual removal                                 |

## 12. Host capability matrix

| Host                          | Produces                                      | How                                                                                                                                                                                                                           |
| ----------------------------- | --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Linux (NixOS or any with Nix) | `spa/`, `.exe`, raw + `.deb` + `.rpm`, `.apk` | `just build` · `nix develop path:/path/to/gwa-native#windows` → `gwa-native build <app> --target windows` · `nix develop path:/path/to/gwa-native#linux` → `gwa-native build <app> --target desktop` (Nix-linked) · `nix develop path:/path/to/gwa-native#android` → `gwa-native build <app> --target android` |
| macOS                         | `spa/`, `.dmg`, `.apk`, `.ipa`                | `nix develop path:/path/to/gwa-native#macos` / `.#android` / `.#ios` → `gwa-native build <app> --target desktop\|android\|ios`                                                                                                                           |
| Windows                       | `spa/`, `.exe`                                | `gwa-native build <app> --target desktop` (no Nix; install Rust, Tauri CLI, Deno, just, nushell)                                                                                                                                  |

Not possible from Linux: `.dmg`, `.ipa` (Apple toolchain). Linux desktop built in a Nix shell is Nix-linked (`/nix/store` loader + RUNPATH): fine for this machine, not for distribution. For portable raw/`.deb`/`.rpm`, run `--target desktop` on a regular distro (Debian 12 = oldest with `webkit2gtk-4.1`, glibc 2.36 → Debian 12+, Ubuntu 22.04+, Fedora, openSUSE); it overwrites same-version Linux files.

## 13. Assumptions

- The client root contains the workspace under `src/` in current GWA projects and directly under the root in older projects. Use `--project-dir` to select another client.
- Commands available on `PATH`: `cargo` (+ `cargo tauri` ≥ 2.12.1), `rustup`, `deno`; `just` for `cycle`; `podman` for the try apps.
- Web apps build with Vite (or a `build` task) into `outputDir(app)` and produce `index.html` (SPA, `ssr = false`, adapter-static `fallback: index.html` for SvelteKit).
- The Tauri app is static: no custom commands/plugins in `host`; CSP in `tauri.conf.json` allows `https://*.yrrrrrf.dev` / `wss://` for the API.
- Generated mobile projects are long-lived and may hold local signing; the runner never deletes `gen/`.
- One version folder per `deno.json` version; changing the version is the only way to keep an older release next to a new one.

## 14. Tests (`cargo test --locked` from the crate)

- Unit (`src/tests.rs`): app naming + identity validation + refused options; materialize keeps lib name/signing and rejects identity changes; Gradle/Xcode callback migration (old and nested `BuildTask.kt` layouts); project lock; frontend output location; publication (all desktop kinds, other versions untouched); iOS artifact lookup.
- Integration (`tests/build_flow.rs`, unix, fake `cargo`/`deno`/`just`/`rustup` on `PATH`): one frontend + one icon pass feed desktop + Android; exact file set in `build/minimal/0.0.1/`; failed second target publishes nothing and propagates exit code 37; `cycle` reuses the web pipeline output; Windows cross-build requires the MinGW env, passes `--target x86_64-pc-windows-gnu` + `nsis`, publishes `minimal.exe`.

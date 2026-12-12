# GWA Native

`gwa-native` builds a GWA client SPA and packages it for desktop or mobile with an embedded Tauri host. It discovers apps under `apps/` and reads their existing `deno.json` files.

## Run from a GWA web client

Install the standalone executable from this crate's checkout.

```sh
cargo install --locked --path /path/to/gwa/cli/src/gwa-native
```

Run these commands from the web client, usually `src/client/web`. The current template keeps its Deno workspace in `src/` and the runner also recognizes older clients with `apps/` and `deno.json` at the client root. Pass `--project-dir /path/to/client` to run from another directory. With the GWA CLI installed, use `gwa native` in place of `gwa-native`.

```sh
gwa-native list
gwa native build svelte --target desktop --dry-run
gwa native build svelte --target desktop
gwa native build svelte --target android
gwa native build svelte --target ios --release --export-method app-store-connect
gwa native cycle svelte --target desktop
gwa native paths svelte
gwa native dev svelte --target desktop
```

`build` defaults to desktop and Android on Linux and Windows, plus iOS on macOS. `cycle` runs the existing web quality checks and reuses their build output. `dev` defaults to Android.

## Platform toolchains

Use the platform flake from this crate while staying in the web client directory.

```sh
nix develop path:/path/to/gwa/cli/src/gwa-native#linux
```

| Shell | Packages or platform tools | Host |
| --- | --- | --- |
| `linux` | GTK and WebKitGTK for Linux builds | Linux |
| `android` | Android SDK, NDK, and Java 21 | Linux, macOS |
| `windows` | MinGW and NSIS for `--target windows` | Linux |
| `macos` | Rust and Tauri tooling for desktop builds with Xcode | macOS |
| `ios` | CocoaPods and Tauri tooling for iOS builds with Xcode | macOS |

An iOS IPA also needs Apple signing. On Windows, use `--target desktop` with your system's Tauri prerequisites installed. For portable Linux packages, run the desktop build on a regular Linux distro such as Debian 12. Builds made in the Nix shell use its system libraries.

From the client directory, `nix run path:/path/to/gwa/cli/src/gwa-native#try-deb -- svelte` opens an already built package in a Debian distrobox. Use `#try-rpm` for Fedora.

## App settings

The package identifier defaults to `dev.yrrrrrf.gwa.<app>` (for example, `notes-2` becomes `dev.yrrrrrf.gwa.notes.app2`), the product name to `GWA <App>`, and the development port to `1420`. Put an optional `native` object in the app's existing `deno.json` to override them. For an existing Android app that uses the previous underscore-based identifier, set `native.identifier` to its published value to preserve it.

```json
{
  "native": {
    "identifier": "dev.example.myapp",
    "productName": "My App",
    "icon": "icons/myapp.png",
    "port": 1420
  }
}
```

`native.icon` is relative to the app directory. By default the runner looks there for `icon.png`, `icon.svg`, or `src/lib/assets/<app>.svg`. Move icons from the old template's `native/icons/` into the app directory and update any explicit icon paths.

## Outputs and local state

Artifacts are written under `build/<app>/<version>/` alongside the existing `spa/`. The desktop build produces an NSIS installer on Windows, a DMG on macOS, and a raw executable plus DEB and RPM packages on Linux. Mobile builds produce an APK or IPA.

Generated native projects, including Gradle or Xcode customizations and local signing settings, live in `${XDG_STATE_HOME:-~/.local/state}/gwa-native/<client-key>/<app>/project` by default. Cargo target caches live separately under `${XDG_CACHE_HOME:-~/.cache}/gwa-native`. On Windows both use `LOCALAPPDATA` when the respective XDG variables are unset. Set `GWA_NATIVE_STATE_DIR` or `GWA_NATIVE_CACHE_DIR` to override the base directories.

To migrate an existing generated project, run `gwa-native build <app> --dry-run` and move the old `native/projects/<app>` directory to the printed `project` path before building. Keep any local signing files with the project.

From this crate's source directory, use `cargo run --locked -- fmt`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` to validate the runner. See [ARCHITECTURE.md](ARCHITECTURE.md) for details.

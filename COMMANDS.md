# GWA CLI command reference

`gwa create` makes a whole project. `gwa new-app` adds a web app to an existing project. `gwa native` builds or runs that web app as a desktop or mobile app.

## How the crates work

- **`gwa` is the Rust scaffolding engine.** The Python CLI calls it through `gwa._core`, a PyO3 extension. The engine clones the GWA template’s `main` branch into a temporary directory, applies the project settings, generates files such as `README.md` and `.env`, then copies the result to your chosen destination. The Python CLI handles argument parsing and confirmation. [Scaffolding engine](src/engine/mod.rs#L22) · [Python bindings](src/lib.rs#L118)
- **`gwa-native` is the Rust packager.** It reads the app’s `deno.json`, builds the SPA through a Deno task or Vite, and copies the SPA into a generated Tauri project. The embedded Tauri host opens the app in a native WebView. The runner calls `cargo tauri` and puts the finished packages alongside the SPA under `build/<app>/<version>/`. Generated Tauri projects and Cargo caches live outside the web client. [Native build flow](src/gwa-native/src/main.rs#L186) · [Tauri host](src/gwa-native/host/src/lib.rs#L1)

## Main CLI commands

| Command | What it does |
| --- | --- |
| `gwa create <name>` | Scaffolds a whole GWA project. `-d` / `--destination` chooses the parent directory, and `-y` / `--yes` skips confirmation. Database options are `--db-name`, `--db-admin`, and `--db-password`. |
| `gwa new-app <name>` | Copies `src/client/web/src/apps/svelte` into `src/client/web/src/apps/<name>`, updates the app metadata and logo, then runs Deno setup and SvelteKit sync. This command is implemented in Python. |
| `gwa native <command>` | Forwards the command and its options to the `gwa-native` executable on your `PATH` and returns its exit status. |
| `gwa --help` | Shows the commands. Each command also has its own `--help`. |
| `gwa --version` or `gwa -v` | Shows the Python runtime, CLI package, and Rust engine versions. |

For `new-app`, use `--description` for the manifest description, `--port` for the development port, or `--local` to leave `src/client/deploy.toml` untouched. Use `--project-dir` to point at a web client from elsewhere. For `create`, the `--server/--no-server`, `--frontend/--no-frontend`, and `--tauri/--no-tauri` switches still refer to older template paths in the engine. [Command registration](src/gwa/cli/commands.py#L13) · [App scaffolding](src/gwa/cli/new_app.py#L128) · [Component rules](src/engine/plan.rs#L74)

## Every `gwa native` command

| Command | What it does |
| --- | --- |
| `list` | Lists discovered apps, their package IDs, and build directories. |
| `init <app>` | Generates the Tauri project and prepares platform-specific files and icons. |
| `dev <app>` | Runs the app in Tauri for development. Defaults to Android. Use `--target desktop` for a desktop window. |
| `build <app>` | Builds the SPA and packages it for the selected targets. |
| `cycle <app>` | Runs the web client’s `just cycle`, then packages the resulting SPA. |
| `info <app>` | Prepares the Tauri project and runs `cargo tauri info` for diagnostics. |
| `paths <app>` | Lists artifacts already present for the app’s current version. |
| `fmt` | Checks Rust formatting in the packager and host source checkout. |
| `help [command]` | Shows help for the runner or one of its commands. |
| `frontend <app> --mode build\|dev` | Internal hook Tauri uses to build the SPA or start its dev server. |

`build` and `cycle` accept `--target desktop|windows|android|ios|both|all`. The default is desktop plus Android, with iOS added on macOS. `windows` cross-builds an installer from Linux. `init` and `dev` take one target from `desktop`, `android`, or `ios`. Use `--arch` for Android architecture, `--debug` or `--release` for the build profile, and `--export-method` for iOS export. Add `--dry-run` to `build`, `cycle`, `init`, `dev`, or `info` to inspect the resolved paths and config before running Tauri. The standalone executable also supports `--version` or `-V`. [Native command definitions](src/gwa-native/src/main.rs#L22) · [Platform targets](src/gwa-native/src/platform.rs#L19)

## Everyday workflow

Run these from your web client.

```sh
gwa new-app notes --local
gwa native dev notes --target desktop
gwa native build notes --target android
gwa native paths notes
```

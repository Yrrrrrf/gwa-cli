# What the CLI needs next

State of the code on 2026-12-26 (branch `single-source-config`, commit `352e762`). Nothing here is done yet.

**Goal:** all the logic in Rust, no copy of anything the template already knows, and no option that does
nothing.

## Summary

| # | Task | Why | Size |
| --- | --- | --- | --- |
| 1 | Move `new-app` to Rust | It is the only command whose logic is written in Python | Medium |
| 2 | Stop `new-app` from installing TypeScript 6 | The template no longer uses it. Solved by task 1 | Small |
| 3 | Remove `--no-server` and `--no-frontend` | The projects they create cannot run any `just` command | Small |
| 4 | Remove the options and code that do nothing | `--db-admin` is accepted and ignored; three files never compile | Small |
| 5 | Correct `README.md` and `COMMANDS.md` | They describe FastAPI, a wizard and a single binary that do not exist | Small |
| 6 | Test a real project from start to end | Today no test creates a project and runs it | Medium |
| 7 | Release in the right order | `gwa create` downloads the template from GitHub `main` | Small |

Still open: [does the `gwa` command stay in Python?](#open-question-does-the-gwa-command-stay-in-python)

## How the CLI works today

```text
gwa (Python, Typer)              src/gwa/cli/
├── create   → gwa._core (Rust)  src/lib.rs → src/engine/     asks and prints in Python, works in Rust
├── new-app  → Python only       src/gwa/cli/new_app.py       ← the odd one out
└── native   → gwa-native (Rust) src/gwa-native/              a separate program; Python only starts it
```

- `src/lib.rs` is the binding (PyO3). It exposes two functions: `get_crate_version` and `run_engine`.
- `src/engine/` creates projects: `source.rs` downloads the template, `plan.rs` lists the changes,
  `transform.rs` applies them, `mod.rs` runs the three and copies the result.
- `new_app.py` is **not a generated binding**. It is about 200 lines of handwritten Python, added in `1456a99`.

## 1. Move `new-app` to Rust

### What it must keep doing

`gwa new-app <name> [--description] [--port] [--local] [--project-dir]`

1. **Clean the name.** Lowercase, drop a leading `@apps/`, spaces and `_` become `-`. Then it must match
   `[a-z][a-z0-9]*(-[a-z0-9]+)*`.
2. **Find the project.** Walk up from `--project-dir` or the current folder until `src/deploy.toml`,
   `src/client/web/src/deno.json` and `src/client/web/src/apps/svelte/deno.json` all exist. Starting inside
   `src/` works too.
3. **Lock** `src/client/web/src/.gwa-new-app.lock`, without waiting: a second run fails with a clear message.
4. **Stop if the folder exists**, also if it is a symbolic link. Never overwrite.
5. **Ask the template for the port:** `deno run --no-config --allow-read config/resolve.ts new-app <name> [port]`,
   run from `src/`. The template owns the port rules; do not copy them into Rust. Skip this for `--local`.
6. **Copy `apps/svelte`** to `apps/<name>`, or to `drafts/<name>` with `--local`. Leave out symbolic links,
   `node_modules`, `.svelte-kit`, `.vite`, `dist` and `build`.
7. **Rename what names the app.** `svelte.svg` becomes `<name>.svg`, and `@apps/svelte` becomes `@apps/<name>`,
   in `.ts`, `.svelte`, `.html` and `.css` files.
8. **Edit three values in `deno.json`**: `name`, `version` (`0.0.1`) and `description`. Keep the file's formatting,
   because the template's format check runs on it.
9. **Register the app** in `src/client/deploy.toml` under `[apps]`, keeping comments. Write a temporary file and
   rename it, so an interruption cannot leave half a file. Skip this for `--local`.
10. **Generate code** with the template's own recipes (see task 2).
11. **Undo everything on any failure or Ctrl+C:** delete the new folder and restore `client/deploy.toml`, but only
    if nobody else changed that file in the meantime.

### Where the code goes

| File | Change |
| --- | --- |
| `src/engine/new_app.rs` | New: the steps above |
| `src/engine/mod.rs` | `pub mod new_app;` |
| `src/engine/transform.rs` | Replace `replace_toml_string_key` with `toml_edit`, and use the same code for `[apps]` |
| `src/engine/error.rs` | Errors for: no project found, bad name, already exists, locked, command failed (with its exit code) |
| `src/lib.rs` | New binding: `new_app(name, project_dir, description, port, local)` |
| `src/gwa/_core.pyi` | The same signature. This file is written by hand |
| `src/gwa/cli/commands.py` | Only declares the options and calls `_core.new_app` |
| `src/gwa/cli/new_app.py`, `tests/test_new_app.py` | Delete, after their cases exist as Rust tests |
| `pyproject.toml` | Remove `tomlkit` and `filelock`: only `new_app.py` uses them |
| `Cargo.toml` | Add `toml_edit` (`gwa-native` already uses it) |

Two details to watch:
- **`replace_toml_string_key` is fragile.** It edits text line by line and treats any `#` as a comment, also one
  inside a quoted value. `toml_edit` understands the file and keeps the comments.
- **Ctrl+C.** Python turns it into an exception, so the cleanup runs. Rust does not: it needs a signal handler
  (`gwa-native` uses the `ctrlc` crate), or step 11 will not happen.

### Tests to move to Rust

- The app is created, `client/deploy.toml` keeps its comments, and `node_modules` is not copied.
- `--local` does not touch `client/deploy.toml`.
- A refused port leaves no folder and no change.
- A failing recipe restores everything.
- New: a second run at the same time is refused; a name such as `../x` is refused.

## 2. Stop `new-app` from installing TypeScript 6

`new_app.py` runs three `deno` commands with package names written into them:

```text
deno install --entrypoint npm:typescript@6        ← not wanted any more
deno run npm:@inlang/paraglide-js compile …       ← same as the template's `i18n` recipe
deno run npm:@sveltejs/kit/svelte-kit sync        ← same as the template's `_sync-kit` recipe
```

The template already has both recipes, so the CLI should call them and know no package names or versions:

```sh
just --justfile <project>/src/client/web/justfile i18n _sync-kit
```

- `i18n` compiles the translations.
- `_sync-kit` generates SvelteKit's types for `apps/` and `drafts/`. Drafts need template commit `d4bd2e2` or later.
- `just` becomes a requirement of `new-app`. Projects already need it, but the error must say so if it is missing.

I tried this call with a normal app and a draft on 2026-12-25: both were created, and the client's
`just ci -vp` and `just build` passed. That edit was undone; it is not in the code.

## 3. Remove `--no-server` and `--no-frontend`

`plan.rs` deletes `src/server` or `src/client/web`, but the root `justfile` still says:

```text
mod client 'src/client/web/justfile'
mod server 'src/server/justfile'
```

`just` then refuses to run at all. Checked on 2026-12-26 by deleting each folder from a copy of the template:

```text
error: could not find source file for module `server`
```

`--no-tauri` only deletes `src/client/rs`, and `just` still works there.

**Decided: remove both flags.** `gwa create` always creates the server and the web client.

- `src/gwa/cli/commands.py`: remove the `--server/--no-server` and `--frontend/--no-frontend` options.
- `src/lib.rs` and `src/config.rs`: remove `include_server` and `include_frontend`.
- `src/engine/plan.rs`: remove the two deletions and always write `src/server/.env`. Update its tests.
- `src/engine/transform.rs`: remove the `SERVER_BEGIN` and `FRONTEND_BEGIN` handling.
- `COMMANDS.md`: remove both switches.

## 4. Remove what does nothing

**Options that are accepted and ignored**

| What | Where it ends |
| --- | --- |
| `--db-admin` / `db_owner_admin` | In a `{{db_owner_admin}}` placeholder no generated file has. The template's database user is always `root` |
| `author_email`, `app_identifier`, `deno_package_name` | In placeholders no generated file has |
| `author_name` | Only in the generated README, always as `GWA User` or `Test User`. No option sets it |

Remove them.

**Code that never runs**

- `src/cli.rs`, `src/interactive.rs` and `src/validators.rs`: `lib.rs` never declares them, so they are not
  even compiled.
- `Action::Rename` and `Action::ApplyTemplate`: `build_plan` never creates them.
- The `SERVER_BEGIN`, `FRONTEND_BEGIN` and `TAURI_BEGIN` sections: no template file has these markers.
- `examples/`: two old prototypes and an empty `main`.

**Dependencies to remove with them:** `dev_utils` and `criterion` are used nowhere. `cargo-generate` appears only in
an example. `clap` and `inquire` are used only by the examples and the three files above.

**The compiled file `src/gwa/_core.abi3.so` is in git.** It is build output for one platform, it goes stale, and the
build creates it again. Untrack it and add `*.so` to `.gitignore`.

**The same facts are written twice:** `commands.py` and `lib.rs` both build the defaults for the database name, the
password and the identifiers. Keep them in Rust only, and let Python pass only what the user typed.

## 5. Correct the documentation

`README.md`:
- says the backend is FastAPI; it is Rust (Axum) with SurrealDB
- describes an interactive wizard; `create` only asks "Proceed with project creation?"
- says it is "a single native binary"; it is a Python package with a Rust extension
- the "Command-Line Options" section stops after the usage line

`COMMANDS.md`:
- says the component switches "still refer to older template paths"; the paths are right now, the problem is task 3
- links to line numbers, which move with every edit. Link to files only

## 6. Test a real project

Unit tests cover the pieces, but none runs a created project. Add one test that is started by hand, because it
needs `deno`, `just` and network access:

1. `GWA_TEMPLATE_PATH=<clean checkout> gwa create demo --yes`. Use a clean checkout: a local folder is copied as it
   is, with its `node_modules` and `target`.
2. Check `host` in `src/deploy.toml` and `[database] name` in `src/server/server.toml`.
3. `gwa new-app notes` and `gwa new-app sketch --local`.
4. In `src/client/web`: `just ci -vp`, then `just build`.
5. With Podman available: `just server::test`.
6. `gwa native build svelte --target desktop`. No packaged app has been opened since the configuration changed.
   Also check `gwa native dev`: like the template, it starts Vite through Deno.

## 7. Release order

`src/engine/source.rs` always downloads the template's `main` branch, so an old CLI gets a new template and the
other way around.

1. Merge and push the **template** first. On 2026-12-26 its `single-source-config` branch has three commits that
   GitHub's `main` does not have.
2. Run task 6 against GitHub, without `GWA_TEMPLATE_PATH`.
3. Release the **CLI**.

The versions disagree today: `pyproject.toml` says `0.0.8`, `Cargo.toml`
says `0.1.5` and the last release commit says `v0.0.5`.

## Open question: does the `gwa` command stay in Python?

After task 1, Python only reads the options, asks for confirmation and prints. Not decided:

- **A.** Keep that thin Python layer over the Rust code.
- **B.** Make the command a Rust program too. `create`, `native` and `--version` would also have to move.

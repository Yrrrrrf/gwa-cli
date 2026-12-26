use std::{fs, path::Path};

use anyhow::Result;
use tempfile::TempDir;

use crate::{
    files, platform,
    project::{self, App},
};

fn write(root: &Path, path: &str, contents: &str) -> Result<()> {
    files::write_changed(&root.join(path), contents.as_bytes())?;
    Ok(())
}

fn fixture() -> Result<(TempDir, App)> {
    let root = TempDir::new()?;
    let path = root.path().join("client");
    write(
        &path,
        "apps/minimal/deno.json",
        r#"{"version":"0.3.2","authors":["Fernando"]}"#,
    )?;
    write(&path, "apps/minimal/icon.svg", "<svg/>")?;
    let mut app = App::open(dunce::canonicalize(path)?, "minimal".into())?;
    app.project = root.path().join("state");
    app.host = app.project.join("src-tauri");
    app.frontend = app.project.join("frontend");
    app.cache = root.path().join("cache");
    Ok((root, app))
}

#[test]
fn app_name_comes_from_deno_json_and_identity_is_validated() -> Result<()> {
    let (root, _) = fixture()?;
    let path = root.path().join("client");
    // The deno.json name decides the app (and build/<app>/), as in config/app.config.ts.
    write(
        &path,
        "apps/svelte/deno.json",
        r#"{"name":"@apps/vision","version":"1.0.0","native":{"identifier":"dev.yrrrrrf.gwa.vision","productName":"GWA Svelte"}}"#,
    )?;
    let app = App::open(dunce::canonicalize(&path)?, "vision".into())?;
    assert!(app.directory.ends_with("apps/svelte"));
    assert!(app.output.ends_with("build/vision/1.0.0"));
    assert!(app.dist.ends_with("build/vision/1.0.0/spa"));

    write(
        &path,
        "apps/svelte/deno.json",
        r#"{"name":"@apps/vision","version":"1.0.0","native":{"identifier":"dev.yrrrrrf.gwa.minimal"}}"#,
    )?;
    assert!(
        project::registry(&path)
            .unwrap_err()
            .to_string()
            .contains("Duplicate")
    );
    // The output path has one source (outputDir), so the old per-app options are refused.
    for removed in [r#""slug":"x""#, r#""frontendDist":"dist""#] {
        write(
            &path,
            "apps/svelte/deno.json",
            &format!(r#"{{"version":"1.0.0","native":{{{removed}}}}}"#),
        )?;
        assert!(
            project::registry(&path).is_err(),
            "{removed} must be rejected"
        );
    }
    Ok(())
}

#[test]
fn src_workspace_keeps_builds_at_the_client_root() -> Result<()> {
    let temp = TempDir::new()?;
    let root = dunce::canonicalize(temp.path())?;
    write(&root, "src/deno.json", "{}")?;
    write(
        &root,
        "src/apps/notes-2/deno.json",
        r#"{"name":"@apps/notes-2","version":"1.2.3"}"#,
    )?;
    let app_dir = root.join("src/apps/notes-2");
    assert_eq!(project::root(Some(&root))?, root);
    assert_eq!(project::root(Some(&app_dir))?, root);
    let app = App::open(root.clone(), "notes-2".into())?;
    assert_eq!(app.directory, app_dir);
    assert_eq!(app.workspace, root.join("src"));
    assert_eq!(app.dist, root.join("build/notes-2/1.2.3/spa"));
    assert_eq!(app.entry.identifier, "dev.yrrrrrf.gwa.notes.app2");
    Ok(())
}

#[test]
fn materialize_preserves_generated_native_library_and_signing() -> Result<()> {
    let (_root, mut app) = fixture()?;
    app.materialize()?;
    assert!(app.icon()?.ends_with("apps/minimal/icon.svg"));
    let manifest = app.host.join("Cargo.toml");
    let current = fs::read_to_string(&manifest)?;
    fs::write(
        &manifest,
        current.replace("gwa_native_lib", "existing_mobile_lib"),
    )?;
    write(
        &app.host,
        "gen/apple/Signing.xcconfig",
        "local team settings",
    )?;

    app.materialize()?;
    assert!(fs::read_to_string(&manifest)?.contains("existing_mobile_lib"));
    assert!(
        fs::read_to_string(app.host.join("src/main.rs"))?.contains("existing_mobile_lib::run()")
    );
    assert!(
        fs::read_to_string(app.host.join("Cargo.lock"))?
            .contains("name = \"gwa-minimal\"\nversion = \"0.3.2\"")
    );
    assert_eq!(
        fs::read_to_string(app.host.join("gen/apple/Signing.xcconfig"))?,
        "local team settings"
    );
    let config = app.config()?;
    assert_eq!(
        config["build"]["beforeDevCommand"]["script"],
        "gwa-native frontend minimal --mode dev"
    );
    assert_eq!(config["identifier"], "dev.yrrrrrf.gwa.minimal");
    app.entry.identifier = "dev.example.changed".into();
    assert!(
        app.materialize()
            .unwrap_err()
            .to_string()
            .contains("identity changed")
    );
    Ok(())
}

const ANDROID_TASK: &str = "src-tauri/gen/android/buildSrc/src/main/kotlin/BuildTask.kt";
const APPLE_YML: &str = "src-tauri/gen/apple/project.yml";
const PBXPROJ: &str = "src-tauri/gen/apple/GWA.xcodeproj/project.pbxproj";
const DENO_BRIDGE: &str = r#"{"workspace":[],"nodeModulesDir":"auto","tasks":{"tauri":"deno run -A npm:@tauri-apps/cli@2.12.1"}}"#;
const GRADLE_CALLBACK: &str = r#"
val executable = """deno""";
val args = listOf("task", "tauri", "android", "android-studio-script");
val keep = "gradle customization"
"#;

#[test]
fn migrate_existing_gradle_and_xcode_callbacks_in_place() -> Result<()> {
    let root = TempDir::new()?;
    let project = root.path();
    write(project, ANDROID_TASK, GRADLE_CALLBACK)?;
    write(
        project,
        APPLE_YML,
        "deno task tauri ios xcode-script -v\nDEVELOPMENT_TEAM: keep\n",
    )?;
    write(
        project,
        PBXPROJ,
        "shellScript = \"deno task tauri ios xcode-script -v\";\n",
    )?;
    write(project, "deno.json", DENO_BRIDGE)?;
    platform::migrate_callbacks(project, &[platform::Target::Android, platform::Target::Ios])?;
    assert!(!project.join("deno.json").exists());
    let android = fs::read_to_string(project.join(ANDROID_TASK))?;
    assert!(android.contains(r#""""cargo""""#));
    assert!(android.contains(r#"listOf("tauri", "android", "android-studio-script")"#));
    assert!(android.contains("gradle customization"));
    assert!(fs::read_to_string(project.join(APPLE_YML))?.contains("DEVELOPMENT_TEAM: keep"));
    assert!(fs::read_to_string(project.join(PBXPROJ))?.contains("cargo tauri ios xcode-script"));

    platform::migrate_callbacks(project, &[platform::Target::Android, platform::Target::Ios])?;
    assert_eq!(fs::read_to_string(project.join(ANDROID_TASK))?, android);
    Ok(())
}

#[test]
fn unrecognized_mobile_callback_keeps_the_bridge_and_source() -> Result<()> {
    let root = TempDir::new()?;
    let project = root.path();
    write(project, ANDROID_TASK, GRADLE_CALLBACK)?;
    write(project, APPLE_YML, "deno task custom ios xcode-script -v\n")?;
    write(project, "deno.json", DENO_BRIDGE)?;
    assert!(
        platform::migrate_callbacks(project, &[platform::Target::Android, platform::Target::Ios])
            .is_err()
    );
    assert_eq!(
        fs::read_to_string(project.join(ANDROID_TASK))?,
        GRADLE_CALLBACK
    );
    assert!(project.join("deno.json").is_file());
    Ok(())
}

#[test]
fn project_lock_rejects_concurrent_writers_and_recovers_on_drop() -> Result<()> {
    let root = TempDir::new()?;
    let first = files::lock(root.path())?;
    assert!(files::lock(root.path()).is_err());
    drop(first);
    let _lock = files::lock(root.path())?;
    Ok(())
}
#[test]
fn frontend_must_land_where_the_web_config_puts_it() -> Result<()> {
    let (_root, app) = fixture()?;
    let wrong = app.directory.join("dist");
    let result = files::prepare_frontend(&app, Some(|| write(&wrong, "index.html", "elsewhere")));
    assert!(result.unwrap_err().to_string().contains("outputDir"));
    Ok(())
}

#[test]
fn successful_frontend_snapshot_and_single_target_publication() -> Result<()> {
    let (_root, app) = fixture()?;
    // Another version lives in its own folder: build/minimal/0.3.1/.
    let older = app.output.parent().unwrap().join("0.3.1");
    write(&older, "minimal.apk", "older version")?;
    let apk = app.artifact(files::Kind::Android);
    write(&app.output, "minimal.apk", "android")?;
    write(&app.frontend, "old.js", "obsolete")?;
    files::prepare_frontend(&app, Some(|| write(&app.dist, "index.html", "new")))?;
    let snapshot = app.frontend.join("index.html");
    assert!(!app.frontend.join("old.js").exists());
    let timestamp = fs::metadata(&snapshot)?.modified()?;
    files::prepare_frontend(&app, Some(|| write(&app.dist, "index.html", "new")))?;
    assert_eq!(fs::metadata(&snapshot)?.modified()?, timestamp);

    // One desktop build publishes every desktop output of this OS (Linux: raw, deb, rpm).
    let mut built = Vec::new();
    for &kind in files::Kind::DESKTOP {
        let name = format!("candidate-{}", kind.label());
        write(&app.project, &name, kind.label())?;
        built.push((kind, app.project.join(name)));
    }
    let published = files::publish(&app, &built)?;
    let mut expected = vec![files::Kind::Spa];
    expected.extend(files::Kind::DESKTOP);
    expected.push(files::Kind::Android);
    assert_eq!(
        published.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
        expected
    );
    // build/<app>/<version>/{spa/,<app>.<kind>}
    assert!(app.dist.ends_with("build/minimal/0.3.2/spa"));
    assert!(
        app.artifact(files::Kind::Deb)
            .ends_with("build/minimal/0.3.2/minimal.deb")
    );
    assert!(
        app.artifact(files::Kind::Linux)
            .ends_with("build/minimal/0.3.2/minimal")
    );
    assert_eq!(fs::read_to_string(app.dist.join("index.html"))?, "new");
    for &kind in files::Kind::DESKTOP {
        assert_eq!(fs::read_to_string(app.artifact(kind))?, kind.label());
    }
    assert_eq!(fs::read_to_string(&apk)?, "android");
    assert_eq!(fs::read_dir(&app.output)?.count(), expected.len());
    assert_eq!(
        fs::read_to_string(older.join("minimal.apk"))?,
        "older version"
    );
    Ok(())
}

#[test]
fn ipa_is_collected_from_xcode_export_directory() -> Result<()> {
    let (_root, app) = fixture()?;
    let relative = "gen/apple/build/arm64/GWA Minimal.ipa";
    write(&app.host, relative, "signed device export")?;
    let built = platform::built_artifacts(&app, platform::Target::Ios, "release")?;
    assert_eq!(built, [(files::Kind::Ios, app.host.join(relative))]);
    Ok(())
}

#[test]
fn newer_tauri_nests_the_gradle_build_task_under_the_package() -> Result<()> {
    // Tauri 2.12+ writes buildSrc/src/main/java/<package>/kotlin/BuildTask.kt.
    let root = TempDir::new()?;
    let project = root.path();
    write(project, "src-tauri/gen/android/gradlew", "")?;
    let nested = "src-tauri/gen/android/buildSrc/src/main/java/dev/example/app/kotlin/BuildTask.kt";
    write(project, nested, GRADLE_CALLBACK)?;
    platform::migrate_callbacks(project, &[platform::Target::Android])?;
    let task = fs::read_to_string(project.join(nested))?;
    assert!(task.contains(r#"listOf("tauri", "android", "android-studio-script")"#));
    // A second run (already migrated) is not mistaken for a missing task.
    platform::migrate_callbacks(project, &[platform::Target::Android])?;
    assert_eq!(fs::read_to_string(project.join(nested))?, task);
    Ok(())
}

#[test]
fn deploy_toml_derives_identity_csp_drafts_webview_and_release_apk_variants() -> Result<()> {
    let temp = TempDir::new()?;
    let project_root = dunce::canonicalize(temp.path())?;
    write(
        &project_root,
        "src/deploy.toml",
        "host = \"open-shop\"\ndomain = \"acme.example\"\n",
    )?;
    write(
        &project_root,
        "src/client/deploy.toml",
        "[apps]\nstore = 5173\n",
    )?;
    let client_root = project_root.join("src/client/web");
    write(&client_root, "src/deno.json", "{}")?;
    write(
        &client_root,
        "src/apps/store/deno.json",
        r#"{"name":"@apps/store","version":"0.2.0"}"#,
    )?;
    write(&client_root, "src/apps/store/icon.svg", "<svg/>")?;
    // Local unregistered draft (`gwa new-app scratch --local`):
    write(
        &client_root,
        "src/drafts/scratch/deno.json",
        r#"{"name":"@apps/scratch","version":"0.0.1"}"#,
    )?;

    let entries = project::registry(&client_root)?;
    assert!(entries.contains_key("store"));
    assert!(entries.contains_key("scratch"));

    let mut app = App::open(client_root.clone(), "store".into())?;
    app.project = temp.path().join("state");
    app.host = app.project.join("src-tauri");
    app.frontend = app.project.join("frontend");
    app.cache = temp.path().join("cache");

    assert_eq!(app.entry.identifier, "example.acme.open_shop.store");
    assert_eq!(app.package(), "open-shop-store");
    let config = app.config()?;
    let csp = config["app"]["security"]["csp"].as_str().unwrap();
    assert!(csp.contains("https://open-shop.acme.example"));
    assert!(csp.contains("wss://open-shop.acme.example"));

    // When both `spa/` and `webview/` exist, `prepare_frontend` packages `webview/` (root base).
    write(&app.dist, "index.html", "<p>web spa</p>")?;
    write(&app.webview_dist, "index.html", "<p>root webview</p>")?;
    files::prepare_frontend(&app, None::<fn() -> Result<()>>)?;
    assert_eq!(
        fs::read_to_string(app.frontend.join("index.html"))?,
        "<p>root webview</p>"
    );

    // Release unsigned and debug APKs coexist without overwriting each other.
    write(
        &app.host,
        "gen/android/app/build/outputs/apk/universal/debug/app-debug.apk",
        "debug-apk",
    )?;
    write(
        &app.host,
        "gen/android/app/build/outputs/apk/universal/release/app-release-unsigned.apk",
        "unsigned-release-apk",
    )?;
    let debug_built = platform::built_artifacts(&app, platform::Target::Android, "debug")?;
    let release_built = platform::built_artifacts(&app, platform::Target::Android, "release")?;
    files::publish(&app, &debug_built)?;
    files::publish(&app, &release_built)?;
    assert_eq!(
        fs::read_to_string(app.output.join("store.apk"))?,
        "debug-apk"
    );
    assert_eq!(
        fs::read_to_string(app.output.join("store-release-unsigned.apk"))?,
        "unsigned-release-apk"
    );
    Ok(())
}

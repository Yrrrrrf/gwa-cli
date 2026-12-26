use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toml_edit::{Array, DocumentMut, value};

use crate::files::{Kind, write_changed};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawEntry {
    identifier: Option<String>,
    product_name: Option<String>,
    icon: Option<PathBuf>,
    port: Option<u16>,
    tauri: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub identifier: String,
    pub product_name: Option<String>,
    pub icon: Option<PathBuf>,
    pub port: Option<u16>,
    pub tauri: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct Metadata {
    // "@apps/react" → "react": the same name config/app.config.ts uses for build/<app>/.
    name: Option<String>,
    version: semver::Version,
    #[serde(default)]
    authors: Vec<String>,
    license: Option<String>,
    #[serde(default)]
    tasks: BTreeMap<String, Value>,
    #[serde(default)]
    native: Option<RawEntry>,
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
struct Identity {
    identifier: String,
    product_name: String,
}

#[derive(Debug, Clone)]
pub struct ProductDeploy {
    pub host: String,
    pub domain: String,
}

#[derive(Debug)]
pub struct App {
    pub root: PathBuf,
    pub workspace: PathBuf,
    pub slug: String,
    pub product_host: String,
    pub deploy: Option<ProductDeploy>,
    pub entry: Entry,
    pub directory: PathBuf,
    pub dist: PathBuf,
    pub webview_dist: PathBuf,
    pub output: PathBuf,
    pub project: PathBuf,
    pub host: PathBuf,
    pub frontend: PathBuf,
    pub cache: PathBuf,
    metadata: Metadata,
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
    serde_json::from_slice(&data).with_context(|| format!("Parsing {}", path.display()))
}

pub fn root(directory: Option<&Path>) -> Result<PathBuf> {
    let start = match directory {
        Some(path) => dunce::canonicalize(path)
            .with_context(|| format!("Opening client directory {}", path.display()))?,
        None => dunce::canonicalize(env::current_dir()?)?,
    };
    let root = start
        .ancestors()
        .find(|path| is_workspace(&workspace(path)))
        .with_context(|| {
            format!(
                "No GWA client found from {}. Pass --project-dir pointing to the web client",
                start.display()
            )
        })?;
    Ok(root
        .parent()
        .filter(|parent| workspace(parent) == root)
        .unwrap_or(root)
        .to_path_buf())
}

fn is_workspace(path: &Path) -> bool {
    path.join("apps").is_dir() && path.join("deno.json").is_file()
}

fn workspace(root: &Path) -> PathBuf {
    let source = root.join("src");
    if is_workspace(&source) {
        source
    } else {
        root.to_path_buf()
    }
}

fn valid_slug(slug: &str) -> bool {
    slug.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn valid_identifier(identifier: &str) -> bool {
    identifier.split('.').count() >= 2
        && identifier.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        })
}

fn relative_to(base: &Path, value: &Path, label: &str) -> Result<PathBuf> {
    ensure!(
        value
            .components()
            .any(|part| matches!(part, Component::Normal(_)))
            && value
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "{label} must stay inside {}: {}",
        base.display(),
        value.display()
    );
    Ok(base.join(value))
}

fn title_words(raw: &str) -> String {
    let mut out = String::new();
    for part in raw.split('-') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn default_product_name(host: &str, slug: &str) -> String {
    let prefix = if host == "gwa" {
        String::from("GWA")
    } else {
        title_words(host)
    };
    let app_title = title_words(slug);
    if app_title.is_empty() {
        prefix
    } else {
        format!("{prefix} {app_title}")
    }
}

/// The shared manifest (`host`, `domain`) at or up to two folders above the client. The client's
/// own `deploy.toml` only lists its apps, so a file without a host is not the one.
pub fn load_product_deploy(root: &Path) -> Result<Option<ProductDeploy>> {
    for path in root.ancestors().take(3).map(|dir| dir.join("deploy.toml")) {
        if !path.is_file() {
            continue;
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("Reading {}", path.display()))?;
        let doc: DocumentMut = text
            .parse()
            .with_context(|| format!("Parsing {}", path.display()))?;
        let field = |key: &str| doc.get(key).and_then(|v| v.as_str()).map(str::to_owned);
        if let (Some(host), Some(domain)) = (field("host"), field("domain")) {
            let valid = valid_slug(&host) && domain.contains('.');
            return Ok(valid.then_some(ProductDeploy { host, domain }));
        }
    }
    Ok(None)
}

fn default_identifier(deploy: Option<&ProductDeploy>, slug: &str) -> String {
    let app_segment = slug.replace('-', ".app");
    if let Some(d) = deploy {
        let rev_domain = d
            .domain
            .split('.')
            .rev()
            .map(|part| part.replace('-', "_"))
            .collect::<Vec<_>>()
            .join(".");
        let host_segment = d.host.replace('-', "_");
        format!("{rev_domain}.{host_segment}.{app_segment}")
    } else {
        format!("dev.yrrrrrf.gwa.{app_segment}")
    }
}

pub fn registry(root: &Path) -> Result<BTreeMap<String, (PathBuf, Entry)>> {
    let ws = workspace(root);
    let deploy = load_product_deploy(root)?;
    let product_host = deploy
        .as_ref()
        .map_or("gwa", |d| d.host.as_str());
    let mut scan_roots = vec![ws.join("apps")];
    let drafts = ws.join("drafts");
    if drafts.is_dir() {
        scan_roots.push(drafts);
    }
    let mut entries = BTreeMap::new();
    let mut identifiers = BTreeSet::new();
    for apps in scan_roots {
        let real_apps = dunce::canonicalize(&apps)?;
        for folder in fs::read_dir(&apps)? {
            let folder = folder?;
            let Some(name) = folder.file_name().into_string().ok() else {
                continue;
            };
            let path = folder.path();
            let manifest = path.join("deno.json");
            if !path.is_dir() || !manifest.is_file() {
                continue;
            }
            let metadata: Metadata = read_json(&manifest)?;
            let raw = metadata.native.unwrap_or_default();
            let slug = metadata
                .name
                .as_deref()
                .and_then(|name| name.rsplit('/').next())
                .map_or_else(|| name.clone(), str::to_owned);
            ensure!(valid_slug(&slug), "Invalid native app name {slug}");
            ensure!(
                raw.product_name
                    .as_ref()
                    .is_none_or(|name| !name.trim().is_empty()),
                "{slug}.productName must be a nonempty string"
            );
            let entry = Entry {
                identifier: raw
                    .identifier
                    .unwrap_or_else(|| default_identifier(deploy.as_ref(), &slug)),
                product_name: Some(
                    raw.product_name
                        .unwrap_or_else(|| default_product_name(product_host, &slug)),
                ),
                icon: raw.icon,
                port: raw.port,
                tauri: raw.tauri,
            };
            ensure!(
                valid_identifier(&entry.identifier),
                "{slug}.identifier must be a lowercase reverse-domain identifier"
            );
            ensure!(
                identifiers.insert(entry.identifier.clone()),
                "Duplicate native identifier: {}",
                entry.identifier
            );
            ensure!(
                entry.port.is_none_or(|port| (1024..=65534).contains(&port)),
                "{slug}.port must be between 1024 and 65534"
            );
            if let Some(overrides) = &entry.tauri {
                let overrides = overrides
                    .as_object()
                    .context("tauri overrides must be an object")?;
                for (key, value) in overrides {
                    ensure!(
                        matches!(key.as_str(), "app" | "bundle" | "plugins") && value.is_object(),
                        "Unsupported native override {slug}.tauri.{key}"
                    );
                }
                ensure!(
                    overrides
                        .get("bundle")
                        .and_then(|bundle| bundle.get("icon"))
                        .is_none(),
                    "Set the icon in {slug} deno.json native.icon instead of tauri.bundle.icon"
                );
            }
            let directory = dunce::canonicalize(&path)?;
            ensure!(
                directory != real_apps && directory.starts_with(&real_apps),
                "App directory escapes {}",
                apps.display()
            );
            ensure!(
                entries.insert(slug.clone(), (directory, entry)).is_none(),
                "Duplicate native app name: {slug}"
            );
        }
    }
    Ok(entries)
}

fn resolve_existing_parent(path: &Path) -> Result<PathBuf> {
    let existing = path
        .ancestors()
        .find(|candidate| candidate.exists())
        .context("No existing parent for native storage")?;
    Ok(dunce::canonicalize(existing)?.join(path.strip_prefix(existing)?))
}

fn storage_directory(
    root: &Path,
    slug: &str,
    setting: &str,
    xdg: &str,
    home_default: &str,
    name: &str,
) -> Result<PathBuf> {
    let base = env::var_os(setting)
        .or_else(|| env::var_os(xdg).filter(|path| !path.is_empty()))
        .or_else(|| cfg!(windows).then(|| env::var_os("LOCALAPPDATA")).flatten())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME")
                .or_else(|| env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(home_default))
        })
        .with_context(|| format!("Set {setting} to a directory outside the client tree"))?;
    let base = resolve_existing_parent(&std::path::absolute(base)?)?;
    ensure!(
        !base.starts_with(root) && !base.components().any(|part| part == Component::ParentDir),
        "{setting} must stay outside the client tree"
    );
    let root_name = root
        .to_str()
        .context("The client root must be valid Unicode")?;
    let key: String = Sha256::digest(root_name.as_bytes())
        .iter()
        .take(10)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let directory = base.join("gwa-native").join(&key).join(slug).join(name);
    ensure!(
        !resolve_existing_parent(&directory)?.starts_with(root),
        "{setting} resolves inside the client tree"
    );
    Ok(directory)
}

impl App {
    pub fn open(root: PathBuf, slug: String) -> Result<Self> {
        ensure!(valid_slug(&slug), "Invalid native app name: {slug}");
        let deploy = load_product_deploy(&root)?;
        let product_host = deploy
            .as_ref()
            .map_or_else(|| String::from("gwa"), |d| d.host.clone());
        let (directory, entry) = registry(&root)?
            .remove(&slug)
            .with_context(|| format!("Unknown native app {slug}. Run list to see enabled apps"))?;
        let metadata: Metadata = read_json(&directory.join("deno.json"))?;
        // Release layout, shared with config/app.config.ts `outputDir`:
        // build/<app>/<version>/{spa/,webview/,<app>.<kind>}, one folder per version.
        let output = root
            .join("build")
            .join(&slug)
            .join(metadata.version.to_string());
        let dist = output.join(artifact_name(&slug, Kind::Spa));
        let webview_dist = output.join("webview");
        let project = storage_directory(
            &root,
            &slug,
            "GWA_NATIVE_STATE_DIR",
            "XDG_STATE_HOME",
            ".local/state",
            "project",
        )?;
        let host = project.join("src-tauri");
        let frontend = project.join("frontend");
        let cache = storage_directory(
            &root,
            &slug,
            "GWA_NATIVE_CACHE_DIR",
            "XDG_CACHE_HOME",
            ".cache",
            "target",
        )?;
        Ok(Self {
            workspace: workspace(&root),
            root,
            slug,
            product_host,
            deploy,
            entry,
            directory,
            dist,
            webview_dist,
            output,
            project,
            host,
            frontend,
            cache,
            metadata,
        })
    }

    pub fn version(&self) -> &semver::Version {
        &self.metadata.version
    }

    /// Where `kind` is published inside build/<app>/<version>/ (see `artifact_name`).
    pub fn artifact(&self, kind: Kind) -> PathBuf {
        self.output.join(artifact_name(&self.slug, kind))
    }

    pub fn has_task(&self, name: &str) -> bool {
        self.metadata.tasks.contains_key(name)
    }

    pub fn port(&self) -> u16 {
        self.entry.port.unwrap_or(1420)
    }

    pub fn package(&self) -> String {
        format!("{}-{}", self.product_host, self.slug)
    }

    pub fn frontend_dist(&self) -> &Path {
        if self.webview_dist.join("index.html").is_file() {
            &self.webview_dist
        } else {
            &self.dist
        }
    }

    pub fn executable_name(&self) -> String {
        format!("{}{}", self.package(), env::consts::EXE_SUFFIX)
    }

    pub fn icon(&self) -> Result<PathBuf> {
        let path = if let Some(icon) = &self.entry.icon {
            relative_to(&self.directory, icon, "Native icon")?
        } else {
            [
                self.directory.join("icon.png"),
                self.directory.join("icon.svg"),
                // The app's own logo (also its favicon): src/lib/assets/<app>.svg.
                self.directory
                    .join(format!("src/lib/assets/{}.svg", self.slug)),
            ]
            .into_iter()
            .find(|path| path.is_file())
            .with_context(|| format!("No icon for {}. Put icon.png or icon.svg in the app directory, or set deno.json native.icon", self.slug))?
        };
        ensure!(
            matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("png" | "svg")
            ),
            "Use a square PNG or SVG for {}",
            path.display()
        );
        let path = dunce::canonicalize(&path)
            .with_context(|| format!("Reading icon {}", path.display()))?;
        ensure!(
            path.is_file() && path.starts_with(&self.root),
            "Native icon must be a file inside the client tree"
        );
        Ok(path)
    }

    fn identity(&self) -> Identity {
        Identity {
            identifier: self.entry.identifier.clone(),
            product_name: self
                .entry
                .product_name
                .clone()
                .unwrap_or_else(|| self.slug.clone()),
        }
    }

    pub fn config(&self) -> Result<Value> {
        let mut config: Value = serde_json::from_str(include_str!("../host/tauri.conf.json"))?;
        if let Some(overrides) = &self.entry.tauri {
            merge(&mut config, overrides.clone());
        }
        let identity = self.identity();
        let hook = |mode| {
            json!({
                "script": format!("gwa-native frontend {} --mode {mode}", self.slug),
                "cwd": self.root
            })
        };
        merge(
            &mut config,
            json!({
                "identifier": identity.identifier,
                "productName": identity.product_name,
                "version": self.version().to_string(),
                "build": {
                    "beforeBuildCommand": hook("build"),
                    "beforeDevCommand": hook("dev"),
                    "devUrl": format!("http://localhost:{}", self.port()),
                    "frontendDist": self.frontend,
                },
                "bundle": { "icon": ["icons/icon.png"] },
            }),
        );
        if let Some(deploy) = &self.deploy
            && self
                .entry
                .tauri
                .as_ref()
                .and_then(|v| v.pointer("/app/security/csp"))
                .is_none()
            && let Some(csp) = config
                .pointer("/app/security/csp")
                .and_then(Value::as_str)
                .map(str::to_owned)
        {
            let https_origin = format!("https://{}.{}", deploy.host, deploy.domain);
            let wss_origin = format!("wss://{}.{}", deploy.host, deploy.domain);
            if !csp.contains(&https_origin) {
                let updated = csp
                    .replace(
                        "img-src 'self' data: blob:",
                        &format!("img-src 'self' data: blob: {https_origin}"),
                    )
                    .replace(
                        "connect-src 'self'",
                        &format!("connect-src 'self' {https_origin} {wss_origin}"),
                    );
                config["app"]["security"]["csp"] = Value::String(updated);
            }
        }
        if let Some(windows) = config
            .pointer_mut("/app/windows")
            .and_then(Value::as_array_mut)
            && let Some(window) = windows.first_mut().and_then(Value::as_object_mut)
            && self
                .entry
                .tauri
                .as_ref()
                .and_then(|v| v.pointer("/app/windows"))
                .is_none()
        {
            window.insert("title".into(), Value::String(identity.product_name));
        }
        Ok(config)
    }

    pub fn prepare_cache(&self) -> Result<()> {
        let legacy = self.host.join("target");
        fs::create_dir_all(
            self.cache
                .parent()
                .context("Invalid Cargo cache directory")?,
        )?;
        if legacy.is_dir()
            && !self.cache.try_exists()?
            && let Err(error) = fs::rename(&legacy, &self.cache)
        {
            eprintln!(
                "Previous Cargo cache kept at {} ({error})",
                legacy.display()
            );
        }
        Ok(())
    }

    pub fn materialize(&self) -> Result<()> {
        let identity = self.identity();
        let identity_file = self.project.join("identity.json");
        let config_file = self.host.join("tauri.conf.json");
        let previous = if identity_file.try_exists()? {
            Some(read_json::<Identity>(&identity_file)?)
        } else if config_file.try_exists()? {
            Some(read_json::<Identity>(&config_file)?)
        } else {
            None
        };
        ensure!(
            previous.is_none_or(|previous| previous == identity),
            "Native identity changed for {}. Migrate the existing project before building",
            self.slug
        );

        let mut manifest: DocumentMut = include_str!("../host/Cargo.toml.in").parse()?;
        let original_name = manifest["package"]["name"]
            .as_str()
            .context("Host package name is required")?
            .to_owned();
        manifest["package"]["name"] = value(self.package());
        manifest["package"]["version"] = value(self.version().to_string());
        manifest["package"]["license"] = value(self.metadata.license.as_deref().unwrap_or("MIT"));
        let authors: Array = self
            .metadata
            .authors
            .iter()
            .map(|author| author.as_str())
            .collect();
        manifest["package"]["authors"] = value(authors);
        let mut main = include_str!("../host/src/main.rs").to_owned();
        let generated_manifest = self.host.join("Cargo.toml");
        if generated_manifest.is_file() {
            let previous: DocumentMut = fs::read_to_string(&generated_manifest)?.parse()?;
            if let (Some(current), Some(old)) = (
                manifest["lib"]["name"].as_str(),
                previous["lib"]["name"].as_str(),
            ) && current != old
            {
                main = main.replace(&format!("{current}::"), &format!("{old}::"));
                manifest["lib"]["name"] = value(old);
            }
        }
        let mut lock: DocumentMut = include_str!("../host/Cargo.lock").parse()?;
        let packages = lock["package"]
            .as_array_of_tables_mut()
            .context("Host lockfile package list is required")?;
        let package = packages
            .iter_mut()
            .find(|row| row.get("source").is_none() && row["name"].as_str() == Some(&original_name))
            .context("Host package missing from its lockfile")?;
        package["name"] = value(self.package());
        package["version"] = value(self.version().to_string());
        write_changed(&generated_manifest, manifest.to_string().as_bytes())?;
        write_changed(&self.host.join("Cargo.lock"), lock.to_string().as_bytes())?;
        write_changed(&self.host.join("src/main.rs"), main.as_bytes())?;
        write_changed(
            &self.host.join("build.rs"),
            include_bytes!("../host/build.rs"),
        )?;
        write_changed(
            &self.host.join("src/lib.rs"),
            include_bytes!("../host/src/lib.rs"),
        )?;
        write_json(&config_file, &self.config()?)?;
        write_json(&identity_file, &identity)?;
        Ok(())
    }

    pub fn verify_dist(&self) -> Result<()> {
        ensure!(
            self.webview_dist.join("index.html").is_file()
                || self.dist.join("index.html").is_file(),
            "Frontend build must produce {} or {} (see outputDir in config/app.config.ts)",
            self.webview_dist.join("index.html").display(),
            self.dist.join("index.html").display()
        );
        Ok(())
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut contents = serde_json::to_vec_pretty(value)?;
    contents.push(b'\n');
    write_changed(path, &contents)?;
    Ok(())
}

fn merge(base: &mut Value, patch: Value) {
    if let (Some(base), Value::Object(patch)) = (base.as_object_mut(), &patch) {
        for (key, value) in patch {
            merge(base.entry(key).or_insert(Value::Null), value.clone());
        }
    } else {
        *base = patch;
    }
}

/// The name of `kind` inside build/<app>/<version>/: `spa/` for the web build (config/app.config.ts
/// `outputDir`), `<app>.<extension>` for native outputs, and `<app>` for the raw Linux program.
fn artifact_name(slug: &str, kind: Kind) -> String {
    match (kind, kind.extension()) {
        (Kind::Spa, _) => "spa".into(),
        (Kind::AndroidRelease, _) => format!("{slug}-release.apk"),
        (Kind::AndroidReleaseUnsigned, _) => format!("{slug}-release-unsigned.apk"),
        (_, "") => slug.into(),
        (_, extension) => format!("{slug}.{extension}"),
    }
}

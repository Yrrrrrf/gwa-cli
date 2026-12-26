//! Transformation plan module — aligns `gwa create` with the single-origin GWA template (`src/deploy.toml`).
#![allow(dead_code)]

use super::EngineError;
use crate::config::ProjectConfig;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Clone)]
pub enum Action {
    Delete(PathBuf),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    ConfigureManifest {
        host: String,
        db_name: Option<String>,
    },
    ApplyTemplate {
        path: PathBuf,
        context: TemplateContext,
    },
    CreateFile {
        path: PathBuf,
        content: String,
        context: TemplateContext,
    },
}

#[derive(Debug, PartialEq, Clone)]
pub struct TemplateContext {
    pub project_name: String,
    pub author_name: String,
    pub author_email: String,
    pub app_identifier: String,
    pub db_name: Option<String>,
    pub db_owner_admin: Option<String>,
    pub db_owner_pword: Option<String>,
    pub include_server: bool,
    pub include_frontend: bool,
    pub include_tauri_desktop: bool,
    pub deno_package_name: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct TransformationPlan {
    pub actions: Vec<Action>,
}

fn sanitize_host_label(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_hyphen = false;
    for ch in raw.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_hyphen = false;
        } else if !slug.is_empty() && !prev_hyphen {
            slug.push('-');
            prev_hyphen = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() || !slug.as_bytes()[0].is_ascii_lowercase() {
        format!("app-{}", if slug.is_empty() { "gwa" } else { &slug })
    } else {
        slug
    }
}

pub fn build_plan(config: &ProjectConfig) -> Result<TransformationPlan, EngineError> {
    let mut plan = TransformationPlan::default();

    for path in [".git", ".github", "docs", "NEXT.md", "build", "README.md"] {
        plan.actions.push(Action::Delete(PathBuf::from(path)));
    }

    if !config.include_tauri_desktop {
        plan.actions
            .push(Action::Delete(PathBuf::from("src/client/rs")));
    }
    if !config.include_server {
        plan.actions
            .push(Action::Delete(PathBuf::from("src/server")));
    }
    if !config.include_frontend {
        plan.actions
            .push(Action::Delete(PathBuf::from("src/client/web")));
    }

    let host = sanitize_host_label(&config.project_name);
    plan.actions.push(Action::ConfigureManifest {
        host: host.clone(),
        db_name: config.db_name.clone(),
    });

    let context = TemplateContext {
        project_name: config.project_name.clone(),
        author_name: config.author_name.clone(),
        author_email: config.author_email.clone(),
        app_identifier: config.app_identifier.clone(),
        db_name: config.db_name.clone(),
        db_owner_admin: config.db_owner_admin.clone(),
        db_owner_pword: config.db_owner_pword.clone(),
        include_server: config.include_server,
        include_frontend: config.include_frontend,
        include_tauri_desktop: config.include_tauri_desktop,
        deno_package_name: config.deno_package_name.clone(),
    };

    let readme_content = r#"# {{project_name}}

Generated from the GWA template.

## Single Source of Truth

- **`src/deploy.toml`** — what client and server share: host, domain and published ports.
- **`src/client/deploy.toml`** — the web apps and their dev ports.
- **`src/server/server.toml`** — profiles, database, limits, workers and services.
- **`src/client/web/src/translations/`** — one JSON file per language; the language list is in `project.inlang/settings.json`.
- **`src/client/web/src/config/tsconfig.json`** — every import path; Vite reads its aliases from here.

## Quick Start

```sh
just prepare
just server::run          # Terminal 1: SurrealDB + Rust engine pods
just run svelte           # Terminal 2: Vite dev server with /api proxy
```

### Add Surfaces & Native Targets

```sh
gwa new-app notes
gwa native build svelte --target desktop
just pi-manifest
```

## License

MIT © {{author_name}}
"#
    .to_string();

    plan.actions.push(Action::CreateFile {
        path: PathBuf::from("README.md"),
        content: readme_content,
        context: context.clone(),
    });

    if config.include_server {
        let env_content = r#"# Development overrides (production requires >= 24-character non-default secrets)
GWA_DB_PASSWORD="{{db_owner_pword}}"
"#
        .to_string();
        plan.actions.push(Action::CreateFile {
            path: PathBuf::from("src/server/.env"),
            content: env_content,
            context,
        });
    }

    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProjectConfig;

    #[test]
    fn test_plan_generation_with_all_components() {
        let config = ProjectConfig {
            project_name: "my-app".to_string(),
            author_name: "Test User".to_string(),
            author_email: "test@example.com".to_string(),
            app_identifier: "com.example.myapp".to_string(),
            db_name: Some("my_app".to_string()),
            db_owner_admin: Some("my_app_owner".to_string()),
            db_owner_pword: Some("password".to_string()),
            include_server: true,
            include_frontend: true,
            include_tauri_desktop: true,
            deno_package_name: "@test/my-app".to_string(),
        };

        let plan = build_plan(&config).unwrap();
        assert!(plan.actions.contains(&Action::Delete(PathBuf::from(".github"))));
        assert!(!plan.actions.contains(&Action::Delete(PathBuf::from("src/server"))));
        assert!(!plan.actions.contains(&Action::Delete(PathBuf::from("src/client/web"))));
        assert!(plan.actions.contains(&Action::ConfigureManifest {
            host: "my-app".to_string(),
            db_name: Some("my_app".to_string()),
        }));
    }

    #[test]
    fn test_plan_conditional_component_deletions() {
        let no_server = build_plan(&ProjectConfig {
            project_name: "my-app".to_string(),
            include_server: false,
            include_frontend: true,
            include_tauri_desktop: false,
            ..Default::default()
        })
        .unwrap();
        assert!(no_server
            .actions
            .contains(&Action::Delete(PathBuf::from("src/server"))));
        assert!(no_server
            .actions
            .contains(&Action::Delete(PathBuf::from("src/client/rs"))));

        let no_frontend = build_plan(&ProjectConfig {
            project_name: "my-app".to_string(),
            include_server: true,
            include_frontend: false,
            include_tauri_desktop: true,
            ..Default::default()
        })
        .unwrap();
        assert!(no_frontend
            .actions
            .contains(&Action::Delete(PathBuf::from("src/client/web"))));
    }

    #[test]
    fn test_generated_project_updates_deploy_toml_without_corrupting_gwa_identifiers() {
        let config = ProjectConfig {
            project_name: "open-shop".to_string(),
            author_name: "Ada".to_string(),
            db_name: Some("catalog".to_string()),
            db_owner_pword: Some("dev-secret".to_string()),
            include_server: true,
            include_frontend: true,
            include_tauri_desktop: true,
            ..Default::default()
        };

        let plan = build_plan(&config).unwrap();
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(directory.path().join("src/client/web/src/apps/svelte/src")).unwrap();
        std::fs::write(
            directory.path().join("src/deploy.toml"),
            "# preserve comment\nhost = \"gwa\"\ndomain = \"yrrrrrf.dev\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(directory.path().join("src/server")).unwrap();
        let server = directory.path().join("src/server/server.toml");
        std::fs::write(
            &server,
            "[other]\nname = \"kept\"\n[database]\nname = \"main\"\nversion = \"3.3.0\"\n",
        )
        .unwrap();
        std::fs::write(
            directory
                .path()
                .join("src/client/web/src/apps/svelte/src/app.html"),
            "<div id=\"gwa-app\">defineGWA()</div>",
        )
        .unwrap();

        crate::engine::transform::execute(&plan, directory.path()).unwrap();

        let deploy = std::fs::read_to_string(directory.path().join("src/deploy.toml")).unwrap();
        assert!(deploy.contains("# preserve comment"));
        assert!(deploy.contains("host = \"open-shop\""));
        let server = std::fs::read_to_string(server).unwrap();
        assert!(server.contains("[other]\nname = \"kept\""));
        assert!(server.contains("[database]\nname = \"catalog\""));
        let html = std::fs::read_to_string(
            directory
                .path()
                .join("src/client/web/src/apps/svelte/src/app.html"),
        )
        .unwrap();
        assert_eq!(html, "<div id=\"gwa-app\">defineGWA()</div>");
        let readme = std::fs::read_to_string(directory.path().join("README.md")).unwrap();
        assert!(readme.starts_with("# open-shop\n"));
    }
}

//! Transformation executor module — applies structured manifest updates and placeholder substitutions.

use super::{
    EngineError,
    plan::{Action, TemplateContext, TransformationPlan},
};
use std::fs;
use std::path::Path;

fn replace_toml_string_key(source: &str, key: &str, new_value: &str) -> String {
    let mut lines = Vec::new();
    let mut replaced = false;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if !replaced
            && let Some(rest) = trimmed.strip_prefix(key)
            && rest.trim_start().starts_with('=')
        {
            let comment = line.find('#').map(|idx| &line[idx..]).unwrap_or("");
            if comment.is_empty() {
                lines.push(format!("{key} = \"{new_value}\""));
            } else {
                lines.push(format!("{key} = \"{new_value}\" {comment}"));
            }
            replaced = true;
        } else {
            lines.push(line.to_owned());
        }
    }
    let mut out = lines.join("\n");
    if source.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn valid_db_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

pub fn execute(plan: &TransformationPlan, temp_dir: &Path) -> Result<(), EngineError> {
    for action in &plan.actions {
        match action {
            Action::Delete(path) => {
                let full_path = temp_dir.join(path);
                if full_path.exists() {
                    if full_path.is_dir() {
                        fs::remove_dir_all(&full_path).map_err(|e| {
                            EngineError::FileSystem(format!(
                                "Failed to delete directory {:?}: {}",
                                path, e
                            ))
                        })?;
                    } else {
                        fs::remove_file(&full_path).map_err(|e| {
                            EngineError::FileSystem(format!(
                                "Failed to delete file {:?}: {}",
                                path, e
                            ))
                        })?;
                    }
                }
            }
            Action::Rename { from, to } => {
                let from_path = temp_dir.join(from);
                let to_path = temp_dir.join(to);
                if from_path.exists() {
                    fs::rename(&from_path, &to_path).map_err(|e| {
                        EngineError::FileSystem(format!(
                            "Failed to rename {:?} to {:?}: {}",
                            from, to, e
                        ))
                    })?;
                }
            }
            Action::ConfigureManifest { host, db_name } => {
                edit_file(&temp_dir.join("src/deploy.toml"), |text| {
                    replace_toml_string_key(text, "host", host)
                })?;
                if let Some(db) = db_name.as_deref().filter(|s| valid_db_ident(s)) {
                    edit_file(&temp_dir.join("src/server/server.toml"), |text| {
                        // Only inside [database]: other tables may have a `name` too.
                        let Some(at) = text.find("[database]") else {
                            return text.to_owned();
                        };
                        let (before, table) = text.split_at(at);
                        format!("{before}{}", replace_toml_string_key(table, "name", db))
                    })?;
                }
            }
            Action::ApplyTemplate { path, context } => {
                let full_path = temp_dir.join(path);
                if full_path.is_file() {
                    let content = fs::read_to_string(&full_path).map_err(|e| {
                        EngineError::FileSystem(format!(
                            "Failed to read file {:?} for templating: {}",
                            path, e
                        ))
                    })?;
                    let processed = apply_template_replacements(&content, context);
                    fs::write(&full_path, processed).map_err(|e| {
                        EngineError::FileSystem(format!(
                            "Failed to write templated content to {:?}: {}",
                            path, e
                        ))
                    })?;
                }
            }
            Action::CreateFile {
                path,
                content,
                context,
            } => {
                let full_path = temp_dir.join(path);
                if let Some(parent) = full_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        EngineError::FileSystem(format!(
                            "Failed to create parent directory for {:?}: {}",
                            path, e
                        ))
                    })?;
                }
                let processed = apply_template_replacements(content, context);
                fs::write(&full_path, processed).map_err(|e| {
                    EngineError::FileSystem(format!(
                        "Failed to write content to {:?}: {}",
                        path, e
                    ))
                })?;
            }
        }
    }
    Ok(())
}

fn edit_file(path: &Path, change: impl Fn(&str) -> String) -> Result<(), EngineError> {
    if !path.is_file() {
        return Ok(());
    }
    let failed = |e: std::io::Error| EngineError::FileSystem(format!("Failed to edit {path:?}: {e}"));
    let text = fs::read_to_string(path).map_err(failed)?;
    fs::write(path, change(&text)).map_err(failed)
}

/// Replaces explicit `{{...}}` placeholders and `"General Web App"` ONLY—never raw `"gwa"`,
/// which would corrupt `#gwa-app`, `defineGWA`, `gwa_project`, and `@sdk/core` `gwa()`.
fn apply_template_replacements(content: &str, context: &TemplateContext) -> String {
    let mut result = content.to_string();

    result = result.replace("{{project_name}}", &context.project_name);
    result = result.replace("General Web App", &context.project_name);
    result = result.replace("{{author_name}}", &context.author_name);
    result = result.replace("{{author_email}}", &context.author_email);
    result = result.replace("{{app_identifier}}", &context.app_identifier);

    if let Some(ref db_name) = context.db_name {
        result = result.replace("{{db_name}}", db_name);
    }
    if let Some(ref db_owner_admin) = context.db_owner_admin {
        result = result.replace("{{db_owner_admin}}", db_owner_admin);
    }
    if let Some(ref db_owner_pword) = context.db_owner_pword {
        result = result.replace("{{db_owner_pword}}", db_owner_pword);
    }
    result = result.replace("{{deno_package_name}}", &context.deno_package_name);

    if !context.include_server {
        result = remove_conditional_section(&result, "SERVER_BEGIN", "SERVER_END");
    }
    if !context.include_frontend {
        result = remove_conditional_section(&result, "FRONTEND_BEGIN", "FRONTEND_END");
    }
    if !context.include_tauri_desktop {
        result = remove_conditional_section(&result, "TAURI_BEGIN", "TAURI_END");
    }

    result
}

fn remove_conditional_section(content: &str, start_marker: &str, end_marker: &str) -> String {
    let start_tag = format!("<!-- {} -->", start_marker);
    let end_tag = format!("<!-- {} -->", end_marker);

    let mut result = content.to_string();
    while let Some(start_pos) = result.find(&start_tag) {
        if let Some(end_pos) = result.find(&end_tag)
            && end_pos > start_pos
        {
            let end_marker_end = end_pos + end_tag.len();
            result = format!("{}{}", &result[..start_pos], &result[end_marker_end..]);
            continue;
        }
        break;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_transformation_execution_preserves_gwa_symbols() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("README.md"),
            "Project: General Web App\nAuthor: {{author_name}}\nHost: #gwa-app",
        )
        .unwrap();
        fs::create_dir(dir.path().join(".github")).unwrap();
        fs::write(dir.path().join(".github/issue.md"), "bug report").unwrap();

        let mut plan = TransformationPlan::default();
        plan.actions
            .push(Action::Delete(std::path::PathBuf::from(".github")));
        plan.actions.push(Action::ApplyTemplate {
            path: std::path::PathBuf::from("README.md"),
            context: TemplateContext {
                project_name: "My New Cool App".to_string(),
                author_name: "Test User".to_string(),
                author_email: "test@example.com".to_string(),
                app_identifier: "com.example.myapp".to_string(),
                db_name: Some("my_app".to_string()),
                db_owner_admin: Some("my_app_owner".to_string()),
                db_owner_pword: Some("password".to_string()),
                include_server: true,
                include_frontend: true,
                include_tauri_desktop: true,
                deno_package_name: "@test/myapp".to_string(),
            },
        });

        execute(&plan, dir.path()).unwrap();

        assert!(!dir.path().join(".github").exists());
        let readme_content = fs::read_to_string(dir.path().join("README.md")).unwrap();
        assert!(readme_content.contains("My New Cool App"));
        assert!(readme_content.contains("#gwa-app"));
        assert!(readme_content.contains("Test User"));
    }

    #[test]
    fn test_conditional_removal() {
        let content =
            "Line 1\n<!-- SERVER_BEGIN -->\nServer code\n<!-- SERVER_END -->\nLine 2".to_string();
        let result = remove_conditional_section(&content, "SERVER_BEGIN", "SERVER_END");
        assert_eq!(result, "Line 1\n\nLine 2");
    }
}

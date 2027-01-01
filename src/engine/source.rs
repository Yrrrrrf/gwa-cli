//! Source fetcher module - clones the template repository or copies a local checkout via `GWA_TEMPLATE_PATH`.

use super::EngineError;
use fs_extra::dir::{CopyOptions, copy};
use std::{env, io::ErrorKind, path::Path, process::Command};
use tempfile::TempDir;

const TEMPLATE_URL: &str = "https://github.com/Yrrrrrf/gwa.git";
const TEMPLATE_BRANCH: &str = "main";

pub fn fetch() -> Result<TempDir, EngineError> {
    let temp_dir = TempDir::new().map_err(|e| EngineError::SourceFetchFailed(e.to_string()))?;

    if let Some(local_path) = env::var_os("GWA_TEMPLATE_PATH").filter(|v| !v.is_empty()) {
        return copy_local_template(Path::new(&local_path), temp_dir);
    }

    clone_repo(TEMPLATE_URL, TEMPLATE_BRANCH, temp_dir.path())?;

    println!(
        "✅ Source template cloned into: {}",
        temp_dir.path().display()
    );
    Ok(temp_dir)
}

fn copy_local_template(source: &Path, temp_dir: TempDir) -> Result<TempDir, EngineError> {
    if !source.is_dir() {
        return Err(EngineError::SourceFetchFailed(format!(
            "GWA_TEMPLATE_PATH '{}' is not a directory",
            source.display()
        )));
    }
    let mut options = CopyOptions::new();
    options.content_only = true;
    copy(source, temp_dir.path(), &options)
        .map_err(|e| EngineError::SourceFetchFailed(e.to_string()))?;
    Ok(temp_dir)
}

fn clone_repo(url: &str, branch: &str, destination: &Path) -> Result<(), EngineError> {
    let output = Command::new("git")
        .args([
            "clone",
            "--depth",
            "1",
            "--branch",
            branch,
            "--single-branch",
            "--",
            url,
        ])
        .arg(destination)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                EngineError::SourceFetchFailed(
                    "git executable not found on PATH; please install Git".to_string(),
                )
            } else {
                EngineError::SourceFetchFailed(format!("failed to invoke git: {e}"))
            }
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("git clone exited with {}", output.status)
        } else {
            stderr
        };
        return Err(EngineError::SourceFetchFailed(detail));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn clone_repo_fetches_shallow_branch_from_git_repository() {
        let origin = tempfile::tempdir().unwrap();
        let run_git = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(origin.path())
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };

        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        fs::write(origin.path().join("hello.txt"), "gwa").unwrap();
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);

        let dest = tempfile::tempdir().unwrap();
        let origin_url = format!("file://{}", origin.path().display());
        clone_repo(&origin_url, "main", dest.path()).unwrap();

        assert_eq!(
            fs::read_to_string(dest.path().join("hello.txt")).unwrap(),
            "gwa"
        );
    }

    #[test]
    fn clone_repo_surfaces_git_stderr_on_failure() {
        let dest = tempfile::tempdir().unwrap();
        let missing = dest.path().join("does-not-exist.git");
        let err = clone_repo(&missing.display().to_string(), "main", dest.path()).unwrap_err();
        assert!(matches!(err, EngineError::SourceFetchFailed(_)));
    }
}

//! Source fetcher module - clones the template repository or copies a local checkout via `GWA_TEMPLATE_PATH`.

use super::EngineError;
use fs_extra::dir::{CopyOptions, copy};
use std::{env, path::Path};
use tempfile::TempDir;

const TEMPLATE_URL: &str = "https://github.com/Yrrrrrf/gwa.git";
const TEMPLATE_BRANCH: &str = "main";

pub fn fetch() -> Result<TempDir, EngineError> {
    let temp_dir = TempDir::new().map_err(|e| EngineError::SourceFetchFailed(e.to_string()))?;

    if let Some(local_path) = env::var_os("GWA_TEMPLATE_PATH").filter(|v| !v.is_empty()) {
        let source = Path::new(&local_path);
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
        return Ok(temp_dir);
    }

    let mut fo = git2::FetchOptions::new();
    fo.depth(1);

    let mut builder = git2::build::RepoBuilder::new();
    builder.fetch_options(fo);
    builder.branch(TEMPLATE_BRANCH);

    builder
        .clone(TEMPLATE_URL, temp_dir.path())
        .map_err(|e| EngineError::SourceFetchFailed(e.to_string()))?;

    println!(
        "✅ Source template cloned into: {}",
        temp_dir.path().display()
    );
    Ok(temp_dir)
}

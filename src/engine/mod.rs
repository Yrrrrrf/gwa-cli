//! The core "Transformation Engine" module.
//!
//! This module orchestrates the entire project generation process by:
//! 1. Fetching the source template
//! 2. Building a transformation plan based on user configuration
//! 3. Executing the plan on the fetched files
//! 4. Deploying the result to the destination
// in src/engine/mod.rs

pub mod error;
pub mod plan;
pub mod source;
pub mod transform;

use crate::config::ProjectConfig;
use fs_extra::dir::{copy, CopyOptions};
// Add the 'fs' module for directory creation and checking
use std::{fs, path::Path};

pub use error::EngineError;

pub fn run(config: &ProjectConfig, destination: &Path) -> Result<(), EngineError> {
    run_with_fetcher(config, destination, source::fetch)
}

fn run_with_fetcher<F>(
    config: &ProjectConfig,
    destination: &Path,
    fetch: F,
) -> Result<(), EngineError>
where
    F: FnOnce() -> Result<tempfile::TempDir, EngineError>,
{
    println!("🚀 Engine starting...");

    let final_project_path = destination.join(&config.project_name);
    validate_destination(&final_project_path)?;

    // 1. Fetch source
    let temp_dir = fetch()?;

    // 2. Build transformation plan
    println!("📝 Building transformation plan...");
    let plan = plan::build_plan(config)?;

    // 3. Execute the plan
    println!("⚙️  Applying transformations...");
    transform::execute(&plan, temp_dir.path())?;

    // 4. Create (if needed) and copy to final destination
    validate_destination(&final_project_path)?;
    if final_project_path.exists() {
        println!("✔️ Destination directory exists and is empty. Using it.");
    } else {
        println!(
            "✔️ Creating destination directory: {}",
            final_project_path.display()
        );
        fs::create_dir_all(&final_project_path)?;
    }

    println!(
        "🚚 Copying project files to {}...",
        final_project_path.display()
    );
    let mut options = CopyOptions::new();
    options.content_only = true;

    copy(temp_dir.path(), &final_project_path, &options)
        .map_err(|e| EngineError::FinalCopyFailed(format!("Failed to copy project: {}", e)))?;

    println!(
        "\n✅ Project '{}' created successfully!",
        config.project_name
    );
    Ok(())
}

fn validate_destination(final_project_path: &Path) -> Result<(), EngineError> {
    if final_project_path.exists() {
        if !final_project_path.is_dir() {
            return Err(EngineError::FileSystem(format!(
                "Destination '{}' exists but it is not a directory.",
                final_project_path.display()
            )));
        }

        let is_empty = final_project_path.read_dir()?.next().is_none();
        if !is_empty {
            return Err(EngineError::FileSystem(format!(
                "Destination directory '{}' already exists and is not empty. Aborting.",
                final_project_path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_source_fetch_does_not_create_destination_directory() {
        let workspace = tempfile::tempdir().unwrap();
        let dest_root = workspace.path().join("apps");
        fs::create_dir_all(&dest_root).unwrap();

        let config = ProjectConfig {
            project_name: "yg".to_string(),
            ..Default::default()
        };

        let err = run_with_fetcher(&config, &dest_root, || {
            Err(EngineError::SourceFetchFailed("network failure".to_string()))
        })
        .unwrap_err();
        assert!(matches!(err, EngineError::SourceFetchFailed(_)));
        assert!(
            !dest_root.join("yg").exists(),
            "failed fetch must not leave an empty destination directory behind"
        );

        // Non-empty existing destination must also be rejected upfront before fetching
        let occupied = dest_root.join("yg");
        fs::create_dir_all(&occupied).unwrap();
        fs::write(occupied.join("keep.txt"), "hi").unwrap();
        let mut fetched = false;
        let err = run_with_fetcher(&config, &dest_root, || {
            fetched = true;
            Ok(tempfile::tempdir().unwrap())
        })
        .unwrap_err();
        assert!(matches!(err, EngineError::FileSystem(_)));
        assert!(!fetched, "fetch must not run when destination is non-empty");
    }
}
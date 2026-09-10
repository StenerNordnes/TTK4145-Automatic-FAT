use crate::{config::CONFIG, fat::FATTest, harness::Harness, trace::OrchestratorEvent};
use anyhow::{Context, Result};
use std::{fs, path::PathBuf};

pub fn load_all() -> Result<Vec<FATTest>> {
    let dir = &CONFIG.tests_folder;
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|p| p.path())
        .filter(|p| p.extension().is_some_and(|f| f == "yml" || f == "yaml"))
        .collect();

    paths.sort();

    paths
        .iter()
        .map(|p| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .context("bad file name")?;
            FATTest::new(name).with_context(|| format!("loading {name}"))
        })
        .collect()
}

pub async fn run_all(harness: &mut Harness) -> Result<()> {
    let tests = load_all()?;

    for test in tests {
        match test.run(harness).await {
            Ok(()) => println!("PASSED: {}", test.name),
            Err(e) => {
                println!("FAILED: {} - {e}", test.name);

                harness
                    .tracer
                    .emit(OrchestratorEvent::TearDown(e.to_string()))
                    .await?;

                harness.teardown().await.context("teardown failed")?;
            }
        }
    }

    Ok(())
}

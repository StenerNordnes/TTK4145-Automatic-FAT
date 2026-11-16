use crate::{
    config::CONFIG,
    fat::{FATTest, InvariantError, Verdict},
    harness::Harness,
    trace::{OrchestratorEvent, TraceEntry},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::BufWriter,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize)]
pub enum TestOutcome {
    Passed,
    Failed(String), // Contains the anyhow Error trace
}

impl From<Result<()>> for TestOutcome {
    fn from(value: Result<()>) -> Self {
        match value {
            Ok(()) => TestOutcome::Passed,
            Err(e) => TestOutcome::Failed(e.to_string()),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FATTestResult {
    /// Name of the test
    pub name: String,
    /// Outcome of the test. Either a pass or error eg. timeout error
    pub outcome: TestOutcome,
    /// Result from test verification step
    pub verification: Vec<Verdict>,
    /// Trace emitted during the test
    pub trace: Vec<TraceEntry>,
    /// List of global invariant violations in the trace
    pub violations: Vec<InvariantError>,
    /// Repetition index
    #[serde(default)]
    pub repetition: usize,
    /// Seed of the random number generator for the whole process
    #[serde(default)]
    pub seed: u64,
}

impl FATTestResult {
    pub fn save(&self) -> Result<()> {
        let folder_path = Path::new(&CONFIG.results_folder);

        fs::create_dir_all(folder_path)?;

        let file_path = folder_path.join(format!("{}_{:02}.json", self.name, self.repetition));

        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(file_path)?;

        let writer = BufWriter::new(file);

        serde_json::to_writer_pretty(writer, self)?;
        Ok(())
    }
}

pub fn load_all() -> Result<Vec<FATTest>> {
    let dir = &CONFIG.tests_folder;
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|p| p.path())
        .filter(|p| p.extension().is_some_and(|f| f == "yml" || f == "yaml"))
        .filter(|p| {
            if let Some(name) = &CONFIG.test_name {
                p.file_stem().and_then(|n| n.to_str()) == Some(name.as_str())
            } else {
                // If no test name was provided, keep everything
                true
            }
        })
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

pub async fn run_all(harness: &mut Harness) -> Result<Vec<FATTestResult>> {
    let tests = load_all()?;
    let mut results = Vec::with_capacity(tests.len());

    for repetition in 0..CONFIG.repetitions {
        for test in &tests {
            let outcome = test.run(harness, repetition).await;

            if let Err(e) = &outcome {
                harness
                    .tracer
                    .emit(OrchestratorEvent::TearDown(format!("{e:#}")))?;

                harness
                    .teardown()
                    .await
                    .with_context(|| format!("teardown after test {} failed", test.name))?;
            }

            let trace = harness.tracer.get_test_trace().unwrap_or_else(|error| {
                eprintln!("{} rep {repetition}: {error:#}", test.name);
                Vec::new()
            });

            let violations = test.verify_invariants(&trace);
            let verification = test.verify(&trace);

            let res = FATTestResult {
                name: test.name.clone(),
                outcome: outcome.into(),
                verification,
                trace,
                violations,
                repetition,
                seed: harness.seed,
            };

            res.save()
                .unwrap_or_else(|e| eprintln!("Failed to save FatTestResult: {e}"));

            results.push(res);
        }
    }

    Ok(results)
}

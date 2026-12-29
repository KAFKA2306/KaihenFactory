#[path = "../kaihen_runtime/quality_harness.rs"]
mod quality_harness;
use quality_harness::measurements;
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("unit-proof-report.json"));
    let report = measurements();
    let json = serde_json::to_vec_pretty(&report)?;
    fs::write(&output, json)?;
    println!("{}", output.display());
    if report.iter().any(|row| !row.passed) { std::process::exit(1); }
    Ok(())
}

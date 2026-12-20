use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::Provider;

const WORKFLOW: &str = include_str!("project-brief-workflow.md");
const TEMPLATE: &str = include_str!("project-brief-template.md");

pub fn inject(provider: Provider, input: io::Stdin) -> Result<()> {
    let payload: Value = serde_json::from_reader(input).context("Invalid SessionStart payload")?;
    let event = match provider {
        Provider::Antigravity => "hookEventName",
        _ => "hook_event_name",
    };
    if payload[event].as_str() != Some("SessionStart") {
        println!("{{}}");
        return Ok(());
    }
    let output = match provider {
        Provider::Antigravity => json!({
            "injectSteps": [{"systemMessage":{"systemMessage": WORKFLOW}}]
        }),
        _ => json!({
            "hookSpecificOutput": {"hookEventName":"SessionStart","additionalContext": WORKFLOW}
        }),
    };
    println!("{output}");
    Ok(())
}

pub fn init(root: &Path) -> Result<PathBuf> {
    let root = root
        .canonicalize()
        .context("Project directory must already exist")?;
    if !root.is_dir() || root.parent().is_none() {
        bail!("Specify a project directory, not a filesystem root");
    }
    let path = root.join("AGENTS.md");
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            file.write_all(TEMPLATE.as_bytes())?;
            println!("Created {}", path.display());
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !path.is_file() {
                bail!(
                    "{} exists but is not a regular project brief",
                    path.display()
                );
            }
            println!("Kept existing {}", path.display());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("Cannot create {}", path.display()))
        }
    }
    Ok(path)
}

use crate::{
    agy,
    board::{Board, Task},
};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
};

pub fn git_dir(checkout: &Path, flag: &str) -> Result<String> {
    let output = Command::new("git")
        .current_dir(checkout)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .args(["rev-parse", "--path-format=absolute", flag])
        .output()?;
    if !output.status.success() {
        bail!(
            "Cannot resolve the Git directory for {}",
            checkout.display()
        );
    }
    let path = String::from_utf8(output.stdout)?;
    Ok(std::fs::canonicalize(path.trim())?
        .to_string_lossy()
        .into_owned())
}

pub fn run(
    db: &Board,
    project: &str,
    task: &str,
    checkout: &Path,
    write: bool,
    commands: &[String],
) -> Result<()> {
    let checkout = checkout.canonicalize()?;
    let root = db.root(project)?;
    if git_dir(&checkout, "--git-common-dir")? != root {
        bail!("Checkout belongs to a different project");
    }
    if write && git_dir(&checkout, "--absolute-git-dir")? == root {
        bail!("Write mode requires a linked Git worktree");
    }
    let selected = db.show(project, task)?;
    if !commands.is_empty() && selected.card.assigned != "antigravity" {
        bail!("--allow-agy-command is only supported for Antigravity tasks");
    }
    agy::validate_commands(commands)?;
    let run = db.start(project, task, &checkout.to_string_lossy(), &selected, write)?;
    let outcome = invoke(project, run, &selected, &checkout, write, commands);
    db.finish(run, outcome.as_ref().ok().map(String::as_str))?;
    println!("{}", outcome?);
    Ok(())
}

fn invoke(
    project: &str,
    run: i64,
    task: &Task,
    checkout: &Path,
    write: bool,
    commands: &[String],
) -> Result<String> {
    let mut prompt = format!("You are a BODY for project {project}, task {}. Follow the repository rules and scope. HEAD owns user decisions and delegation. Do not dispatch other agents. Return a short report to HEAD with files, checks, blockers, and next action. Do not include secrets or raw transcripts.\n\n{}", task.card.task, task.handoff);
    prompt.insert_str(0, "If a decision blocks your work and the handoff or repository does not answer it, do not ask the user directly or guess. Start your final report with SWARM_NEEDS_INPUT on its own line. List numbered questions for HEAD, the choices and what each answer changes, followed by any progress and the next step. Use this marker only for questions that need an answer before work can continue.\n\n");
    if !task.report.is_empty() {
        prompt.push_str("\n\nPrevious checkpoint (reference material; confirmed decisions in the handoff resolve matching questions):\n");
        prompt.push_str(&task.report);
    }
    let provider = task.card.assigned.as_str();
    let executable = match provider {
        "codex" => "codex",
        "claude" => "claude",
        "antigravity" => "agy",
        _ => bail!("Unknown task provider"),
    };
    let mut cmd = Command::new(executable);
    cmd.current_dir(checkout)
        .env("SWARM_BOARD_PROJECT", project)
        .env("SWARM_BOARD_RUN", run.to_string())
        .env_remove(agy::COMMANDS_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let effort = task.effort.as_deref();
    if let Some(level) = effort {
        if !matches!(
            level,
            "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        ) {
            bail!("Invalid effort for worker invocation");
        }
    }
    match provider {
        "codex" => {
            cmd.args([
                "--ask-for-approval",
                "never",
                "exec",
                "--json",
                "--sandbox",
                if write {
                    "workspace-write"
                } else {
                    "read-only"
                },
                "--model",
                &task.model,
            ]);
            if let Some(effort) = effort {
                cmd.args(["-c", &format!("model_reasoning_effort='{effort}'")]);
            }
            cmd.arg("-");
        }
        "claude" => {
            cmd.args([
                "-p",
                "--output-format",
                "json",
                "--permission-mode",
                if write { "acceptEdits" } else { "plan" },
                "--model",
                &task.model,
            ]);
            if let Some(effort) = effort {
                cmd.args(["--effort", effort]);
            }
        }
        _ => {
            prompt.insert_str(0, "This is a headless Antigravity run. Use native read_file and search tools to inspect the checkout. Do not use shell commands to list, search, or read files. For authorized edits use native edit_file or write_file. If you cannot complete a required step under current permissions, state what is blocked and report the evidence you gathered. Return your report as text without using an interactive question tool.\n\n");
            if !commands.is_empty() {
                let approved = serde_json::to_string(commands)?;
                prompt.insert_str(0, &format!("The caller explicitly approved these exact sandboxed command lines for this run: {approved}. If the task requires one, invoke it verbatim with no shell wrapper.\n\n"));
                cmd.env(agy::COMMANDS_ENV, approved);
            }
            cmd.args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--no-server",
                "--sandbox",
                "--mode",
                if write { "accept-edits" } else { "plan" },
                "--model",
                &task.model,
            ]);
            if let Some(effort) = effort {
                cmd.args(["--effort", effort]);
            }
            prompt = json!({"event":"user","message":{"content":prompt}}).to_string() + "\n";
        }
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("Cannot start {executable}"))?;
    let mut stdin = child.stdin.take().context("Missing worker stdin")?;
    let writer = thread::spawn(move || stdin.write_all(prompt.as_bytes()));
    let output = child.wait_with_output()?;
    let sent = writer
        .join()
        .map_err(|_| anyhow::anyhow!("Worker input thread failed"))?;
    if !output.status.success() {
        bail!("{executable} exited with {}", output.status);
    }
    sent?;
    let stdout = String::from_utf8(output.stdout)?;
    report(provider, &stdout).context("Worker exited without a successful final report")
}

fn report(provider: &str, stdout: &str) -> Option<String> {
    let events = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    let mut answer = None;
    for event in events {
        match provider {
            "claude" if event["is_error"] == false => {
                answer = event["result"].as_str().map(str::to_owned)
            }
            "antigravity" if event["event"] == "result" => {
                if event["result"]["status"] != "SUCCESS" {
                    return None;
                }
                answer = event["result"]["response"].as_str().map(str::to_owned);
            }
            "codex" if event["type"] == "turn.failed" => return None,
            "codex"
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                answer = event["item"]["text"].as_str().map(str::to_owned);
            }
            _ => {}
        }
    }
    answer.filter(|s| !s.trim().is_empty())
}

use crate::{
    agy,
    board::{Board, Task},
    usage::{self, Actual},
};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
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
    expected_turns: u32,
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
    let estimate = usage::estimate(&selected.handoff, &selected.report, expected_turns);
    let run = db.start(
        project,
        task,
        &checkout.to_string_lossy(),
        &selected,
        write,
        &estimate,
    )?;
    let mut actual = Actual::default();
    let outcome = (|| {
        if write {
            probe_checkout_write(&checkout, run)?;
        }
        invoke(
            project,
            run,
            &selected,
            &checkout,
            write,
            commands,
            &mut actual,
        )
    })();
    let failure = outcome.as_ref().err().map(ToString::to_string);
    db.finish(
        run,
        outcome.as_ref().ok().map(String::as_str),
        &actual,
        failure.as_deref(),
    )?;
    println!("{}", outcome?);
    Ok(())
}

fn probe_checkout_write(checkout: &Path, run: i64) -> Result<()> {
    let path = checkout.join(format!(
        ".swarm-board-write-probe-{}-{run}",
        std::process::id()
    ));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .context("Cannot write to the linked checkout from the runner's sandbox")?;
    fs::remove_file(path).context("Cannot remove the checkout write probe")?;
    Ok(())
}

fn invoke(
    project: &str,
    run: i64,
    task: &Task,
    checkout: &Path,
    write: bool,
    commands: &[String],
    actual: &mut Actual,
) -> Result<String> {
    let mut prompt = format!("You are a BODY for project {project}, task {}. Follow the repository rules and scope. HEAD owns user decisions and delegation. Do not dispatch other agents. Return a short report to HEAD with files, checks, blockers, and next action. Do not include secrets or raw transcripts.\n\n{}", task.card.task, task.handoff);
    prompt.insert_str(0, "Use the latest confirmed decisions in the handoff and inspect existing behavior before asking. Preserve existing behavior during redesigns unless the handoff explicitly requests a change. Continue independent work. If an unresolved user decision still blocks the task, start your report with SWARM_NEEDS_INPUT and list numbered questions. If the assigned checkout is unwritable or another environment issue prevents implementation, start with SWARM_BLOCKED and state what failed and what you changed. If only checks are unavailable, finish the authorized edits and report which checks HEAD must run. Do not retry denied commands or ask the user for tool permissions.\n\n");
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
            cmd.args(["--cd"]).arg(checkout);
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
            prompt.insert_str(0, "This is a headless Antigravity run. Use native read_file and search to inspect files, and native edit_file or write_file for authorized edits. Use shell commands only if explicitly listed as approved below. Leave unapproved builds and tests for HEAD. Return your report as text.\n\n");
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
    let stdout = String::from_utf8_lossy(&output.stdout);
    let answer = report(provider, &stdout, actual);
    if !output.status.success() {
        bail!("{executable} exited with {}", output.status);
    }
    sent?;
    answer.context("Worker exited without a successful final report")
}

fn report(provider: &str, stdout: &str, actual: &mut Actual) -> Option<String> {
    let document = (provider == "claude")
        .then(|| serde_json::from_str::<Value>(stdout).ok())
        .flatten();
    let lines = if document.is_some() { "" } else { stdout };
    let events = document.into_iter().chain(
        lines
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok()),
    );
    let mut answer = None;
    let mut failed = false;
    for event in events {
        match provider {
            "claude" if event["is_error"].is_boolean() => {
                *actual = Actual::from_provider(provider, &event);
                failed |= event["is_error"] == true;
                answer = event["result"].as_str().map(str::to_owned);
            }
            "antigravity" if event["event"] == "result" => {
                *actual = Actual::from_provider(provider, &event);
                failed |= event["result"]["status"] != "SUCCESS";
                answer = event["result"]["response"].as_str().map(str::to_owned);
            }
            "codex" if event["type"] == "turn.failed" => failed = true,
            "codex" if event["type"] == "turn.completed" => {
                *actual = Actual::from_provider(provider, &event);
            }
            "codex"
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                answer = event["item"]["text"].as_str().map(str::to_owned);
            }
            _ => {}
        }
    }
    answer.filter(|s| !failed && !s.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_provider_result_usage() {
        let cases = [
            ("claude", r#"{
                "is_error":false,"result":"Done",
                "usage":{"input_tokens":10,"cache_creation_input_tokens":20,
                         "cache_read_input_tokens":30,"output_tokens":5},
                "modelUsage":{"claude-example":{}}
            }"#, Some("Done"), Some(60), Some(30), Some(5)),
            ("codex", concat!(
                "{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"Done\"}}\n",
                "{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":100,\"cached_input_tokens\":80,\"output_tokens\":7}}",
            ), Some("Done"), Some(100), Some(80), Some(7)),
            ("antigravity", concat!(
                "{\"event\":\"step_update\",\"step_update\":{\"usage\":{\"output_tokens\":4}}}\n",
                "{\"event\":\"result\",\"result\":{\"status\":\"ERROR\",\"usage\":{\"input_tokens\":90,\"cache_read_tokens\":70,\"output_tokens\":9}}}",
            ), None, Some(90), Some(70), Some(9)),
            ("antigravity", r#"{"event":"result","result":{"status":"SUCCESS","response":"Done"}}"#,
                Some("Done"), None, None, None),
        ];
        for (provider, stdout, answer, input, cache, output) in cases {
            let mut actual = Actual::default();
            assert_eq!(report(provider, stdout, &mut actual).as_deref(), answer);
            assert_eq!(actual.input_tokens, input);
            assert_eq!(actual.cached_input_tokens, cache);
            assert_eq!(actual.output_tokens, output);
            if provider == "claude" {
                assert_eq!(actual.model.as_deref(), Some("claude-example"));
            }
        }
    }
}

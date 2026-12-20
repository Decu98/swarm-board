use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::{env, io};

pub const COMMANDS_ENV: &str = "SWARM_BOARD_AGY_COMMANDS";

pub fn validate_commands(commands: &[String]) -> Result<()> {
    if commands.iter().any(|command| {
        command.trim().is_empty()
            || command.trim() != command
            || command.chars().any(|c| {
                c.is_control() || "|&;<>$%!`".contains(c) || (cfg!(unix) && "*?[]{}~()".contains(c))
            })
    }) {
        bail!("Each AGY approval must be one literal command line without shell operators or expansions");
    }
    Ok(())
}

pub fn command_hook() -> Result<()> {
    let response = if env::var("SWARM_BOARD_RUN").is_ok() {
        let commands = env::var(COMMANDS_ENV)
            .ok()
            .and_then(|value| serde_json::from_str::<Vec<String>>(&value).ok())
            .filter(|commands| validate_commands(commands).is_ok())
            .unwrap_or_default();
        let event = serde_json::from_reader(io::stdin()).unwrap_or(Value::Null);
        command_decision(&event, &commands)
    } else {
        json!({})
    };
    println!("{response}");
    Ok(())
}

fn command_decision(event: &Value, commands: &[String]) -> Value {
    let tool = &event["toolCall"];
    let args = &tool["args"];
    if event["hookEventName"] == "PreToolUse"
        && tool["name"] == "run_command"
        && matches!(args.get("BypassSandbox"), None | Some(Value::Bool(false)))
        && args["CommandLine"]
            .as_str()
            .is_some_and(|line| commands.iter().any(|command| command == line))
    {
        json!({"decision":"auto_approve"})
    } else {
        json!({"decision":"deny","reason":"This shell call is unavailable for this BODY. Use native file tools, or leave the shell verification to HEAD and report it as pending."})
    }
}

#[cfg(test)]
#[test]
fn headless_shell_calls_require_exact_approval() {
    let mut event = json!({
        "hookEventName":"PreToolUse",
        "toolCall":{"name":"run_command","args":{"CommandLine":"git status --short"}}
    });
    assert_eq!(command_decision(&event, &[])["decision"], "deny");
    let commands = ["git status --short".into()];
    assert_eq!(
        command_decision(&event, &commands)["decision"],
        "auto_approve"
    );
    event["toolCall"]["args"]["BypassSandbox"] = true.into();
    assert_eq!(command_decision(&event, &commands)["decision"], "deny");
    assert_eq!(
        command_decision(&Value::Null, &commands)["decision"],
        "deny"
    );
}

#[cfg(all(test, unix))]
mod tests {
    use super::validate_commands;

    #[test]
    fn approved_commands_must_not_expand_shell_patterns() {
        assert!(validate_commands(&["git status --short".into()]).is_ok());
        assert!(validate_commands(&["git diff *.rs".into()]).is_err());
        assert!(validate_commands(&["cat ~/notes.md".into()]).is_err());
    }
}

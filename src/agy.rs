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
    let response = match env::var(COMMANDS_ENV) {
        Ok(commands) if env::var("SWARM_BOARD_RUN").is_ok() => {
            let commands: Vec<String> = serde_json::from_str(&commands)?;
            validate_commands(&commands)?;
            let event: Value = serde_json::from_reader(io::stdin())?;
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
                json!({})
            }
        }
        _ => json!({}),
    };
    println!("{response}");
    Ok(())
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

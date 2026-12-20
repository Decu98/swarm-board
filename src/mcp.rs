use crate::{board::Board, runner::git_dir};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Write},
    path::Path,
};

pub fn serve(db: &Board, project: Option<&str>) -> Result<()> {
    let mut project = match project {
        Some(id) => {
            db.root(id)?;
            Some(id.to_owned())
        }
        None => match env::current_dir()
            .ok()
            .and_then(|path| git_dir(&path, "--git-common-dir").ok())
        {
            Some(git_dir) => db.project_for_git_dir(&git_dir)?,
            None => None,
        },
    };
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let message = match serde_json::from_str::<Value>(&line) {
            Ok(value) => value,
            Err(_) => {
                writeln!(
                    stdout,
                    "{}",
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}})
                )?;
                stdout.flush()?;
                continue;
            }
        };
        let Some(id) = message.get("id") else {
            continue;
        };
        let response = match message["method"].as_str() {
            Some("initialize") => json!({"protocolVersion":"2025-03-26",
                "serverInfo":{"name":"swarm-board","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}}),
            Some("ping") => json!({}),
            Some("tools/list") => json!({"tools": [
                tool("list_tasks", "Show up to 20 compact task cards for this project.", None),
                tool("list_questions", "List task cards awaiting user decisions. Use show_task for the full questions.", None),
                tool("show_task", "Read one task's handoff, report and checkout.", Some("task")),
                tool("search_tasks", "Find tasks by ID, title or text within this project.", Some("query"))
            ]}),
            Some("tools/call") => {
                let result = call(db, &mut project, &message["params"]);
                let is_error = result.is_err();
                let text = result.unwrap_or_else(|error| error.to_string());
                json!({"isError":is_error,"content":[{"type":"text","text":text}]})
            }
            _ => {
                writeln!(
                    stdout,
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}})
                )?;
                stdout.flush()?;
                continue;
            }
        };
        writeln!(
            stdout,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"result":response})
        )?;
        stdout.flush()?;
    }
    Ok(())
}

fn tool(name: &str, description: &str, argument: Option<&str>) -> Value {
    let mut schema = json!({"type":"object","additionalProperties":false,
        "properties":{"workspace":{"type":"string","minLength":1,
        "description":"Absolute path of the active checkout. Supply only if automatic project detection needs it."}}});
    if let Some(key) = argument {
        schema["properties"][key] = json!({"type":"string","minLength":1});
        schema["required"] = json!([key]);
    }
    json!({"name":name,"description":description,"inputSchema":schema,
          "annotations":{"readOnlyHint":true}})
}

fn call(db: &Board, project: &mut Option<String>, params: &Value) -> Result<String> {
    let name = params["name"].as_str().unwrap_or_default();
    if !matches!(
        name,
        "list_tasks" | "list_questions" | "show_task" | "search_tasks"
    ) {
        bail!("Unknown task tool");
    }
    if let Some(workspace) = params["arguments"].get("workspace") {
        let path = Path::new(
            workspace
                .as_str()
                .context("Workspace must be an absolute path.")?,
        );
        if !path.is_absolute() {
            bail!("Workspace must be an absolute path.");
        }
        let git_dir = git_dir(path, "--git-common-dir")?;
        let selected = db
            .project_for_git_dir(&git_dir)?
            .context("This Git repository is not registered with Swarm Board.")?;
        match project {
            Some(current) if *current != selected => {
                bail!("This session is already bound to another project.")
            }
            Some(_) => {}
            None => *project = Some(selected),
        }
    }
    let project = project.as_deref()
        .context("Could not detect the active project. Retry this tool with the absolute checkout path in workspace.")?;
    let input = |key: &str| {
        params["arguments"][key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .with_context(|| format!("Missing or empty '{key}'"))
    };
    Ok(match name {
        "list_tasks" => serde_json::to_string(&db.list(project, None)?)?,
        "list_questions" => serde_json::to_string(&db.questions(project)?)?,
        "show_task" => serde_json::to_string(&db.show(project, input("task")?)?)?,
        "search_tasks" => serde_json::to_string(&db.list(project, Some(input("query")?))?)?,
        _ => bail!("Unknown task tool"),
    })
}

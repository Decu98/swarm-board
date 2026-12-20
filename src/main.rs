mod agy;
mod board;
mod brief;
mod mcp;
mod runner;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use std::{env, io, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Provider {
    Claude,
    Codex,
    Antigravity,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
}

#[derive(Parser)]
struct Cli {
    #[arg(long, global = true, env = "SWARM_BOARD_DB")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    Register {
        project: String,
        root: PathBuf,
    },
    Add {
        project: String,
        task: String,
        #[arg(long)]
        title: String,
        #[arg(long, value_enum)]
        provider: Provider,
        #[arg(long)]
        model: String,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        handoff: PathBuf,
    },
    Assign {
        project: String,
        task: String,
        #[arg(long, value_enum)]
        provider: Provider,
        #[arg(long)]
        model: String,
        #[arg(long)]
        effort: Option<String>,
    },
    List {
        project: String,
    },
    Show {
        project: String,
        task: String,
    },
    Questions {
        project: String,
    },
    Answer {
        project: String,
        task: String,
        #[arg(long)]
        answers: PathBuf,
    },
    Search {
        project: String,
        query: String,
    },
    Run {
        project: String,
        task: String,
        #[arg(long)]
        checkout: PathBuf,
        #[arg(long)]
        write: bool,
        /// Explicitly approve one exact sandboxed Antigravity command for this run. Repeat as needed.
        #[arg(long)]
        allow_agy_command: Vec<String>,
    },
    Checkpoint {
        project: String,
        task: String,
        #[arg(long)]
        report: PathBuf,
    },
    Recover {
        project: String,
        task: String,
    },
    Review {
        project: String,
        task: String,
    },
    Hook {
        #[arg(value_enum)]
        provider: Provider,
    },
    BriefHook {
        #[arg(value_enum)]
        provider: Provider,
    },
    BriefInit {
        root: PathBuf,
    },
    AgyCommandHook,
    Mcp {
        #[arg(long, env = "SWARM_BOARD_PROJECT")]
        project: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match &cli.action {
        Action::BriefHook { provider } => return brief::inject(*provider, io::stdin()),
        Action::AgyCommandHook => return agy::command_hook(),
        Action::BriefInit { root } => {
            brief::init(root)?;
            return Ok(());
        }
        _ => {}
    }
    if matches!(cli.action, Action::Hook { .. })
        && (env::var("SWARM_BOARD_PROJECT").is_err() || env::var("SWARM_BOARD_RUN").is_err())
    {
        println!("{{}}");
        return Ok(());
    }
    let path = match cli.db {
        Some(path) => path,
        None => PathBuf::from(
            env::var_os("LOCALAPPDATA")
                .context("Set SWARM_BOARD_DB when LOCALAPPDATA is unavailable")?,
        )
        .join("SwarmBoard")
        .join("board.sqlite3"),
    };
    let db = board::Board::open(&path)?;
    match cli.action {
        Action::Register { project, root } => {
            db.register(&project, &runner::git_dir(&root, "--git-common-dir")?)?;
        }
        Action::Add {
            project,
            task,
            title,
            provider,
            model,
            effort,
            handoff,
        } => {
            let handoff = std::fs::read_to_string(handoff)?;
            if handoff.trim().is_empty() {
                bail!("The handoff is empty");
            }
            db.add(
                &project,
                &task,
                &title,
                provider,
                &model,
                effort.as_deref(),
                handoff.trim_start_matches('\u{feff}'),
            )?;
        }
        Action::Assign {
            project,
            task,
            provider,
            model,
            effort,
        } => db.assign(&project, &task, provider, &model, effort.as_deref())?,
        Action::List { project } => board::print_json(&db.list(&project, None)?)?,
        Action::Show { project, task } => board::print_json(&db.show(&project, &task)?)?,
        Action::Questions { project } => board::print_json(&db.questions(&project)?)?,
        Action::Answer {
            project,
            task,
            answers,
        } => db.answer(&project, &task, &std::fs::read_to_string(answers)?)?,
        Action::Search { project, query } => board::print_json(&db.list(&project, Some(&query))?)?,
        Action::Run {
            project,
            task,
            checkout,
            write,
            allow_agy_command,
        } => {
            // Make an explicit --db path available to the spawned hooks regardless of cwd.
            env::set_var("SWARM_BOARD_DB", std::fs::canonicalize(&path)?);
            runner::run(&db, &project, &task, &checkout, write, &allow_agy_command)?;
        }
        Action::Checkpoint {
            project,
            task,
            report,
        } => db.checkpoint(&project, &task, &std::fs::read_to_string(report)?)?,
        Action::Recover { project, task } => db.recover(&project, &task)?,
        Action::Review { project, task } => db.review(&project, &task)?,
        Action::Hook { provider } => {
            let result = db.hook(provider, serde_json::from_reader(io::stdin()));
            if let Err(error) = result {
                eprintln!("swarm-board hook: {error:#}");
            }
            println!("{{}}");
        }
        Action::Mcp { project } => mcp::serve(&db, project.as_deref())?,
        Action::BriefHook { .. } | Action::BriefInit { .. } | Action::AgyCommandHook => {
            unreachable!()
        }
    }
    Ok(())
}

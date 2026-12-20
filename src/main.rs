mod agy;
mod board;
mod brief;
mod history;
mod mcp;
mod runner;
mod usage;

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
    /// Preview approximate input and output tokens before dispatch.
    Estimate {
        project: String,
        task: String,
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..=1000))]
        expected_turns: u32,
    },
    /// Read the estimate and provider-reported usage for each task attempt.
    Usage {
        project: String,
        task: String,
    },
    /// Show project assignments, task outcomes, and token history.
    History {
        project: String,
        /// Export structured history, including all attempts by default.
        #[arg(long)]
        json: bool,
        /// Cap the attempt list. Project totals still cover all recorded attempts.
        #[arg(long)]
        limit: Option<usize>,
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
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..=1000))]
        expected_turns: u32,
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
    /// Record the result of a BODY run started through the HEAD client's native agent tool.
    BodyReport {
        project: String,
        task: String,
        #[arg(long)]
        checkout: PathBuf,
        #[arg(long)]
        report: PathBuf,
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..=1000))]
        expected_turns: u32,
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
        input_tokens: Option<i64>,
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
        output_tokens: Option<i64>,
        /// Mark counters that cover only the last model request.
        #[arg(long)]
        final_request_usage: bool,
        #[arg(long)]
        actual_model: Option<String>,
        #[arg(long)]
        actual_effort: Option<String>,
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

fn default_db_path() -> Result<PathBuf> {
    let absolute_env = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let data_dir = if cfg!(target_os = "windows") {
        absolute_env("LOCALAPPDATA").map(|path| path.join("SwarmBoard"))
    } else if cfg!(target_os = "macos") {
        absolute_env("HOME").map(|path| path.join("Library/Application Support/SwarmBoard"))
    } else {
        absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|path| path.join(".local/share")))
            .map(|path| path.join("swarm-board"))
    };
    Ok(data_dir
        .context("Cannot locate the user data directory; set SWARM_BOARD_DB to an absolute database path")?
        .join("board.sqlite3"))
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
        None => default_db_path()?,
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
        Action::Estimate {
            project,
            task,
            expected_turns,
        } => {
            let selected = db.show(&project, &task)?;
            board::print_json(&usage::estimate(
                &selected.handoff,
                &selected.report,
                expected_turns,
            ))?;
        }
        Action::Usage { project, task } => board::print_json(&db.usage(&project, &task)?)?,
        Action::History {
            project,
            json,
            limit,
        } => {
            let history = db.history(
                &project,
                limit.unwrap_or(if json { usize::MAX } else { 20 }),
            )?;
            if json {
                board::print_json(&history)?;
            } else {
                print!("{history}");
            }
        }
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
            expected_turns,
            allow_agy_command,
        } => {
            // Make an explicit --db path available to the spawned hooks regardless of cwd.
            env::set_var("SWARM_BOARD_DB", std::fs::canonicalize(&path)?);
            runner::run(
                &db,
                &project,
                &task,
                &checkout,
                write,
                &allow_agy_command,
                expected_turns,
            )?;
        }
        Action::Checkpoint {
            project,
            task,
            report,
        } => db.checkpoint(&project, &task, &std::fs::read_to_string(report)?)?,
        Action::BodyReport {
            project,
            task,
            checkout,
            report,
            expected_turns,
            input_tokens,
            output_tokens,
            final_request_usage,
            actual_model,
            actual_effort,
        } => {
            let checkout = checkout.canonicalize()?;
            if runner::git_dir(&checkout, "--git-common-dir")? != db.root(&project)? {
                bail!("Checkout belongs to a different project");
            }
            db.body_report(
                &project,
                &task,
                &checkout.to_string_lossy(),
                &std::fs::read_to_string(report)?,
                expected_turns,
                &usage::Actual {
                    input_tokens,
                    output_tokens,
                    model: actual_model,
                    effort: actual_effort,
                    source: (input_tokens.is_some() || output_tokens.is_some()).then_some(
                        if final_request_usage {
                            "native_final_request"
                        } else {
                            "native_run"
                        },
                    ),
                    ..usage::Actual::default()
                },
            )?;
        }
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

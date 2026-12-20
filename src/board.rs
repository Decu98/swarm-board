use crate::{
    history::History,
    usage::{self, Actual, Estimate},
    Provider,
};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::{env, path::Path, time::Duration};

pub struct Board(Connection);
pub const NEEDS_INPUT: &str = "SWARM_NEEDS_INPUT";
const BLOCKED: &str = "SWARM_BLOCKED";

#[derive(Serialize)]
pub struct Card {
    pub task: String,
    pub title: String,
    pub status: String,
    pub assigned: String,
    pub summary: String,
}

#[derive(Serialize)]
pub struct Task {
    pub card: Card,
    pub model: String,
    pub effort: Option<String>,
    pub handoff: String,
    pub report: String,
    pub checkout: String,
}

impl Board {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS projects (
               id TEXT PRIMARY KEY, git_dir TEXT NOT NULL UNIQUE
             );
             CREATE TABLE IF NOT EXISTS tasks (
               project TEXT NOT NULL REFERENCES projects(id), id TEXT NOT NULL,
               title TEXT NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL, effort TEXT,
               handoff TEXT NOT NULL, report TEXT NOT NULL DEFAULT '',
               summary TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'ready',
               PRIMARY KEY(project,id)
             );
             CREATE TABLE IF NOT EXISTS runs (
               id INTEGER PRIMARY KEY, project TEXT NOT NULL, task TEXT NOT NULL,
               provider TEXT NOT NULL, checkout TEXT NOT NULL, state TEXT NOT NULL,
               writes INTEGER NOT NULL,
               FOREIGN KEY(project,task) REFERENCES tasks(project,id)
             );
             CREATE TABLE IF NOT EXISTS run_usage (
               run INTEGER PRIMARY KEY REFERENCES runs(id),
               model TEXT NOT NULL, effort TEXT,
               estimated_input_tokens INTEGER NOT NULL, estimated_output_tokens INTEGER NOT NULL,
               expected_turns INTEGER NOT NULL,
               input_tokens INTEGER, output_tokens INTEGER,
               cached_input_tokens INTEGER, cache_write_input_tokens INTEGER,
               actual_model TEXT, actual_effort TEXT, usage_source TEXT
             );
             CREATE TABLE IF NOT EXISTS events (
               run INTEGER NOT NULL REFERENCES runs(id), kind TEXT NOT NULL,
               event_key TEXT NOT NULL, recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
               PRIMARY KEY(run,kind,event_key)
             );",
        )?;
        Ok(Self(db))
    }

    pub fn register(&self, project: &str, git_dir: &str) -> Result<()> {
        validate_id(project)?;
        self.0.execute(
            "INSERT INTO projects VALUES (?1,?2)
            ON CONFLICT(id) DO NOTHING",
            params![project, git_dir],
        )?;
        if self.root(project)? != git_dir {
            bail!("Project ID is already bound to another repository");
        }
        Ok(())
    }

    pub fn root(&self, project: &str) -> Result<String> {
        self.0
            .query_row("SELECT git_dir FROM projects WHERE id=?1", [project], |r| {
                r.get(0)
            })
            .with_context(|| format!("Unknown project '{project}'"))
    }

    pub fn project_for_git_dir(&self, git_dir: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT id FROM projects WHERE git_dir=?1",
                [git_dir],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn add(
        &self,
        project: &str,
        task: &str,
        title: &str,
        provider: Provider,
        model: &str,
        effort: Option<&str>,
        handoff: &str,
    ) -> Result<()> {
        validate_id(task)?;
        self.root(project)?;
        self.0.execute(
            "INSERT INTO tasks(project,id,title,provider,model,effort,handoff)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                project,
                task,
                title,
                provider.name(),
                model,
                effort,
                handoff
            ],
        )?;
        Ok(())
    }

    pub fn assign(
        &self,
        project: &str,
        task: &str,
        provider: Provider,
        model: &str,
        effort: Option<&str>,
    ) -> Result<()> {
        if self.0.execute(
            "UPDATE tasks SET provider=?3,model=?4,effort=?5,status='ready'
            WHERE project=?1 AND id=?2 AND status IN ('ready','blocked')",
            params![project, task, provider.name(), model, effort],
        )? != 1
        {
            bail!("Only a ready or blocked task may be assigned");
        }
        Ok(())
    }

    pub fn list(&self, project: &str, query: Option<&str>) -> Result<Vec<Card>> {
        self.root(project)?;
        let mut stmt = self.0.prepare(
            "SELECT id,title,status,provider,summary FROM tasks
             WHERE project=?1 AND (?2 IS NULL OR instr(lower(id || ' ' || title || ' ' ||
              handoff || ' ' || report),lower(?2))>0)
             ORDER BY CASE WHEN id=?2 THEN 0
                           WHEN instr(lower(title),lower(?2))>0 THEN 1 ELSE 2 END,
                      CASE status WHEN 'needs_input' THEN 0 WHEN 'blocked' THEN 1
                                  WHEN 'running' THEN 2 WHEN 'review' THEN 3
                                  WHEN 'ready' THEN 4 ELSE 5 END,id
             LIMIT 20",
        )?;
        let rows = stmt.query_map(params![project, query], card)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn questions(&self, project: &str) -> Result<Vec<Card>> {
        self.root(project)?;
        let mut stmt = self.0.prepare(
            "SELECT id,title,status,provider,summary FROM tasks
             WHERE project=?1 AND status='needs_input' ORDER BY id",
        )?;
        let rows = stmt.query_map([project], card)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn answer(&self, project: &str, task: &str, answers: &str) -> Result<()> {
        let answers = answers.trim_start_matches('\u{feff}').trim();
        if answers.is_empty() {
            bail!("The confirmed answers file is empty");
        }
        let addition = format!("\n\n## Confirmed decisions\n\n{answers}\n");
        if self.0.execute(
            "UPDATE tasks SET handoff=handoff || ?3,status='ready',summary='User answers recorded.'
             WHERE project=?1 AND id=?2 AND status='needs_input'",
            params![project, task, addition],
        )? != 1
        {
            bail!("Only tasks awaiting user input accept answers");
        }
        Ok(())
    }

    pub fn show(&self, project: &str, task: &str) -> Result<Task> {
        self.0
            .query_row(
                "SELECT id,title,status,provider,summary,model,effort,handoff,report,
             COALESCE((SELECT checkout FROM runs WHERE project=?1 AND task=?2
                       ORDER BY id DESC LIMIT 1),'')
             FROM tasks WHERE project=?1 AND id=?2",
                params![project, task],
                |r| {
                    Ok(Task {
                        card: card(r)?,
                        model: r.get(5)?,
                        effort: r.get(6)?,
                        handoff: r.get(7)?,
                        report: r.get(8)?,
                        checkout: r.get(9)?,
                    })
                },
            )
            .with_context(|| format!("Unknown task '{project}/{task}'"))
    }

    pub fn usage(&self, project: &str, task: &str) -> Result<Vec<Value>> {
        self.show(project, task)?;
        let mut stmt = self.usage_rows()?;
        let rows = stmt.query_map(params![project, task], |row| row.get::<_, String>(1))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    pub fn history(&self, project: &str, limit: usize) -> Result<History> {
        let tx = self.0.unchecked_transaction()?;
        self.root(project)?;
        let tasks = {
            let mut stmt = tx.prepare(
                "SELECT id,title,status,provider,summary FROM tasks
                 WHERE project=?1 ORDER BY provider,id",
            )?;
            let rows = stmt.query_map([project], card)?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut history = History::new(project, tasks);
        {
            let mut stmt = self.usage_rows()?;
            let mut rows = stmt.query(params![project, Option::<&str>::None])?;
            while let Some(row) = rows.next()? {
                let mut run: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
                run["task"] = row.get::<_, String>(0)?.into();
                run["recorded_at_utc"] = row.get::<_, Option<String>>(2)?.into();
                history.record(run, limit);
            }
        }
        tx.commit()?;
        Ok(history)
    }

    fn usage_rows(&self) -> Result<rusqlite::Statement<'_>> {
        Ok(self.0.prepare(
            "SELECT r.task,json_object(
               'run',r.id,'provider',r.provider,'state',r.state,'model',u.model,'effort',u.effort,
               'estimated_input_tokens',u.estimated_input_tokens,
               'estimated_output_tokens',u.estimated_output_tokens,'expected_turns',u.expected_turns,
               'input_tokens',u.input_tokens,'output_tokens',u.output_tokens,
               'cached_input_tokens',u.cached_input_tokens,'cache_write_input_tokens',u.cache_write_input_tokens,
               'actual_model',u.actual_model,'actual_effort',u.actual_effort,'usage_source',u.usage_source),
               (SELECT MIN(recorded_at) FROM events
                WHERE run=r.id AND kind IN ('runner','body_report'))
             FROM runs r LEFT JOIN run_usage u ON u.run=r.id
             WHERE r.project=?1 AND (?2 IS NULL OR r.task=?2) ORDER BY r.id DESC",
        )?)
    }

    pub fn start(
        &self,
        project: &str,
        task: &str,
        checkout: &str,
        selected: &Task,
        writes: bool,
        estimate: &Estimate,
    ) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        if tx.execute(
            "UPDATE tasks SET status='running'
            WHERE project=?1 AND id=?2 AND status='ready'
              AND provider=?3 AND model=?4 AND effort IS ?5",
            params![
                project,
                task,
                selected.card.assigned,
                selected.model,
                selected.effort
            ],
        )? != 1
        {
            bail!("Task must be ready and its assignment must match; reload it before running");
        }
        let busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM runs
            WHERE checkout=?1 AND state='running' AND (writes OR ?2))",
            params![checkout, writes],
            |r| r.get(0),
        )?;
        if busy {
            bail!("The checkout already has an active run that conflicts with this one");
        }
        tx.execute(
            "INSERT INTO runs(project,task,provider,checkout,state,writes)
                    VALUES (?1,?2,?3,?4,'running',?5)",
            params![project, task, selected.card.assigned, checkout, writes],
        )?;
        let run = tx.last_insert_rowid();
        record_estimate(&tx, run, selected, estimate)?;
        tx.commit()?;
        Ok(run)
    }

    pub fn finish(
        &self,
        run: i64,
        report: Option<&str>,
        actual: &Actual,
        failure: Option<&str>,
    ) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let state = report.map(report_state).unwrap_or("blocked");
        if tx.execute(
            "UPDATE runs SET state=?2 WHERE id=?1 AND state='running'",
            params![run, state],
        )? != 1
        {
            bail!("Run {run} is no longer active");
        }
        record_actual(&tx, run, actual)?;
        let summary = report
            .map(summary)
            .or_else(|| failure.map(summary))
            .unwrap_or_else(|| "Runner stopped before returning a report.".into());
        tx.execute(
            "UPDATE tasks SET status=?2,report=COALESCE(?3,report),summary=?4
                     WHERE (project,id)=(SELECT project,task FROM runs WHERE id=?1)",
            params![run, state, report, summary],
        )?;
        tx.execute(
            "INSERT INTO events(run,kind,event_key) VALUES (?1,'runner',?2)",
            params![run, state],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn body_report(
        &self,
        project: &str,
        task: &str,
        checkout: &str,
        report: &str,
        expected_turns: u32,
        actual: &Actual,
    ) -> Result<()> {
        let report = report.trim_start_matches('\u{feff}').trim();
        if report.is_empty() {
            bail!("The BODY report is empty");
        }
        let state = report_state(report);
        let tx = self.0.unchecked_transaction()?;
        let selected = self.show(project, task)?;
        let estimate = usage::estimate(&selected.handoff, &selected.report, expected_turns);
        if tx.execute(
            "UPDATE tasks SET status=?3,report=?4,summary=?5
             WHERE project=?1 AND id=?2 AND status='ready'",
            params![project, task, state, report, summary(report)],
        )? != 1
        {
            bail!("Only a ready task accepts a native BODY report");
        }
        tx.execute(
            "INSERT INTO runs(project,task,provider,checkout,state,writes)
             SELECT project,id,provider,?3,?4,0 FROM tasks WHERE project=?1 AND id=?2",
            params![project, task, checkout, state],
        )?;
        let run = tx.last_insert_rowid();
        record_estimate(&tx, run, &selected, &estimate)?;
        record_actual(&tx, run, actual)?;
        tx.execute(
            "INSERT INTO events(run,kind,event_key) VALUES (?1,'body_report',?2)",
            params![run, state],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn checkpoint(&self, project: &str, task: &str, report: &str) -> Result<()> {
        if self.0.execute(
            "UPDATE tasks SET report=?3,summary=?4
            WHERE project=?1 AND id=?2 AND status IN ('running','blocked','ready')",
            params![project, task, report, summary(report)],
        )? != 1
        {
            bail!("Only a ready, running, or blocked task accepts a checkpoint");
        }
        Ok(())
    }

    pub fn review(&self, project: &str, task: &str) -> Result<()> {
        if self.0.execute(
            "UPDATE tasks SET status='done' WHERE project=?1 AND id=?2
            AND status='review'",
            params![project, task],
        )? != 1
        {
            bail!("Only tasks awaiting review can be closed");
        }
        Ok(())
    }

    pub fn recover(&self, project: &str, task: &str) -> Result<()> {
        let run = self
            .0
            .query_row(
                "SELECT id FROM runs
            WHERE project=?1 AND task=?2 AND state='running'",
                params![project, task],
                |row| row.get::<_, i64>(0),
            )
            .context("No active run to recover")?;
        self.finish(run, None, &Actual::default(), None)
    }

    pub fn hook(&self, provider: Provider, payload: serde_json::Result<Value>) -> Result<()> {
        let payload = payload?;
        let event = payload
            .get("hook_event_name")
            .or_else(|| payload.get("hookEventName"))
            .and_then(Value::as_str);
        if event != Some("Stop") {
            return Ok(());
        }
        let project = env::var("SWARM_BOARD_PROJECT")?;
        let run: i64 = env::var("SWARM_BOARD_RUN")?.parse()?;
        // Store stable provider IDs only. Never copy a transcript, prompt, or hook payload.
        let mut key = String::new();
        for field in ["session_id", "turn_id", "conversationId", "executionNum"] {
            if let Some(value) = payload.get(field) {
                let part = value
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| value.as_u64().map(|n| n.to_string()));
                if let Some(part) = part.filter(|s| {
                    s.len() <= 80 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                }) {
                    key.push_str(&part);
                    key.push(':');
                }
            }
        }
        self.0.execute(
            "INSERT OR IGNORE INTO events(run,kind,event_key)
            SELECT id,'stop',?4 FROM runs
            WHERE id=?1 AND project=?2 AND provider=?3 AND state='running'",
            params![run, project, provider.name(), key],
        )?;
        Ok(())
    }
}

fn card(row: &rusqlite::Row<'_>) -> rusqlite::Result<Card> {
    Ok(Card {
        task: row.get(0)?,
        title: row.get(1)?,
        status: row.get(2)?,
        assigned: row.get(3)?,
        summary: row.get(4)?,
    })
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        bail!("IDs use 1–64 lowercase letters, digits or hyphens");
    }
    Ok(())
}

fn record_estimate(db: &Connection, run: i64, task: &Task, estimate: &Estimate) -> Result<()> {
    db.execute(
        "INSERT INTO run_usage(run,model,effort,estimated_input_tokens,estimated_output_tokens,expected_turns)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![run, task.model, task.effort, estimate.input_tokens, estimate.output_tokens, estimate.expected_turns],
    )?;
    Ok(())
}

fn record_actual(db: &Connection, run: i64, actual: &Actual) -> Result<()> {
    db.execute(
        "UPDATE run_usage SET input_tokens=?2,output_tokens=?3,cached_input_tokens=?4,
         cache_write_input_tokens=?5,actual_model=?6,actual_effort=?7,usage_source=?8 WHERE run=?1",
        params![
            run,
            actual.input_tokens,
            actual.output_tokens,
            actual.cached_input_tokens,
            actual.cache_write_input_tokens,
            actual.model,
            actual.effort,
            actual.source
        ],
    )?;
    Ok(())
}

fn report_state(report: &str) -> &'static str {
    match report.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(NEEDS_INPUT) => "needs_input",
        Some(BLOCKED) => "blocked",
        _ => "review",
    }
}

fn summary(report: &str) -> String {
    let first = report
        .lines()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !matches!(*line, "REPORT" | NEEDS_INPUT | BLOCKED)
        })
        .unwrap_or(report);
    first.chars().take(240).collect()
}

pub fn print_json(data: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(data)?);
    Ok(())
}

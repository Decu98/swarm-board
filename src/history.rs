use crate::board::Card;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, fmt};

#[derive(Serialize)]
pub struct History {
    project: String,
    task_states: BTreeMap<String, usize>,
    totals: Totals,
    providers: BTreeMap<String, Totals>,
    tasks: Vec<Card>,
    attempts: Vec<Value>,
}

#[derive(Default, Serialize)]
struct Totals {
    assigned_tasks: usize,
    attempts: usize,
    estimated: Tokens,
    measured: Tokens,
    final_request_only: Tokens,
}

#[derive(Default, Serialize)]
struct Tokens {
    input: Count,
    output: Count,
}

#[derive(Default, Serialize)]
struct Count {
    tokens: Option<u128>,
    attempts: usize,
}

impl Count {
    fn record(&mut self, value: &Value) {
        if let Some(tokens) = value.as_u64() {
            self.tokens = Some(self.tokens.unwrap_or(0) + u128::from(tokens));
            self.attempts += 1;
        }
    }
}

impl fmt::Display for Count {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.tokens {
            Some(tokens) => write!(out, "{tokens} ({})", self.attempts),
            None => write!(out, "—"),
        }
    }
}

impl Totals {
    fn record(&mut self, attempt: &Value) {
        self.attempts += 1;
        self.estimated
            .input
            .record(&attempt["estimated_input_tokens"]);
        self.estimated
            .output
            .record(&attempt["estimated_output_tokens"]);
        let measured = if attempt["usage_source"] == "native_final_request" {
            &mut self.final_request_only
        } else {
            &mut self.measured
        };
        measured.input.record(&attempt["input_tokens"]);
        measured.output.record(&attempt["output_tokens"]);
    }
}

impl History {
    pub fn new(project: &str, tasks: Vec<Card>) -> Self {
        let mut history = Self {
            project: project.into(),
            task_states: BTreeMap::new(),
            totals: Totals {
                assigned_tasks: tasks.len(),
                ..Totals::default()
            },
            providers: BTreeMap::new(),
            tasks,
            attempts: Vec::new(),
        };
        for task in &history.tasks {
            *history.task_states.entry(task.status.clone()).or_default() += 1;
            history
                .providers
                .entry(task.assigned.clone())
                .or_default()
                .assigned_tasks += 1;
        }
        history
    }

    pub fn record(&mut self, attempt: Value, limit: usize) {
        self.totals.record(&attempt);
        self.providers
            .entry(text(&attempt["provider"]).to_owned())
            .or_default()
            .record(&attempt);
        if self.attempts.len() < limit {
            self.attempts.push(attempt);
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("—")
}

fn tokens(value: &Value) -> String {
    value
        .as_u64()
        .map_or_else(|| "—".into(), |count| count.to_string())
}

fn terminal_text(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

impl fmt::Display for History {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(out, "Swarm history for {}", self.project)?;
        write!(out, "{} tasks", self.totals.assigned_tasks)?;
        for (state, count) in &self.task_states {
            write!(out, "  |  {state}: {count}")?;
        }
        writeln!(
            out,
            "\n\nToken totals (input / output, attempts with data in parentheses)"
        )?;
        writeln!(
            out,
            "{:<13} {:>8} {:>8}  {:<25}  {:<25}  Last request only",
            "Provider", "Assigned", "Attempts", "Estimated", "Measured"
        )?;
        for (name, totals) in std::iter::once(("Total", &self.totals)).chain(
            self.providers
                .iter()
                .map(|(name, totals)| (name.as_str(), totals)),
        ) {
            let pair = |counts: &Tokens| format!("{} / {}", counts.input, counts.output);
            writeln!(
                out,
                "{name:<13} {:>8} {:>8}  {:<25}  {:<25}  {}",
                totals.assigned_tasks,
                totals.attempts,
                pair(&totals.estimated),
                pair(&totals.measured),
                pair(&totals.final_request_only)
            )?;
        }
        writeln!(out, "\nTasks")?;
        for task in &self.tasks {
            writeln!(
                out,
                "  {}  [{}, {}]  {}",
                task.task,
                task.assigned,
                task.status,
                terminal_text(&task.title)
            )?;
            if !task.summary.is_empty() {
                writeln!(out, "    {}", terminal_text(&task.summary))?;
            }
        }
        writeln!(
            out,
            "\nAttempts ({} of {}, newest first; tokens input / output)",
            self.attempts.len(),
            self.totals.attempts
        )?;
        for run in &self.attempts {
            let model = run["actual_model"]
                .as_str()
                .unwrap_or_else(|| text(&run["model"]));
            let effort = run["actual_effort"]
                .as_str()
                .unwrap_or_else(|| text(&run["effort"]));
            let scope = if run["usage_source"] == "native_final_request" {
                " (last request)"
            } else {
                ""
            };
            writeln!(
                out,
                "  #{}  {}  [{}, {}]  {} / {}  {}",
                run["run"],
                text(&run["task"]),
                text(&run["provider"]),
                text(&run["state"]),
                terminal_text(model),
                terminal_text(effort),
                text(&run["recorded_at_utc"])
            )?;
            writeln!(
                out,
                "    Estimated {} / {}   Measured {} / {}{scope}",
                tokens(&run["estimated_input_tokens"]),
                tokens(&run["estimated_output_tokens"]),
                tokens(&run["input_tokens"]),
                tokens(&run["output_tokens"])
            )?;
        }
        Ok(())
    }
}

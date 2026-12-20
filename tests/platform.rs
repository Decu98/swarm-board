use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test_board(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_swarm-board"));
    command
        .current_dir(root)
        .env_remove("SWARM_BOARD_DB")
        .env("LOCALAPPDATA", root.join("local"))
        .env("HOME", root.join("home"))
        .env("XDG_DATA_HOME", root.join("xdg"));
    command
}

fn checked(command: &mut Command) -> Vec<u8> {
    let output = command.output().expect("launch command");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn registers_project_using_platform_data_directory() {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "swarm-board-platform-{}-{timestamp}",
        process::id()
    )));
    fs::create_dir(&scratch.0).unwrap();
    checked(
        Command::new("git")
            .current_dir(&scratch.0)
            .args(["init", "-q"]),
    );
    checked(test_board(&scratch.0).args(["register", "example", "."]));
    let relative_path = if cfg!(target_os = "windows") {
        "local/SwarmBoard/board.sqlite3"
    } else if cfg!(target_os = "macos") {
        "home/Library/Application Support/SwarmBoard/board.sqlite3"
    } else {
        "xdg/swarm-board/board.sqlite3"
    };
    assert!(scratch.0.join(relative_path).is_file());
    checked(test_board(&scratch.0).args(["list", "example"]));

    if cfg!(target_os = "linux") {
        checked(
            test_board(&scratch.0)
                .env("XDG_DATA_HOME", "relative-and-invalid")
                .args(["register", "example", "."]),
        );
        assert!(scratch
            .0
            .join("home/.local/share/swarm-board/board.sqlite3")
            .is_file());
    }

    let explicit = scratch.0.join("custom.sqlite3");
    checked(
        test_board(&scratch.0)
            .env("SWARM_BOARD_DB", &explicit)
            .args(["register", "example", "."]),
    );
    assert!(explicit.is_file());
}

#[test]
fn records_native_body_reports_and_questions() {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch = Scratch(
        std::env::temp_dir().join(format!("swarm-board-body-{}-{timestamp}", process::id())),
    );
    fs::create_dir(&scratch.0).unwrap();
    checked(
        Command::new("git")
            .current_dir(&scratch.0)
            .args(["init", "-q"]),
    );
    checked(test_board(&scratch.0).args(["register", "example", "."]));
    fs::write(scratch.0.join("handoff.md"), "Inspect the example.").unwrap();

    for (task, report, status) in [
        ("complete", "Verified the example.", "review"),
        (
            "question",
            "\u{feff}\nSWARM_NEEDS_INPUT\n1. Which format?",
            "needs_input",
        ),
    ] {
        checked(test_board(&scratch.0).args([
            "add",
            "example",
            task,
            "--title",
            task,
            "--provider",
            "claude",
            "--model",
            "sonnet",
            "--effort",
            "medium",
            "--handoff",
            "handoff.md",
        ]));
        let output = checked(test_board(&scratch.0).args([
            "estimate",
            "example",
            task,
            "--expected-turns",
            "2",
        ]));
        let estimate: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(estimate["input_tokens"], 22010);
        assert_eq!(estimate["output_tokens"], 2000);
        fs::write(scratch.0.join("report.md"), report).unwrap();
        let report_args = [
            "body-report",
            "example",
            task,
            "--checkout",
            ".",
            "--report",
            "report.md",
            "--expected-turns",
            "2",
        ];
        let mut command = test_board(&scratch.0);
        command.args(report_args);
        if task == "complete" {
            command.args([
                "--input-tokens",
                "200",
                "--output-tokens",
                "0",
                "--final-request-usage",
                "--actual-model",
                "claude-example",
                "--actual-effort",
                "high",
            ]);
        }
        checked(&mut command);
        let output = checked(test_board(&scratch.0).args(["show", "example", task]));
        let record: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(record["card"]["status"], status);
        assert_eq!(
            record["report"],
            report.trim_start_matches('\u{feff}').trim()
        );
        assert!(!record["checkout"].as_str().unwrap().is_empty());
        let duplicate = test_board(&scratch.0).args(report_args).output().unwrap();
        assert!(!duplicate.status.success());
        let output = checked(test_board(&scratch.0).args(["usage", "example", task]));
        let usage: Vec<serde_json::Value> = serde_json::from_slice(&output).unwrap();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0]["estimated_input_tokens"], estimate["input_tokens"]);
        assert_eq!(
            usage[0]["estimated_output_tokens"],
            estimate["output_tokens"]
        );
        assert_eq!(usage[0]["model"], "sonnet");
        assert_eq!(usage[0]["effort"], "medium");
        if task == "complete" {
            assert_eq!(usage[0]["input_tokens"], 200);
            assert_eq!(usage[0]["output_tokens"], 0);
            assert_eq!(usage[0]["usage_source"], "native_final_request");
            assert_eq!(usage[0]["actual_model"], "claude-example");
            assert_eq!(usage[0]["actual_effort"], "high");
        } else {
            assert!(usage[0]["input_tokens"].is_null());
            assert!(usage[0]["usage_source"].is_null());
        }
    }

    let output = checked(test_board(&scratch.0).args(["questions", "example"]));
    let questions: Vec<serde_json::Value> = serde_json::from_slice(&output).unwrap();
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0]["task"], "question");

    fs::write(scratch.0.join("answers.md"), "Use plain text.").unwrap();
    checked(test_board(&scratch.0).args([
        "answer",
        "example",
        "question",
        "--answers",
        "answers.md",
    ]));
    checked(test_board(&scratch.0).args([
        "assign",
        "example",
        "question",
        "--provider",
        "codex",
        "--model",
        "example-model",
        "--effort",
        "low",
    ]));
    fs::write(scratch.0.join("report.md"), "Used plain text.").unwrap();
    checked(test_board(&scratch.0).args([
        "body-report",
        "example",
        "question",
        "--checkout",
        ".",
        "--report",
        "report.md",
        "--input-tokens",
        "500",
        "--output-tokens",
        "30",
    ]));
    let output = checked(test_board(&scratch.0).args(["usage", "example", "question"]));
    let history: Vec<serde_json::Value> = serde_json::from_slice(&output).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0]["model"], "example-model");
    assert_eq!(history[0]["effort"], "low");
    assert_eq!(history[1]["model"], "sonnet");
    assert_eq!(history[1]["effort"], "medium");

    checked(test_board(&scratch.0).args(["review", "example", "complete"]));
    let other_root = scratch.0.join("other-repo");
    fs::create_dir(&other_root).unwrap();
    checked(
        Command::new("git")
            .current_dir(&other_root)
            .args(["init", "-q"]),
    );
    checked(test_board(&scratch.0).args(["register", "other", "other-repo"]));
    let other = checked(test_board(&scratch.0).args(["history", "other", "--json"]));
    let other: serde_json::Value = serde_json::from_slice(&other).unwrap();
    assert_eq!(other["totals"]["attempts"], 0);
    assert!(other["totals"]["measured"]["input"]["tokens"].is_null());

    let output = checked(test_board(&scratch.0).args(["history", "example", "--json"]));
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["task_states"]["done"], 1);
    assert_eq!(report["task_states"]["review"], 1);
    assert_eq!(report["totals"]["attempts"], 3);
    assert_eq!(report["totals"]["estimated"]["input"]["attempts"], 3);
    assert_eq!(report["totals"]["measured"]["input"]["tokens"], 500);
    assert_eq!(report["totals"]["measured"]["output"]["tokens"], 30);
    assert_eq!(report["totals"]["measured"]["input"]["attempts"], 1);
    assert_eq!(
        report["totals"]["final_request_only"]["input"]["tokens"],
        200
    );
    assert_eq!(
        report["totals"]["final_request_only"]["output"]["tokens"],
        0
    );
    assert_eq!(report["providers"]["claude"]["assigned_tasks"], 1);
    assert_eq!(report["providers"]["claude"]["attempts"], 2);
    assert_eq!(report["providers"]["codex"]["assigned_tasks"], 1);
    assert_eq!(report["attempts"].as_array().unwrap().len(), 3);
    assert_eq!(report["attempts"][0]["task"], "question");
    assert!(report["attempts"][0]["recorded_at_utc"].as_str().is_some());

    let output =
        checked(test_board(&scratch.0).args(["history", "example", "--json", "--limit", "1"]));
    let limited: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(limited["totals"], report["totals"]);
    assert_eq!(limited["attempts"].as_array().unwrap().len(), 1);
    let output = checked(test_board(&scratch.0).args(["history", "example"]));
    let terminal = String::from_utf8(output).unwrap();
    assert!(terminal.contains("Verified the example."));
    assert!(terminal.contains("Used plain text."));
    assert!(terminal.contains("Measured 200 / 0 (last request)"));
    assert!(!terminal.contains("Inspect the example."));

    checked(test_board(&scratch.0).args([
        "add",
        "other",
        "blocked",
        "--title",
        "Blocked test",
        "--provider",
        "claude",
        "--model",
        "sonnet",
        "--handoff",
        "handoff.md",
    ]));
    fs::write(
        scratch.0.join("report.md"),
        "SWARM_BLOCKED\nCheckout is read-only.",
    )
    .unwrap();
    checked(test_board(&scratch.0).args([
        "body-report",
        "other",
        "blocked",
        "--checkout",
        "other-repo",
        "--report",
        "report.md",
    ]));
    let output = checked(test_board(&scratch.0).args(["show", "other", "blocked"]));
    let blocked: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(blocked["card"]["status"], "blocked");
    assert_eq!(blocked["card"]["summary"], "Checkout is read-only.");
}

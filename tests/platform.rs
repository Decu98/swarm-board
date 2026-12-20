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
            "--handoff",
            "handoff.md",
        ]));
        fs::write(scratch.0.join("report.md"), report).unwrap();
        let report_args = [
            "body-report",
            "example",
            task,
            "--checkout",
            ".",
            "--report",
            "report.md",
        ];
        checked(test_board(&scratch.0).args(report_args));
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
    }

    let output = checked(test_board(&scratch.0).args(["questions", "example"]));
    let questions: Vec<serde_json::Value> = serde_json::from_slice(&output).unwrap();
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0]["task"], "question");
}

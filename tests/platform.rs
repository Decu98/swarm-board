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

fn checked(command: &mut Command) {
    let output = command.output().expect("launch command");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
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

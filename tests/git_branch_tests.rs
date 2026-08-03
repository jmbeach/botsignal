// Unit tests for resolve_git_branch function

use botsignal::process_discovery::resolve_git_branch;
use std::process::Command;
use tempfile::TempDir;

// @spec DISC-019
#[test]
fn returns_branch_name_for_valid_git_repo() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();

    // Initialize a git repo
    Command::new("git")
        .args(["init"])
        .current_dir(dir)
        .output()
        .expect("git init failed");

    // Configure git user for commit
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(dir)
        .output()
        .unwrap();

    // Create an initial commit so HEAD exists
    std::fs::write(dir.join("README.md"), "hello").unwrap();
    Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(dir)
        .output()
        .unwrap();

    let branch = resolve_git_branch(dir.to_str().unwrap());
    assert!(branch.is_some(), "expected Some branch name for valid git repo");
    // Default branch could be "main" or "master" depending on git config
    let name = branch.unwrap();
    assert!(
        name == "main" || name == "master",
        "expected default branch name, got: {name}"
    );
}

// @spec DISC-020
#[test]
fn returns_none_for_non_git_directory() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();

    let branch = resolve_git_branch(dir.to_str().unwrap());
    assert!(
        branch.is_none(),
        "expected None for directory that is not a git repo"
    );
}

// @spec DISC-020
#[test]
fn returns_none_for_nonexistent_path() {
    let branch = resolve_git_branch("/tmp/botsignal-nonexistent-path-abc123");
    assert!(
        branch.is_none(),
        "expected None for nonexistent path"
    );
}

// @spec DISC-019
#[test]
fn returns_head_for_detached_head_state() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();

    // Initialize a git repo with a commit
    Command::new("git")
        .args(["init"])
        .current_dir(dir)
        .output()
        .expect("git init failed");
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(dir)
        .output()
        .unwrap();

    std::fs::write(dir.join("file.txt"), "content").unwrap();
    Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(dir)
        .output()
        .unwrap();

    // Detach HEAD
    Command::new("git")
        .args(["checkout", "--detach"])
        .current_dir(dir)
        .output()
        .expect("git checkout --detach failed");

    let branch = resolve_git_branch(dir.to_str().unwrap());
    assert_eq!(
        branch.as_deref(),
        Some("HEAD"),
        "expected 'HEAD' for detached HEAD state"
    );
}

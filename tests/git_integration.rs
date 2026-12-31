//! Local git helper tests against temporary repositories and a bare remote.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_root(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("jigit-{name}-{}-{nanos}", std::process::id()))
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git should be installed")
}

fn run_ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn init_repo(work: &Path, branch: &str) -> std::process::Output {
    let output = Command::new("git")
        .args(["init", "-b", branch])
        .arg(work)
        .output()
        .expect("git should be installed");
    assert!(
        output.status.success(),
        "git init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[tokio::test]
async fn probes_branch_dirty_state_and_pushes_to_remote() {
    let root = temp_root("git-push");
    let work = root.join("work");
    let remote = root.join("remote.git");
    std::fs::create_dir_all(&root).unwrap();
    init_repo(&work, "main");
    run_ok(&root, &["init", "--bare", remote.to_str().unwrap()]);
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    std::fs::write(work.join("README.md"), "hello\n").unwrap();
    run_ok(&work, &["add", "README.md"]);
    run_ok(&work, &["commit", "-m", "initial"]);
    run_ok(
        &work,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );

    let path = work.to_str().unwrap().to_owned();
    let info = jigit::git::probe(&path).await.unwrap();
    assert_eq!(info.branch, "main");
    assert!(!info.dirty);
    assert_eq!(info.changed_files, 0);
    assert_eq!(info.remotes, vec!["origin".to_string()]);

    std::fs::write(work.join("draft.txt"), "notes\n").unwrap();
    let dirty = jigit::git::probe(&path).await.unwrap();
    assert!(dirty.dirty);
    assert_eq!(dirty.changed_files, 1);

    let mismatch = jigit::git::push_branch(&path, "origin", Some("feature/other"))
        .await
        .unwrap_err();
    assert!(mismatch.to_string().contains("does not match"));

    let pushed = jigit::git::push_branch(&path, "origin", None)
        .await
        .unwrap();
    assert_eq!(pushed, "main");
    let cross_repo = jigit::git::push_branch(&path, "origin", Some("alice:main"))
        .await
        .unwrap();
    assert_eq!(cross_repo, "main");

    let verify = Command::new("git")
        .args([
            "--git-dir",
            remote.to_str().unwrap(),
            "rev-parse",
            "--verify",
            "refs/heads/main",
        ])
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "remote should contain the pushed branch"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn probe_rejects_plain_directories_and_detached_head() {
    let root = temp_root("git-probe");
    let plain = root.join("plain");
    let work = root.join("work");
    std::fs::create_dir_all(&plain).unwrap();
    let err = jigit::git::probe(plain.to_str().unwrap())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("rev-parse") || err.to_string().contains("git"));

    init_repo(&work, "main");
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    std::fs::write(work.join("README.md"), "hello\n").unwrap();
    run_ok(&work, &["add", "README.md"]);
    run_ok(&work, &["commit", "-m", "initial"]);
    run_ok(&work, &["checkout", "--detach", "HEAD"]);
    let err = jigit::git::probe(work.to_str().unwrap()).await.unwrap_err();
    assert!(err.to_string().contains("detached HEAD"));

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn status_stage_diff_branch_and_clone_workflow() {
    let root = temp_root("git-worktree");
    let work = root.join("work");
    let cloned = root.join("cloned");
    std::fs::create_dir_all(&root).unwrap();
    init_repo(&work, "main");
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    std::fs::write(work.join("README.md"), "hello\n").unwrap();
    run_ok(&work, &["add", "README.md"]);
    run_ok(&work, &["commit", "-m", "initial"]);

    std::fs::write(work.join("draft.txt"), "notes\n").unwrap();
    let path = work.to_str().unwrap().to_owned();
    let changed = jigit::git::changed_files(&path).await.unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].path, "draft.txt");
    assert_eq!(changed[0].index_status, "?");
    assert_eq!(changed[0].worktree_status, "?");

    jigit::git::stage(&path, Some("draft.txt")).await.unwrap();
    let staged = jigit::git::changed_files(&path).await.unwrap();
    assert_eq!(staged[0].index_status, "A");
    let diff = jigit::git::diff(&path, true).await.unwrap();
    assert!(diff.contains("+notes"));

    jigit::git::unstage(&path, Some("draft.txt")).await.unwrap();
    let unstaged = jigit::git::changed_files(&path).await.unwrap();
    assert_eq!(unstaged[0].index_status, "?");

    jigit::git::create_branch(&path, "feature/test")
        .await
        .unwrap();
    assert_eq!(
        jigit::git::probe(&path).await.unwrap().branch,
        "feature/test"
    );

    let cloned_path = cloned.to_str().unwrap();
    jigit::git::clone(&path, cloned_path).await.unwrap();
    assert!(cloned.join(".git").is_dir());
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn branches_fetch_pull_and_discard_workflow() {
    let root = temp_root("git-branches");
    let work = root.join("work");
    let other = root.join("other");
    let remote = root.join("remote.git");
    std::fs::create_dir_all(&root).unwrap();
    init_repo(&work, "main");
    run_ok(&root, &["init", "--bare", remote.to_str().unwrap()]);
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    std::fs::write(work.join("README.md"), "hello\n").unwrap();
    run_ok(&work, &["add", "README.md"]);
    run_ok(&work, &["commit", "-m", "initial"]);
    run_ok(
        &work,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    run_ok(&work, &["push", "-u", "origin", "main"]);

    let work_path = work.to_str().unwrap().to_owned();
    let other_path = other.to_str().unwrap().to_owned();
    run_ok(
        &root,
        &[
            "--git-dir",
            remote.to_str().unwrap(),
            "symbolic-ref",
            "HEAD",
            "refs/heads/main",
        ],
    );
    jigit::git::clone(remote.to_str().unwrap(), &other_path)
        .await
        .unwrap();
    run_ok(&other, &["config", "user.name", "Test"]);
    run_ok(&other, &["config", "user.email", "test@example.com"]);

    jigit::git::create_branch(&work_path, "feature/x")
        .await
        .unwrap();
    let branches = jigit::git::branches(&work_path).await.unwrap();
    assert!(
        branches
            .iter()
            .any(|branch| branch.name == "main" && !branch.current)
    );
    assert!(
        branches
            .iter()
            .any(|branch| branch.name == "feature/x" && branch.current)
    );

    jigit::git::checkout(&work_path, "main").await.unwrap();
    let err = jigit::git::delete_branch(&work_path, "main")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("checked-out"));
    jigit::git::delete_branch(&work_path, "feature/x")
        .await
        .unwrap();
    assert!(
        !jigit::git::branches(&work_path)
            .await
            .unwrap()
            .iter()
            .any(|branch| branch.name == "feature/x")
    );
    std::fs::write(work.join("new.txt"), "new\n").unwrap();
    run_ok(&work, &["add", "new.txt"]);
    run_ok(&work, &["commit", "-m", "add new"]);
    run_ok(&work, &["push", "origin", "main"]);

    let commits = jigit::git::log(&work_path, 5).await.unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].summary, "add new");
    assert_eq!(commits[0].author, "Test");
    assert!(commits[0].date.is_some());

    jigit::git::fetch(&other_path).await.unwrap();
    jigit::git::pull_with_mode(&other_path, jigit::git::PullMode::FfOnly)
        .await
        .unwrap();
    assert!(other.join("new.txt").is_file());

    std::fs::write(other.join("README.md"), "changed\n").unwrap();
    jigit::git::discard(&other_path, "README.md", false)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(other.join("README.md")).unwrap(),
        "hello\n"
    );
    std::fs::write(other.join("extra.txt"), "temp\n").unwrap();
    let changed = jigit::git::changed_files(&other_path).await.unwrap();
    assert!(changed[0].is_untracked());
    jigit::git::discard(&other_path, "extra.txt", true)
        .await
        .unwrap();
    assert!(!other.join("extra.txt").exists());

    std::fs::write(other.join("local.txt"), "local\n").unwrap();
    jigit::git::commit_and_push(&other_path, "push from test", "origin")
        .await
        .unwrap();
    let shown = jigit::git::show_commit(&other_path, "HEAD").await.unwrap();
    assert!(shown.contains("push from test"));
    assert!(shown.contains("local.txt"));
    jigit::git::fetch(&work_path).await.unwrap();
    let commits = jigit::git::log(&other_path, 5).await.unwrap();
    assert_eq!(commits[0].summary, "push from test");

    std::fs::write(other.join("README.md"), "dirty\n").unwrap();
    std::fs::write(other.join("untracked.tmp"), "tmp\n").unwrap();
    jigit::git::discard_all(&other_path).await.unwrap();
    assert!(
        jigit::git::changed_files(&other_path)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!other.join("untracked.tmp").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn stages_single_hunks_and_handles_merge_and_rebase_conflicts() {
    let root = temp_root("git-conflicts");
    let work = root.join("work");
    std::fs::create_dir_all(&root).unwrap();
    init_repo(&work, "main");
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    let initial = (1..=10)
        .map(|line| format!("line{line}\n"))
        .collect::<String>();
    std::fs::write(work.join("hunks.txt"), &initial).unwrap();
    std::fs::write(work.join("shared.txt"), "base\n").unwrap();
    run_ok(&work, &["add", "hunks.txt", "shared.txt"]);
    run_ok(&work, &["commit", "-m", "initial"]);
    let path = work.to_str().unwrap().to_owned();

    let mut edited = initial.replace("line1\n", "line1 changed\n");
    edited = edited.replace("line10\n", "line10 changed\n");
    std::fs::write(work.join("hunks.txt"), edited).unwrap();
    let (_, hunks) = jigit::git::split_diff_hunks(&jigit::git::diff(&path, false).await.unwrap());
    assert_eq!(hunks.len(), 2);
    jigit::git::stage_hunk(&path, "hunks.txt", 0).await.unwrap();
    let staged = jigit::git::diff(&path, true).await.unwrap();
    let unstaged = jigit::git::diff(&path, false).await.unwrap();
    assert!(staged.contains("+line1 changed"));
    assert!(!staged.contains("+line10 changed"));
    assert!(unstaged.contains("+line10 changed"));
    assert!(!unstaged.contains("+line1 changed"));
    jigit::git::unstage(&path, Some("hunks.txt")).await.unwrap();
    jigit::git::discard(&path, "hunks.txt", false)
        .await
        .unwrap();

    jigit::git::create_branch(&path, "feature").await.unwrap();
    std::fs::write(work.join("shared.txt"), "feature\n").unwrap();
    run_ok(&work, &["commit", "-am", "feature change"]);
    jigit::git::checkout(&path, "main").await.unwrap();
    std::fs::write(work.join("shared.txt"), "main\n").unwrap();
    run_ok(&work, &["commit", "-am", "main change"]);

    let merge = jigit::git::merge_branch(&path, "feature").await;
    assert!(merge.is_err());
    let merge_probe = jigit::git::probe(&path).await.unwrap();
    assert_eq!(merge_probe.conflicts, 1);
    assert_eq!(merge_probe.operation.as_deref(), Some("merge"));
    jigit::git::merge_abort(&path).await.unwrap();
    let after_abort = jigit::git::probe(&path).await.unwrap();
    assert_eq!(after_abort.branch, "main");
    assert_eq!(after_abort.conflicts, 0);
    assert_eq!(after_abort.operation, None);
    assert_eq!(
        std::fs::read_to_string(work.join("shared.txt")).unwrap(),
        "main\n"
    );

    jigit::git::checkout(&path, "feature").await.unwrap();
    let rebase = jigit::git::rebase_branch(&path, "main").await;
    assert!(rebase.is_err());
    let rebase_probe = jigit::git::probe(&path).await.unwrap();
    assert_eq!(rebase_probe.conflicts, 1);
    assert_eq!(rebase_probe.operation.as_deref(), Some("rebase"));
    jigit::git::rebase_abort(&path).await.unwrap();
    let after_abort = jigit::git::probe(&path).await.unwrap();
    assert_eq!(after_abort.branch, "feature");
    assert_eq!(after_abort.conflicts, 0);
    assert_eq!(after_abort.operation, None);

    let rebase = jigit::git::rebase_branch(&path, "main").await;
    assert!(rebase.is_err());
    std::fs::write(work.join("shared.txt"), "resolved\n").unwrap();
    jigit::git::stage(&path, Some("shared.txt")).await.unwrap();
    jigit::git::rebase_continue(&path).await.unwrap();
    let after_continue = jigit::git::probe(&path).await.unwrap();
    assert_eq!(after_continue.branch, "feature");
    assert_eq!(after_continue.conflicts, 0);
    assert_eq!(after_continue.operation, None);
    assert_eq!(
        std::fs::read_to_string(work.join("shared.txt")).unwrap(),
        "resolved\n"
    );

    jigit::git::checkout(&path, "main").await.unwrap();
    jigit::git::merge_branch(&path, "feature").await.unwrap();
    assert_eq!(
        std::fs::read_to_string(work.join("shared.txt")).unwrap(),
        "resolved\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn continues_merge_after_resolving_conflicts() {
    let root = temp_root("git-merge-continue");
    let work = root.join("work");
    std::fs::create_dir_all(&root).unwrap();
    init_repo(&work, "main");
    run_ok(&work, &["config", "user.name", "Test"]);
    run_ok(&work, &["config", "user.email", "test@example.com"]);
    std::fs::write(work.join("shared.txt"), "base\n").unwrap();
    run_ok(&work, &["add", "shared.txt"]);
    run_ok(&work, &["commit", "-m", "base"]);
    let path = work.to_str().unwrap().to_owned();

    jigit::git::create_branch(&path, "feature").await.unwrap();
    std::fs::write(work.join("shared.txt"), "feature\n").unwrap();
    run_ok(&work, &["commit", "-am", "feature change"]);
    jigit::git::checkout(&path, "main").await.unwrap();
    std::fs::write(work.join("shared.txt"), "main\n").unwrap();
    run_ok(&work, &["commit", "-am", "main change"]);

    assert!(jigit::git::merge_branch(&path, "feature").await.is_err());
    assert_eq!(
        jigit::git::probe(&path).await.unwrap().operation.as_deref(),
        Some("merge")
    );
    std::fs::write(work.join("shared.txt"), "resolved\n").unwrap();
    jigit::git::stage(&path, Some("shared.txt")).await.unwrap();
    jigit::git::merge_continue(&path).await.unwrap();
    let info = jigit::git::probe(&path).await.unwrap();
    assert_eq!(info.branch, "main");
    assert_eq!(info.conflicts, 0);
    assert_eq!(info.operation, None);
    assert_eq!(
        std::fs::read_to_string(work.join("shared.txt")).unwrap(),
        "resolved\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}

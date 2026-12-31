//! Local `git` CLI helpers used when preparing a pull request.
//!
//! All functions are async and run on the worker thread; the UI thread never
//! spawns a process. Only the `git` binary on `PATH` is required.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Upper bound for a single git invocation (a push over a slow link included).
pub const GIT_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRepoInfo {
    pub branch: String,
    pub dirty: bool,
    pub changed_files: usize,
    pub conflicts: usize,
    pub remotes: Vec<String>,
    /// In-progress sequencer operation (`merge`, `rebase`, ...), if any.
    pub operation: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct GitError(String);

impl GitError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

async fn run_git(path: &str, args: &[&str]) -> Result<String, GitError> {
    let output = tokio::time::timeout(
        GIT_TIMEOUT,
        Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| GitError::new(format!("git {} timed out", args.join(" "))))?
    .map_err(|err| GitError::new(format!("could not run git: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(GitError::new(if detail.is_empty() {
            format!("git {} failed with {}", args.join(" "), output.status)
        } else {
            format!("git {}: {detail}", args.join(" "))
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

async fn git_dir(path: &str) -> Option<String> {
    run_git(path, &["rev-parse", "--absolute-git-dir"])
        .await
        .ok()
}

fn in_progress_operation_in(git_dir: &str) -> Option<String> {
    let dir = Path::new(git_dir);
    if dir.join("rebase-merge").is_dir() || dir.join("rebase-apply").is_dir() {
        return Some("rebase".into());
    }
    if dir.join("MERGE_HEAD").exists() {
        return Some("merge".into());
    }
    if dir.join("CHERRY_PICK_HEAD").exists() {
        return Some("cherry-pick".into());
    }
    if dir.join("REVERT_HEAD").exists() {
        return Some("revert".into());
    }
    None
}

async fn in_progress_rebase_branch(path: &str) -> Option<String> {
    let git_dir = git_dir(path).await?;
    for state_dir in ["rebase-merge", "rebase-apply"] {
        let head_file = Path::new(&git_dir).join(state_dir).join("head-name");
        let Ok(name) = std::fs::read_to_string(head_file) else {
            continue;
        };
        let name = name.trim();
        if let Some(branch) = name.strip_prefix("refs/heads/") {
            return Some(branch.to_owned());
        }
        if !name.is_empty() {
            return Some(name.to_owned());
        }
    }
    None
}

/// Inspect a local working tree: current branch, dirty state, and remotes.
pub async fn probe(path: &str) -> Result<LocalRepoInfo, GitError> {
    let path = path.trim();
    if path.is_empty() {
        return Err(GitError::new("local repository path is empty"));
    }
    if !Path::new(path).is_dir() {
        return Err(GitError::new(format!("not a directory: {path}")));
    }
    let inside = run_git(path, &["rev-parse", "--is-inside-work-tree"]).await?;
    if inside != "true" {
        return Err(GitError::new(format!("{path} is not a git work tree")));
    }
    let branch = run_git(path, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let branch = if branch.is_empty() || branch == "HEAD" {
        in_progress_rebase_branch(path).await.ok_or_else(|| {
            GitError::new("detached HEAD: check out a branch before creating a pull request")
        })?
    } else {
        branch
    };
    let status = run_git(path, &["status", "--porcelain"]).await?;
    let changed_files = status
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    let conflicts = status
        .lines()
        .filter(|line| line.len() >= 2 && is_conflict_status(&line[0..1], &line[1..2]))
        .count();
    let remotes_output = run_git(path, &["remote"]).await.unwrap_or_default();
    let remotes = remotes_output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    let operation = match git_dir(path).await {
        Some(dir) => in_progress_operation_in(&dir),
        None => None,
    };
    Ok(LocalRepoInfo {
        branch,
        dirty: changed_files > 0,
        changed_files,
        conflicts,
        remotes,
        operation,
    })
}

/// One changed file in a local working tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalChangedFile {
    pub path: String,
    pub index_status: String,
    pub worktree_status: String,
}

fn is_conflict_status(index: &str, worktree: &str) -> bool {
    matches!(
        format!("{index}{worktree}").as_str(),
        "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU"
    )
}

impl LocalChangedFile {
    pub fn is_conflict(&self) -> bool {
        is_conflict_status(&self.index_status, &self.worktree_status)
    }

    pub fn is_untracked(&self) -> bool {
        self.index_status == "?" || self.worktree_status == "?"
    }
}

/// One recent commit from the local repository history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCommit {
    pub sha: String,
    pub summary: String,
    pub author: String,
    pub date: Option<chrono::DateTime<chrono::Utc>>,
}

/// One local branch reported by `git for-each-ref`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBranch {
    pub name: String,
    pub current: bool,
}

/// Merge strategy for `git pull`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullMode {
    #[default]
    FfOnly,
    Merge,
    Rebase,
}

impl PullMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "merge" => Self::Merge,
            "rebase" => Self::Rebase,
            _ => Self::FfOnly,
        }
    }
}

/// List local branches sorted by most recent commit.
pub async fn branches(path: &str) -> Result<Vec<LocalBranch>, GitError> {
    let info = probe(path).await?;
    let output = run_git(
        path,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )
    .await?;
    Ok(output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|name| LocalBranch {
            name: name.to_owned(),
            current: name == info.branch,
        })
        .collect())
}

/// List recent commits from the local repository history.
pub async fn log(path: &str, limit: usize) -> Result<Vec<LocalCommit>, GitError> {
    probe(path).await?;
    let count = limit.clamp(1, 50).to_string();
    let output = match run_git(
        path,
        &[
            "log",
            &format!("-n{count}"),
            "--format=%h%x1f%s%x1f%an%x1f%aI",
        ],
    )
    .await
    {
        Ok(output) => output,
        Err(err)
            if err.0.contains("does not have any commits yet")
                || err
                    .0
                    .contains("unknown revision or path not in the working tree") =>
        {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\u{1f}');
            let sha = parts.next()?.trim().to_owned();
            let summary = parts.next()?.trim().to_owned();
            let author = parts.next()?.trim().to_owned();
            let date = parts
                .next()
                .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw.trim()).ok())
                .map(|date| date.with_timezone(&chrono::Utc));
            (!sha.is_empty()).then_some(LocalCommit {
                sha,
                summary,
                author,
                date,
            })
        })
        .collect())
}

/// Delete a local branch that is not currently checked out (`git branch -d`).
pub async fn delete_branch(path: &str, branch: &str) -> Result<String, GitError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(GitError::new("branch name is empty"));
    }
    let info = probe(path).await?;
    if info.branch == branch {
        return Err(GitError::new(format!(
            "cannot delete the checked-out branch '{branch}'"
        )));
    }
    run_git(path, &["branch", "-d", branch]).await?;
    Ok(format!("Deleted branch {branch}."))
}

/// Fetch all remotes and prune stale remote-tracking branches.
pub async fn fetch(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(path, &["fetch", "--all", "--prune"]).await?;
    Ok("Fetched all remotes.".to_owned())
}

/// Discard worktree changes for one tracked file, or remove an untracked file.
pub async fn discard(path: &str, file: &str, untracked: bool) -> Result<String, GitError> {
    let file = file.trim();
    if file.is_empty() {
        return Err(GitError::new("file path is empty"));
    }
    probe(path).await?;
    if untracked {
        run_git(path, &["clean", "-f", "--", file]).await?;
        Ok(format!("Removed untracked {file}."))
    } else {
        run_git(path, &["restore", "--worktree", "--", file]).await?;
        Ok(format!("Discarded changes in {file}."))
    }
}

/// List changed files in the working tree (`git status --porcelain`).
pub async fn changed_files(path: &str) -> Result<Vec<LocalChangedFile>, GitError> {
    probe(path).await?;
    let output = run_git(path, &["status", "--porcelain"]).await?;
    let mut files = Vec::new();
    for line in output.lines() {
        if line.len() < 4 {
            continue;
        }
        let index_status = line[0..1].to_owned();
        let worktree_status = line[1..2].to_owned();
        let raw_path = line[3..].trim();
        let path = raw_path
            .rsplit_once(" -> ")
            .map(|(_, new)| new.to_owned())
            .unwrap_or_else(|| raw_path.to_owned());
        if path.is_empty() {
            continue;
        }
        files.push(LocalChangedFile {
            path,
            index_status,
            worktree_status,
        });
    }
    Ok(files)
}

/// Unified diff of unstaged (`staged = false`) or staged changes.
pub async fn diff(path: &str, staged: bool) -> Result<String, GitError> {
    probe(path).await?;
    let args = if staged {
        vec!["diff", "--cached"]
    } else {
        vec!["diff"]
    };
    let output = run_git(path, &args).await?;
    if output.is_empty() {
        Ok(if staged {
            "(no staged changes)".to_owned()
        } else {
            "(no unstaged changes)".to_owned()
        })
    } else {
        Ok(output)
    }
}

/// Stage one file, or everything when `file` is `None`.
pub async fn stage(path: &str, file: Option<&str>) -> Result<String, GitError> {
    probe(path).await?;
    match file {
        Some(file) => {
            run_git(path, &["add", "--", file]).await?;
            Ok(format!("Staged {file}."))
        }
        None => {
            run_git(path, &["add", "-A"]).await?;
            Ok("Staged all changes.".to_owned())
        }
    }
}

/// Unstage one file, or everything when `file` is `None`.
pub async fn unstage(path: &str, file: Option<&str>) -> Result<String, GitError> {
    probe(path).await?;
    match file {
        Some(file) => {
            run_git(path, &["restore", "--staged", "--", file]).await?;
            Ok(format!("Unstaged {file}."))
        }
        None => {
            run_git(path, &["reset", "-q"]).await?;
            Ok("Unstaged all changes.".to_owned())
        }
    }
}

/// Create and check out a new branch.
pub async fn create_branch(path: &str, branch: &str) -> Result<String, GitError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(GitError::new("branch name is empty"));
    }
    probe(path).await?;
    run_git(path, &["checkout", "-b", branch]).await?;
    Ok(format!("Created and checked out {branch}."))
}

/// Clone `url` into `destination`.
pub async fn clone(url: &str, destination: &str) -> Result<String, GitError> {
    let url = url.trim();
    let destination = destination.trim();
    if url.is_empty() || destination.is_empty() {
        return Err(GitError::new("clone URL and destination are required"));
    }
    let output = tokio::time::timeout(
        GIT_TIMEOUT,
        Command::new("git")
            .args(["clone", "--", url, destination])
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| GitError::new("git clone timed out"))?
    .map_err(|err| GitError::new(format!("could not run git: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(GitError::new(if stderr.is_empty() {
            format!("git clone failed with {}", output.status)
        } else {
            format!("git clone: {stderr}")
        }));
    }
    Ok(format!("Cloned into {destination}."))
}

/// Pull the current branch with the requested merge strategy.
pub async fn pull_with_mode(path: &str, mode: PullMode) -> Result<String, GitError> {
    probe(path).await?;
    let args = match mode {
        PullMode::FfOnly => vec!["pull", "--ff-only"],
        PullMode::Merge => vec!["pull", "--no-rebase"],
        PullMode::Rebase => vec!["pull", "--rebase"],
    };
    let output = run_git(path, &args).await?;
    if output.is_empty() {
        Ok("Already up to date.".to_owned())
    } else {
        Ok(output.lines().next().unwrap_or("Pulled").to_owned())
    }
}

/// Pull the current branch with a fast-forward-only merge.
pub async fn pull(path: &str) -> Result<String, GitError> {
    pull_with_mode(path, PullMode::FfOnly).await
}

/// Check out an existing local branch.
pub async fn checkout(path: &str, branch: &str) -> Result<String, GitError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(GitError::new("branch name is empty"));
    }
    probe(path).await?;
    run_git(path, &["checkout", branch]).await?;
    Ok(format!("Checked out {branch}."))
}

/// Merge `branch` into the checked-out branch (`git merge --no-edit`).
pub async fn merge_branch(path: &str, branch: &str) -> Result<String, GitError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(GitError::new("branch name is empty"));
    }
    probe(path).await?;
    let output = run_git(path, &["merge", "--no-edit", branch]).await?;
    Ok(output.lines().next().unwrap_or("Merged.").to_owned())
}

/// Rebase the checked-out branch onto `branch`.
pub async fn rebase_branch(path: &str, branch: &str) -> Result<String, GitError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(GitError::new("branch name is empty"));
    }
    probe(path).await?;
    let output = run_git(path, &["rebase", branch]).await?;
    Ok(output.lines().next().unwrap_or("Rebased.").to_owned())
}

pub async fn merge_abort(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(path, &["merge", "--abort"]).await?;
    Ok("Merge aborted.".to_owned())
}

pub async fn merge_continue(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(path, &["merge", "--continue"]).await?;
    Ok("Merge continued.".to_owned())
}

pub async fn rebase_abort(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(path, &["rebase", "--abort"]).await?;
    Ok("Rebase aborted.".to_owned())
}

pub async fn rebase_continue(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(path, &["rebase", "--continue"]).await?;
    Ok("Rebase continued.".to_owned())
}

/// Split a unified diff into its file header and individual hunks.
pub fn split_diff_hunks(patch: &str) -> (String, Vec<String>) {
    let mut header = String::new();
    let mut hunks: Vec<String> = Vec::new();
    for line in patch.lines() {
        if line.starts_with("@@") {
            hunks.push(format!("{line}\n"));
        } else if let Some(current) = hunks.last_mut() {
            current.push_str(line);
            current.push('\n');
        } else {
            header.push_str(line);
            header.push('\n');
        }
    }
    (header, hunks)
}

async fn run_git_input(path: &str, args: &[&str], input: &str) -> Result<String, GitError> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| GitError::new(format!("could not run git: {err}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .await
            .map_err(|err| GitError::new(format!("could not write git input: {err}")))?;
    }
    let output = tokio::time::timeout(GIT_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| GitError::new(format!("git {} timed out", args.join(" "))))?
        .map_err(|err| GitError::new(format!("could not run git: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(GitError::new(if stderr.is_empty() {
            format!("git {} failed with {}", args.join(" "), output.status)
        } else {
            format!("git {}: {stderr}", args.join(" "))
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Stage a single unstaged hunk (0-based index) of a tracked file.
pub async fn stage_hunk(path: &str, file: &str, hunk_index: usize) -> Result<String, GitError> {
    probe(path).await?;
    let diff = run_git(path, &["diff", "--", file]).await?;
    let (header, hunks) = split_diff_hunks(&diff);
    let Some(hunk) = hunks.get(hunk_index) else {
        return Err(GitError::new("selected diff hunk is no longer available"));
    };
    let patch = format!("{header}{hunk}");
    run_git_input(
        path,
        &["apply", "--cached", "--whitespace=nowarn", "-"],
        &patch,
    )
    .await?;
    Ok(format!("Staged hunk {} of {file}.", hunk_index + 1))
}

/// Stage all changes in the working tree and create a commit.
pub async fn commit(path: &str, message: &str) -> Result<String, GitError> {
    let message = message.trim();
    if message.is_empty() {
        return Err(GitError::new("commit message is empty"));
    }
    probe(path).await?;
    let status = run_git(path, &["status", "--porcelain"]).await?;
    if status.trim().is_empty() {
        return Err(GitError::new("nothing to commit"));
    }
    run_git(path, &["add", "-A"]).await?;
    let output = run_git(path, &["commit", "-m", message]).await?;
    Ok(output
        .lines()
        .next()
        .unwrap_or("Committed changes.")
        .to_owned())
}

/// Stage all changes, create a commit and push it to `remote`.
pub async fn commit_and_push(path: &str, message: &str, remote: &str) -> Result<String, GitError> {
    let committed = commit(path, message).await?;
    push(path, remote).await?;
    Ok(committed)
}

/// Discard all tracked and untracked local changes (`git restore` + `git clean -fd`).
pub async fn discard_all(path: &str) -> Result<String, GitError> {
    probe(path).await?;
    run_git(
        path,
        &[
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
            "--",
            ".",
        ],
    )
    .await?;
    run_git(path, &["clean", "-fd"]).await?;
    Ok("Discarded all local changes.".to_owned())
}

/// Human-readable `git show` output for a local commit (truncated for display).
pub async fn show_commit(path: &str, sha: &str) -> Result<String, GitError> {
    let sha = sha.trim();
    if sha.is_empty() || sha.chars().any(|ch| ch.is_whitespace()) {
        return Err(GitError::new("invalid commit hash"));
    }
    probe(path).await?;
    let output = run_git(
        path,
        &[
            "show",
            "--stat",
            "--patch",
            "--format=fuller",
            "--no-color",
            sha,
        ],
    )
    .await?;
    const MAX_LEN: usize = 60_000;
    if output.len() > MAX_LEN {
        let mut truncated = output.chars().take(MAX_LEN).collect::<String>();
        truncated.push_str("\n… diff truncated");
        Ok(truncated)
    } else {
        Ok(output)
    }
}

/// Push the current branch to `remote`.
pub async fn push(path: &str, remote: &str) -> Result<String, GitError> {
    let branch = push_branch(path, remote, None).await?;
    Ok(format!("Pushed {branch} to {}.", remote.trim()))
}

/// Push the checked-out branch of a local repository to `remote`.
///
/// When `expected_head` is non-empty it must match the checked-out branch, so
/// the PR head always refers to the branch that was actually pushed. A
/// cross-repository head spec such as `owner:branch` is accepted when its
/// branch part matches. Returns the name of the pushed branch.
pub async fn push_branch(
    path: &str,
    remote: &str,
    expected_head: Option<&str>,
) -> Result<String, GitError> {
    let remote = remote.trim();
    if remote.is_empty() {
        return Err(GitError::new("remote name is empty"));
    }
    let info = probe(path).await?;
    if let Some(expected) = expected_head.map(str::trim).filter(|head| !head.is_empty()) {
        let expected_branch = expected
            .rsplit_once(':')
            .map_or(expected, |(_, branch)| branch);
        if expected_branch != info.branch {
            return Err(GitError::new(format!(
                "head branch '{expected_branch}' does not match the checked-out local branch '{}'",
                info.branch
            )));
        }
    }
    run_git(path, &["push", "--set-upstream", remote, &info.branch]).await?;
    Ok(info.branch)
}

#[cfg(test)]
mod tests {
    use super::in_progress_operation_in;

    #[test]
    fn detects_merge_and_rebase_state_markers() {
        let base = std::env::temp_dir().join(format!("jigit-git-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(in_progress_operation_in(base.to_str().unwrap()), None);
        std::fs::write(base.join("MERGE_HEAD"), "deadbeef\n").unwrap();
        assert_eq!(
            in_progress_operation_in(base.to_str().unwrap()).as_deref(),
            Some("merge")
        );
        std::fs::remove_file(base.join("MERGE_HEAD")).unwrap();
        std::fs::create_dir_all(base.join("rebase-merge")).unwrap();
        assert_eq!(
            in_progress_operation_in(base.to_str().unwrap()).as_deref(),
            Some("rebase")
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

use anyhow::{Context, Result};
use std::process::Command;

use crate::error::WagayaError;

// ============================================================
// Git command wrapper
// ============================================================

fn run_git(args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .context("git コマンドの実行に失敗しました")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(WagayaError::GitError(stderr).into());
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git_with_stdin(args: &[&str], stdin_data: &[u8]) -> Result<String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new("git")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("git コマンドの実行に失敗しました")?;

    if let Some(ref mut stdin) = child.stdin {
        stdin.write_all(stdin_data)?;
    }

    let output = child.wait_with_output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(WagayaError::GitError(stderr).into());
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

// ============================================================
// Branch / Env operations
// ============================================================

pub fn current_branch() -> Result<String> {
    run_git(&["rev-parse", "--abbrev-ref", "HEAD"])
}

pub fn current_env() -> Result<String> {
    let branch = current_branch()?;
    branch
        .strip_prefix("env/")
        .map(|s| s.to_string())
        .ok_or_else(|| WagayaError::NotEnvBranch(branch).into())
}

/// env/* ブランチの一覧を返す (env/ プレフィックスを除去した名前)
pub fn list_env_branches() -> Result<Vec<String>> {
    let output = run_git(&[
        "for-each-ref",
        "--format=%(refname:short)",
        "refs/heads/env/",
    ])?;
    Ok(output
        .lines()
        .filter_map(|line| line.strip_prefix("env/"))
        .map(|s| s.to_string())
        .collect())
}

pub fn ensure_branch_exists(branch: &str) -> Result<()> {
    run_git(&["rev-parse", "--verify", branch])
        .map_err(|_| WagayaError::GitError(format!("ブランチ '{}' が存在しません", branch)))?;
    Ok(())
}

pub fn create_branch(name: &str, from: &str) -> Result<()> {
    run_git(&["branch", name, from])?;
    Ok(())
}

pub fn checkout(branch: &str) -> Result<()> {
    run_git(&["checkout", branch])?;
    Ok(())
}

pub fn add(paths: &[&str]) -> Result<()> {
    let mut args = vec!["add"];
    args.extend(paths);
    run_git(&args)?;
    Ok(())
}

pub fn commit(message: &str) -> Result<()> {
    run_git(&["commit", "-m", message])?;
    Ok(())
}

// ============================================================
// Commit operations
// ============================================================

pub fn head_oid() -> Result<String> {
    run_git(&["rev-parse", "HEAD"])
}

pub fn rev_parse(rev: &str) -> Result<String> {
    run_git(&["rev-parse", rev])
}

pub fn commit_message(oid: &str) -> Result<String> {
    run_git(&["log", "-1", "--format=%B", oid])
}

/// oid の親コミットのOIDを返す
pub fn parent_oid(oid: &str) -> Result<String> {
    run_git(&["rev-parse", &format!("{}^", oid)])
}

/// range (a..b) のコミット一覧をOIDで返す（古い順）
pub fn log_range_oids(range: &str) -> Result<Vec<String>> {
    let output = run_git(&["log", "--format=%H", "--reverse", range])?;
    Ok(output.lines().map(|l| l.to_string()).collect())
}

/// 指定ブランチ上で module パスに触れたコミット一覧を返す
pub fn log_commits_touching_paths(branch: &str, paths: &[String]) -> Result<Vec<String>> {
    let mut args = vec![
        "log".to_string(),
        "--format=%H".to_string(),
        "--reverse".to_string(),
        branch.to_string(),
        "--".to_string(),
    ];
    args.extend(paths.iter().cloned());
    let args_ref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let output = run_git(&args_ref)?;
    Ok(output
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect())
}

// ============================================================
// Diff / Patch operations
// ============================================================

pub fn diff(base: &str, target: &str) -> Result<String> {
    run_git(&["diff", base, target])
}

pub fn diff_paths(base: &str, target: &str, paths: &[String]) -> Result<String> {
    let mut args = vec!["diff", base, target, "--"];
    let path_refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
    args.extend(path_refs);
    run_git(&args)
}

pub fn apply_patch(patch: &str) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    run_git_with_stdin(&["apply", "--index"], patch.as_bytes())
        .map_err(|e| WagayaError::PatchApplyFailed(e.to_string()))?;
    Ok(())
}

// ============================================================
// Tree / Commit creation (for patch objects)
// ============================================================

/// 現在のindexからtree objectを作る
pub fn write_tree() -> Result<String> {
    run_git(&["write-tree"])
}

/// tree + parent + message から commit objectを作る
pub fn commit_tree(tree: &str, parent: &str, message: &str) -> Result<String> {
    run_git(&["commit-tree", tree, "-p", parent, "-m", message])
}

/// tree + message から親なしの commit objectを作る
pub fn commit_tree_no_parent(tree: &str, message: &str) -> Result<String> {
    run_git(&["commit-tree", tree, "-m", message])
}

// ============================================================
// Ref operations
// ============================================================

pub fn update_ref(ref_name: &str, oid: &str) -> Result<()> {
    run_git(&["update-ref", ref_name, oid])?;
    Ok(())
}

pub fn read_ref(ref_name: &str) -> Result<String> {
    run_git(&["rev-parse", ref_name])
}

/// refs/wagaya/patches/ 配下のref一覧を返す
pub fn list_patch_refs() -> Result<Vec<(String, String)>> {
    let output = run_git(&[
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        "refs/wagaya/patches/",
    ])?;
    if output.is_empty() {
        return Ok(vec![]);
    }
    Ok(output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(2, ' ').collect();
            if parts.len() == 2 {
                Some((parts[0].to_string(), parts[1].to_string()))
            } else {
                None
            }
        })
        .collect())
}

// ============================================================
// Stash-like index manipulation for patch
// ============================================================

/// 指定コミットのtreeでindexを読み込む
pub fn read_tree(tree_ish: &str) -> Result<()> {
    run_git(&["read-tree", tree_ish])?;
    Ok(())
}

/// 指定コミットのtreeでindexをリセットする (soft)
pub fn read_tree_reset(tree_ish: &str) -> Result<()> {
    run_git(&["read-tree", "--reset", tree_ish])?;
    Ok(())
}

// ============================================================
// Trailer parsing
// ============================================================

#[derive(Debug, Clone, Default)]
pub struct PatchTrailers {
    pub patch_id: String,
    pub source_env: String,
    pub source_commits: Vec<String>,
    pub base_commit: String,
    pub patched_by: String,
    pub modules: Vec<String>,
    pub kind: String,
}

pub fn parse_trailers(message: &str) -> PatchTrailers {
    let mut trailers = PatchTrailers::default();
    for line in message.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("Wagaya-Patch-Id:") {
            trailers.patch_id = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Source-Env:") {
            trailers.source_env = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Source-Commits:") {
            trailers.source_commits = val
                .trim()
                .split(',')
                .map(|s| s.trim().to_string())
                .collect();
        } else if let Some(val) = line.strip_prefix("Wagaya-Base-Commit:") {
            trailers.base_commit = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Patched-By:") {
            trailers.patched_by = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Modules:") {
            trailers.modules = val
                .trim()
                .split(',')
                .map(|s| s.trim().to_string())
                .collect();
        } else if let Some(val) = line.strip_prefix("Wagaya-Kind:") {
            trailers.kind = val.trim().to_string();
        }
    }
    trailers
}

#[derive(Debug, Clone, Default)]
pub struct ApplyTrailers {
    pub applied_patch_id: String,
    pub origin_env: String,
    pub patched_by: String,
    pub modules: Vec<String>,
    pub kind: String,
}

pub fn parse_apply_trailers(message: &str) -> ApplyTrailers {
    let mut trailers = ApplyTrailers::default();
    for line in message.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("Wagaya-Applied-Patch-Id:") {
            trailers.applied_patch_id = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Origin-Env:") {
            trailers.origin_env = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Patched-By:") {
            trailers.patched_by = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Wagaya-Modules:") {
            trailers.modules = val
                .trim()
                .split(',')
                .map(|s| s.trim().to_string())
                .collect();
        } else if let Some(val) = line.strip_prefix("Wagaya-Kind:") {
            trailers.kind = val.trim().to_string();
        }
    }
    trailers
}

/// 現在のブランチの履歴に指定patch_idのapplyが存在するか
pub fn has_applied(patch_id: &str) -> Result<bool> {
    let output = run_git(&["log", "--format=%B", "HEAD"])?;
    for line in output.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("Wagaya-Applied-Patch-Id:")
            && val.trim() == patch_id
        {
            return Ok(true);
        }
    }
    Ok(false)
}

// ============================================================
// Tests
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_patch_trailers() {
        let message = r#"Patch nvim/lsp from env/macbook

Wagaya-Patch-Id: rm1S24kaWzddSGOz4YfTW
Wagaya-Source-Env: env/macbook
Wagaya-Source-Commits: abc1234,def5678
Wagaya-Base-Commit: 0001111
Wagaya-Patched-By: user@example.com
Wagaya-Modules: nvim/lsp
Wagaya-Kind: patch
"#;
        let t = parse_trailers(message);
        assert_eq!(t.patch_id, "rm1S24kaWzddSGOz4YfTW");
        assert_eq!(t.source_env, "env/macbook");
        assert_eq!(t.source_commits, vec!["abc1234", "def5678"]);
        assert_eq!(t.base_commit, "0001111");
        assert_eq!(t.patched_by, "user@example.com");
        assert_eq!(t.modules, vec!["nvim/lsp"]);
        assert_eq!(t.kind, "patch");
    }

    #[test]
    fn test_parse_apply_trailers() {
        let message = r#"Apply patch rm1S24kaWzddSGOz4YfTW

Wagaya-Applied-Patch-Id: rm1S24kaWzddSGOz4YfTW
Wagaya-Origin-Env: env/macbook
Wagaya-Patched-By: user@example.com
Wagaya-Modules: nvim/lsp
Wagaya-Kind: apply
"#;
        let t = parse_apply_trailers(message);
        assert_eq!(t.applied_patch_id, "rm1S24kaWzddSGOz4YfTW");
        assert_eq!(t.origin_env, "env/macbook");
        assert_eq!(t.patched_by, "user@example.com");
        assert_eq!(t.modules, vec!["nvim/lsp"]);
        assert_eq!(t.kind, "apply");
    }

    #[test]
    fn test_parse_trailers_empty() {
        let t = parse_trailers("just a message\nno trailers here");
        assert_eq!(t.patch_id, "");
        assert_eq!(t.kind, "");
    }

    #[test]
    fn test_parse_trailers_with_whitespace() {
        let message = "Wagaya-Patch-Id:  abc123  \nWagaya-Kind:  patch  ";
        let t = parse_trailers(message);
        assert_eq!(t.patch_id, "abc123");
        assert_eq!(t.kind, "patch");
    }
}

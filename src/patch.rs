use anyhow::{Context, Result};

use crate::config;
use crate::error::WagayaError;
use crate::git;

// ============================================================
// patch create
// ============================================================

pub fn run_patch_create(
    from: &str,
    module: Option<&str>,
    commit_oid: Option<&str>,
    range: Option<&str>,
) -> Result<()> {
    // Validate source branch
    git::ensure_branch_exists(from)?;

    // Determine source commits
    let source_commits = collect_source_commits(from, module, commit_oid, range)?;

    if source_commits.is_empty() {
        anyhow::bail!("対象コミットが見つかりません");
    }

    // B0 = parent of the oldest selected commit
    let oldest = &source_commits[0];
    let base_oid = git::parent_oid(oldest)
        .context("最も古いコミットの親を取得できません（初回コミットの可能性があります）")?;

    // newest selected commit
    let newest = source_commits.last().unwrap();

    // Generate diff: either module-filtered or full
    let patch = if let Some(module_name) = module {
        let manifest = config::load_module_manifest(module_name)?;
        let module_dir = config::module_dir(module_name);
        let mut paths: Vec<String> = manifest
            .dotfiles
            .iter()
            .map(|entry| {
                module_dir
                    .join(config::dotfile_source(entry))
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        // Also include manifest itself
        paths.push(
            config::module_manifest_path(module_name)
                .to_string_lossy()
                .to_string(),
        );
        git::diff_paths(&base_oid, newest, &paths)?
    } else {
        git::diff(&base_oid, newest)?
    };

    if patch.is_empty() {
        anyhow::bail!("選択された範囲に差分がありません");
    }

    // Create patch commit:
    // 1. Read B0 tree into index
    // 2. Apply patch to index
    // 3. Write tree
    // 4. Create commit with B0 as parent

    let patch_id = generate_patch_id();

    let modules_str = module.unwrap_or("*").to_string();
    let env_name = from.strip_prefix("env/").unwrap_or(from);

    let user = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());

    let title = if let Some(m) = module {
        format!("Patch {} from {}", m, from)
    } else {
        format!("Patch from {}", from)
    };

    let source_commits_str = source_commits.join(",");

    let message = format!(
        "{title}\n\n\
         Wagaya-Patch-Id: {patch_id}\n\
         Wagaya-Source-Env: {from}\n\
         Wagaya-Source-Commits: {source_commits_str}\n\
         Wagaya-Base-Commit: {base_oid}\n\
         Wagaya-Patched-By: {user}\n\
         Wagaya-Modules: {modules_str}\n\
         Wagaya-Kind: patch",
        title = title,
        patch_id = patch_id,
        from = from,
        source_commits_str = source_commits_str,
        base_oid = base_oid,
        user = user,
        modules_str = modules_str,
    );

    // Create the patch commit using a temp index
    let patch_commit = create_patch_commit(&base_oid, &patch, &message)?;

    // Store in custom ref
    let ref_name = format!("refs/wagaya/patches/{}", patch_id);
    git::update_ref(&ref_name, &patch_commit)?;

    println!("Patch object を作成しました:");
    println!("  ID: {}", patch_id);
    println!("  Ref: {}", ref_name);
    println!("  Source: {} ({})", from, env_name);
    if let Some(m) = module {
        println!("  Module: {}", m);
    }
    println!(
        "  Commits: {} ({} commits)",
        &source_commits_str,
        source_commits.len()
    );

    Ok(())
}

fn collect_source_commits(
    from: &str,
    module: Option<&str>,
    commit_oid: Option<&str>,
    range: Option<&str>,
) -> Result<Vec<String>> {
    if let Some(oid) = commit_oid {
        // Single commit
        let resolved = git::rev_parse(oid)?;
        return Ok(vec![resolved]);
    }

    if let Some(range_str) = range {
        // Range a..b
        let oids = git::log_range_oids(range_str)?;
        if oids.is_empty() {
            anyhow::bail!("範囲 '{}' にコミットが見つかりません", range_str);
        }
        return Ok(oids);
    }

    if let Some(module_name) = module {
        // All commits on branch that touch this module's paths
        let manifest = config::load_module_manifest(module_name)?;
        let module_dir = config::module_dir(module_name);
        let mut paths: Vec<String> = manifest
            .dotfiles
            .iter()
            .map(|entry| {
                module_dir
                    .join(config::dotfile_source(entry))
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        paths.push(
            config::module_manifest_path(module_name)
                .to_string_lossy()
                .to_string(),
        );
        let oids = git::log_commits_touching_paths(from, &paths)?;
        return Ok(oids);
    }

    anyhow::bail!("--commit, --range, または --module のいずれかを指定してください");
}

fn create_patch_commit(base_oid: &str, patch: &str, message: &str) -> Result<String> {
    // Use GIT_INDEX_FILE env to work with a temp index
    let tmp_index = std::env::temp_dir().join(format!("wagaya-patch-{}.idx", std::process::id()));

    let result = (|| -> Result<String> {
        // Read base tree into temp index
        run_git_with_env(
            &["read-tree", base_oid],
            &[("GIT_INDEX_FILE", tmp_index.to_str().unwrap())],
        )?;

        // Apply patch to temp index
        if !patch.is_empty() {
            run_git_with_env_and_stdin(
                &["apply", "--cached"],
                &[("GIT_INDEX_FILE", tmp_index.to_str().unwrap())],
                patch.as_bytes(),
            )?;
        }

        // Write tree from temp index
        let tree = run_git_with_env(
            &["write-tree"],
            &[("GIT_INDEX_FILE", tmp_index.to_str().unwrap())],
        )?;

        // Create commit
        let commit_oid = git::commit_tree(&tree, base_oid, message)?;
        Ok(commit_oid)
    })();

    // Cleanup temp index
    let _ = std::fs::remove_file(&tmp_index);

    result
}

fn run_git_with_env(args: &[&str], env: &[(&str, &str)]) -> Result<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let output = cmd.output().context("git コマンドの実行に失敗しました")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(WagayaError::GitError(stderr).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git_with_env_and_stdin(
    args: &[&str],
    env: &[(&str, &str)],
    stdin_data: &[u8],
) -> Result<String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut cmd = std::process::Command::new("git");
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().context("git コマンドの実行に失敗しました")?;
    if let Some(ref mut stdin) = child.stdin {
        stdin.write_all(stdin_data)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(WagayaError::PatchApplyFailed(stderr).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn generate_patch_id() -> String {
    // nanoid without _ and -
    let alphabet: Vec<char> = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
        .chars()
        .collect();
    nanoid::nanoid!(21, &alphabet)
}

// ============================================================
// patch list
// ============================================================

pub fn run_patch_list(module_filter: Option<&str>, from_filter: Option<&str>) -> Result<()> {
    let refs = git::list_patch_refs()?;

    if refs.is_empty() {
        println!("patch object はありません。");
        return Ok(());
    }

    let mut count = 0;
    for (_ref_name, oid) in &refs {
        let message = git::commit_message(oid)?;
        let trailers = git::parse_trailers(&message);

        // Filter by module
        if let Some(mf) = module_filter {
            if !trailers.modules.iter().any(|m| m == mf) {
                continue;
            }
        }

        // Filter by source env
        if let Some(ff) = from_filter {
            if trailers.source_env != ff {
                continue;
            }
        }

        let title = message.lines().next().unwrap_or("(no title)");

        if count > 0 {
            println!();
        }
        println!("ID:      {}", trailers.patch_id);
        println!("Title:   {}", title);
        println!("Source:  {}", trailers.source_env);
        println!("By:      {}", trailers.patched_by);
        println!("Modules: {}", trailers.modules.join(", "));
        println!("Commits: {}", trailers.source_commits.join(", "));
        count += 1;
    }

    if count == 0 {
        println!("条件に合う patch object はありません。");
    }

    Ok(())
}

// ============================================================
// apply
// ============================================================

pub fn run_apply(patch_id: &str) -> Result<()> {
    // Ensure we're on an env branch
    let env_name = git::current_env()?;

    // Check for duplicate apply
    if git::has_applied(patch_id)? {
        return Err(WagayaError::DuplicateApply(patch_id.to_string()).into());
    }

    // Read patch object
    let ref_name = format!("refs/wagaya/patches/{}", patch_id);
    let patch_oid =
        git::read_ref(&ref_name).map_err(|_| WagayaError::PatchNotFound(patch_id.to_string()))?;

    let message = git::commit_message(&patch_oid)?;
    let trailers = git::parse_trailers(&message);

    if trailers.kind != "patch" {
        anyhow::bail!("指定された ref は patch object ではありません");
    }

    let base_oid = &trailers.base_commit;

    // Generate diff(B0, P)
    let patch = git::diff(base_oid, &patch_oid)?;

    if patch.is_empty() {
        println!("差分がないため、apply は不要です。");
        return Ok(());
    }

    // Apply patch to current working tree
    git::apply_patch(&patch).map_err(|e| {
        WagayaError::PatchApplyFailed(format!(
            "patch '{}' の変更を現在の環境に適用できませんでした。\n\
             手動でのマージが必要な場合があります。\n詳細: {}",
            patch_id, e
        ))
    })?;

    // Create apply commit
    let title = message.lines().next().unwrap_or("patch");
    let apply_message = format!(
        "Apply: {title}\n\n\
         Wagaya-Applied-Patch-Id: {patch_id}\n\
         Wagaya-Origin-Env: {source_env}\n\
         Wagaya-Patched-By: {patched_by}\n\
         Wagaya-Modules: {modules}\n\
         Wagaya-Kind: apply",
        title = title,
        patch_id = patch_id,
        source_env = trailers.source_env,
        patched_by = trailers.patched_by,
        modules = trailers.modules.join(","),
    );

    git::add(&["."])?;
    git::commit(&apply_message)?;

    println!("Patch '{}' を環境 {} に適用しました。", patch_id, env_name);
    println!("  Source: {}", trailers.source_env);
    println!("  Modules: {}", trailers.modules.join(", "));

    Ok(())
}

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// ~/.local/share/wagaya (固定のフォールバックパス)
fn fallback_repo_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("ホームディレクトリを取得できません")?;
    Ok(home.join(".local").join("share").join("wagaya"))
}

/// $XDG_DATA_HOME/wagaya
fn xdg_repo_dir() -> Option<PathBuf> {
    std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|xdg| PathBuf::from(xdg).join("wagaya"))
}

/// new / init 用: 新規作成先のパスを決定する
/// 優先順位: WAGAYA_DIR > $XDG_DATA_HOME/wagaya > ~/.local/share/wagaya
pub fn resolve_repo_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("WAGAYA_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(xdg) = xdg_repo_dir() {
        return Ok(xdg);
    }
    fallback_repo_dir()
}

/// 既存リポジトリ用: 実在するパスを探す
/// 優先順位: WAGAYA_DIR > $XDG_DATA_HOME/wagaya (存在する場合) > ~/.local/share/wagaya
pub fn find_repo_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("WAGAYA_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(xdg) = xdg_repo_dir()
        && xdg.join(".git").exists()
    {
        return Ok(xdg);
    }
    fallback_repo_dir()
}

/// リポジトリが初期化済みか確認する
pub fn is_initialized() -> Result<bool> {
    let dir = find_repo_dir()?;
    Ok(dir.join(".git").exists())
}

/// 新規リポジトリを初期化する
pub fn init_repo(env_name: &str) -> Result<PathBuf> {
    let dir = resolve_repo_dir()?;

    if dir.join(".git").exists() {
        anyhow::bail!(
            "wagaya リポジトリは既に初期化されています: {}",
            dir.display()
        );
    }

    // ディレクトリ作成
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("ディレクトリの作成に失敗: {}", dir.display()))?;

    // git init
    run_git_in(&dir, &["init"])?;

    // wagaya.toml を作成
    let config = crate::config::RootConfig { modules: vec![] };
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(dir.join("wagaya.toml"), &toml_str)?;

    // modules ディレクトリ作成
    std::fs::create_dir_all(dir.join("modules"))?;

    // .gitkeep for modules
    std::fs::write(dir.join("modules/.gitkeep"), "")?;

    // initial commit on a temporary branch, then rename to env/<name>
    run_git_in(&dir, &["add", "."])?;
    run_git_in(&dir, &["commit", "-m", "Initial wagaya setup"])?;

    // ブランチ名を env/<name> にリネーム
    let branch_name = format!("env/{}", env_name);
    run_git_in(&dir, &["branch", "-m", &branch_name])?;

    Ok(dir)
}

/// 既存のリモートリポジトリからクローンする
/// from_branch: コピー元のブランチ (env/xxx 形式)
pub fn clone_repo(url: &str, env_name: &str, from_branch: &str) -> Result<PathBuf> {
    let dir = resolve_repo_dir()?;

    if dir.join(".git").exists() {
        anyhow::bail!(
            "wagaya リポジトリは既に初期化されています: {}",
            dir.display()
        );
    }

    // clone
    let dir_str = dir.to_string_lossy().to_string();
    run_git_at_cwd(&["clone", url, &dir_str])?;

    // コピー元ブランチの存在確認
    run_git_in(
        &dir,
        &["rev-parse", "--verify", &format!("origin/{}", from_branch)],
    )
    .map_err(|_| anyhow::anyhow!("リモートにブランチ '{}' が見つかりません", from_branch))?;

    // コピー元をチェックアウトし、そこから新しい env ブランチを作成
    let new_branch = format!("env/{}", env_name);
    run_git_in(
        &dir,
        &[
            "checkout",
            "-b",
            &new_branch,
            &format!("origin/{}", from_branch),
        ],
    )?;

    Ok(dir)
}

/// 作業ディレクトリを wagaya リポジトリに切り替える
pub fn enter_repo() -> Result<()> {
    let dir = find_repo_dir()?;
    if !dir.join(".git").exists() {
        anyhow::bail!(
            "wagaya リポジトリが初期化されていません。\n\
             まず `wagaya new <env名>` を実行してください。\n\
             パス: {}",
            dir.display()
        );
    }
    std::env::set_current_dir(&dir)
        .with_context(|| format!("ディレクトリへの移動に失敗: {}", dir.display()))?;
    Ok(())
}

fn run_git_in(dir: &Path, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .context("git コマンドの実行に失敗しました")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        anyhow::bail!("git エラー: {}", stderr);
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git_at_cwd(args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .output()
        .context("git コマンドの実行に失敗しました")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        anyhow::bail!("git エラー: {}", stderr);
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fallback_repo_dir() {
        let dir = fallback_repo_dir().unwrap();
        assert!(dir.to_string_lossy().ends_with(".local/share/wagaya"));
    }

    #[test]
    fn test_resolve_repo_dir_with_env_var() {
        unsafe {
            std::env::set_var("WAGAYA_DIR", "/tmp/test-wagaya");
        }
        let dir = resolve_repo_dir().unwrap();
        assert_eq!(dir, PathBuf::from("/tmp/test-wagaya"));
        let dir2 = find_repo_dir().unwrap();
        assert_eq!(dir2, PathBuf::from("/tmp/test-wagaya"));
        unsafe {
            std::env::remove_var("WAGAYA_DIR");
        }
    }
}

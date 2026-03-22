use anyhow::Result;
use std::path::Path;

use crate::config::{self, expand_tilde, FileMode, ModuleManifest};

pub fn run_deploy(dry_run: bool) -> Result<()> {
    let root_config = config::load_root_config()?;

    if root_config.modules.is_empty() {
        println!("deploy 対象のモジュールがありません。");
        return Ok(());
    }

    // Resolve dependencies
    let sorted_modules = config::resolve_dependencies(&root_config.modules)?;

    println!("=== Deploy Plan ===");

    // Load all manifests and check commands
    let mut all_missing_commands: Vec<(String, String)> = vec![];
    let mut manifests: Vec<(String, ModuleManifest)> = vec![];

    for module_name in &sorted_modules {
        let manifest = config::load_module_manifest(module_name)?;

        // Check required commands
        for cmd in &manifest.required_commands {
            if !command_exists(cmd) {
                all_missing_commands.push((cmd.clone(), module_name.clone()));
            }
        }

        manifests.push((module_name.clone(), manifest));
    }

    // Show missing commands warning
    if !all_missing_commands.is_empty() {
        println!("\n⚠ 不足コマンド:");
        for (cmd, module) in &all_missing_commands {
            println!("  - {} (required by: {})", cmd, module);
        }
        println!();
    }

    // Show deploy plan
    for (module_name, manifest) in &manifests {
        println!("\n[{}]", module_name);
        for file in &manifest.dotfiles {
            let target = expand_tilde(&file.target)?;
            let mode_str = match file.mode {
                FileMode::Symlink => "symlink",
                FileMode::Copy => "copy",
            };
            let source_path = config::module_dir(module_name).join(&file.source);
            println!(
                "  {} -> {} ({})",
                source_path.display(),
                target.display(),
                mode_str
            );
        }
    }

    if dry_run {
        println!("\n(dry-run: 実際の展開は行いません)");
        return Ok(());
    }

    // Execute deploy
    println!("\n=== Deploying ===");
    for (module_name, manifest) in &manifests {
        deploy_module(module_name, manifest)?;
    }

    println!("\nDeploy 完了!");
    Ok(())
}

fn deploy_module(module_name: &str, manifest: &ModuleManifest) -> Result<()> {
    let module_dir = config::module_dir(module_name);

    for file in &manifest.dotfiles {
        let source = module_dir.join(&file.source);
        let target = expand_tilde(&file.target)?;

        // source が存在するか確認
        let source_abs = std::fs::canonicalize(&source).map_err(|_| {
            anyhow::anyhow!(
                "ソースファイルが見つかりません: {} (module: {})",
                source.display(),
                module_name
            )
        })?;

        // target のディレクトリを作成
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }

        match file.mode {
            FileMode::Symlink => {
                deploy_symlink(&source_abs, &target, module_name)?;
            }
            FileMode::Copy => {
                deploy_copy(&source_abs, &target, module_name)?;
            }
        }
    }

    println!("  [✓] {}", module_name);
    Ok(())
}

fn deploy_symlink(source: &Path, target: &Path, module_name: &str) -> Result<()> {
    // 既存のシンボリックリンクの処理
    if target.is_symlink() {
        let existing = std::fs::read_link(target)?;
        if existing == source {
            // 既に正しいリンク
            return Ok(());
        }
        // 既存のシンボリックリンクを削除して再作成
        std::fs::remove_file(target)?;
    } else if target.exists() {
        // 既存のファイル/ディレクトリは上書きしない（安全側）
        anyhow::bail!(
            "ターゲット '{}' は既に存在します (module: {})。\
             手動で削除してから再実行してください。",
            target.display(),
            module_name
        );
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, target).map_err(|e| {
            anyhow::anyhow!(
                "シンボリックリンクの作成に失敗しました: {} -> {} ({})\n\
                 ヒント: ファイルシステムの権限を確認してください。",
                source.display(),
                target.display(),
                e
            )
        })?;
    }

    #[cfg(not(unix))]
    {
        // Windows fallback: copy instead
        std::fs::copy(source, target)?;
    }

    Ok(())
}

fn deploy_copy(source: &Path, target: &Path, _module_name: &str) -> Result<()> {
    std::fs::copy(source, target)?;
    Ok(())
}

fn command_exists(cmd: &str) -> bool {
    which(cmd).is_some()
}

fn which(cmd: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(cmd))
            .find(|p| p.is_file())
    })
}

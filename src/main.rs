mod cli;
mod config;
mod deploy;
mod doctor;
#[allow(dead_code)]
mod error;
#[allow(dead_code)]
mod git;
mod patch;
#[allow(dead_code)]
mod repo;

use anyhow::Result;
use clap::Parser;

use cli::{Cli, Commands, EnvCommands, ModuleCommands, PatchCommands};

/// 環境名に env/ プレフィックスがなければ自動で付与する
fn ensure_env_prefix(name: &str) -> String {
    if name.starts_with("env/") {
        name.to_string()
    } else {
        format!("env/{}", name)
    }
}

/// 環境名から env/ プレフィックスを除去する
fn strip_env_prefix(name: &str) -> &str {
    name.strip_prefix("env/").unwrap_or(name)
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        // init はリポジトリが存在しない状態で実行するので enter_repo しない
        Commands::Init { env, repo: url } => {
            let env_name = strip_env_prefix(&env);
            cmd_init(env_name, url.as_deref())
        }
        // add はファイルパスを enter_repo 前に絶対パスに解決する必要がある
        Commands::Add { file, module } => {
            let abs_path = std::fs::canonicalize(&file)
                .map_err(|_| anyhow::anyhow!("パスが見つかりません: {}", file))?;
            repo::enter_repo()?;
            cmd_add(&abs_path, &module)
        }
        // それ以外のコマンドはリポジトリに移動してから実行
        other => {
            repo::enter_repo()?;
            match other {
                Commands::Init { .. } | Commands::Add { .. } => unreachable!(),
                Commands::Env { command } => match command {
                    EnvCommands::Current => cmd_env_current(),
                    EnvCommands::New {
                        name,
                        from,
                        interactive,
                        modules,
                    } => cmd_env_new(
                        &ensure_env_prefix(&name),
                        from.as_deref().map(ensure_env_prefix),
                        interactive,
                        modules,
                    ),
                },
                Commands::Deploy { dry_run } => cmd_deploy(dry_run),
                Commands::Doctor => cmd_doctor(),
                Commands::Patch { command } => match command {
                    PatchCommands::Create {
                        from,
                        module,
                        commit,
                        range,
                    } => cmd_patch_create(
                        &ensure_env_prefix(&from),
                        module.as_deref(),
                        commit.as_deref(),
                        range.as_deref(),
                    ),
                    PatchCommands::List { module, from } => cmd_patch_list(
                        module.as_deref(),
                        from.as_deref().map(ensure_env_prefix).as_deref(),
                    ),
                },
                Commands::Apply { patch_id } => cmd_apply(&patch_id),
                Commands::Module { command } => match command {
                    ModuleCommands::Add { names } => cmd_module_add(&names),
                    ModuleCommands::Remove { names } => cmd_module_remove(&names),
                    ModuleCommands::List => cmd_module_list(),
                },
                Commands::Status => cmd_status(),
            }
        }
    }
}

fn cmd_init(env_name: &str, url: Option<&str>) -> Result<()> {
    let dir = if let Some(url) = url {
        repo::clone_repo(url, env_name)?
    } else {
        repo::init_repo(env_name)?
    };

    println!("wagaya リポジトリを初期化しました:");
    println!("  パス: {}", dir.display());
    println!("  環境: env/{}", env_name);
    Ok(())
}

fn cmd_env_current() -> Result<()> {
    let env_name = git::current_env()?;
    println!("{}", env_name);
    Ok(())
}

fn cmd_env_new(
    name: &str,
    from: Option<String>,
    interactive: bool,
    modules: Option<Vec<String>>,
) -> Result<()> {
    use config::load_root_config;

    if let Some(ref from_branch) = from {
        // Check source branch exists
        git::ensure_branch_exists(from_branch)?;
        git::create_branch(name, from_branch)?;
    } else {
        // Create from current HEAD
        let head = git::head_oid()?;
        git::create_branch(name, &head)?;
    }

    git::checkout(name)?;

    // Determine which modules to include
    let selected_modules = if let Some(mods) = modules {
        mods
    } else if interactive {
        let root_config = load_root_config()?;
        select_modules_interactive(&root_config.modules)?
    } else {
        vec![]
    };

    // Update wagaya.toml with selected modules
    let new_config = config::RootConfig {
        modules: selected_modules,
    };
    let toml_str = toml::to_string_pretty(&new_config)?;
    std::fs::write("wagaya.toml", toml_str)?;

    // Commit the updated config
    git::add(&["wagaya.toml"])?;
    git::commit(&format!("Initialize env {}", name))?;

    let from_desc = from.as_deref().unwrap_or("HEAD");
    println!("新しい環境 {} を作成しました (from {})", name, from_desc);
    Ok(())
}

fn select_modules_interactive(available: &[String]) -> Result<Vec<String>> {
    use std::io::{self, Write};

    if available.is_empty() {
        println!("利用可能なモジュールがありません。");
        return Ok(vec![]);
    }

    println!("初期選択方法を選んでください:");
    println!("  1) none (何も選択しない)");
    println!("  2) source env の全モジュール");
    print!("選択 [1]: ");
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let choice = input.trim();

    let mut selected: Vec<bool> = if choice == "2" {
        vec![true; available.len()]
    } else {
        vec![false; available.len()]
    };

    loop {
        println!("\nモジュール一覧 (* = 選択済み):");
        for (i, m) in available.iter().enumerate() {
            let mark = if selected[i] { "*" } else { " " };
            println!("  [{}] {} {}", i + 1, mark, m);
        }
        println!("  0) 確定");
        print!("トグルする番号 (0で確定): ");
        io::stdout().flush()?;

        input.clear();
        io::stdin().read_line(&mut input)?;
        let num: usize = match input.trim().parse() {
            Ok(n) => n,
            Err(_) => continue,
        };

        if num == 0 {
            break;
        }
        if num <= available.len() {
            selected[num - 1] = !selected[num - 1];
        }
    }

    Ok(available
        .iter()
        .zip(selected.iter())
        .filter(|(_, &s)| s)
        .map(|(m, _)| m.clone())
        .collect())
}

fn cmd_add(path: &std::path::Path, module_name: &str) -> Result<()> {
    use config::{FileEntry, FileMode, ModuleManifest};

    let is_dir = path.is_dir();
    let is_file = path.is_file();

    if !is_dir && !is_file {
        anyhow::bail!(
            "指定されたパスはファイルでもディレクトリでもありません: {}",
            path.display()
        );
    }

    // ホームディレクトリからの相対パスを dotfiles/ 以下に保持する
    // e.g. ~/.config/nvim/init.lua -> dotfiles/.config/nvim/init.lua
    let home =
        dirs::home_dir().ok_or_else(|| anyhow::anyhow!("ホームディレクトリを取得できません"))?;
    let rel_from_home = path
        .strip_prefix(&home)
        .map(|r| r.to_path_buf())
        .unwrap_or_else(|_| {
            // ホーム外のパスはファイル名だけ使う
            std::path::PathBuf::from(
                path.file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("unknown")),
            )
        });

    let module_dir = config::module_dir(module_name);
    let source_rel_path = std::path::Path::new("dotfiles").join(&rel_from_home);
    let source_rel = source_rel_path.to_string_lossy().to_string();
    let dest_in_repo = module_dir.join(&source_rel);

    // 親ディレクトリを作成
    if let Some(parent) = dest_in_repo.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // 既に同名エントリがあるかチェック
    if dest_in_repo.exists() {
        anyhow::bail!(
            "モジュール内に同名のエントリが既に存在します: {}",
            dest_in_repo.display()
        );
    }

    // リポジトリにコピー
    if is_dir {
        copy_dir_recursive(path, &dest_in_repo)?;
    } else {
        std::fs::copy(path, &dest_in_repo)?;
    }

    // target パスをチルダ形式に
    let target_tilde = config::to_tilde_path(path);

    let new_entry = FileEntry {
        source: source_rel,
        target: target_tilde.clone(),
        mode: FileMode::Symlink,
    };

    // manifest の読み込みまたは新規作成
    let manifest_path = config::module_manifest_path(module_name);
    let mut manifest = if manifest_path.exists() {
        config::load_module_manifest(module_name)?
    } else {
        ModuleManifest {
            name: module_name.to_string(),
            dotfiles: vec![],
            depends: vec![],
            required_commands: vec![],
        }
    };

    // 重複チェック
    if manifest.dotfiles.iter().any(|f| f.target == target_tilde) {
        anyhow::bail!(
            "ターゲット '{}' は既にモジュール '{}' に登録されています",
            target_tilde,
            module_name
        );
    }

    manifest.dotfiles.push(new_entry);
    config::save_module_manifest(module_name, &manifest)?;

    // wagaya.toml にモジュールを追加（まだなければ）
    let mut root_config = config::load_root_config()?;
    if !root_config.modules.contains(&module_name.to_string()) {
        root_config.modules.push(module_name.to_string());
        config::save_root_config(&root_config)?;
    }

    // 元パスをシンボリックリンクに張り替え
    let abs_source = std::fs::canonicalize(&dest_in_repo)?;

    if is_dir {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }

    #[cfg(unix)]
    std::os::unix::fs::symlink(&abs_source, path).map_err(|e| {
        anyhow::anyhow!(
            "シンボリックリンクの作成に失敗しました: {} -> {} ({})\n\
             ヒント: ファイルシステムの権限を確認してください。",
            abs_source.display(),
            path.display(),
            e
        )
    })?;

    #[cfg(not(unix))]
    {
        if is_dir {
            copy_dir_recursive(&abs_source, path)?;
        } else {
            std::fs::copy(&abs_source, path)?;
        }
    }

    let kind = if is_dir { "directory" } else { "file" };
    println!(
        "{} -> {} (symlink, {})",
        target_tilde,
        dest_in_repo.display(),
        kind
    );
    println!("モジュール '{}' に追加しました。", module_name);

    Ok(())
}

/// ディレクトリを再帰的にコピーする
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn cmd_deploy(dry_run: bool) -> Result<()> {
    deploy::run_deploy(dry_run)
}

fn cmd_doctor() -> Result<()> {
    doctor::run_doctor()
}

fn cmd_patch_create(
    from: &str,
    module: Option<&str>,
    commit: Option<&str>,
    range: Option<&str>,
) -> Result<()> {
    patch::run_patch_create(from, module, commit, range)
}

fn cmd_patch_list(module: Option<&str>, from: Option<&str>) -> Result<()> {
    patch::run_patch_list(module, from)
}

fn cmd_apply(patch_id: &str) -> Result<()> {
    patch::run_apply(patch_id)
}

fn cmd_module_add(names: &[String]) -> Result<()> {
    let mut root_config = config::load_root_config()?;

    let mut added = vec![];
    let mut skipped = vec![];

    for name in names {
        // manifest が存在するか確認
        let manifest_path = config::module_manifest_path(name);
        if !manifest_path.exists() {
            anyhow::bail!(
                "モジュール '{}' の manifest.toml が見つかりません。\n\
                 先に `wagaya add <file> --module {}` でファイルを追加するか、\n\
                 modules/{}/manifest.toml を手動で作成してください。",
                name,
                name,
                name
            );
        }

        if root_config.modules.contains(name) {
            skipped.push(name.clone());
        } else {
            root_config.modules.push(name.clone());
            added.push(name.clone());
        }
    }

    if !added.is_empty() {
        config::save_root_config(&root_config)?;
        for name in &added {
            println!("追加: {}", name);
        }
    }

    for name in &skipped {
        println!("既に登録済み: {}", name);
    }

    Ok(())
}

fn cmd_module_remove(names: &[String]) -> Result<()> {
    let mut root_config = config::load_root_config()?;

    let mut removed = vec![];
    let mut not_found = vec![];

    for name in names {
        if let Some(pos) = root_config.modules.iter().position(|m| m == name) {
            root_config.modules.remove(pos);
            removed.push(name.clone());
        } else {
            not_found.push(name.clone());
        }
    }

    if !removed.is_empty() {
        config::save_root_config(&root_config)?;
        for name in &removed {
            println!("除外: {}", name);
        }
    }

    for name in &not_found {
        println!("登録されていません: {}", name);
    }

    Ok(())
}

fn cmd_module_list() -> Result<()> {
    let root_config = config::load_root_config()?;

    // 利用可能な全モジュールを探索
    let available = discover_modules()?;

    if available.is_empty() {
        println!("モジュールがありません。");
        return Ok(());
    }

    for name in &available {
        let enabled = root_config.modules.contains(name);
        let mark = if enabled { "*" } else { " " };
        println!("  [{}] {}", mark, name);
    }

    println!();
    println!("* = deploy 対象");

    Ok(())
}

/// modules/ ディレクトリ配下の manifest.toml を探索して利用可能なモジュール名一覧を返す
fn discover_modules() -> Result<Vec<String>> {
    let modules_dir = std::path::Path::new("modules");
    if !modules_dir.exists() {
        return Ok(vec![]);
    }

    let mut result = vec![];
    discover_modules_recursive(modules_dir, "", &mut result)?;
    result.sort();
    Ok(result)
}

fn discover_modules_recursive(
    dir: &std::path::Path,
    prefix: &str,
    result: &mut Vec<String>,
) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let name = entry.file_name().to_string_lossy().to_string();
        let module_name = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };

        // この階層に manifest.toml があればモジュール
        if path.join("manifest.toml").exists() {
            result.push(module_name.clone());
        }

        // さらにサブディレクトリも探索 (nvim/core のようなネスト対応)
        discover_modules_recursive(&path, &module_name, result)?;
    }
    Ok(())
}

fn cmd_status() -> Result<()> {
    let env_name = git::current_env()?;
    let root_config = config::load_root_config()?;
    let repo_dir = repo::resolve_repo_dir()?;

    println!("環境: {}", env_name);
    println!("リポジトリ: {}", repo_dir.display());
    println!("モジュール数: {}", root_config.modules.len());
    for m in &root_config.modules {
        println!("  - {}", m);
    }
    Ok(())
}

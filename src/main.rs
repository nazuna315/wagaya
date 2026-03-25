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
        // new / init はリポジトリが存在しない状態で実行するので enter_repo しない
        Commands::New { env } => {
            let env_name = strip_env_prefix(&env);
            cmd_new(env_name)
        }
        Commands::Init { env, remote, from } => {
            let env_name = strip_env_prefix(&env);
            let from_branch = ensure_env_prefix(&from);
            cmd_init(env_name, &remote, &from_branch)
        }
        // manage はファイルパスを enter_repo 前に絶対パスに解決する必要がある
        Commands::Manage { file, module } => {
            let abs_path = std::fs::canonicalize(&file)
                .map_err(|_| anyhow::anyhow!("パスが見つかりません: {}", file))?;
            repo::enter_repo()?;
            cmd_manage(&abs_path, &module)
        }
        // unmanage はパスをホーム相対に解決してから enter_repo
        Commands::Unmanage {
            file,
            module,
            delete,
        } => {
            let home = dirs::home_dir()
                .ok_or_else(|| anyhow::anyhow!("ホームディレクトリを取得できません"))?;
            let abs_path = if std::path::Path::new(&file).is_absolute() {
                std::path::PathBuf::from(&file)
            } else {
                std::env::current_dir()?.join(&file)
            };
            let entry = abs_path
                .strip_prefix(&home)
                .map_err(|_| {
                    anyhow::anyhow!(
                        "ホームディレクトリ外のパスは指定できません: {}",
                        abs_path.display()
                    )
                })?
                .to_string_lossy()
                .to_string();
            repo::enter_repo()?;
            cmd_unmanage(&entry, &module, delete)
        }
        // それ以外のコマンドはリポジトリに移動してから実行
        other => {
            repo::enter_repo()?;
            match other {
                Commands::New { .. }
                | Commands::Init { .. }
                | Commands::Manage { .. }
                | Commands::Unmanage { .. } => {
                    unreachable!()
                }
                Commands::Env { command } => match command {
                    None => cmd_env(),
                    Some(EnvCommands::List) => cmd_env_list(),
                },
                Commands::Home => cmd_home(),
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
                    PatchCommands::Apply { patch_id } => cmd_apply(&patch_id),
                    PatchCommands::List { module, from } => cmd_patch_list(
                        module.as_deref(),
                        from.as_deref().map(ensure_env_prefix).as_deref(),
                    ),
                },
                Commands::Module { command } => match command {
                    ModuleCommands::Use { names } => cmd_module_use(&names),
                    ModuleCommands::Unuse { names } => cmd_module_unuse(&names),
                    ModuleCommands::List => cmd_module_list(),
                },
            }
        }
    }
}

fn cmd_new(env_name: &str) -> Result<()> {
    let dir = repo::init_repo(env_name)?;
    println!("wagaya リポジトリを作成しました:");
    println!("  パス: {}", dir.display());
    println!("  環境: env/{}", env_name);
    Ok(())
}

fn cmd_home() -> Result<()> {
    let dir = repo::find_repo_dir()?;
    println!("{}", dir.display());
    Ok(())
}

fn cmd_init(env_name: &str, url: &str, from_branch: &str) -> Result<()> {
    let dir = repo::clone_repo(url, env_name, from_branch)?;
    println!("wagaya リポジトリをクローンしました:");
    println!("  パス: {}", dir.display());
    println!("  環境: env/{}", env_name);
    println!("  コピー元: {}", from_branch);
    Ok(())
}

fn cmd_env() -> Result<()> {
    let env_name = git::current_env()?;
    println!("{}", env_name);
    Ok(())
}

fn cmd_env_list() -> Result<()> {
    let current = git::current_env().ok();
    let envs = git::list_env_branches()?;

    if envs.is_empty() {
        println!("環境ブランチがありません。");
        return Ok(());
    }

    for env in &envs {
        let marker = if current.as_deref() == Some(env) {
            "* "
        } else {
            "  "
        };
        println!("{}{}", marker, env);
    }

    Ok(())
}

fn cmd_manage(path: &std::path::Path, module_name: &str) -> Result<()> {
    use config::ModuleManifest;

    let is_dir = path.is_dir();
    let is_file = path.is_file();

    if !is_dir && !is_file {
        anyhow::bail!(
            "指定されたパスはファイルでもディレクトリでもありません: {}",
            path.display()
        );
    }

    // ホームディレクトリからの相対パスを求める
    let home =
        dirs::home_dir().ok_or_else(|| anyhow::anyhow!("ホームディレクトリを取得できません"))?;
    let rel_from_home = path.strip_prefix(&home).map_err(|_| {
        anyhow::anyhow!(
            "ホームディレクトリ外のパスは追加できません: {}",
            path.display()
        )
    })?;
    let entry = rel_from_home.to_string_lossy().to_string();

    // リポジトリ内の配置先
    let module_dir = config::module_dir(module_name);
    let dest_in_repo = module_dir.join(config::dotfile_source(&entry));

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

    // manifest の読み込みまたは新規作成
    let manifest_path = config::module_manifest_path(module_name);
    let mut manifest = if manifest_path.exists() {
        config::load_module_manifest(module_name)?
    } else {
        ModuleManifest {
            dotfiles: vec![],
            depends: vec![],
            required_commands: vec![],
        }
    };

    // 重複チェック
    if manifest.dotfiles.contains(&entry) {
        anyhow::bail!(
            "'{}' は既にモジュール '{}' に登録されています",
            entry,
            module_name
        );
    }

    manifest.dotfiles.push(entry.clone());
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
        "~/{} -> {} (symlink, {})",
        entry,
        dest_in_repo.display(),
        kind
    );
    println!("モジュール '{}' に追加しました。", module_name);

    Ok(())
}

fn cmd_unmanage(entry: &str, module_name: &str, delete: bool) -> Result<()> {
    // manifest を読み込み
    let manifest_path = config::module_manifest_path(module_name);
    if !manifest_path.exists() {
        anyhow::bail!("モジュール '{}' が見つかりません", module_name);
    }
    let mut manifest = config::load_module_manifest(module_name)?;

    // エントリの存在確認
    let pos = manifest
        .dotfiles
        .iter()
        .position(|e| e == entry)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "'{}' はモジュール '{}' に登録されていません",
                entry,
                module_name
            )
        })?;

    // ターゲットパス (シンボリックリンクがあるはずの場所)
    let target = config::dotfile_target(entry)?;
    // リポジトリ内のソース
    let module_dir = config::module_dir(module_name);
    let source = module_dir.join(config::dotfile_source(entry));

    if !source.exists() {
        anyhow::bail!("リポジトリ内のソースが見つかりません: {}", source.display());
    }

    if delete {
        // --delete: シンボリックリンクを削除し、元の場所にも復元しない
        if target.is_symlink() {
            std::fs::remove_file(&target)?;
        }
    } else {
        // デフォルト: シンボリックリンクを削除して実体を復元
        if target.is_symlink() {
            std::fs::remove_file(&target)?;
            if source.is_dir() {
                copy_dir_recursive(&source, &target)?;
            } else {
                std::fs::copy(&source, &target)?;
            }
        } else if !target.exists() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if source.is_dir() {
                copy_dir_recursive(&source, &target)?;
            } else {
                std::fs::copy(&source, &target)?;
            }
        }
    }

    // リポジトリからソースを削除
    if source.is_dir() {
        std::fs::remove_dir_all(&source)?;
    } else {
        std::fs::remove_file(&source)?;
    }

    // manifest からエントリを削除
    manifest.dotfiles.remove(pos);

    println!("~/{} の管理を解除しました (module: {})", entry, module_name);

    if manifest.dotfiles.is_empty() {
        // dotfiles が空になったのでモジュールごと削除
        let module_dir = config::module_dir(module_name);
        if module_dir.exists() {
            std::fs::remove_dir_all(&module_dir)?;
        }

        // wagaya.toml からも除外
        let mut root_config = config::load_root_config()?;
        if let Some(pos) = root_config.modules.iter().position(|m| m == module_name) {
            root_config.modules.remove(pos);
            config::save_root_config(&root_config)?;
        }

        println!("モジュール '{}' は空になったため削除しました", module_name);
    } else {
        config::save_module_manifest(module_name, &manifest)?;
    }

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

fn cmd_module_use(names: &[String]) -> Result<()> {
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

fn cmd_module_unuse(names: &[String]) -> Result<()> {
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

        if path.join("manifest.toml").exists() {
            // manifest.toml があればモジュールとして登録し、配下は探索しない
            result.push(module_name.clone());
        } else {
            // manifest.toml がなければサブディレクトリを探索 (nvim/core のようなネスト対応)
            discover_modules_recursive(&path, &module_name, result)?;
        }
    }
    Ok(())
}

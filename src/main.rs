mod cli;
mod config;
mod deploy;
mod doctor;
#[allow(dead_code)]
mod error;
#[allow(dead_code)]
mod git;
mod promote;
#[allow(dead_code)]
mod repo;

use anyhow::Result;
use clap::Parser;

use cli::{Cli, Commands, EnvCommands};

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
        // それ以外のコマンドはリポジトリに移動してから実行
        other => {
            repo::enter_repo()?;
            match other {
                Commands::Init { .. } => unreachable!(),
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
                Commands::Promote {
                    from,
                    module,
                    commit,
                    range,
                } => cmd_promote(
                    &ensure_env_prefix(&from),
                    module.as_deref(),
                    commit.as_deref(),
                    range.as_deref(),
                ),
                Commands::Promotes { module, from } => cmd_promotes(
                    module.as_deref(),
                    from.as_deref().map(ensure_env_prefix).as_deref(),
                ),
                Commands::Adopt { promote_id } => cmd_adopt(&promote_id),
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

fn cmd_deploy(dry_run: bool) -> Result<()> {
    deploy::run_deploy(dry_run)
}

fn cmd_doctor() -> Result<()> {
    doctor::run_doctor()
}

fn cmd_promote(
    from: &str,
    module: Option<&str>,
    commit: Option<&str>,
    range: Option<&str>,
) -> Result<()> {
    promote::run_promote(from, module, commit, range)
}

fn cmd_promotes(module: Option<&str>, from: Option<&str>) -> Result<()> {
    promote::run_promotes(module, from)
}

fn cmd_adopt(promote_id: &str) -> Result<()> {
    promote::run_adopt(promote_id)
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

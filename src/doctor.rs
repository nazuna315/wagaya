use anyhow::Result;
use std::collections::BTreeMap;

use crate::config;

pub fn run_doctor() -> Result<()> {
    let root_config = config::load_root_config()?;

    if root_config.modules.is_empty() {
        println!("deploy 対象のモジュールがありません。");
        return Ok(());
    }

    let sorted_modules = config::resolve_dependencies(&root_config.modules)?;

    // Collect all required commands with their requiring modules
    let mut cmd_map: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for module_name in &sorted_modules {
        let manifest = config::load_module_manifest(module_name)?;
        for cmd in &manifest.required_commands {
            cmd_map
                .entry(cmd.clone())
                .or_default()
                .push(module_name.clone());
        }
    }

    // Check each command
    let mut missing: Vec<(String, Vec<String>)> = vec![];
    let mut found: Vec<String> = vec![];

    for (cmd, modules) in &cmd_map {
        if command_exists(cmd) {
            found.push(cmd.clone());
        } else {
            missing.push((cmd.clone(), modules.clone()));
        }
    }

    // Report
    if !found.is_empty() {
        println!("✓ 検出済みコマンド:");
        for cmd in &found {
            println!("  - {}", cmd);
        }
    }

    if !missing.is_empty() {
        println!("\n✗ 不足コマンド:");
        for (cmd, modules) in &missing {
            println!("  - {} (required by: {})", cmd, modules.join(", "));
        }
    } else {
        println!("\nすべての必要コマンドが揃っています。");
    }

    Ok(())
}

fn command_exists(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join(cmd))
                .any(|p| p.is_file())
        })
        .unwrap_or(false)
}

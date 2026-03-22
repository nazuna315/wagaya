use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::error::WagayaError;

// ============================================================
// wagaya.toml
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RootConfig {
    pub modules: Vec<String>,
}

pub fn load_root_config() -> Result<RootConfig> {
    load_root_config_from(Path::new("wagaya.toml"))
}

pub fn load_root_config_from(path: &Path) -> Result<RootConfig> {
    let content = std::fs::read_to_string(path)
        .map_err(|_| WagayaError::ConfigNotFound(path.display().to_string()))?;
    let config: RootConfig = toml::from_str(&content)
        .with_context(|| format!("wagaya.toml の解析に失敗: {}", path.display()))?;
    Ok(config)
}

// ============================================================
// module manifest.toml
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleManifest {
    pub name: String,
    /// ホームディレクトリからの相対パス (symlink を張る単位)
    /// e.g. [".config/nvim", ".gitconfig"]
    pub dotfiles: Vec<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub required_commands: Vec<String>,
}

/// dotfiles エントリからモジュール内のソースパスを導出する
/// e.g. ".config/nvim" -> "dotfiles/.config/nvim"
pub fn dotfile_source(entry: &str) -> String {
    format!("dotfiles/{}", entry)
}

/// dotfiles エントリからターゲットの絶対パスを導出する
/// e.g. ".config/nvim" -> /Users/xxx/.config/nvim
pub fn dotfile_target(entry: &str) -> Result<PathBuf> {
    let home = dirs::home_dir().context("ホームディレクトリを取得できません")?;
    Ok(home.join(entry))
}

pub fn module_manifest_path(module_name: &str) -> PathBuf {
    Path::new("modules").join(module_name).join("manifest.toml")
}

pub fn load_module_manifest(module_name: &str) -> Result<ModuleManifest> {
    let path = module_manifest_path(module_name);
    load_module_manifest_from(&path, module_name)
}

pub fn load_module_manifest_from(path: &Path, module_name: &str) -> Result<ModuleManifest> {
    let content = std::fs::read_to_string(path)
        .map_err(|_| WagayaError::ModuleNotFound(module_name.to_string()))?;
    let manifest: ModuleManifest =
        toml::from_str(&content).map_err(|e| WagayaError::ManifestParseError {
            module: module_name.to_string(),
            detail: e.to_string(),
        })?;
    Ok(manifest)
}

/// module_name からモジュールのディレクトリパスを返す
pub fn module_dir(module_name: &str) -> PathBuf {
    Path::new("modules").join(module_name)
}

/// module manifest を保存する
pub fn save_module_manifest(module_name: &str, manifest: &ModuleManifest) -> Result<()> {
    let path = module_manifest_path(module_name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let toml_str = toml::to_string_pretty(manifest)?;
    std::fs::write(&path, toml_str)?;
    Ok(())
}

/// wagaya.toml を保存する
pub fn save_root_config(config: &RootConfig) -> Result<()> {
    let toml_str = toml::to_string_pretty(config)?;
    std::fs::write("wagaya.toml", toml_str)?;
    Ok(())
}

/// 依存関係を解決し、トポロジカルソートされたモジュール一覧を返す
pub fn resolve_dependencies(modules: &[String]) -> Result<Vec<String>> {
    use std::collections::{HashMap, HashSet, VecDeque};

    // Load all manifests
    let mut manifests: HashMap<String, ModuleManifest> = HashMap::new();
    let mut to_load: VecDeque<String> = modules.iter().cloned().collect();
    let mut seen: HashSet<String> = modules.iter().cloned().collect();

    while let Some(name) = to_load.pop_front() {
        let manifest = load_module_manifest(&name)?;
        for dep in &manifest.depends {
            if seen.insert(dep.clone()) {
                to_load.push_back(dep.clone());
            }
        }
        manifests.insert(name, manifest);
    }

    // Topological sort (Kahn's algorithm)
    let all_modules: Vec<String> = manifests.keys().cloned().collect();
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    for m in &all_modules {
        in_degree.entry(m.clone()).or_insert(0);
        for dep in &manifests[m].depends {
            // dep が all_modules にいない場合はスキップ（既にロード済み）
            if manifests.contains_key(dep) {
                in_degree
                    .entry(m.clone())
                    .and_modify(|d| *d += 1)
                    .or_insert(1);
            }
        }
    }

    let mut queue: VecDeque<String> = all_modules
        .iter()
        .filter(|m| *in_degree.get(*m).unwrap_or(&0) == 0)
        .cloned()
        .collect();

    let mut sorted = Vec::new();
    while let Some(m) = queue.pop_front() {
        sorted.push(m.clone());
        // m に依存しているモジュールの in_degree を減らす
        for (other, manifest) in &manifests {
            if manifest.depends.contains(&m) {
                if let Some(deg) = in_degree.get_mut(other) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(other.clone());
                    }
                }
            }
        }
    }

    if sorted.len() != all_modules.len() {
        anyhow::bail!("モジュール間に循環依存があります");
    }

    Ok(sorted)
}

// ============================================================
// Tests
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_root_config() {
        let toml_str = r#"
modules = ["zsh", "git", "nvim/core", "nvim/lsp"]
"#;
        let config: RootConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.modules, vec!["zsh", "git", "nvim/core", "nvim/lsp"]);
    }

    #[test]
    fn test_parse_root_config_empty() {
        let toml_str = r#"modules = []"#;
        let config: RootConfig = toml::from_str(toml_str).unwrap();
        assert!(config.modules.is_empty());
    }

    #[test]
    fn test_parse_module_manifest() {
        let toml_str = r#"
name = "nvim/lsp"

dotfiles = [".config/nvim/lua/lsp.lua"]

depends = ["nvim/core"]

required_commands = ["nvim", "git", "rg", "fd", "node"]
"#;
        let manifest: ModuleManifest = toml::from_str(toml_str).unwrap();
        assert_eq!(manifest.name, "nvim/lsp");
        assert_eq!(manifest.dotfiles, vec![".config/nvim/lua/lsp.lua"]);
        assert_eq!(manifest.depends, vec!["nvim/core"]);
        assert_eq!(
            manifest.required_commands,
            vec!["nvim", "git", "rg", "fd", "node"]
        );
    }

    #[test]
    fn test_parse_module_manifest_minimal() {
        let toml_str = r#"
name = "git"
dotfiles = [".gitconfig"]
"#;
        let manifest: ModuleManifest = toml::from_str(toml_str).unwrap();
        assert_eq!(manifest.name, "git");
        assert_eq!(manifest.dotfiles, vec![".gitconfig"]);
        assert!(manifest.depends.is_empty());
        assert!(manifest.required_commands.is_empty());
    }

    #[test]
    fn test_dotfile_source() {
        assert_eq!(dotfile_source(".config/nvim"), "dotfiles/.config/nvim");
        assert_eq!(dotfile_source(".gitconfig"), "dotfiles/.gitconfig");
    }

    #[test]
    fn test_dotfile_target() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(
            dotfile_target(".config/nvim").unwrap(),
            home.join(".config/nvim")
        );
    }

    #[test]
    fn test_module_manifest_path() {
        assert_eq!(
            module_manifest_path("nvim/lsp"),
            PathBuf::from("modules/nvim/lsp/manifest.toml")
        );
        assert_eq!(
            module_manifest_path("git"),
            PathBuf::from("modules/git/manifest.toml")
        );
    }

    #[test]
    fn test_env_name_from_branch() {
        // テスト用: branch名からenv名を取り出すロジック
        let branch = "env/macbook";
        let env_name = branch.strip_prefix("env/").unwrap();
        assert_eq!(env_name, "macbook");
    }
}

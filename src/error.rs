use std::fmt;

#[derive(Debug)]
pub enum WagayaError {
    NotGitRepo,
    NotEnvBranch(String),
    ConfigNotFound(String),
    ModuleNotFound(String),
    ManifestParseError { module: String, detail: String },
    GitError(String),
    PromoteNotFound(String),
    DuplicateApply(String),
    PatchApplyFailed(String),
    CommandNotFound(Vec<String>),
    InvalidTargetPath(String),
}

impl fmt::Display for WagayaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotGitRepo => write!(f, "Git リポジトリではありません"),
            Self::NotEnvBranch(branch) => {
                write!(f, "現在のブランチ '{}' は env/* 形式ではありません", branch)
            }
            Self::ConfigNotFound(path) => {
                write!(f, "設定ファイルが見つかりません: {}", path)
            }
            Self::ModuleNotFound(name) => {
                write!(f, "モジュールが見つかりません: {}", name)
            }
            Self::ManifestParseError { module, detail } => {
                write!(
                    f,
                    "モジュール '{}' の manifest.toml の解析に失敗しました: {}",
                    module, detail
                )
            }
            Self::GitError(msg) => write!(f, "Git エラー: {}", msg),
            Self::PromoteNotFound(id) => {
                write!(f, "promote object が見つかりません: {}", id)
            }
            Self::DuplicateApply(id) => {
                write!(f, "promote '{}' は既に適用済みです", id)
            }
            Self::PatchApplyFailed(msg) => {
                write!(f, "パッチの適用に失敗しました: {}", msg)
            }
            Self::CommandNotFound(cmds) => {
                write!(f, "以下のコマンドが見つかりません: {}", cmds.join(", "))
            }
            Self::InvalidTargetPath(path) => {
                write!(f, "不正なターゲットパス: {}", path)
            }
        }
    }
}

impl std::error::Error for WagayaError {}

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wagaya", about = "dotfiles 管理用 CLI ツール")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// リポジトリを初期化する
    Init {
        /// 最初の環境名 (env/ プレフィックスは省略可)
        env: String,
        /// 既存のリモートリポジトリからクローンする
        #[arg(long)]
        repo: Option<String>,
    },
    /// 環境管理
    Env {
        #[command(subcommand)]
        command: EnvCommands,
    },
    /// モジュールを展開する
    Deploy {
        /// 実際には展開せず計画のみ表示
        #[arg(long)]
        dry_run: bool,
    },
    /// 不足コマンドを診断する
    Doctor,
    /// promote object の管理
    Promote {
        #[command(subcommand)]
        command: PromoteCommands,
    },
    /// promote object を現在の環境に適用する
    Apply {
        /// promote ID
        promote_id: String,
    },
    /// 既存ファイルをモジュールに追加し、元の場所にシンボリックリンクを張る
    Add {
        /// 追加するファイルのパス
        file: String,
        /// 追加先のモジュール名
        #[arg(long)]
        module: String,
    },
    /// deploy 対象モジュールの管理
    Module {
        #[command(subcommand)]
        command: ModuleCommands,
    },
    /// 現在の環境の概要を表示する
    Status,
}

#[derive(Subcommand)]
pub enum ModuleCommands {
    /// モジュールを deploy 対象に追加する
    Add {
        /// モジュール名 (複数指定可)
        #[arg(required = true, num_args = 1..)]
        names: Vec<String>,
    },
    /// モジュールを deploy 対象から除外する
    Remove {
        /// モジュール名 (複数指定可)
        #[arg(required = true, num_args = 1..)]
        names: Vec<String>,
    },
    /// モジュール一覧を表示する
    List,
}

#[derive(Subcommand)]
pub enum PromoteCommands {
    /// promote object を作成する
    Create {
        /// ソース環境名 (env/ プレフィックスは省略可)
        #[arg(long)]
        from: String,
        /// 対象モジュール
        #[arg(long)]
        module: Option<String>,
        /// 対象コミット
        #[arg(long)]
        commit: Option<String>,
        /// コミット範囲 (a..b)
        #[arg(long)]
        range: Option<String>,
    },
    /// promote object 一覧を表示する
    List {
        /// モジュールでフィルタ
        #[arg(long)]
        module: Option<String>,
        /// ソース環境でフィルタ (env/ プレフィックスは省略可)
        #[arg(long)]
        from: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum EnvCommands {
    /// 現在の環境を表示する
    Current,
    /// 新しい環境を作成する
    New {
        /// 新しい環境名 (env/ プレフィックスは省略可)
        name: String,
        /// ベースとなる環境名 (省略時は現在の HEAD から作成, env/ プレフィックスは省略可)
        #[arg(long)]
        from: Option<String>,
        /// 対話的にモジュールを選択する
        #[arg(long)]
        interactive: bool,
        /// 含めるモジュール (複数指定可)
        #[arg(long = "module", num_args = 1)]
        modules: Option<Vec<String>>,
    },
}

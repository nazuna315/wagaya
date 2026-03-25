use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wagaya", about = "dotfiles 管理用 CLI ツール")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// リポジトリを新規作成する
    New {
        /// 環境名 (env/ プレフィックスは省略可)
        env: String,
    },
    /// リモートリポジトリからクローンして環境を作成する
    Init {
        /// 環境名 (env/ プレフィックスは省略可)
        env: String,
        /// リモートリポジトリの URL
        #[arg(long)]
        remote: String,
        /// コピー元の環境名 (env/ プレフィックスは省略可)
        #[arg(long)]
        from: String,
    },
    /// 環境の管理
    Env {
        #[command(subcommand)]
        command: Option<EnvCommands>,
    },
    /// リポジトリのパスを表示する
    Home,
    /// モジュールを展開する
    Deploy {
        /// 実際には展開せず計画のみ表示
        #[arg(long)]
        dry_run: bool,
    },
    /// 不足コマンドを診断する
    Doctor,
    /// patch object の管理
    Patch {
        #[command(subcommand)]
        command: PatchCommands,
    },
    /// ファイル/ディレクトリを管理対象に追加し、元の場所にシンボリックリンクを張る
    Manage {
        /// 追加するファイルのパス
        file: String,
        /// 追加先のモジュール名
        #[arg(long)]
        module: String,
    },
    /// 管理対象からファイル/ディレクトリを除外し、元の場所に実体を復元する
    Unmanage {
        /// 除外するパス (ホームからの相対パス or 絶対パス)
        file: String,
        /// 対象モジュール名
        #[arg(long)]
        module: String,
        /// 元の場所に復元せず削除する
        #[arg(long)]
        delete: bool,
    },
    /// deploy 対象モジュールの管理
    Module {
        #[command(subcommand)]
        command: ModuleCommands,
    },
}

#[derive(Subcommand)]
pub enum ModuleCommands {
    /// モジュールを deploy 対象にする
    Use {
        /// モジュール名 (複数指定可)
        #[arg(required = true, num_args = 1..)]
        names: Vec<String>,
    },
    /// モジュールを deploy 対象から外す
    Unuse {
        /// モジュール名 (複数指定可)
        #[arg(required = true, num_args = 1..)]
        names: Vec<String>,
    },
    /// モジュール一覧を表示する
    List,
}

#[derive(Subcommand)]
pub enum EnvCommands {
    /// 環境の一覧を表示する
    List,
}

#[derive(Subcommand)]
pub enum PatchCommands {
    /// patch object を作成する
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
    /// patch を現在の環境に適用する
    Apply {
        /// patch ID
        patch_id: String,
    },
    /// patch object 一覧を表示する
    List {
        /// モジュールでフィルタ
        #[arg(long)]
        module: Option<String>,
        /// ソース環境でフィルタ (env/ プレフィックスは省略可)
        #[arg(long)]
        from: Option<String>,
    },
}

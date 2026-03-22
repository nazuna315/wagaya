# wagaya

dotfiles 管理用 CLI ツール。複数環境の dotfiles を Git ベースで管理し、環境ごとに独立して進化させつつ、価値のある変更だけを shared promote object として昇格・共有できる。

## コンセプト: branch-per-env モデル

- 中央の `main` ブランチは使わない
- 各環境は `env/<name>` ブランチが長寿命の正本
- 各 env branch では普通に commit / push する
- 共有したい変更は **promote object** として昇格させる
- 他の環境は promote object を **adopt** して取り込む

```
env/macbook  ──●──●──●──●──  (通常の作業)
                        │
                   promote (特定の変更を抽出)
                        │
                        ▼
              refs/wagaya/promotes/<id>
                        │
                   adopt (別の環境に適用)
                        │
                        ▼
env/work-linux ──●──●──●──●──
```

## 設定ファイル

### wagaya.toml (root 設定)

各 env branch のルートに置く。この環境で deploy 対象とするモジュール一覧を定義する。

```toml
modules = [
  "zsh",
  "git",
  "nvim/core",
  "nvim/lsp",
]
```

### modules/**/manifest.toml (モジュール定義)

各モジュールの deploy 対象ファイル、依存関係、必要コマンドを定義する。

```toml
name = "nvim/lsp"

files = [
  { source = "files/lua/lsp.lua", target = "~/.config/nvim/lua/lsp.lua", mode = "symlink" }
]

depends = ["nvim/core"]

required_commands = ["nvim", "git", "rg", "fd", "node"]
```

- `source`: モジュールディレクトリからの相対パス
- `target`: 展開先パス (`~` はホームディレクトリに展開)
- `mode`: `"symlink"` または `"copy"`
- `depends`: 依存モジュール (トポロジカルソートで先に deploy)
- `required_commands`: PATH 上に必要なコマンド

## セットアップ

### リポジトリの場所

wagaya はリポジトリを固定のパスで管理する。デフォルトは `~/.local/share/wagaya`。

`WAGAYA_DIR` 環境変数でオーバーライド可能:

```bash
export WAGAYA_DIR=~/dotfiles
```

すべてのコマンド（`init` 以外）は自動的にこのリポジトリ内で実行される。どのディレクトリからでも `wagaya` コマンドを利用できる。

### `wagaya init`

リポジトリを初期化し、最初の環境ブランチを作成する。

```bash
# 新規作成
wagaya init macbook

# 既存のリモートリポジトリからクローン
wagaya init macbook --repo git@github.com:user/dotfiles.git
```

環境名の `env/` プレフィックスは全コマンド共通で省略可能（自動で付与される）。

## CLI コマンド

### `wagaya env current`

現在の環境名を表示する。

```bash
$ wagaya env current
macbook
```

### `wagaya env new`

新しい環境ブランチを作成する。`--from` を省略すると現在の HEAD から作成される。

```bash
# 現在の HEAD から新規作成
wagaya env new new-laptop

# 既存の環境から作成
wagaya env new new-laptop --from macbook

# 対話的にモジュールを選択
wagaya env new new-laptop --from macbook --interactive

# 特定のモジュールを指定
wagaya env new new-laptop --from macbook --module zsh --module git
```

### `wagaya add`

既存のファイルやディレクトリをモジュールに取り込み、元の場所にシンボリックリンクを張る。モジュールが存在しなければ自動作成される。

```bash
# ファイルを追加
wagaya add ~/.gitconfig --module git

# ディレクトリごと追加 (後から追加されたファイルも自動的に管理下に入る)
wagaya add ~/.config/nvim --module nvim/core
```

動作:
1. ファイルまたはディレクトリを `modules/<module>/files/` 以下にコピー（ホームからの相対パスを保持）
2. manifest.toml にエントリを追加（モジュールが未作成なら新規作成）
3. wagaya.toml にモジュールを追加（未登録なら）
4. 元のパスを削除し、リポジトリ内へのシンボリックリンクに張り替え

配置例:
```
wagaya add ~/.gitconfig --module git
  → modules/git/files/.gitconfig

wagaya add ~/.config/nvim --module nvim/core
  → modules/nvim/core/files/.config/nvim/
```

### `wagaya module`

deploy 対象モジュールの管理。`wagaya.toml` を直接編集する必要はない。

```bash
# モジュールを deploy 対象に追加
wagaya module add git nvim/core

# モジュールを deploy 対象から除外
wagaya module remove nvim/lsp

# モジュール一覧を表示 (* = deploy 対象)
wagaya module list
```

`module list` は `modules/` ディレクトリ内の全モジュールを探索し、deploy 対象かどうかを表示する。

### `wagaya deploy`

現在の環境の `wagaya.toml` に定義されたモジュールを展開する。

```bash
wagaya deploy          # 実行
wagaya deploy --dry-run  # 計画のみ表示
```

動作:
1. 依存関係を解決してトポロジカルソート
2. 各モジュールの `required_commands` を確認 (不足は警告)
3. ファイルを symlink/copy で展開

安全性:
- 既存の通常ファイルは上書きしない (手動削除が必要)
- 既存のシンボリックリンクは正しいリンク先なら維持、異なれば更新

### `wagaya doctor`

現在の環境のモジュールが必要とするコマンドを診断する。

```bash
$ wagaya doctor
✓ 検出済みコマンド:
  - git
  - nvim

✗ 不足コマンド:
  - fd (required by: nvim/lsp)
  - node (required by: nvim/lsp)
```

### `wagaya promote`

promote object の作成と一覧表示。

#### `wagaya promote create`

任意の環境の push 済み履歴から promote object を作成する。

```bash
# モジュール単位で promote
wagaya promote create --from macbook --module nvim/lsp

# 特定のコミットを promote
wagaya promote create --from macbook --commit abc1234

# コミット範囲を promote
wagaya promote create --from macbook --range abc1234..def5678 --module nvim/lsp
```

promote object は `refs/wagaya/promotes/<id>` に custom ref として保存される。

#### `wagaya promote list`

promote object の一覧を表示する。

```bash
wagaya promote list                     # 全一覧
wagaya promote list --module nvim/lsp   # モジュールでフィルタ
wagaya promote list --from macbook      # ソース環境でフィルタ
```

### `wagaya adopt`

promote object を現在の環境に採用する。

```bash
wagaya adopt <promote_id>
```

動作:
1. promote object から base (B0) と promoted commit (P) を取得
2. `diff(B0, P)` を現在の環境の HEAD に適用
3. adopt commit を作成 (トレーラー付き)

重複防止: 同じ promote_id は二重に adopt できない。

### `wagaya status`

現在の環境の概要を表示する。

```bash
$ wagaya status
環境: macbook
リポジトリ: /Users/you/.local/share/wagaya
モジュール数: 4
  - zsh
  - git
  - nvim/core
  - nvim/lsp
```

## リポジトリ構造

```
~/.local/share/wagaya/  # WAGAYA_DIR でオーバーライド可能
  wagaya.toml           # env branch のモジュール一覧
  modules/
    nvim/
      core/
        manifest.toml
        files/...
      lsp/
        manifest.toml
        files/...
    git/
      manifest.toml
      files/...
    zsh/
      manifest.toml
      files/...
```

## required_commands

- `manifest.toml` の `required_commands` は PATH 上のコマンド存在を確認するだけ
- 自動インストールは行わない
- `deploy` 時: 対象モジュールの不足コマンドを警告表示
- `doctor` 時: 全モジュールの不足コマンドを集約表示

## 今後の拡張候補

- `--continue` / `--abort` による adopt のコンフリクト解決
- TUI ベースの対話的モジュール選択
- `promote` の push / fetch (`git push origin refs/wagaya/promotes/*`)
- overlay 機能 (環境固有の上書きレイヤー)
- status / diff の充実 (deploy 済みファイルの差分表示)
- GitBackend trait による git2 への差し替え
- Windows 対応の強化

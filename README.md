# wagaya

dotfiles 管理用 CLI ツール。複数環境の dotfiles を Git ベースで管理し、環境ごとに独立して進化させつつ、価値のある変更だけを shared patch object として昇格・共有できる。

## コンセプト: branch-per-env モデル

- 中央の `main` ブランチは使わない
- 各環境は `env/<name>` ブランチが長寿命の正本
- 各 env branch では普通に commit / push する
- 共有したい変更は **patch object** として昇格させる
- 他の環境は patch object を **apply** して取り込む

```
env/macbook  ──●──●──●──●──  (通常の作業)
                        │
                   patch (特定の変更を抽出)
                        │
                        ▼
              refs/wagaya/patches/<id>
                        │
                   apply (別の環境に適用)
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

各モジュールの deploy 対象、依存関係、必要コマンドを定義する。

```toml
# nvim/lsp

dotfiles = [".config/nvim/lua/lsp.lua"]

depends = ["nvim/core"]

required_commands = ["nvim", "git", "rg", "fd", "node"]
```

- `dotfiles`: ホームディレクトリからの相対パス (symlink を張る単位)
  - ソースパスは `dotfiles/<エントリ>` から自動導出
  - ターゲットパスは `~/<エントリ>` から自動導出
- `depends`: 依存モジュール (トポロジカルソートで先に deploy)
- `required_commands`: PATH 上に必要なコマンド

## セットアップ

### リポジトリの場所

wagaya はリポジトリを固定のパスで管理する。

パスの優先順位:
1. `WAGAYA_DIR` 環境変数
2. `$XDG_DATA_HOME/wagaya`
3. `~/.local/share/wagaya` (デフォルト)

`WAGAYA_DIR` でオーバーライドする例:

```bash
export WAGAYA_DIR=~/dotfiles
```

すべてのコマンド（`new` / `init` 以外）は自動的にこのリポジトリ内で実行される。どのディレクトリからでも `wagaya` コマンドを利用できる。

### `wagaya new`

リポジトリを新規作成し、環境ブランチを作成する。

```bash
wagaya new macbook
```

### `wagaya init`

リモートリポジトリからクローンし、既存の環境をベースに新しい環境ブランチを作成する。

```bash
wagaya init macbook --remote git@github.com:user/dotfiles.git --from work-linux
```

環境名の `env/` プレフィックスは全コマンド共通で省略可能（自動で付与される）。

## CLI コマンド

### `wagaya home`

リポジトリのパスを表示する。

```bash
$ wagaya home
/Users/you/.local/share/wagaya
```

### `wagaya env`

現在の環境名を表示する。

```bash
$ wagaya env
macbook
```

#### `wagaya env list`

環境ブランチの一覧を表示する。現在の環境には `*` マークが付く。

```bash
$ wagaya env list
* macbook
  work-linux
```

### `wagaya manage`

既存のファイルやディレクトリを管理対象に追加し、元の場所にシンボリックリンクを張る。モジュールが存在しなければ自動作成される。

```bash
# ファイルを管理対象に追加
wagaya manage ~/.gitconfig --module git

# ディレクトリごと追加 (後から追加されたファイルも自動的に管理下に入る)
wagaya manage ~/.config/nvim --module nvim/core
```

動作:
1. ファイルまたはディレクトリを `modules/<module>/dotfiles/` 以下にコピー（ホームからの相対パスを保持）
2. manifest.toml にエントリを追加（モジュールが未作成なら新規作成）
3. wagaya.toml にモジュールを追加（未登録なら）
4. 元のパスを削除し、リポジトリ内へのシンボリックリンクに張り替え

配置例:
```
wagaya manage ~/.gitconfig --module git
  → modules/git/dotfiles/.gitconfig

wagaya manage ~/.config/nvim --module nvim/core
  → modules/nvim/core/dotfiles/.config/nvim/
```

### `wagaya unmanage`

`manage` の逆操作。管理対象からファイル/ディレクトリを除外し、シンボリックリンクを削除して元の場所に実体を復元する。

```bash
# 管理を解除し、元の場所に実体を復元
wagaya unmanage ~/.gitconfig --module git

# 管理を解除し、元の場所にも復元せず削除
wagaya unmanage ~/.gitconfig --module git --delete
```

動作:
1. シンボリックリンクを削除し、リポジトリ内の実体を元の場所にコピー（`--delete` 時は復元しない）
2. リポジトリ内のソースを削除
3. manifest.toml からエントリを除去
4. モジュールの dotfiles が空になった場合、モジュールディレクトリを削除し wagaya.toml からも除外

### `wagaya module`

deploy 対象モジュールの管理。`wagaya.toml` を直接編集する必要はない。

```bash
# モジュールを deploy 対象にする
wagaya module use git nvim/core

# モジュールを deploy 対象から外す
wagaya module unuse nvim/lsp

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
3. ファイルを symlink で展開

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

### `wagaya patch`

patch の作成・一覧・適用。

#### `wagaya patch create`

任意の環境の push 済み履歴から patch object を作成する。

```bash
# モジュール単位で patch
wagaya patch create --from macbook --module nvim/lsp

# 特定のコミットを patch
wagaya patch create --from macbook --commit abc1234

# コミット範囲を patch
wagaya patch create --from macbook --range abc1234..def5678 --module nvim/lsp
```

patch object は `refs/wagaya/patches/<id>` に custom ref として保存される。

#### `wagaya patch list`

patch object の一覧を表示する。

```bash
wagaya patch list                     # 全一覧
wagaya patch list --module nvim/lsp   # モジュールでフィルタ
wagaya patch list --from macbook      # ソース環境でフィルタ
```

#### `wagaya patch apply`

patch を現在の環境に適用する。

```bash
wagaya patch apply <patch_id>
```

動作:
1. patch object から base (B0) と patched commit (P) を取得
2. `diff(B0, P)` を現在の環境の HEAD に適用
3. apply commit を作成 (トレーラー付き)

重複防止: 同じ patch_id は二重に apply できない。


## リポジトリ構造

```
~/.local/share/wagaya/  # WAGAYA_DIR でオーバーライド可能
  wagaya.toml           # env branch のモジュール一覧
  modules/
    nvim/
      core/
        manifest.toml
        dotfiles/...
      lsp/
        manifest.toml
        dotfiles/...
    git/
      manifest.toml
      dotfiles/...
    zsh/
      manifest.toml
      dotfiles/...
```

## required_commands

- `manifest.toml` の `required_commands` は PATH 上のコマンド存在を確認するだけ
- 自動インストールは行わない
- `deploy` 時: 対象モジュールの不足コマンドを警告表示
- `doctor` 時: 全モジュールの不足コマンドを集約表示

## 未実装: `wagaya sync`

リポジトリの変更を commit + push するコマンド。

### `wagaya sync`

```bash
wagaya sync                    # 変更があれば commit + push
wagaya sync -m "update zsh"   # コミットメッセージを指定
```

### `wagaya sync --check`

未コミットの変更があるかどうかを確認する。変更がなければ終了コード 0、あれば 1 を返す。

```bash
wagaya sync --check && echo "clean" || echo "changed"
```

### `wagaya shell-init`

シェルに wagaya の変更通知を統合する。`.zshrc` に一行追加するだけでセットアップできる。

```bash
# .zshrc に追加
eval "$(wagaya shell-init zsh)"
```

動作:
- `precmd` フックを登録し、一定間隔（例: 5分）ごとに `wagaya sync --check` を実行
- 結果を環境変数 `WAGAYA_CHANGED` にセット (`"1"` = 未コミット変更あり, `"0"` = クリーン)
- プロンプトへの表示はユーザーが自由に組み立てる

プロンプトでの利用例:

```bash
# 素の zsh
PROMPT='%~ $([ "$WAGAYA_CHANGED" = "1" ] && echo "[wagaya!]") $ '
```

```toml
# starship
[custom.wagaya]
when = '[ "$WAGAYA_CHANGED" = "1" ]'
symbol = "🏠"
format = "[$symbol]($style) "
```

## 今後の拡張候補

- `--continue` / `--abort` による apply のコンフリクト解決
- TUI ベースの対話的モジュール選択
- `patch` の push / fetch (`git push origin refs/wagaya/patches/*`)
- overlay 機能 (環境固有の上書きレイヤー)
- status / diff の充実 (deploy 済みファイルの差分表示)
- GitBackend trait による git2 への差し替え
- Windows 対応の強化

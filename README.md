# GitHub Issues Triage

![重要度順に並んだ Issue 一覧](docs/images/gh-issues-triage-screenshot.png)

GitHub リポジトリの Issues を見比べ、重要度の高い課題を探すツールです。プルリクエストは除外します。

リポジトリを指定すると、作成日時が新しい Issue を最大 100 件取得します。TypeSafe AI Jev に番号・タイトル・本文を送り、重要度、仕様整理に必要な情報がそろっているか、ブランチ名の分類を判定します。

| やりたいこと | コマンド |
| --- | --- |
| 閲覧できるリポジトリの Open Issue をまとめて表示する | `gh-issues-triage` |
| Open Issue 一覧表示 | `gh-issues-triage owner/repo` |
| 重要度の高い課題を1件取得する | `gh-issues-triage next owner/repo --format json` |
| Todo の課題を一覧表示する | `gh-issues-triage owner/repo --status todo` |
| Backlog で重要度の高い課題を1件取得する | `gh-issues-triage next owner/repo --format json --status backlog` |
| ヘルプを表示する | `gh-issues-triage -h` または `gh-issues-triage next -h` |

引数なしの場合は、GitHub App で閲覧できるリポジトリから、更新日時が新しい Open Issue を全体で最大 100 件表示します。端末では、Issue 行を左クリックすると対象リポジトリの一覧が開きます。集約一覧の表示に TypeSafe API キーやローカルリポジトリの設定は不要です。遷移先では、リポジトリを指定して起動した場合と同じ設定を使います。

端末では集約一覧を画面幅に合わせ、マウスを重ねた Issue 行を強調します。リポジトリ一覧の最下行で SEARCH の右隣にある `BACK` をクリックすると、集約一覧の元の位置に戻ります。
集約一覧の左下にある `HELP` でヘルプを開き、`QUIT` で終了できます。

`--status` には `backlog`、`todo`、`in-progress`、`in-review` を指定できます。指定すると、その GitHub ステータスの Open Issue を最大 100 件取得して判定します。

## 構成

![構成図](docs/images/gh-issues-triage-architecture.png)

## インストール

Apple Silicon Mac 用（`macos-aarch64`）、ARM64 Linux 用（`linux-aarch64`）、x86_64 Debian 12 用（`linux-x86_64`）のバイナリを配布しています。該当するアーカイブを展開し、中の `gh-issues-triage` を `PATH` の通ったディレクトリに置きます。[GitHub Releases](https://github.com/tkumata/gh-issues-triage/releases)

ソースからインストールする場合は、Rust 1.100 以上、Pandoc、GNU groff が必要です。Pandoc と GNU groff はアプリ内ヘルプをビルドするときに使います。

macOS では `brew install pandoc groff`、Debian や Ubuntu では `apt install pandoc groff` で用意できます。配布済みバイナリは両ツールなしで動作します。このリポジトリのディレクトリで次を実行します。

```sh
make install
```

## 初回設定と起動

1. GitHub App の設定で `Enable Device Flow` を有効にし、リポジトリ権限の `Issues` に読み取り権限を設定します。非公開リポジトリを使う場合は、対象リポジトリに App をインストールし、そのリポジトリを閲覧できるアカウントで認証します。[GitHub App の設定](https://docs.github.com/en/apps/maintaining-github-apps/modifying-a-github-app-registration)・[ユーザーとしての認証](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/authenticating-with-a-github-app-on-behalf-of-a-user)
2. GitHub App の Client ID と TypeSafe の API キーを環境変数に設定します。`owner/repo` は対象の「ユーザー名または組織名/リポジトリ名」に置き換えます。

   ```sh
   export GITHUB_CLIENT_ID='<GitHub App の Client ID>'
   export TYPESAFE_API_KEY='<TypeSafe の API キー>'
   gh-issues-triage owner/repo
   ```

3. 認証案内が表示されたら、ブラウザで表示された URL を開き、コードを入力します。認証が完了すると Issue の取得が始まります。

GitHub のトークンは macOS のキーチェーンまたは Linux の Secret Service に保存されます。アクセストークンの失効時は、保存済みのリフレッシュトークンで更新します。再認証を求められたら、表示された URL とコードを使います。

## 一覧から重要度の高い課題を探す

一覧は重要度の高い順に表示されます。探すときは、`Ready` 列を確認します。

| Ready | 判定の意味 |
| --- | --- |
| `Yes` | 求める動作や起きている問題が具体的で、仕様整理を始められる |
| `Needs information` | 要望の中心となる動作や条件が不明で、追加説明が必要 |
| `Needs investigation` | 仕様を整理する前に事実を調べる必要がある |

課題を探すには、以下の操作で絞り込みが可能です。

| 操作 | 動作 |
| --- | --- |
| Issue の行をクリック | 本文とブランチ名の候補を表示 |
| 重要度・番号・Author・日付の見出しをクリック | その列で並べ替え。同じ見出しをもう一度押すと順序を反転 |
| `SEARCH` または `s` | 検索欄を開く |
| マウスホイール | 一覧や本文をスクロール |
| `HELP` または `h` | ヘルプを表示 |
| `QUIT` または `q` | 終了 |

検索語を入力し、`Search` をクリックします。空白で区切った語がすべてタイトルまたは本文に含まれる Issue を、取得済みの一覧から表示します。空欄で検索すると絞り込みを解除します。本文やヘルプから一覧に戻るには `Close` をクリックします。

### Issue からローカルブランチを作る

ローカルにクローンしたリポジトリの親ディレクトリを、既存の絶対パスで設定します。例えば、`owner/repo` のクローンが `/path/to/dev_dir/repo` にある場合は、次のように設定します。

```sh
gh-issues-triage config set-root /path/to/dev_dir
```

一覧で Issue を開き、`Create branch` をクリックします。ローカルの `main` から `fix/issue-42` のようなブランチを作って切り替えます。同名ブランチがある場合はエラーを表示します。

## 重要度の高い課題を JSON で1件取得する

```sh
gh-issues-triage next owner/repo --format json
```

一覧と同じ取得範囲から、`Ready` が `Yes` で最も重要度が高い Issue を返します。同点の場合は、GitHub から取得した順序を優先します。

```json
{"repository":"owner/repo","number":42,"title":"保存処理の修正","body":"保存ボタンを押すとエラーが出る。","score":3.6,"readiness":"Yes","branch_name":"fix/issue-42"}
```

標準出力は1行の JSON です。条件に合う課題がなければ `null` を出力して正常終了します。認証案内とエラーは標準エラー出力に表示し、終了コードは引数の誤りで `2`、処理の失敗で `1` です。`branch_name` は名前の候補です。このコマンドはプロジェクトルートの設定を使わずに実行できます。

## 関連資料

- [要求定義](docs/current/REQUIREMENTS.md)
- [仕様](docs/current/SPECIFICATIONS.md)
- [設計](docs/current/DESIGN.md)
- [構成図](docs/images/gh-issues-triage-architecture.png)

## Issue の書き方のコツ

- 機能の要望では、何をできるようにしたいかを具体的に書きます。例えば「一覧を CSV に出力したい」の場合、CSV の列などは仕様整理の段階で決めればいいものなので書かなくて問題ないです。「一覧」を「CSV」に「出力」すると明確になっているので、Ready が Yes になります。
- 不具合の報告では、何をしたときに何が起きたかを書きます。例えば「タイトル画面で xxx を選択すると、xxx を表示して操作不能になる」など。

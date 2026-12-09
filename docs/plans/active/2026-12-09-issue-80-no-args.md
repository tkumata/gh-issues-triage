# Issue #80 引数なしで Issue を一覧表示する

## Status

- Phase: verified
- Approval: TypeSafe AI Jev 1.14.0。一覧要件 0.98、CLI 要件 0.87、一覧検証 0.81、CLI 検証 0.90。

## Goal

ユーザがリポジトリ名を入力せず、複数リポジトリの Open Issue を確認できるようにする。

## Scope

- 引数なしの起動、複数リポジトリの一覧、CLI ヘルプ。
- 関連する現行文書と回帰検証。

## Non-goals

- 集約一覧での検索、ソート操作、ブランチ作成、Jev によるトリアージ。
- リポジトリを指定した既存の一覧と `next` の動作変更。

## Required Behavior

- CLI は引数なしで、取得した Open Issue をリポジトリごとに標準出力へ表示する。
- 対象は GitHub App のユーザトークンで閲覧できるリポジトリとする。
- CLI は `GET /issues` を `filter=all`、`state=open`、更新日時の降順で取得する。
- CLI は Pull Request を除外し、更新日時が新しい Open Issue から全体で最大 100 件を表示する。
- グループは各リポジトリの最も新しい更新順とする。グループ内は更新日時の降順とする。
- 列順は `Repository`、`Issue`、`Title`、`Status`、`Updated` とする。
- 一覧は Issue 番号を `#番号` で表示し、リポジトリの間に区切り線を表示する。
- 一覧は `updated_at` を日本標準時に変換し、`YYYY-MM-DD` 形式で表示する。
- 一覧は `Backlog`、`Todo`、`In progress`、`In review` を表示する。
- 一覧は `Status` が未設定または未知の値の場合、セルを空欄にする。
- 一覧は端末の操作を待たず終了し、標準出力をリダイレクトできる。
- CLI は既存の GitHub の認証処理を使う。設定済みのプロジェクトルートは不要とする。
- CLI は指定された4形式のヘルプを標準出力に表示し、終了コード `0` を返す。
- CLI は `next` の実行に引き続き `<owner>/<repo>` を要求する。
- `next` はリポジトリ名を省いた場合、標準エラー出力に理由を表示し、終了コード `2` を返す。

## Tasks

### Task 1: 引数なしの一覧を追加する

- Objective: 複数リポジトリの Open Issue を一つの表に表示する。
- Scope: CLI の分岐、GitHub の取得処理、一覧の描画、現行文書。
- Acceptance Criteria: 複数リポジトリの Issue が、指定された列順でリポジトリ別に並ぶ。
- Acceptance Criteria: Pull Request は表示対象から除外する。
- Acceptance Criteria: 引数なしの起動は、GitHub App で閲覧できる Issue を最大 100 件表示する。
- Acceptance Criteria: 引数なしの起動は `TYPESAFE_API_KEY` とプロジェクトルートを要求しない。
- Acceptance Criteria: 0 件の場合は空の一覧を表示する。取得に失敗した場合はエラーを返す。
- Verification: GitHub のリクエスト条件と、複数ページでの Pull Request 除外と 100 件の上限を確認する。
- Verification: 2 リポジトリ以上のサンプル応答で更新順、列順、グループを確認する。
- Verification: 日本標準時の日付境界、ステータスの空欄、制御文字を含むタイトルを確認する。
- Verification: 空の応答と不正な応答で、成功とエラーを区別する。
- Verification: ビルドした CLI を引数なしで起動し、API キーなしで標準出力へ表が出ることを確認する。

### Task 2: ヘルプの起動方法を追加する

- Objective: 通常コマンドと `next` の両方からヘルプを開けるようにする。
- Scope: 引数解析、ヘルプ、現行文書。
- Acceptance Criteria: `-h`、`--help`、`next -h`、`next --help` でヘルプを表示する。
- Acceptance Criteria: `next` でリポジトリ名を省くと、引数エラーを返す。
- Verification: ビルドした CLI で4形式のヘルプが標準出力に出ることと、終了コード `0` を確認する。
- Verification: `next --format json` の終了コード `2` と、リポジトリ指定時の既存の引数解析を確認する。
- Verification: `make check` と `make build` を実行する。

## Decisions

- 対象リポジトリは、閲覧可能、本人所有、設定済みルート直下の3案を Jev で比較した。
- ユーザは GitHub App で閲覧可能なリポジトリを選択した。
- 最大 100 件と日本標準時の表示は、既存の一覧の方針に合わせる。

## Results

- `make check` と `make build` は成功した。
- テストは 87 件成功した。TypeSafe 実 API を呼ぶ既存テスト 1 件は未実行。
- ビルドした CLI は、4 形式のヘルプで終了コード `0` を返した。
- ビルドした CLI は、`next --format json` で終了コード `2` を返した。
- 引数なしで実行し、GitHub App で閲覧できる 10 リポジトリの Open Issue 14 件を確認した。
- TypeSafe API キーと root の設定を省き、標準出力へ表が出ることを確認した。

## References

- [GitHub Issue #80](https://github.com/tkumata/gh-issues-triage/issues/80)
- [現行の要求](../../current/REQUIREMENTS.md)
- [現行仕様](../../current/SPECIFICATIONS.md)
- [GitHub REST API の Issue 一覧](https://docs.github.com/en/rest/issues/issues#list-issues-assigned-to-the-authenticated-user)

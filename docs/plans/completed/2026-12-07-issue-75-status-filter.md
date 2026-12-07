# Issue #75 GitHub Issues の Status で処理対象を変える

## Status

- Phase: completed
- Approval: TypeSafe AI Jev 1.14.0。Yes の確率は 0.80。
- Completion: 2026-12-07 にユーザが完了を確認。

## Goal

CLI で指定した GitHub Issue のステータスを使い、Jev の判定対象を絞る。

## Scope

- 一覧コマンドと `next --format json` の引数。
- GitHub REST API の取得結果の絞り込み。
- CLI ヘルプ、README、現行仕様、および回帰検証。

## Non-goals

- GitHub 上のステータスの変更。
- Jev の質問、候補選択ルール、および結果の表示形式の変更。

## Required Behavior

- 一覧コマンドと `next --format json` は `--status` を1回指定できなければならない。
- CLI は次の値を GitHub Issue の `status.name` に対応付けなければならない。

  | CLI の値 | GitHub の名前 |
  | --- | --- |
  | `backlog` | `Backlog` |
  | `todo` | `Todo` |
  | `in-progress` | `In progress` |
  | `in-review` | `In review` |

- 値が不明、欠落、または重複している場合、CLI は引数エラーを返さなければならない。
- `--status` を省略した場合、従来の取得と判定を維持しなければならない。
- `--status` を指定した場合、既存の REST API から Open Issue を取得しなければならない。
- 指定値と一致する Issue のみを作成日時の新しい順に最大 100 件取得しなければならない。
- アプリケーションは、最大件数に達するか最終ページを読むまで、後続ページを取得しなければならない。
- アプリケーションは、プルリクエストとステータス未設定の Issue を除外しなければならない。
- ステータスが設定されている応答の形式が不正な場合、アプリケーションは取得エラーを返さなければならない。
- アプリケーションは、絞り込み済みの Issue を既存の Jev 判定に渡さなければならない。
- 対象が 0 件の場合、アプリケーションは既存の空結果を出力し、Jev を呼び出してはならない。
- 一覧の表示形式と `next` の JSON スキーマを維持しなければならない。

## Tasks

### Task 1: CLI にステータス指定を追加する

- Objective: 両方のコマンドで同じステータス指定を使えるようにする。
- Scope: `src/cli.rs`、`src/main.rs`、CLI ヘルプ、README。
- Acceptance Criteria: 4 種類の値と省略を受理し、不正な指定を拒否する。
- Verification: CLI のテストで両方のコマンドと不正な引数を確認する。

### Task 2: Jev の処理前に Issue を絞り込む

- Objective: 指定されたステータスに一致する Open Issue を Jev に渡す。
- Scope: `src/github.rs`、共通の Issue 取得経路、現行の要求と仕様。
- Acceptance Criteria: 除外後に上限を適用し、0 件と省略時は既存の結果を返す。
- Verification: テストデータで 4 種類の一致、除外、後続ページ、応答エラーを確認する。
- Verification: Task 1 と結合し、`make check` と `make build` で確認する。

## Results

- `make check` と `make build` に合格。テストは 82 件成功、1 件未実行。
- 実 GitHub の `next` で、該当なしの場合に `null` を返すことを確認。
- `todo` 指定時と指定省略時に、Jev の API キー確認へ進むことを確認。
- 実 Jev による Issue 判定と、対話端末での一覧表示は未確認。

## References

- [GitHub Issue #75](https://github.com/tkumata/gh-issues-triage/issues/75)
- [GitHub の Issue ステータス](https://docs.github.com/en/issues/tracking-your-work-with-issues/learning-about-issues/about-issue-statuses)
- [現行仕様](../../current/SPECIFICATIONS.md)

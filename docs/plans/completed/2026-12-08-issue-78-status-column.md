# Issue #78 ステータス列を追加する

## Status

- Phase: completed
- Approval: TypeSafe AI Jev 1.14.0。要件の網羅性は 0.78、検証範囲は 0.90。
- Completion: 2026-12-08 にユーザが完了を確認。

## Goal

ユーザが Issue の一覧から各 Issue のステータスを確認できるようにする。

## Scope

- 一覧と検索結果で共用する表の表示。
- GitHub REST API の応答から一覧用の情報を取得する処理。
- 現行の要求、仕様、および回帰検証。

## Non-goals

- ステータス列でのソート。
- `next --format json` の出力項目と候補選択の変更。

## Required Behavior

- アプリケーションは番号列と Author 列の間に `Status` 列を表示する。
- アプリケーションは既存の `status.name` を次の表示値に対応付ける。

  | GitHub の `status.name` | 表示値 |
  | --- | --- |
  | `Backlog` | `Backlog` |
  | `Todo` | `Todo` |
  | `In progress` | `In-progress` |
  | `In review` | `In-Review` |

- 未設定または表にない名前の場合、既存の欠損表示に従って `-` を表示する。
- 設定済みの `status.name` の形式が不正な場合、一覧でも取得エラーを返す。
- `--status` の絞り込みには、従来と同じ照合規則を使う。
- 表は `Status` 列を含めて端末の表示幅に収める。
- `Status` の見出しをクリックしても、ソートを変更しない。
- `next --format json` の候補には `status` キーを含めない。

## Tasks

### Task 1: 表にステータスを表示する

- Objective: 一覧で Issue のステータスを確認できるようにする。
- Scope: `src/github.rs`、`src/model.rs`、`src/presentation.rs` と関連するテストおよび現行文書。
- Acceptance Criteria: 一覧と検索結果の表で、指定の列順と表示値を確認できる。
- Acceptance Criteria: ソート操作と `next` の JSON 出力契約を維持する。
- Verification: テストでステータスの取得、表示、欠損、不正な形式を確認する。
- Verification: 表の列順、表示幅、ソート領域、`next` の JSON のキーを確認する。
- Verification: `make check` と `make build` を実行する。

## Results

- `make check` と `make build` に合格した。
- テストは 84 件成功し、TypeSafe の実 API を呼ぶ既存テスト 1 件は未実行。
- 一覧の最小表示幅は、表示するステータスに応じて従来より 9〜14 桁広い。
- 実端末での表示確認は未実施。

## References

- [GitHub Issue #78](https://github.com/tkumata/gh-issues-triage/issues/78)
- [現行の要求](../../current/REQUIREMENTS.md)
- [現行仕様](../../current/SPECIFICATIONS.md)

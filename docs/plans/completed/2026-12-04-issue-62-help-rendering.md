# Issue #62 アプリ内ヘルプのレンダリング

## Status

- Phase: completed
- Approval: ユーザ承認済み。
- Jev の計画評価: Yes 0.84 (`jev-1.14.0`)。

## Goal

アプリ内ヘルプを man page 形式で表示し、見出しと操作説明を読みやすくする。
配布バイナリだけでヘルプを表示できるようにする。

## Scope

- ヘルプの原本 `docs/HELP.md` と Cargo のビルドスクリプト。
- TUI のヘルプダイアログの描画と回帰検証。
- README のビルド手順、現行仕様のヘルプ節、Release ワークフロー。

## Non-goals

- CLI の `--help` の変更。
- Issue 本文、検索、ブランチ作成ダイアログの描画や操作の変更。

## Required Behavior

- 現在のヘルプにある操作、検索、アイコン、重要度、Ready の説明を
  `docs/HELP.md` に移す。
- `build.rs` は `pandoc -s -f markdown -t man docs/HELP.md` の出力を
  メモリ経由で `groff -Kutf8 -Tutf8 -man` に渡す。
- ビルドスクリプトは変換結果を `OUT_DIR/help.txt` に保存する。
- ビルドスクリプトは `docs/HELP.md` の変更時に変換を再実行する。
- コマンドが見つからない場合、ビルドはコマンド名と不足を表示して失敗する。
- 変換に失敗した場合、ビルドは失敗した工程と原因を表示する。
- 一時ファイルなしで変換し、生成した `help.txt` は Git の管理対象外に置く。
- 実行バイナリは `include_str!()` で `help.txt` を埋め込む。
- ヘルプは太字、下線、見出し、インデントを表示する。
- ヘルプは枠内の表示列数で折り返す。装飾コードの表示幅は 0 列とする。
- 空白が使える箇所では語の境界を優先して折り返す。
- 狭い端末でも、日本語と絵文字を含む本文を末尾まで表示する。
- 装飾は折り返し後の本文に引き継ぎ、枠とボタンには引き継がない。
- `HELP` と `h` で開く操作、ホイール、固定の `Close` を維持する。
- Release は macOS、Ubuntu ARM、Debian x86_64 の全経路で
  Pandoc と GNU groff を実際のビルド環境に用意する。

## Tasks

### Task 1: ヘルプをビルド時に変換する

- Objective: Markdown から、バイナリに埋め込める整形済みヘルプを作る。
- Scope: `docs/HELP.md`、`build.rs`、README、Release ワークフロー。
- Acceptance Criteria
  - `cargo build` が `OUT_DIR/help.txt` に UTF-8 のヘルプを生成する。
  - 原本の更新を次のビルドで反映する。
  - Pandoc と groff それぞれの起動失敗と変換失敗を識別できる。
  - README が両ツールをビルド依存として案内する。
  - Debian x86_64 では、Rust のビルドコンテナ内に両ツールを用意する。
- Verification
  - `cargo build` の生成結果で日本語、絵文字、太字、下線を確認する。
  - 原本の一時変更と再ビルドで更新を確認し、変更を戻す。
  - 両コマンドの欠落と異常終了を再現し、ビルドエラーを確認する。
  - `actionlint` と Release 設定の確認を行う。
- Result
  - 原本の変更と復元が生成物とバイナリに反映された。
  - GNU groff 1.22.4 と 1.25.0 で日本語、絵文字、装飾を確認した。
  - 両コマンドの欠落と異常終了のエラー表示を確認した。
  - `actionlint` は成功した。GitHub Actions 上の実行は未確認。

### Task 2: 整形済みヘルプを表示する

- Objective: 幅に合わせて装飾付きヘルプを表示し、既存の操作を維持する。
- Scope: ヘルプの埋め込み、ヘルプの描画、関連する現行仕様と回帰検証。
- Acceptance Criteria
  - 端末の最小サポート幅と標準的な幅で、本文が枠からはみ出さない。
  - 折り返した行から表示を始めても、装飾と枠を正しく描画する。
  - Pandoc と groff が PATH にない状態で、ビルド済みバイナリの
    TUI ヘルプを開き、スクロールし、一覧へ戻ることができる。
- Verification
  - Task 1 の生成物を埋め込んだバイナリを使用する。
  - 日本語と装飾を含む行の折り返しと枠の列位置を回帰テストで確認する。
  - 端末で `HELP`、`h`、ホイール、`Close` と本文末尾の表示を確認する。
  - 変換ツールを PATH から外した環境で、同じバイナリのヘルプを確認する。
  - `make check` と `make build` で既存の検証を行う。
- Result
  - `make check` と `make build` は成功した。
  - テストデータで本番の TUI 処理を起動し、変換ツールが PATH にない環境の
    疑似端末で `HELP`、`h`、ホイール、`Close` を確認した。
  - ビルド済みバイナリへの埋め込みは確認した。
  - 実データを使う起動はタイムアウトし、その環境での TUI 操作は未確認。

## References

- [Issue #62](https://github.com/tkumata/gh-issues-triage/issues/62)
- [現行仕様のヘルプ節](../../current/SPECIFICATIONS.md#ヘルプ)
- [GNU groff マニュアル](https://www.gnu.org/software/groff/manual/groff.html)

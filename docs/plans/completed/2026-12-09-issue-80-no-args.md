# Issue #80 引数なしで Issue を一覧表示する

## Status

- Phase: completed
- Completion: 2026-12-09 にユーザが完了を確認。
- Approval: TypeSafe AI Jev 1.14.0。一覧要件 0.98、CLI 要件 0.87、一覧検証 0.81、CLI 検証 0.90。
- Task 3: completed。ユーザ承認済み。
- Task 4: completed。Jev 1.14.0 承認済み。横幅 0.90、強調 0.94、遷移 0.83、検証 0.93。
- Task 5: completed。Jev 1.14.0 承認済み。表示と操作 0.92、入力範囲 0.91、検証 0.86。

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
- 入出力の一方が端末でない場合、または 0 件の場合は表を出力して終了する。
- 対話端末では Issue 行の左クリックで、対象リポジトリの一覧を開く。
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

### Task 3: Issue 行からリポジトリの一覧を開く

- Objective: 引数なしの一覧から、クリックした行のリポジトリを開けるようにする。
- Scope: 集約一覧の端末描画と入力、リポジトリ一覧への遷移、関連文書。
- Acceptance Criteria: 対話端末では、Issue 行の左クリックで対象リポジトリの一覧に切り替える。
- Acceptance Criteria: 遷移先は `gh-issues-triage <owner>/<repo>` と同じ表示と操作を使う。
- Acceptance Criteria: 画面を切り替える場合、CLI は起動時の GitHub 認証と端末セッションを使う。
- Acceptance Criteria: 見出し、罫線、空白行のクリックでは遷移しない。
- Acceptance Criteria: 表が端末の高さを超える場合、ホイールで行を移動できる。
- Acceptance Criteria: どちらの一覧でも `q` または Ctrl+C でコマンドを終了する。
- Acceptance Criteria: 入出力の一方が端末でない場合、または 0 件の場合は表の出力後に終了する。
- Verification: スクロール後の座標と対象リポジトリの対応をテストする。
- Verification: 擬似端末でクリックによる画面遷移と終了時の端末復元を確認する。
- Verification: 非対話時の出力と、既存コマンドの動作を確認する。
- Verification: `make check` と `make build` を実行する。

### Task 4: 集約一覧の横幅、行の強調、戻る操作を追加する

- Objective: 集約一覧の行を見分け、リポジトリ一覧から元の集約一覧に戻れるようにする。
- Scope: 対話端末の集約一覧と、集約一覧から開いたリポジトリ一覧。
- Acceptance Criteria: 端末に表を描画できる場合、集約一覧の各行を端末と同じ横幅で表示する。
- Acceptance Criteria: 短いタイトルしかない場合は、余った幅を `Title` 列に割り当てる。
- Acceptance Criteria: 横幅が足りない場合は、リポジトリ名とタイトルを折り返す。
- Acceptance Criteria: Issue にマウスを重ねると、折り返し部分も含めて既存の一覧と同じ色で強調する。
- Acceptance Criteria: マウスが Issue 行を離れた場合、またはスクロールや端末サイズの変更時は強調を解除する。
- Acceptance Criteria: 集約一覧から開いたリポジトリ一覧の左上に、固定の `BACK` ボタンを表示する。
- Acceptance Criteria: `BACK` をクリックすると、取得済みの集約一覧とスクロール位置を復元する。
- Acceptance Criteria: 往復は同じ端末セッションで行い、集約一覧への復帰では再取得と認証を行わない。
- Acceptance Criteria: リポジトリ指定起動、リダイレクト出力、`q` と Ctrl+C の終了操作は既存どおりとする。
- Verification: 広い端末と狭い端末で、見出し、罫線、Issue 行の表示幅を確認する。
- Verification: 同じリポジトリの別の Issue や罫線に強調が及ばないことを確認する。
- Verification: 擬似端末で、スクロールした位置からリポジトリ一覧を開き、左上の `BACK` で元の位置へ戻ることを確認する。
- Verification: 擬似端末で、往復と終了時の端末モードを確認する。
- Verification: `make check` と `make build` を実行する。

### Task 5: 集約一覧の左下に HELP と QUIT を表示する

- Objective: 集約一覧からマウスでヘルプを開き、CLI を終了できるようにする。
- Scope: 引数なしで開く対話端末の集約一覧と関連文書。
- Acceptance Criteria: 左下に `HELP` と `QUIT` をこの順で固定表示する。
- Acceptance Criteria: ラベル、余白、反転表示はリポジトリ一覧と共通にする。
- Acceptance Criteria: `HELP` または `h` で既存のヘルプを開き、閉じると元の位置へ戻る。
- Acceptance Criteria: `QUIT`、`q`、Ctrl+C で端末を復元して終了する。
- Acceptance Criteria: 最下行は操作ボタン専用とし、Issue のクリックとスクロールの対象から外す。
- Acceptance Criteria: リポジトリ一覧とリダイレクト出力には従来の表示を使う。
- Verification: 起動した CLI の擬似端末で、最下行の位置、ヘルプの開閉、終了を確認する。
- Verification: ボタン間の空白とヘルプの背後の行が操作を受け付けないことを確認する。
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

### Task 3 の追加検証

- `make check` と `make build` は成功した。テストは 88 件成功した。
- 折り返した行、スクロール後の行、罫線の座標をテストした。
- 擬似端末で公開リポジトリの Issue 行をクリックし、既存の一覧が開くことを確認した。
- 擬似端末で同じ端末セッション内の画面遷移と、終了時の端末復元を確認した。
- 画面遷移では、起動時のアクセストークンで対象リポジトリの Issue を取得する処理を確認した。
- TypeSafe API キーなしのリダイレクト出力と、CLI ヘルプおよび `next` の引数を確認した。

### Task 4 の追加検証

- `make check` と `make build` は成功した。テストは 89 件成功した。
- 擬似端末で 180 列と 65 列に切り替え、表の横幅が端末と一致することを確認した。
- 擬似端末で Issue 行の強調、罫線へ移動した際の強調解除を確認した。
- 公開 Issue で、左上の `BACK` をクリックすると元のスクロール位置に戻ることを確認した。
- 往復は同じ端末セッションで行い、終了時に端末を復元した。

### Task 5 の追加検証

- `make check` と `make build` は成功した。テストは 90 件成功した。
- 擬似端末の左下に `HELP` と `QUIT` が表示されることを確認した。
- ボタン間の空白と、ヘルプの背後にあるボタンがクリックを受け付けないことを確認した。
- ヘルプを閉じたときのスクロール位置と、`QUIT` で終了したときの端末復元を確認した。
- 高さ 10 行の端末で `HELP` を押した場合の案内と、端末を広げた後のヘルプ表示を確認した。

## References

- [GitHub Issue #80](https://github.com/tkumata/gh-issues-triage/issues/80)
- [現行の要求](../../current/REQUIREMENTS.md)
- [現行仕様](../../current/SPECIFICATIONS.md)
- [現行設計](../../current/DESIGN.md)
- [GitHub REST API の Issue 一覧](https://docs.github.com/en/rest/issues/issues#list-issues-assigned-to-the-authenticated-user)

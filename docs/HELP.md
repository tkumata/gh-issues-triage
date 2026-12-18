---
title: gh-issues-triage
section: 1
header: " "
---

**gh-issues-triage(1)**

# NAME

**gh-issues-triage** - GitHub Issues の優先順位を調べる

# SYNOPSIS

| **gh-issues-triage**
| **gh-issues-triage** `<owner>/<repo>`
| **gh-issues-triage next** `<owner>/<repo> --format json`
| **gh-issues-triage config set-root** `<absolute-directory>`
| **gh-issues-triage** `-h` または `--help`
| **gh-issues-triage next** `-h` または `--help`

# DESCRIPTION

引数なしの場合、閲覧可能な Open Issue をリポジトリごとに表示する。
更新日時が新しい Open Issue を最大 100 件表示する。
端末では、Issue 行を左クリックすると対象リポジトリの一覧が開く。
マウスを重ねた Issue 行は強調表示する。
リポジトリ一覧の最下行で SEARCH の右隣にある **BACK** で、集約一覧の元の位置に戻る。
集約一覧の左下にある **HELP** でヘルプを開く。**QUIT** で終了する。
集約一覧はマウスホイールで移動する。*q* または *Ctrl+C* で終了する。
リポジトリを指定した場合、Issue を重要度順に表示する。
`next` は着手可能な Issue のうち、最も重要度が高い候補を JSON で返す。
`config set-root` は、ローカルリポジトリの親ディレクトリを設定する。

## 一覧画面の操作

- **HELP** ボタン / *h*　ヘルプを開く
- **QUIT** ボタン / *q*　アプリを終了
- **SEARCH** ボタン / *s*　検索を開く
- マウスオーバー　Issue を仮選択
- Issue 行をクリック　本文とブランチ作成ボタンを表示
- マウスホイール　一覧全体をスクロール
- 重要度・番号・Author・日付の見出し　並べ替え

## ダイアログの操作

- **Close**　一覧へ戻る
- 本文とヘルプの内容　マウスホイールでスクロール
- **Create branch**　表示中の Issue のブランチを作成
- *Ctrl+C*　アプリを終了

## 検索方法

- 入力欄に検索語を入力し、**Search** をクリック
- *Backspace*　末尾の文字を削除
- 空白区切りの AND 検索。語順は不問
- タイトルと本文を検索。ASCII 英字の大小は区別しない
- 空欄・空白だけの検索　絞り込みを解除
- **Close**　入力した検索語を破棄して戻る

## 表示の意味

- **重要度**　0 (低) ～ 4 (高)
- 番号 + 🌿　ブランチあり
- 番号のみ　ブランチなし
- 番号 + ?　確認不能
- **Ready**　仕様整理への着手可能度
- **Yes**　着手可能
- **Needs information**　情報の追加が必要
- **Needs investigation**　事前調査が必要

# SEE ALSO

*git*(1)

プロジェクト README

`https://github.com/tkumata/gh-issues-triage#readme`

*gh-issues-triage(1)*

# ReViTree Git 操作 設計書

> 更新：2026/12/12 新規作成（初版）

Git の操作を受け持つ Rust のライブラリ `revitree-git` の IF を定める。画面（TypeScript）はこの IF だけを通して Git を扱う。対応する要求は ReViTree_要求仕様書 の FR-ID で示す。

## 1. 構成

| 層 | 受け持つこと |
| --- | --- |
| 画面（TypeScript） | 表示と操作。Tauri の command で §3・§4 の関数を呼び、event で §5 の通知を受ける |
| Tauri の command | 画面からの呼び出しを `revitree-git` の関数へ渡す。ブロックする処理は別スレッドで動かす |
| `revitree-git` | Git コマンドの組み立て、実行、出力の解析。§2 の型で結果を返す |
| 実行口（`GitRunner`） | Git コマンドを1か所で実行する。この PC の `git` を実行する `LocalGit` と、SSH 先の `git` を実行する `SshGit`（§1.2）がある。command はリポジトリのキーでどちらを使うかを決める |

```mermaid
sequenceDiagram
    participant UI as 画面
    participant Cmd as Tauri command
    participant Lib as revitree-git
    participant Git as git
    UI->>Cmd: list_commits(repo, query)
    Cmd->>Lib: list_commits
    Lib->>Git: log --format=... -z
    Git-->>Lib: 出力
    Lib-->>Cmd: CommitPage
    Cmd-->>UI: JSON
```

### 1.1 Git の実行の取り決め

| 取り決め | 破ったときの症状 |
| --- | --- |
| 解析する出力は `--format` / `--porcelain` / `-z` の機械向けの形式だけを使う。`--format` の項目は NUL で区切り、1件ごとに先頭へ 0x1e を置く | 利用者の言語設定や Git のバージョンで文言が変わり、解析が壊れる。メッセージに含まれうる文字で区切ると項目がずれる |
| `-c core.quotepath=false -c color.ui=false --no-pager` を常に付ける | 日本語のパスが `\343\201...` の形で返る、色の制御文字が混ざる |
| `GIT_TERMINAL_PROMPT=0` を設定し、HTTPS の認証は credential.helper（Git Credential Manager）に任せる | 認証が要るとき Git が端末での入力を待ち続けて止まる |
| SSH のリモートは、利用者が `core.sshCommand` / `GIT_SSH_COMMAND` を設定していなければ `ssh -o BatchMode=yes` で実行する | 鍵のパスフレーズなどの入力を待ち続けて止まる |
| 最初に `git --version` を確かめ、2.40 より古ければ `UnsupportedGitVersion` を返す | 古い Git にないオプションを使った操作ごとに、分かりにくいエラーになる |
| `GIT_OPTIONAL_LOCKS=0` を設定する | `status` がインデックスを書き換え、それをフォルダの監視が拾って再読み込みが繰り返される |
| パスやブランチ名は引数として渡し、シェルを通さない | 空白や記号を含む名前で別のコマンドとして解釈される |
| ファイルのパスは `--` のあとに置く | ブランチと同じ名前のファイルを参照として解釈される |

### 1.2 SSH 先での実行

SSH 先のリポジトリのキーは `ssh://<接続先の識別子>/<リモートのフォルダ>` にする。識別子は `ユーザー@ホスト:ポート`（省いた部分は付けない）、`~` から始まるフォルダは `ssh://<識別子>/~/…` にする。接続先（ホスト・ユーザー・ポート・秘密鍵のパス）は画面が保存し、起動したときに `set_ssh_hosts` で command に渡す。秘密鍵は中身もパスフレーズも保存しない。

| 取り決め | 破ったときの症状 |
| --- | --- |
| この PC の `ssh` に `-o BatchMode=yes -o ConnectTimeout=15 -o StrictHostKeyChecking=accept-new` を付けてつなぐ。鍵は ssh-agent かパスフレーズの無い鍵を使う | パスワードや鍵のパスフレーズの入力を待ち続けて止まる。ホストの鍵が変わったサーバーにも黙ってつながる |
| リモートでは `cd <フォルダ> && GIT_TERMINAL_PROMPT=0 GIT_OPTIONAL_LOCKS=0 git …` を実行し、フォルダと引数はすべて単一引用符で囲む。先頭の `~` だけは囲まずにリモートのシェルに展開させる | 空白や記号を含むパス・ブランチ名が、リモートのシェルで別のコマンドとして解釈される |
| ホスト名とユーザー名は英数字と `._@:-[]` だけにし、`-` から始めさせない | ホスト名が ssh のオプションとして解釈される |
| `ssh` が 255 で終わったら `SshFailed`、リモートのコマンドが 127 なら `RemoteGitNotFound` にする | つながらないことを Git の失敗やリポジトリでないことと取り違え、一覧から消してしまう |
| 追加するときに `git --version` で接続とリモートの Git の版（2.40 以降）を確かめてから登録する | つながらない接続先や古い Git の接続先が登録され、開くたびに分かりにくいエラーになる |
| 作業中のファイルの中身は `GitRunner::read_file`（SSH 先では `cat`）で読む | この PC に同じパスのファイルを探して読めない |

この PC のファイルやプログラムを使う操作は、SSH 先のリポジトリでは `NotSupportedOverSsh` で断る。アーカイブの書き出し（保存先がこの PC）、差分エディタ、既定のエディタで開く、エクスプローラーで開くが当たる。フォルダの監視（§5）も行わない。ターミナル（FR-RP-08）は、PowerShell から `ssh -t` でつなぎ、リモートのフォルダでログインシェルを開く。このときは入力を求めてよいので `BatchMode` は付けない。

## 2. データの形

画面との受け渡しは JSON で、キーは camelCase、列挙型は `kind` で種類を表す。日時は Unix 時刻（秒）で渡し、表示の形式は画面が決める。TypeScript の型は ts-rs で Rust の型から生成し、`cargo test` のときに `bindings/` へ書き出す。64 ビット整数は `number` にする。

### 2.1 リポジトリと参照

| 型 | フィールド | 意味 |
| --- | --- | --- |
| `RepoInfo` | `root` | 作業ツリーの最上位のフォルダ |
| | `head` | `Head` |
| `Head` | `Branch { name }` / `Detached { hash }` / `Unborn { name }` | 現在のブランチ、切り離された HEAD、まだコミットのないブランチ |
| `Refs` | `head` | `Head` |
| | `branches` | `Branch` の一覧 |
| | `remoteBranches` | `RemoteBranch` の一覧 |
| | `tags` | `Tag` の一覧 |
| | `remotes` | `Remote` の一覧 |
| `Branch` | `name`, `hash`, `upstream` | ローカルブランチ。`upstream` は上流ブランチの名前（なければ null） |
| `RemoteBranch` | `remote`, `name`, `hash` | `origin/main` なら `remote` は `origin`、`name` は `main`。リモートの HEAD は `name` が `HEAD` |
| `Tag` | `name`, `hash`, `annotated` | `hash` は指しているコミット。`annotated` は注釈付きか |
| `BranchSummary` | `name`, `remote`, `hash`, `upstream`, `subject`, `authorName`, `commitTime` | ブランチの一覧に出す情報。`remote` はリモート追跡ブランチのときだけ、`subject` 以降は最後のコミットの件名・作成者・コミット日時 |
| `Remote` | `name`, `fetchUrl`, `pushUrl` | `pushUrl` はフェッチ用と同じなら null |

### 2.2 コミット

| 型 | フィールド | 意味 |
| --- | --- | --- |
| `Commit` | `hash`, `parents` | ハッシュと親のハッシュ（マージコミットは2つ以上） |
| | `authorName`, `authorEmail`, `authorTime` | 作成者 |
| | `committerName`, `committerEmail`, `commitTime` | コミットした人 |
| | `subject` | メッセージの1行目 |
| | `signature` | `SignatureStatus`。署名の状態を読まないときは null |
| `SignatureStatus` | `Good` / `Bad` / `UnknownValidity` / `ExpiredSignature` / `ExpiredKey` / `RevokedKey` / `CannotCheck` / `None` | `%G?` の `G` / `B` / `U` / `X` / `Y` / `R` / `E` / `N` |
| `CommitDetails` | `commit`, `body`, `signer`, `files` | `body` はメッセージ全文、`signer` は署名者、`files` は `FileChange` の一覧 |
| `Stash` | `index`, `hash`, `baseHash`, `message`, `time` | `index` は `stash@{n}` の n、`baseHash` は元にしたコミット |
| `TagDetails` | `name`, `targetHash`, `taggerName`, `taggerEmail`, `time`, `message`, `signed` | 注釈付きタグの中身。`signed` は署名が付いているか |

### 2.3 ファイル

| 型 | フィールド | 意味 |
| --- | --- | --- |
| `FileChange` | `path`, `oldPath`, `kind`, `additions`, `deletions` | `oldPath` は名前が変わったときだけ。`additions` / `deletions` は追加・削除した行数で、バイナリと未追跡のファイルは null |
| `ChangeKind` | `Added` / `Modified` / `Deleted` / `Renamed` / `Copied` / `TypeChanged` / `Untracked` / `Conflicted` | 変更の種類 |
| `FileContent` | `text`, `binary`, `encoding` | バイナリ（先頭 8000 バイトに NUL がある）なら `text` は null。`encoding` は読み取りに使った文字コード |
| `FileDiff` | `binary`, `hunks` | 1つのファイルの差分。バイナリなら `hunks` は空 |
| `Hunk` | `oldStart`, `newStart`, `lines` | 変更のまとまり。行番号は 1 から |
| `DiffLine` | `kind`, `old`, `new`, `text` | `kind` は `Context` / `Added` / `Removed`。`old` / `new` はその側の行番号で、その側に無い行は null |

どの行が変わったかは Git の差分（`diff`）に任せる。削除と追加の並びを左右に組にして並べるのは画面で行う。

### 2.4 履歴の行とグラフ

グラフの線の位置は `revitree-git` が計算し、画面は受け取った位置に丸と線を描くだけにする。

| 型 | フィールド | 意味 |
| --- | --- | --- |
| `CommitPage` | `rows`, `hasMore`, `cursor` | 表示する行、続きがあるか、続きを読むときに `LogQuery.cursor` へ渡す値 |
| `Row` | `item`, `graph` | `item` は `RowItem`、`graph` は `GraphCell` |
| `RowItem` | `Commit { commit }` / `WorkingChanges { fileCount }` / `Stash { stash }` | コミット、未コミットの変更、スタッシュ |
| `GraphCell` | `column`, `color`, `lines` | 丸を置く列、色の番号、この行から次の行へ引く線 |
| `GraphLine` | `from`, `to`, `color`, `dashed` | この行の列 `from` から次の行の列 `to` への線。未コミットの変更とスタッシュをつなぐ線は `dashed` |

`cursor` は、ページの最後の行で使っていた列の状態と、最初のページで調べた HEAD の有無・まだ置いていないスタッシュを表す。画面は中身を解釈せず、そのまま次の呼び出しに渡す。

### 2.5 エラー

| `GitError` | 意味 | 画面での扱い |
| --- | --- | --- |
| `GitNotFound` | `git` が見つからない | インストールを案内する |
| `NotARepository` | 指定したフォルダがリポジトリでない | 登録しない |
| `UnsupportedGitVersion { found }` | Git が 2.40 より古い | 更新を案内する |
| `Failed { code, stderr }` | Git が 0 以外で終わった | `stderr` をそのまま見せる |
| `Conflict { stderr }` | 操作が失敗し、マージされていないファイル（`ls-files -u`）が残っている | 競合したことと、解決はターミナルで行うことを見せる |
| `Parse { detail }` | 出力を解析できなかった | 不具合として見せる |
| `Io { detail }` | 起動・読み書きに失敗した | そのまま見せる |
| `DiffToolNotConfigured` | `diff.guitool`・`merge.guitool`・`diff.tool`・`merge.tool` のどれも設定されていない | 差分エディタの設定ダイアログを開く |
| `SshFailed { detail }` | SSH でつながらない、または接続先が登録されていない | `ssh` の `stderr` を見せる。一覧からは消さない |
| `RemoteGitNotFound` | SSH 先に `git` が無い | SSH 先に Git を入れるよう案内する |
| `NotSupportedOverSsh` | SSH 先のリポジトリでは行えない操作 | 行えないことを見せる。画面では先にボタンを押せなくしておく |
| `InvalidInput { detail }` | 入力が正しくない（SSH の接続先・リモートのフォルダ） | `detail` を見せる |

## 3. 読み取りの関数

| 関数 | 引数 | 戻り値 | Git コマンド | FR |
| --- | --- | --- | --- | --- |
| `open_repo` | `path` | `RepoInfo` | `rev-parse --show-toplevel`、`symbolic-ref -q HEAD` | FR-RP-01 |
| `list_refs` | `repo` | `Refs` | `for-each-ref --format=...`、`remote -v` | FR-HS-02、FR-HS-06 |
| `list_branch_summaries` | `repo` | `BranchSummary` の一覧（最後のコミットが新しい順。リモートの HEAD は除く） | `for-each-ref --sort=-committerdate refs/heads refs/remotes` | FR-BR-02、FR-BR-03 |
| `list_commits` | `repo`, `LogQuery` | `CommitPage` | `log --format=...`。最初のページ（`cursor` が null）だけ `rev-parse -q --verify HEAD^{commit}`、`stash list`、`status` | FR-HS-01、03〜11、17、18 |
| `list_stashes` | `repo` | `Stash` の一覧 | `stash list --format=...` | FR-HS-03 |
| `working_changes` | `repo`, `includeUntracked` | `FileChange` の一覧 | `status --porcelain=v1 -z`、行数は `diff -M --numstat -z HEAD`（HEAD が無ければ数えない） | FR-HS-04、FR-DT-03 |
| `commit_details` | `repo`, `hash`, `mailmap`, `signature` | `CommitDetails`。`files` は最初の親との差 | `show -s --format=...`、`diff-tree -r -M -z --name-status`、行数は `--numstat` | FR-DT-01 |
| `compare` | `repo`, `from`, `to` | `FileChange` の一覧 | `diff -M --name-status -z <from> [<to>]`、行数は `--numstat` | FR-DT-02、FR-DT-03 |
| `file_diff` | `repo`, `from`, `to`, `path`, `oldPath`, `context` | `FileDiff` | `diff -M -U<context> <from> [<to>] -- [<oldPath>] <path>`。`from` が null なら空のツリー（`hash-object -t tree --stdin`）と、`from` と `to` が両方 null なら `diff --no-index -- /dev/null <path>` で未追跡のファイルを比べる。`to` が null なら作業ツリーと比べる | FR-DT-05、FR-DT-07 |
| `file_at` | `repo`, `rev`, `path` | `FileContent` | `show <rev>:<path>`（`rev` が null なら作業ツリーのファイル） | FR-DT-05〜07 |
| `tag_details` | `repo`, `name` | `TagDetails`。軽量タグなら null | `for-each-ref refs/tags/<name> --format=...` | FR-DT-11 |
| `read_user` | `repo` | `UserConfig`（`local` と `global` の `name` / `email`。未設定は null） | `config --local / --global --get` | FR-CF-01、FR-CF-02 |
| `read_config` | `repo`, `scope`（`Local` / `Global`。null なら有効な値） | キーと値の表（キーは Git が返すとおり、セクション名と変数名は小文字。同じキーは最後の値）。グローバルの設定ファイルが無ければ空 | `config [--local / --global] -z --list` | FR-CF-01、FR-CF-02 |
| `list_diff_tools` | なし | `DiffTool`（`name`、`description`、この PC で使えるか）の一覧 | `difftool --tool-help`（字下げされた行の最初の塊が使えるツール、2つめが使えないツール） | FR-DT-15 |

### 3.1 `LogQuery`

| フィールド | 意味 | 対応するオプション |
| --- | --- | --- |
| `maxCount`, `skip` | 読み込む件数と、読み飛ばす件数（続きの読み込み） | `--max-count`、`--skip` |
| `order` | `Date` / `AuthorDate` / `Topo` | `--date-order` / `--author-date-order` / `--topo-order` |
| `branches` | 表示するブランチ。空ならすべて | 指定したブランチ名、空なら `--branches` |
| `remotes` | 表示するリモート。空ならリモート追跡ブランチを含めない | `--remotes=<remote>` |
| `tags` | タグの付いたコミットを含めるか | `--tags` |
| `reflog` | reflog にだけ残っているコミットを含めるか | `--reflog` |
| `firstParent` | 最初の親だけをたどるか | `--first-parent` |
| `mailmap` | .mailmap で名前をそろえるか | `%aN` / `%aE` と `%an` / `%ae` の切り替え |
| `signature` | 署名の状態を読むか | `%G?` を含めるか |
| `workingChanges` | 先頭に未コミットの変更の行を置くか | `status --porcelain=v1 -z` |
| `untracked` | 未コミットの変更に未追跡のファイルを含めるか | `--untracked-files=all / no` |
| `stashes` | スタッシュの行を、元にしたコミットの上に置くか | `stash list --format=...` |
| `cursor` | 続きを読むときに、前のページの `CommitPage.cursor` を渡す。最初は null | なし |

`hasMore` は `maxCount + 1` 件を読んで判定する。`skip` と `cursor` は組で渡し、同じ条件で続きを読む。

## 4. 操作の関数

操作の関数は成功なら空の値、失敗なら `GitError` を返す。ダイアログで選べる指定は、関数ごとの引数の構造体に入れる。

| 関数 | 主な引数 | Git コマンド | FR |
| --- | --- | --- | --- |
| `open_diff_tool` | `from`, `to`, `path`, `oldPath`（意味は `file_diff` と同じ。未追跡のファイルは扱わない） | `difftool --no-prompt --gui`。ツールを閉じるまで戻らない。設定が無いと Git が端末で動くツールを選ぶことがあるので、そのときは起動せずに `DiffToolNotConfigured` を返す | FR-DT-15 |
| `clone_repo` | `url`, `dest`（無いか空のフォルダ。`-` で始まる URL は断る） | `clone -q -- <url> <dest>`。この PC にだけ行う | FR-RP-09 |
| `create_branch` | `name`, `at`, `checkout`, `force` | `branch [-f]`、`checkout` | FR-BR-01 |
| `checkout` | `target`（ブランチ・コミット・`refs/tags/<タグ>`） | `checkout <target> --` | FR-BR-02、FR-CM-01 |
| `checkout_remote_branch` | `remoteBranch`, `localName` | `checkout -b <local> <remote>/<branch>` | FR-BR-03 |
| `rename_branch` | `old`, `new` | `branch -m` | FR-BR-04 |
| `delete_branch` | `name`, `force`, `alsoOnRemotes` | `branch -d / -D`、`push <remote> --delete` | FR-BR-05 |
| `merge` | `target`, `noFastForward`, `squash`, `noCommit`, `squashMessage`, `sign` | `merge`、スカッシュ時は `commit`（`squashMessage` が `Default` なら「Merge branch '<target>'」、`GitSquashMsg` なら Git の SQUASH_MSG） | FR-BR-06、FR-CM-05 |
| `rebase` | `onto`, `ignoreDate`, `sign` | `rebase` | FR-BR-07、FR-CM-06 |
| `push_branch` | `name`, `remotes`, `setUpstream`, `force`（`None` / `WithLease` / `Force`） | `push` | FR-BR-08 |
| `delete_remote_branch` | `remote`, `name` | `push <remote> --delete <name>` | FR-BR-09 |
| `fetch_into_branch` | `remote`, `name`, `force` | `fetch [-f] <remote> <name>:<name>` | FR-BR-10 |
| `write_commit_graph` | なし | `commit-graph write --reachable --split --no-progress`。前の commit-graph に無いコミットだけを足す | FR-HS-20 |
| `pull` | `remote`, `name`, `noFastForward`, `squash`, `squashMessage`, `sign` | `pull --no-rebase`（利用者の `pull.rebase` に関わらずマージで取り込む） | FR-BR-11 |
| `archive` | `target`, `format`, `output` | `archive` | FR-BR-13 |
| `add_tag` | `name`, `at`, `annotated`, `message`, `force`, `pushTo`, `sign` | `tag`、`push` | FR-TG-01 |
| `delete_tag` | `name`, `alsoOnRemotes` | `tag -d`、`push <remote> --delete` | FR-TG-02 |
| `push_tag` | `name`, `remotes` | `push <remote> <name>` | FR-TG-03 |
| `cherry_pick` | `hash`, `recordOrigin`, `noCommit`, `mainline`, `sign` | `cherry-pick` | FR-CM-02 |
| `revert` | `hash`, `mainline`, `sign` | `revert --no-edit` | FR-CM-03 |
| `drop_commit` | `hash`, `sign` | `rebase --onto <hash>^ <hash>` | FR-CM-04 |
| `reset` | `to`, `mode`（`Soft` / `Mixed` / `Hard`） | `reset` | FR-CM-07、FR-WT-01 |
| `stash_push` | `message`, `includeUntracked` | `stash push` | FR-ST-01 |
| `stash_apply` / `stash_pop` | `index`, `restoreIndex` | `stash apply / pop [--index]` | FR-ST-02、FR-ST-03 |
| `stash_drop` | `index` | `stash drop` | FR-ST-04 |
| `stash_branch` | `index`, `name` | `stash branch` | FR-ST-05 |
| `clean_untracked` | `directories` | `clean -f [-d]` | FR-WT-02 |
| `restore_file` | `rev`, `path` | `checkout <rev> -- <path>` | FR-DT-09 |
| `fetch` | `remote`（null ならすべて）, `prune`, `pruneTags` | `fetch` | FR-RM-01、FR-RM-02 |
| `add_remote` | `name`, `fetchUrl`, `pushUrl`, `fetchNow` | `remote add`、`remote set-url --push` | FR-RM-03 |
| `edit_remote` | `old`, `new`, `fetchUrl`, `pushUrl`（null ならフェッチ用と同じに戻す） | `remote rename`、`remote set-url`、`config --unset-all remote.<name>.pushurl` | FR-RM-04 |
| `remove_remote` | `name` | `remote remove` | FR-RM-05 |
| `prune_remote` | `name` | `remote prune` | FR-RM-06 |
| `set_user` / `unset_user` | `scope`（`Local` / `Global`）, `name`, `email` | `config` | FR-CF-01 |
| `write_config` | `scope`, `ConfigChange`（`key` と `value`。`value` が null なら消す）の一覧 | `config --replace-all <key> <value>`、`config --unset-all <key>`（無いキーの終了コード 5 は成功とみなす）。`-` から始まるキーは断る | FR-CF-01 |

署名（FR-CM-08）は Git の設定（`commit.gpgSign`・`tag.gpgSign`）に任せ、画面は `sign` に false を渡す。`sign` が true なら関数は `-S`（タグは `-s`）を付ける。リモートへ接続する操作（`push`・`fetch`・`pull`・`remote prune`）は §1.1 の SSH の取り決めに従う。

## 5. 通知

| event | 内容 | FR |
| --- | --- | --- |
| `repo-changed` | ローカルのリポジトリのフォルダ（`.git` を含む）が変わった。画面は再読み込みする | FR-HS-15 |

画面は `watch_repo(path)` で監視するリポジトリを指定する。監視は1つだけで、別のリポジトリを指定すると置き換わる。変化が 300 ミリ秒続かなくなってから1回だけ知らせ、payload は指定したパスにする。`.git/objects`・`.git/logs`・`.lock` の変化は履歴の表示に関係しないので知らせない。

## 6. 検証項目

一時フォルダに本物のリポジトリを作り、次の状態で §3・§4 の関数を確かめる。

| 状態 | 確かめること |
| --- | --- |
| コミットのないリポジトリ | `Head::Unborn` が返り、`list_commits` が空で失敗しない |
| HEAD が切り離されている | `Head::Detached` が返る |
| マージコミットがある | `parents` が2つ。`cherry_pick` / `revert` で `mainline` を渡せる |
| 名前が変わったファイル | `Renamed` と `oldPath` が返り、`file_diff` に `oldPath` を渡すと中身の差分だけが返る |
| 最初のコミット・未追跡のファイル・バイナリ | `file_diff` がすべて追加の行、またはバイナリの印を返す |
| 空白・日本語・記号を含むパスとブランチ名 | そのまま往復する |
| 注釈付きタグと軽量タグ | `annotated` が区別され、`tag_details` が注釈付きだけで中身を返す |
| 未追跡のファイルを含むスタッシュ | `stash_push` と `stash_pop` で未追跡のファイルも戻る |
| 競合するマージ | `GitError::Conflict` が返る |
| `git` が無い環境 | `GitError::GitNotFound` が返る |
| 枝分かれとマージの多い履歴 | 1ページで読んだグラフと、`cursor` で何ページかに分けて読んだグラフが同じになる。ページの境目のコミットに付いたスタッシュも、続きのページに出る |
| 続きのページ | `cursor` を渡すと `log` だけを実行する |
| 認証が要る HTTPS のリモート | アプリから `fetch` したとき Git Credential Manager のウィンドウが出て、入力後に続きが動く（手で確かめる） |

## 7. 未決事項

| 論点 | 決めること |
| --- | --- |
| 文字コード | `file_at` で UTF-8 以外を読むときに使う変換の仕組み。いまは UTF-8 として読み、読めない文字は置き換える |

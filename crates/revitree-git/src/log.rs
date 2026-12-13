use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::graph::{layout, GraphCell, GraphState, Node};
use crate::runner::stdout_of;
use crate::files::status_files;
use crate::{list_stashes, GitError, GitRunner, Stash};

/// コミット(設計書 §2.2)。日時は Unix 時刻(秒)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub commit_time: i64,
    pub subject: String,
    /// 署名の状態。読まないときは null
    pub signature: Option<SignatureStatus>,
}

/// `%G?` の結果
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SignatureStatus {
    Good,
    Bad,
    UnknownValidity,
    ExpiredSignature,
    ExpiredKey,
    RevokedKey,
    CannotCheck,
    None,
}

impl SignatureStatus {
    fn parse(s: &str) -> Option<SignatureStatus> {
        Some(match s {
            "G" => SignatureStatus::Good,
            "B" => SignatureStatus::Bad,
            "U" => SignatureStatus::UnknownValidity,
            "X" => SignatureStatus::ExpiredSignature,
            "Y" => SignatureStatus::ExpiredKey,
            "R" => SignatureStatus::RevokedKey,
            "E" => SignatureStatus::CannotCheck,
            "N" => SignatureStatus::None,
            _ => return None,
        })
    }
}

/// 履歴を読む条件(設計書 §3.1)
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogQuery {
    pub max_count: u32,
    pub skip: u32,
    pub order: CommitOrder,
    /// 表示するブランチ。空ならすべてのブランチと HEAD
    pub branches: Vec<String>,
    /// 表示するリモート(`branches` が空のときだけ使う)
    pub remotes: Vec<String>,
    pub tags: bool,
    pub reflog: bool,
    pub first_parent: bool,
    pub mailmap: bool,
    pub signature: bool,
    pub working_changes: bool,
    /// 未コミットの変更に未追跡のファイルを含めるか
    pub untracked: bool,
    pub stashes: bool,
    /// 続きを読むときに前のページの `CommitPage.cursor` を渡す。最初は null
    pub cursor: Option<String>,
}

/// コミットの並び順
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CommitOrder {
    Date,
    AuthorDate,
    Topo,
}

/// 履歴の1ページ(設計書 §2.4)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommitPage {
    pub rows: Vec<Row>,
    pub has_more: bool,
    /// 続きを読むときに `LogQuery.cursor` へ渡す値。続きがなければ null
    pub cursor: Option<String>,
}

/// 履歴の1行
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Row {
    pub item: RowItem,
    pub graph: GraphCell,
}

/// 行の中身
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum RowItem {
    Commit { commit: Commit },
    WorkingChanges { file_count: u32 },
    Stash { stash: Stash },
}

/// 続きのページへ引き継ぐもの(`CommitPage.cursor` の中身)。続きのページで Git に同じことを聞き直さない
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Cursor {
    /// ページの最後の行で使っていた列
    graph: GraphState,
    /// HEAD がコミットを指しているか(`log` に HEAD を渡すか)
    head: bool,
    /// まだ置いていないスタッシュ
    stashes: Vec<Stash>,
}

/// 履歴をグラフと一緒に1ページ分読む(設計書 §3 `list_commits`、FR-HS-01、03〜11、17、18)
pub fn list_commits(git: &dyn GitRunner, repo: &Path, q: &LogQuery) -> Result<CommitPage, GitError> {
    let mut items: Vec<(RowItem, String, Vec<String>, bool)> = vec![];
    let start = match &q.cursor {
        Some(c) => serde_json::from_str::<Cursor>(c).map_err(|e| GitError::Parse { detail: format!("cursor: {}", e) })?,
        None => {
            // 最初のページだけ、HEAD とスタッシュを調べる
            let head = git.run(repo, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
            let head = if head.status.success() { Some(stdout_of(head)?.trim().to_string()) } else { None };
            // 未コミットの変更は最初のページの先頭に置き、HEAD へつなぐ
            if let (true, 0, Some(hash)) = (q.working_changes, q.skip, &head) {
                let count = status_files(git, repo, q.untracked)?.len();
                if count > 0 {
                    items.push((RowItem::WorkingChanges { file_count: count as u32 }, "*working*".into(), vec![hash.clone()], true));
                }
            }
            let stashes = if q.stashes { list_stashes(git, repo)? } else { vec![] };
            Cursor { graph: GraphState::default(), head: head.is_some(), stashes }
        }
    };
    let (commits, has_more) = read_commits(git, repo, q, start.head)?;
    let mut stashes = start.stashes;
    // 読んだ件数より1件多く読んでいる。その1件は、最後の行から次の行への線の行き先を決めるためにだけ使う
    let mut cut = 0;
    for (i, commit) in commits.into_iter().enumerate() {
        // スタッシュは元にしたコミットの真上に置く
        let (here, rest): (Vec<Stash>, Vec<Stash>) = stashes.into_iter().partition(|s| s.base_hash == commit.hash);
        stashes = rest;
        for stash in here {
            let id = format!("*stash*{}", stash.hash);
            items.push((RowItem::Stash { stash: stash.clone() }, id, vec![stash.base_hash.clone()], true));
        }
        let (id, parents) = (commit.hash.clone(), commit.parents.clone());
        items.push((RowItem::Commit { commit }, id, parents, false));
        if i < q.max_count as usize {
            cut = items.len();
        }
    }
    if !has_more {
        cut = items.len();
    }
    // 続きの1件目(このページに出さない行)の上に置いたスタッシュは、続きのページで置く
    let mut later: Vec<Stash> = items[cut..].iter().filter_map(|(item, _, _, _)| match item { RowItem::Stash { stash } => Some(stash.clone()), _ => None }).collect();
    later.extend(stashes);
    let nodes: Vec<Node> = items.iter().map(|(_, id, parents, dashed)| Node { id, parents, dashed: *dashed }).collect();
    let (cells, end) = layout(&nodes, start.graph, cut);
    let cursor = if has_more {
        let next = Cursor { graph: end, head: start.head, stashes: later };
        Some(serde_json::to_string(&next).map_err(|e| GitError::Parse { detail: e.to_string() })?)
    } else {
        None
    };
    let rows = items.into_iter().zip(cells).map(|((item, _, _, _), graph)| Row { item, graph }).collect();
    Ok(CommitPage { rows, has_more, cursor })
}

/// 条件に合うコミットを `max_count` 件と、続きがあるかを返す。続きがあれば、その1件目も末尾に付けて返す。`head` なら HEAD からも読む
pub(crate) fn read_commits(git: &dyn GitRunner, repo: &Path, q: &LogQuery, head: bool) -> Result<(Vec<Commit>, bool), GitError> {
    // 1件のコミットは 0x1e で始まり、項目は NUL で区切る(メッセージに NUL は入らない)
    let names = if q.mailmap { "%aN%x00%aE%x00%at%x00%cN%x00%cE%x00%ct" } else { "%an%x00%ae%x00%at%x00%cn%x00%ce%x00%ct" };
    let sig = if q.signature { "%G?" } else { "" };
    let format = format!("--format=%x1e%H%x00%P%x00{}%x00{}%x00%s", names, sig);
    let max = format!("--max-count={}", q.max_count as u64 + 1);
    let skip = format!("--skip={}", q.skip);
    let mut args: Vec<String> = vec!["log".into(), format, max, skip];
    args.push(match q.order {
        CommitOrder::Date => "--date-order",
        CommitOrder::AuthorDate => "--author-date-order",
        CommitOrder::Topo => "--topo-order",
    }.into());
    if q.first_parent {
        args.push("--first-parent".into());
    }
    if q.branches.is_empty() {
        args.push("--branches".into());
        args.extend(q.remotes.iter().map(|r| format!("--remotes={}", r)));
        if q.tags {
            args.push("--tags".into());
        }
        if q.reflog {
            args.push("--reflog".into());
        }
        // HEAD が切り離されていても表示する。まだコミットがなければ渡さない(渡すと失敗する)
        if head {
            args.push("HEAD".into());
        }
    } else {
        args.extend(q.branches.iter().cloned());
    }
    args.push("--".into());
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let out = stdout_of(git.run(repo, &argv)?)?;
    let mut commits = out.split('\x1e').filter(|r| !r.trim().is_empty()).map(parse_commit).collect::<Result<Vec<_>, _>>()?;
    let has_more = commits.len() > q.max_count as usize;
    commits.truncate(q.max_count as usize + 1);
    Ok((commits, has_more))
}

fn parse_commit(record: &str) -> Result<Commit, GitError> {
    let record = record.trim_end_matches(['\n', '\r']);
    let f: Vec<&str> = record.splitn(10, '\0').collect();
    if f.len() != 10 {
        return Err(GitError::Parse { detail: format!("log: {:?}", record) });
    }
    parse_commit_fields(&f)
}

/// ハッシュ・親・作成者3項目・コミットした人3項目・署名の状態・件名の10項目を読む
pub(crate) fn parse_commit_fields(f: &[&str]) -> Result<Commit, GitError> {
    let bad = || GitError::Parse { detail: format!("commit: {:?}", f) };
    let time = |s: &str| s.parse::<i64>().map_err(|_| bad());
    Ok(Commit {
        hash: f[0].into(),
        parents: f[1].split(' ').filter(|p| !p.is_empty()).map(String::from).collect(),
        author_name: f[2].into(),
        author_email: f[3].into(),
        author_time: time(f[4])?,
        committer_name: f[5].into(),
        committer_email: f[6].into(),
        commit_time: time(f[7])?,
        signature: SignatureStatus::parse(f[8]),
        subject: f[9].into(),
    })
}

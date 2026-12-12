//! 1つのファイルの差分(設計書 §2.3、§3 `file_diff`)

use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// 1つのファイルの差分。バイナリなら `hunks` は空
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileDiff {
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

/// 変更のまとまり。行番号は 1 から
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<DiffLine>,
}

/// 差分の1行。`old` / `new` はその側の行番号で、その側に無い行は null
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

/// `from` と `to` の間で、1つのファイルの差分を取る(FR-DT-05、FR-DT-07)。
/// `from` が null なら何もない状態から(ルートコミット・未追跡のファイル)、`to` が null なら作業ツリーと比べる。
/// `old_path` は名前が変わったときの元のパス。`context` は変更の前後に付ける行数
pub fn file_diff(
    git: &dyn GitRunner,
    repo: &Path,
    from: Option<&str>,
    to: Option<&str>,
    path: &str,
    old_path: Option<&str>,
    context: u32,
) -> Result<FileDiff, GitError> {
    let unified = format!("-U{}", context);
    let base = ["diff", "--no-color", "--no-ext-diff", "-M", unified.as_str()];
    let out = match (from, to) {
        // 未追跡のファイルは、どのリビジョンにも無いので空のファイルと比べる
        (None, None) => {
            let mut args = base.to_vec();
            args.extend(["--no-index", "--", "/dev/null", path]);
            let out = git.run(repo, &args)?;
            // --no-index は差があると 1 で終わる
            if out.status.code() == Some(1) {
                String::from_utf8_lossy(&out.stdout).into_owned()
            } else {
                stdout_of(out)?
            }
        }
        _ => {
            let empty;
            let from = match from {
                Some(f) => f,
                None => {
                    empty = empty_tree(git, repo)?;
                    empty.as_str()
                }
            };
            let mut args = base.to_vec();
            args.push(from);
            args.extend(to);
            args.push("--");
            args.extend(old_path);
            args.push(path);
            stdout_of(git.run(repo, &args)?)?
        }
    };
    parse_diff(&out)
}

/// 差分エディタ(Git の difftool)で開く(FR-DT-05)。ツールが閉じるまで戻らない。
/// 引数の意味は `file_diff` と同じ。未追跡のファイル(`from` と `to` が両方 null)は比べる相手が無いので扱わない
pub fn open_diff_tool(git: &dyn GitRunner, repo: &Path, from: Option<&str>, to: Option<&str>, path: &str, old_path: Option<&str>) -> Result<(), GitError> {
    // 何も設定されていないと Git が既定のツール(端末で動くものもある)を選ぶので、起動しない
    let mut configured = false;
    for key in ["diff.guitool", "merge.guitool", "diff.tool", "merge.tool"] {
        if git.run(repo, &["config", "--get", key])?.status.success() {
            configured = true;
            break;
        }
    }
    if !configured {
        return Err(GitError::DiffToolNotConfigured);
    }
    if from.is_none() && to.is_none() {
        return Err(GitError::Failed { code: None, stderr: "未追跡のファイルは差分エディタで比べられない".into() });
    }
    let empty;
    let from = match from {
        Some(f) => f,
        None => {
            empty = empty_tree(git, repo)?;
            empty.as_str()
        }
    };
    // --gui は diff.guitool → merge.guitool → diff.tool → merge.tool の順にツールを探す
    let mut args = vec!["difftool", "--no-prompt", "--gui", from];
    args.extend(to);
    args.push("--");
    args.extend(old_path);
    args.push(path);
    stdout_of(git.run(repo, &args)?).map(|_| ())
}

/// 空のツリーのハッシュ。リポジトリのハッシュの種類(SHA-1 / SHA-256)に合わせて Git に計算させる
fn empty_tree(git: &dyn GitRunner, repo: &Path) -> Result<String, GitError> {
    Ok(stdout_of(git.run(repo, &["hash-object", "-t", "tree", "--stdin"])?)?.trim().to_string())
}

/// 1つのファイル分の unified diff を読む
fn parse_diff(out: &str) -> Result<FileDiff, GitError> {
    let mut diff = FileDiff { binary: false, hunks: vec![] };
    let (mut old, mut new) = (0u32, 0u32);
    for line in out.lines() {
        if let Some(header) = line.strip_prefix("@@ ") {
            let (o, n) = parse_hunk_header(header).ok_or_else(|| GitError::Parse { detail: format!("diff: {:?}", line) })?;
            old = o;
            new = n;
            diff.hunks.push(Hunk { old_start: o, new_start: n, lines: vec![] });
            continue;
        }
        let Some(hunk) = diff.hunks.last_mut() else {
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                diff.binary = true;
            }
            continue;
        };
        let (kind, text) = match line.as_bytes().first() {
            Some(b' ') => (LineKind::Context, &line[1..]),
            Some(b'+') => (LineKind::Added, &line[1..]),
            Some(b'-') => (LineKind::Removed, &line[1..]),
            // 「\ No newline at end of file」などは行ではない
            _ => continue,
        };
        let text = text.strip_suffix('\r').unwrap_or(text);
        let text = text.strip_prefix('\u{feff}').unwrap_or(text).to_string();
        let (o, n) = match kind {
            LineKind::Context => (Some(old), Some(new)),
            LineKind::Added => (None, Some(new)),
            LineKind::Removed => (Some(old), None),
        };
        if o.is_some() {
            old += 1;
        }
        if n.is_some() {
            new += 1;
        }
        hunk.lines.push(DiffLine { kind, old: o, new: n, text });
    }
    Ok(diff)
}

/// 「-a,b +c,d @@」から a と c を取り出す。行数が 0 の側は開始が直前の行を指すので、次の行から数える
fn parse_hunk_header(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split(' ');
    let side = |s: Option<&str>, sign: char| -> Option<u32> {
        let s = s?.strip_prefix(sign)?;
        let (start, count) = match s.split_once(',') {
            Some((a, b)) => (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?),
            None => (s.parse::<u32>().ok()?, 1),
        };
        Some(if count == 0 { start + 1 } else { start })
    };
    Some((side(parts.next(), '-')?, side(parts.next(), '+')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 行番号を数える() {
        let out = "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@ fn\n a\r\n-b\n+B\n c\n\\ No newline at end of file\n";
        let d = parse_diff(out).unwrap();
        assert!(!d.binary);
        let lines: Vec<_> = d.hunks[0].lines.iter().map(|l| (l.kind, l.old, l.new, l.text.as_str())).collect();
        assert_eq!(
            lines,
            vec![
                (LineKind::Context, Some(1), Some(1), "a"),
                (LineKind::Removed, Some(2), None, "b"),
                (LineKind::Added, None, Some(2), "B"),
                (LineKind::Context, Some(3), Some(3), "c"),
            ]
        );
    }

    #[test]
    fn 新しいファイルとバイナリ() {
        assert_eq!(parse_hunk_header("-0,0 +1,2 @@"), Some((1, 1)));
        assert_eq!(parse_hunk_header("-5 +7 @@"), Some((5, 7)));
        let d = parse_diff("diff --git a/x b/x\nindex 1..2\nBinary files a/x and b/x differ\n").unwrap();
        assert!(d.binary && d.hunks.is_empty());
    }
}

//! 履歴の読み込みの速さを測る。`cargo run --release -p revitree-git --example bench_history -- <リポジトリ>`
//! commit-graph を消してから作り直すので、捨ててよいクローンで動かす

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Output;
use std::time::{Duration, Instant};

use revitree_git::{list_commits, write_commit_graph, CommitOrder, GitError, GitRunner, LocalGit, LogQuery, RowItem};

/// git のサブコマンドごとにかかった時間を足す
struct Timed {
    inner: LocalGit,
    spent: RefCell<BTreeMap<String, (u32, Duration)>>,
}

impl GitRunner for Timed {
    fn run_env(&self, cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Output, GitError> {
        let t = Instant::now();
        let out = self.inner.run_env(cwd, args, env);
        let mut spent = self.spent.borrow_mut();
        let e = spent.entry(args.first().unwrap_or(&"").to_string()).or_default();
        e.0 += 1;
        e.1 += t.elapsed();
        out
    }
}

impl Timed {
    fn take(&self) -> String {
        let spent = std::mem::take(&mut *self.spent.borrow_mut());
        spent.iter().map(|(k, (n, d))| format!("{} x{} {:.0}ms", k, n, d.as_secs_f64() * 1000.0)).collect::<Vec<_>>().join(", ")
    }
}

fn query(order: CommitOrder) -> LogQuery {
    LogQuery {
        max_count: 300,
        skip: 0,
        order,
        branches: vec![],
        remotes: vec!["origin".into()],
        tags: true,
        reflog: false,
        first_parent: false,
        mailmap: false,
        signature: false,
        working_changes: true,
        untracked: true,
        stashes: true,
        cursor: None,
    }
}

/// `pages` ページ分を続けて読み、かかった時間を返す
fn read_pages(g: &Timed, repo: &Path, pages: usize, order: CommitOrder) -> Duration {
    let t = Instant::now();
    let mut q = query(order);
    for _ in 0..pages {
        let page = list_commits(g, repo, &q).unwrap();
        q.skip += page.rows.iter().filter(|r| matches!(r.item, RowItem::Commit { .. })).count() as u32;
        q.cursor = page.cursor.clone();
        if !page.has_more {
            break;
        }
    }
    t.elapsed()
}

fn ms(d: Duration) -> String {
    format!("{:>7.1}ms", d.as_secs_f64() * 1000.0)
}

fn measure(g: &Timed, repo: &Path, label: &str) {
    for order in [CommitOrder::Date, CommitOrder::Topo] {
        for pages in [1, 10] {
            // 1回目はファイルのキャッシュを温めるために捨てる
            read_pages(g, repo, pages, order);
            g.take();
            let d = read_pages(g, repo, pages, order);
            println!("{} {:?} {:>2} ページ {}  [{}]", label, order, pages, ms(d), g.take());
        }
    }
}

fn main() {
    let repo = std::env::args().nth(1).expect("リポジトリのパスを渡す");
    let repo = Path::new(&repo);
    let g = Timed { inner: LocalGit::new().unwrap(), spent: RefCell::new(BTreeMap::new()) };
    let info = repo.join(".git/objects/info");
    let _ = std::fs::remove_file(info.join("commit-graph"));
    let _ = std::fs::remove_dir_all(info.join("commit-graphs"));
    measure(&g, repo, "commit-graph なし");
    let t = Instant::now();
    write_commit_graph(&g, repo).unwrap();
    println!("commit-graph を作る {}", ms(t.elapsed()));
    let t = Instant::now();
    write_commit_graph(&g, repo).unwrap();
    println!("commit-graph を作る(変わりなし) {}", ms(t.elapsed()));
    g.take();
    measure(&g, repo, "commit-graph あり");
}

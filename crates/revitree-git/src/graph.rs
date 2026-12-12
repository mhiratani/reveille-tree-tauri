//! 履歴のグラフの線の位置を決める(設計書 §2.4)。
//! 列(レーン)は、そこを通る線が次に着くコミットを覚えておく。コミットは、自分を待っている列のうち一番左に置く。
//! 列は使っている間は動かさないので、行ごとの線は「この行の列」から「次の行の列」への線分で表せる。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// 1行分のグラフ
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GraphCell {
    /// 丸を置く列
    pub column: u32,
    /// 丸の色の番号
    pub color: u32,
    /// この行から次の行へ引く線
    pub lines: Vec<GraphLine>,
}

/// この行の列 `from` から次の行の列 `to` への線
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GraphLine {
    pub from: u32,
    pub to: u32,
    pub color: u32,
    /// 未コミットの変更やスタッシュから元のコミットへつなぐ線
    pub dashed: bool,
}

/// グラフに置く1行。`dashed` なら親への線を破線にする
pub(crate) struct Node<'a> {
    pub id: &'a str,
    pub parents: &'a [String],
    pub dashed: bool,
}

/// ページの最後の行で使っていた列。続きのページはここから計算する
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphState {
    lanes: Vec<Option<Lane>>,
    next_color: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Lane {
    expect: String,
    color: u32,
    dashed: bool,
}

impl GraphState {
    fn take_free(&mut self) -> usize {
        match self.lanes.iter().position(|l| l.is_none()) {
            Some(i) => i,
            None => {
                self.lanes.push(None);
                self.lanes.len() - 1
            }
        }
    }

    fn new_color(&mut self) -> u32 {
        let c = self.next_color;
        self.next_color += 1;
        c
    }
}

/// 次の行へ伸びる線(行き先の列は、次の行の位置が決まってから決める)
struct Outgoing {
    from: usize,
    lane: usize,
    expect: String,
    color: u32,
    dashed: bool,
}

/// `nodes` のうち先頭の `cut` 行のグラフと、`cut` 行を置いたあとの状態を返す。
/// `cut` より後ろの行は、最後の行から次の行への線の行き先を決めるためにだけ使う
pub(crate) fn layout(nodes: &[Node], start: GraphState, cut: usize) -> (Vec<GraphCell>, GraphState) {
    let mut state = start;
    let mut snapshot = None;
    let mut placed: Vec<(usize, u32, Vec<Outgoing>)> = Vec::with_capacity(nodes.len());
    for (i, node) in nodes.iter().enumerate() {
        let waiting: Vec<usize> = state.lanes.iter().enumerate().filter(|(_, l)| l.as_ref().is_some_and(|l| l.expect == node.id)).map(|(i, _)| i).collect();
        let (column, color) = match waiting.first() {
            Some(&k) => (k, state.lanes[k].as_ref().map(|l| l.color).unwrap_or(0)),
            None => (state.take_free(), state.new_color()),
        };
        for &k in &waiting {
            state.lanes[k] = None;
        }
        // この行を通り過ぎる線
        let mut out: Vec<Outgoing> = state.lanes.iter().enumerate().filter_map(|(l, lane)| lane.as_ref().map(|lane| Outgoing { from: l, lane: l, expect: lane.expect.clone(), color: lane.color, dashed: lane.dashed })).collect();
        // 親への線。最初の親は同じ列で続け、2つ目以降は待っている列へつなぐか、新しい列を開く
        for (j, parent) in node.parents.iter().enumerate() {
            let existing = if j == 0 { None } else { state.lanes.iter().position(|l| l.as_ref().is_some_and(|l| &l.expect == parent)) };
            let (lane, lane_color) = match existing {
                Some(l) => (l, state.lanes[l].as_ref().map(|l| l.color).unwrap_or(0)),
                None => {
                    let (l, c) = if j == 0 { (column, color) } else { (state.take_free(), state.new_color()) };
                    state.lanes[l] = Some(Lane { expect: parent.clone(), color: c, dashed: node.dashed });
                    (l, c)
                }
            };
            out.push(Outgoing { from: column, lane, expect: parent.clone(), color: lane_color, dashed: node.dashed });
        }
        placed.push((column, color, out));
        if i + 1 == cut {
            snapshot = Some(state.clone());
        }
    }
    let end = snapshot.unwrap_or(state);
    let cells = (0..cut.min(nodes.len()))
        .map(|i| {
            let (column, color, out) = &placed[i];
            let next = nodes.get(i + 1).map(|n| (n.id, placed[i + 1].0));
            let mut lines: Vec<GraphLine> = out
                .iter()
                .map(|o| {
                    let to = match next {
                        Some((id, col)) if id == o.expect => col,
                        _ => o.lane,
                    };
                    GraphLine { from: o.from as u32, to: to as u32, color: o.color, dashed: o.dashed }
                })
                .collect();
            lines.sort_by_key(|l| (l.from, l.to));
            lines.dedup();
            GraphCell { column: *column as u32, color: *color, lines }
        })
        .collect();
    (cells, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes<'a>(spec: &'a [(&'a str, Vec<String>)]) -> Vec<Node<'a>> {
        spec.iter().map(|(id, p)| Node { id, parents: p, dashed: false }).collect()
    }

    fn p(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn 一直線の履歴は1列() {
        let spec = [("c", p(&["b"])), ("b", p(&["a"])), ("a", p(&[]))];
        let (cells, _) = layout(&nodes(&spec), GraphState::default(), 3);
        assert!(cells.iter().all(|c| c.column == 0));
        assert_eq!(cells[0].lines, vec![GraphLine { from: 0, to: 0, color: 0, dashed: false }]);
        assert!(cells[2].lines.is_empty());
    }

    #[test]
    fn マージは2つ目の親を別の列で受けて合流する() {
        // m は a と f のマージ。f は a から分かれたブランチ
        let spec = [("m", p(&["a2", "f"])), ("f", p(&["a"])), ("a2", p(&["a"])), ("a", p(&[]))];
        let (cells, end) = layout(&nodes(&spec), GraphState::default(), 4);
        assert_eq!(cells[0].column, 0);
        assert_eq!(cells[1].column, 1);
        assert_eq!(cells[2].column, 0);
        // f の行から a へ向かう線は、a が来るまで列 1 を通り、a の行で列 0 に合流する
        assert_eq!(cells[2].lines, vec![
            GraphLine { from: 0, to: 0, color: 0, dashed: false },
            GraphLine { from: 1, to: 0, color: 1, dashed: false },
        ]);
        assert!(end.lanes.iter().all(|l| l.is_none()));
    }

    #[test]
    fn 途中で区切っても続きを同じ形で計算できる() {
        let spec = [("m", p(&["a2", "f"])), ("f", p(&["a"])), ("a2", p(&["a"])), ("a", p(&[]))];
        let all = nodes(&spec);
        let (whole, _) = layout(&all, GraphState::default(), 4);
        let (first, state) = layout(&all[..3], GraphState::default(), 2);
        let (second, _) = layout(&all[2..], state, 2);
        assert_eq!([first, second].concat(), whole);
    }
}

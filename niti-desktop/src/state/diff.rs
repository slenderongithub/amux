//! File changes as rows for the diff view, and an approval request's diff text as hunks; a port
//! of niti-app/.../lib/diff.ts. Paired -/+ lines get a word-level highlight span.

use crate::core::types::{Hunk, HunkLine};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Add,
    Del,
    Ctx,
    Gap,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub n: Option<i64>,
    pub text: String,
    /// A character range (start, end) that changed against the paired line.
    pub hi: Option<(usize, usize)>,
}

type Span = Option<(usize, usize)>;

fn mark_change(a: &str, b: &str) -> (Span, Span) {
    let ra: Vec<char> = a.chars().collect();
    let rb: Vec<char> = b.chars().collect();
    let mut p = 0;
    while p < ra.len() && p < rb.len() && ra[p] == rb[p] {
        p += 1;
    }
    let mut s = 0;
    while s < ra.len() - p && s < rb.len() - p && ra[ra.len() - 1 - s] == rb[rb.len() - 1 - s] {
        s += 1;
    }
    let span = |r: &[char]| -> Span {
        let mid = r.len() as isize - p as isize - s as isize;
        if mid <= 0 || mid as usize == r.len() { None } else { Some((p, r.len() - s)) }
    };
    (span(&ra), span(&rb))
}

fn kind_of(k: &str) -> RowKind {
    match k {
        "+" => RowKind::Add,
        "-" => RowKind::Del,
        _ => RowKind::Ctx,
    }
}

pub fn to_rows(hunks: &[Hunk]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (hi, h) in hunks.iter().enumerate() {
        if hi > 0 {
            rows.push(Row { kind: RowKind::Gap, n: None, text: String::new(), hi: None });
        }
        let lines = &h.lines;
        let mut i = 0;
        while i < lines.len() {
            let l = &lines[i];
            if l.k == "-" {
                let mut j = i;
                while j < lines.len() && lines[j].k == "-" {
                    j += 1;
                }
                let mut k = j;
                while k < lines.len() && lines[k].k == "+" {
                    k += 1;
                }
                let dels = &lines[i..j];
                let adds = &lines[j..k];
                let paired = dels.len() == adds.len();
                for (x, d) in dels.iter().enumerate() {
                    let hi = if paired { mark_change(&d.t, &adds[x].t).0 } else { None };
                    rows.push(Row { kind: RowKind::Del, n: d.o, text: d.t.clone(), hi });
                }
                for (x, a) in adds.iter().enumerate() {
                    let hi = if paired { mark_change(&dels[x].t, &a.t).1 } else { None };
                    rows.push(Row { kind: RowKind::Add, n: a.n, text: a.t.clone(), hi });
                }
                i = k;
                continue;
            }
            let n = if l.k == "+" { l.n } else { l.n.or(l.o) };
            rows.push(Row { kind: kind_of(&l.k), n, text: l.t.clone(), hi: None });
            i += 1;
        }
    }
    rows
}

/// A unified diff string (an approval request's `input.diff`) → hunks.
pub fn parse_unified(diff: &str) -> Vec<Hunk> {
    let re_full = regex::Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@").expect("static regex");
    let re_line = regex::Regex::new(r"^@@ line (\d+) @@").expect("static regex");
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut o, mut n) = (0i64, 0i64);
    for raw in diff.split('\n') {
        if let Some(c) = re_full.captures(raw) {
            o = c[1].parse().unwrap_or(1);
            n = c[2].parse().unwrap_or(1);
            hunks.push(Hunk::default());
            continue;
        }
        if let Some(c) = re_line.captures(raw) {
            o = c[1].parse().unwrap_or(1);
            n = o;
            hunks.push(Hunk::default());
            continue;
        }
        if raw.starts_with("---") || raw.starts_with("+++") || raw.starts_with("diff ") || raw.starts_with("index ") {
            continue;
        }
        if hunks.is_empty() {
            hunks.push(Hunk::default());
            o = 1;
            n = 1;
        }
        let cur = &mut hunks.last_mut().expect("pushed above").lines;
        if let Some(t) = raw.strip_prefix('+') {
            cur.push(HunkLine { k: "+".into(), t: t.into(), o: None, n: Some(n) });
            n += 1;
        } else if let Some(t) = raw.strip_prefix('-') {
            cur.push(HunkLine { k: "-".into(), t: t.into(), o: Some(o), n: None });
            o += 1;
        } else if raw.starts_with('\\') {
            continue;
        } else {
            let t = raw.strip_prefix(' ').unwrap_or(raw);
            cur.push(HunkLine { k: " ".into(), t: t.into(), o: Some(o), n: Some(n) });
            o += 1;
            n += 1;
        }
    }
    hunks.retain(|h| !h.lines.is_empty());
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_highlight_on_paired_lines() {
        let hunks = parse_unified("@@ -1,1 +1,1 @@\n-let a = 1;\n+let a = 2;");
        let rows = to_rows(&hunks);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].hi, Some((8, 9)));
        assert_eq!(rows[1].hi, Some((8, 9)));
        assert_eq!(rows[1].n, Some(1));
    }

    #[test]
    fn gap_between_hunks() {
        let hunks = parse_unified("@@ line 3 @@\n a\n+b\n@@ line 9 @@\n c\n");
        let rows = to_rows(&hunks);
        assert!(rows.iter().any(|r| r.kind == RowKind::Gap));
    }
}

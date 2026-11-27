//! The force layout behind the graph, ported from niti-app/.../features/graph/physics.ts (itself
//! web/graph.js): Barnes–Hut repulsion (O(n log n)), Fruchterman–Reingold forces driving damped
//! velocity, normalised gravity, and a hard freeze once the layout is actually still. Pure, so
//! it's testable on its own. Keep the constants in step with web/graph.js (CLAUDE.md rule 2).

#[derive(Debug, Clone)]
pub struct SimNode {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub r: f64,
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SimLink {
    pub s: usize,
    pub t: usize,
}

#[derive(Debug, Clone)]
pub struct SimParams {
    pub link: f64,
    pub charge: f64,
    pub gravity: f64,
    pub alpha: f64,
    pub alpha_decay: f64,
    pub alpha_min: f64,
    pub velocity_decay: f64,
    pub drag_alpha: f64,
}

impl Default for SimParams {
    /// Same values as web/graph.js `sim`: the products run one physics.
    fn default() -> Self {
        SimParams { link: 42., charge: 30., gravity: 6., alpha: 1., alpha_decay: 0.021, alpha_min: 0.0006, velocity_decay: 0.72, drag_alpha: 0.15 }
    }
}

struct Cell {
    x: f64,
    y: f64,
    s: f64,
    mass: f64,
    cx: f64,
    cy: f64,
    body: Option<usize>,
    kids: Option<Box<[Cell; 4]>>,
}

impl Cell {
    fn new(x: f64, y: f64, s: f64) -> Cell {
        Cell { x, y, s, mass: 0., cx: 0., cy: 0., body: None, kids: None }
    }
}

fn build_tree(ns: &[SimNode]) -> Option<Cell> {
    if ns.is_empty() {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for n in ns {
        x0 = x0.min(n.x);
        y0 = y0.min(n.y);
        x1 = x1.max(n.x);
        y1 = y1.max(n.y);
    }
    let mut root = Cell::new(x0, y0, (x1 - x0).max(y1 - y0) + 1.);
    for i in 0..ns.len() {
        insert(&mut root, ns, i, 0);
    }
    Some(root)
}

// The depth/size guard stops coincident nodes subdividing forever: past it, mass accumulates at
// the leaf and Barnes–Hut treats the cluster as one body.
fn insert(node: &mut Cell, ns: &[SimNode], p: usize, depth: u32) {
    node.mass += 1.;
    node.cx += (ns[p].x - node.cx) / node.mass;
    node.cy += (ns[p].y - node.cy) / node.mass;
    if node.s < 1e-3 || depth > 48 {
        return;
    }
    if node.kids.is_none() && node.body.is_none() {
        node.body = Some(p);
        return;
    }
    if node.kids.is_none() {
        let h = node.s / 2.;
        node.kids = Some(Box::new([Cell::new(node.x, node.y, h), Cell::new(node.x + h, node.y, h), Cell::new(node.x, node.y + h, h), Cell::new(node.x + h, node.y + h, h)]));
        if let Some(b) = node.body.take() {
            place(node, ns, b, depth);
        }
    }
    place(node, ns, p, depth);
}

fn place(node: &mut Cell, ns: &[SimNode], p: usize, depth: u32) {
    let h = node.s / 2.;
    let i = (if ns[p].x >= node.x + h { 1 } else { 0 }) + (if ns[p].y >= node.y + h { 2 } else { 0 });
    if let Some(kids) = node.kids.as_mut() {
        insert(&mut kids[i], ns, p, depth + 1);
    }
}

/// A tiny deterministic jitter for coincident points (the JS uses Math.random).
fn jitter(seed: &mut u64) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % 10_000) as f64 / 10_000. - 0.5
}

fn repulse(tree: &Cell, ns: &[SimNode], p: usize, k2: f64, theta: f64, out: &mut (f64, f64), seed: &mut u64) {
    if tree.mass == 0. || tree.body == Some(p) && tree.kids.is_none() {
        return;
    }
    let mut dx = ns[p].x - tree.cx;
    let mut dy = ns[p].y - tree.cy;
    let mut d2 = dx * dx + dy * dy;
    if d2 < 1e-6 {
        dx = jitter(seed) * 0.1;
        dy = jitter(seed) * 0.1;
        d2 = dx * dx + dy * dy;
    }
    match &tree.kids {
        Some(kids) if tree.s * tree.s >= theta * theta * d2 => {
            for c in kids.iter() {
                repulse(c, ns, p, k2, theta, out, seed);
            }
        }
        _ => {
            let f = k2 * tree.mass / d2;
            out.0 += dx * f;
            out.1 += dy * f;
        }
    }
}

// Hard collision: overlapping circles (plus room for a label) are pushed apart by position, not
// force, so they separate even late in the cooldown when alpha has decayed.
const PAD: f64 = 10.;

fn collect_near(tree: &Cell, x: f64, y: f64, reach: f64, out: &mut Vec<usize>) {
    if tree.mass == 0. {
        return;
    }
    if x + reach < tree.x || x - reach > tree.x + tree.s || y + reach < tree.y || y - reach > tree.y + tree.s {
        return;
    }
    if let Some(kids) = &tree.kids {
        for c in kids.iter() {
            collect_near(c, x, y, reach, out);
        }
        return;
    }
    if let Some(b) = tree.body {
        out.push(b);
    }
}

fn collide(ns: &mut [SimNode], p: usize, q: usize, seed: &mut u64) {
    if p == q {
        return;
    }
    let min = ns[p].r + ns[q].r + PAD;
    let mut dx = ns[p].x - ns[q].x;
    let mut dy = ns[p].y - ns[q].y;
    let mut d = dx.hypot(dy);
    if d >= min {
        return;
    }
    if d < 1e-6 {
        dx = jitter(seed);
        dy = jitter(seed);
        d = dx.hypot(dy).max(1e-6);
    }
    let push = (min - d) / d;
    let pf = if ns[p].pinned { 0. } else if ns[q].pinned { 1. } else { 0.5 };
    let qf = if ns[q].pinned { 0. } else if ns[p].pinned { 1. } else { 0.5 };
    ns[p].x += dx * push * pf;
    ns[p].y += dy * push * pf;
    ns[q].x -= dx * push * qf;
    ns[q].y -= dy * push * qf;
}

fn freeze(nodes: &mut [SimNode], sim: &mut SimParams) {
    sim.alpha = 0.;
    for p in nodes {
        p.vx = 0.;
        p.vy = 0.;
    }
}

/// One 60Hz step. Returns false when the layout is frozen (nothing moved).
pub fn tick(nodes: &mut [SimNode], links: &[SimLink], sim: &mut SimParams, dragging: Option<usize>) -> bool {
    let n = nodes.len();
    if n == 0 {
        return false;
    }
    if dragging.is_some() {
        sim.alpha = sim.alpha.max(sim.drag_alpha);
    }
    if sim.alpha < sim.alpha_min {
        if sim.alpha > 0. {
            freeze(nodes, sim);
        }
        return false;
    }
    sim.alpha *= 1. - sim.alpha_decay;
    let a = sim.alpha;
    let k = sim.link;
    let krep = k * k * (sim.charge / 30.);
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut disp = vec![(0.0f64, 0.0f64); n];
    if let Some(tree) = build_tree(nodes) {
        for (i, d) in disp.iter_mut().enumerate() {
            repulse(&tree, nodes, i, krep, 0.9, d, &mut seed);
        }
    }
    for l in links {
        let (s, t) = (&nodes[l.s], &nodes[l.t]);
        let ex = t.x - s.x;
        let ey = t.y - s.y;
        let d = ex.hypot(ey);
        let d = if d == 0. { 1. } else { d };
        let fa = d * 0.9 / k;
        disp[l.s].0 += ex * fa;
        disp[l.s].1 += ey * fa;
        disp[l.t].0 -= ex * fa;
        disp[l.t].1 -= ey * fa;
    }
    let (mut cx, mut cy) = (0., 0.);
    for p in nodes.iter() {
        cx += p.x;
        cy += p.y;
    }
    cx /= n as f64;
    cy /= n as f64;
    let spread = 160f64.max((n as f64).sqrt() * 46.);
    let grav = (sim.gravity / 6.) * krep * n as f64 / (spread * spread);
    let cap = k * 0.5;
    let vd = sim.velocity_decay;
    let mut vmax = 0.0f64;
    for (i, p) in nodes.iter_mut().enumerate() {
        if Some(i) == dragging || p.pinned {
            p.vx = 0.;
            p.vy = 0.;
            continue;
        }
        let mut gx = disp[i].0 + (cx - p.x) * grav;
        let mut gy = disp[i].1 + (cy - p.y) * grav;
        let dl = gx.hypot(gy);
        if dl > cap {
            let sc = cap / dl;
            gx *= sc;
            gy *= sc;
        }
        p.vx = (p.vx + gx * a) * vd;
        p.vy = (p.vy + gy * a) * vd;
        p.x += p.vx;
        p.y += p.vy;
        vmax = vmax.max(p.vx * p.vx + p.vy * p.vy);
    }
    let rmax = nodes.iter().map(|p| p.r).fold(0., f64::max);
    if let Some(after) = build_tree(nodes) {
        let mut near = Vec::new();
        for p in 0..n {
            near.clear();
            collect_near(&after, nodes[p].x, nodes[p].y, nodes[p].r + rmax + PAD, &mut near);
            for &q in &near {
                collide(nodes, p, q, &mut seed);
            }
        }
    }
    if dragging.is_none() && vmax < 0.0025 {
        freeze(nodes, sim);
    }
    true
}

/// Golden-angle spiral seeding: new nodes spread evenly, not piled at the origin.
pub fn seed_position(i: usize, total: usize) -> (f64, f64) {
    let spread = 120f64.max((total as f64).sqrt() * 46.);
    let a = i as f64 * 2.399963;
    let r = spread * ((i + 1) as f64).sqrt() / ((total + 1) as f64).sqrt();
    (a.cos() * r, a.sin() * r)
}

pub fn ring_position(i: usize, total: usize) -> (f64, f64) {
    let r = if total > 1 { 70. + total as f64 * 22. } else { 0. };
    let a = i as f64 / total as f64 * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
    (a.cos() * r, a.sin() * r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(n: usize) -> Vec<SimNode> {
        (0..n)
            .map(|i| {
                let (x, y) = seed_position(i, n);
                SimNode { x, y, vx: 0., vy: 0., r: 5., pinned: false }
            })
            .collect()
    }

    #[test]
    fn settles_and_freezes() {
        let mut ns = nodes(40);
        let links: Vec<SimLink> = (1..40).map(|i| SimLink { s: i - 1, t: i }).collect();
        let mut sim = SimParams::default();
        let mut steps = 0;
        while tick(&mut ns, &links, &mut sim, None) && steps < 5000 {
            steps += 1;
        }
        assert!(steps < 5000, "never froze");
        assert_eq!(sim.alpha, 0.);
        assert!(ns.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn collisions_separate_coincident_nodes() {
        let mut ns: Vec<SimNode> = (0..5).map(|_| SimNode { x: 0., y: 0., vx: 0., vy: 0., r: 5., pinned: false }).collect();
        let mut sim = SimParams::default();
        for _ in 0..200 {
            tick(&mut ns, &[], &mut sim, None);
        }
        for i in 0..5 {
            for j in i + 1..5 {
                assert!((ns[i].x - ns[j].x).hypot(ns[i].y - ns[j].y) > 5., "{i} and {j} still overlap");
            }
        }
    }

    #[test]
    fn pinned_never_moves() {
        let mut ns = nodes(10);
        ns[3].pinned = true;
        let (x, y) = (ns[3].x, ns[3].y);
        let mut sim = SimParams::default();
        for _ in 0..50 {
            tick(&mut ns, &[], &mut sim, None);
        }
        assert_eq!((ns[3].x, ns[3].y), (x, y));
    }
}

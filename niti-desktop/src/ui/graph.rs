//! The graph page (niti-app/.../features/graph): the project's import graph or the team's message
//! graph on one canvas. The engine is a port of engine.ts (itself web/graph.js): physics on a
//! fixed 60Hz step (state/physics.rs), an eased camera (zoom to the cursor, pan with flick-glide,
//! fit), hover and search highlighting that fades, batched edges with arrows, collision-aware
//! labels, message pulses, a clickable minimap, drag to pin, and no redraws once it has settled.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::switch::Switch;
use gpui_component::Sizable as _;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use super::kit::{self, ic, icon};
use super::session::message_color;
use super::theme::{FONT, MONO, R_LG, R_XL, Tokens, tint, tokens};
use super::workspace::{Page, Workspace};
use crate::core::types::FileGraph;
use crate::state::format::fmt_tokens;
use crate::state::physics::{SimLink, SimNode, SimParams, ring_position, seed_position, tick};
use crate::state::reducer::AgentStatus;

const STEP: f64 = 1000. / 60.;
const MINI_W: f32 = 150.;
const MINI_H: f32 = 110.;
const MINI_PAD: f32 = 8.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Project,
    Agents,
}

#[derive(Clone)]
struct GNode {
    id: String,
    label: String,
    group: String,
    color: Hsla,
    deg: usize,
    hl: f32,
    slot: usize,
    status: Option<AgentStatus>,
    lead: bool,
}

struct Pulse {
    a: String,
    b: String,
    color: Hsla,
    born: Instant,
}

#[derive(Clone, Copy)]
struct Cam {
    cx: f64,
    cy: f64,
    k: f64,
    tcx: f64,
    tcy: f64,
    tk: f64,
}

pub struct GraphView {
    ws: WeakEntity<Workspace>,
    mode: Mode,
    nodes: Vec<GNode>,
    sim_nodes: Vec<SimNode>,
    links: Vec<SimLink>,
    sim: SimParams,
    by_id: HashMap<String, usize>,
    adj: Vec<HashSet<usize>>,
    label_order: Vec<usize>,
    pulses: Vec<Pulse>,
    hover: Option<usize>,
    selected: Option<usize>,
    dragging: Option<usize>,
    search_hits: HashSet<usize>,
    search_term: String,
    cam: Cam,
    auto_fit: bool,
    glide: Option<(f64, f64)>,
    over_mini: bool,
    last_t: Option<Instant>,
    phys_acc: f64,
    dim_amt: f32,
    last_focus: Option<usize>,
    fading: bool,
    w: f32,
    h: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    pan_last: Option<Point<f32>>,
    pan_v: (f64, f64),
    pan_t: Instant,
    grab: (f64, f64),
    mini_drag: bool,
    show_labels: bool,
    fitted: bool,
    pub_hover_pos: Point<f32>,
    // page state
    graph: Option<FileGraph>,
    loading: bool,
    err: Option<String>,
    epoch: Option<u64>,
    search: Entity<InputState>,
    forces_open: bool,
    sliders: Vec<(&'static str, Entity<SliderState>)>,
    seen_msgs: usize,
    roster_key: String,
    focus: FocusHandle,
    dark: bool,
    _subs: Vec<Subscription>,
}

actions!(niti_graph, [FocusSearch, Fit, ProjectMode, AgentsMode, ClearGraph]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("/", FocusSearch, Some("Graph")),
        KeyBinding::new("f", Fit, Some("Graph")),
        KeyBinding::new("1", ProjectMode, Some("Graph")),
        KeyBinding::new("2", AgentsMode, Some("Graph")),
        KeyBinding::new("escape", ClearGraph, Some("Graph")),
    ]);
}

fn ease(dt: f64, tau: f64) -> f64 {
    1. - (-dt / tau).exp()
}

impl GraphView {
    pub fn new(ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> GraphView {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find a file…"));
        let mut subs = vec![cx.subscribe_in(&search, window, |g, s, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = s.read(cx).value().to_string();
                g.set_search(&q);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                g.fly_to_search();
                window.focus(&g.focus, cx);
                cx.notify();
            }
            _ => {}
        })];
        let mut sliders = Vec::new();
        for (key, min, max, v) in [("link", 10., 120., 42.), ("charge", 5., 120., 30.), ("gravity", 0., 30., 6.)] {
            let st = cx.new(|_| SliderState::new().min(min).max(max).step(1.).default_value(v));
            subs.push(cx.subscribe(&st, move |g, _, ev: &SliderEvent, cx| {
                let SliderEvent::Change(v) = ev else { return };
                let v = v.start() as f64;
                match key {
                    "link" => g.sim.link = v,
                    "charge" => g.sim.charge = v,
                    _ => g.sim.gravity = v,
                }
                g.reheat(0.6);
                cx.notify();
            }));
            sliders.push((key, st));
        }
        GraphView {
            ws,
            mode: Mode::Project,
            nodes: Vec::new(),
            sim_nodes: Vec::new(),
            links: Vec::new(),
            sim: SimParams::default(),
            by_id: HashMap::new(),
            adj: Vec::new(),
            label_order: Vec::new(),
            pulses: Vec::new(),
            hover: None,
            selected: None,
            dragging: None,
            search_hits: HashSet::new(),
            search_term: String::new(),
            cam: Cam { cx: 0., cy: 0., k: 1., tcx: 0., tcy: 0., tk: 1. },
            auto_fit: false,
            glide: None,
            over_mini: false,
            last_t: None,
            phys_acc: 0.,
            dim_amt: 0.,
            last_focus: None,
            fading: false,
            w: 800.,
            h: 600.,
            bounds: Rc::new(Cell::new(Bounds::default())),
            pan_last: None,
            pan_v: (0., 0.),
            pan_t: Instant::now(),
            grab: (0., 0.),
            mini_drag: false,
            show_labels: true,
            fitted: false,
            pub_hover_pos: point(0., 0.),
            graph: None,
            loading: true,
            err: None,
            epoch: None,
            search,
            forces_open: false,
            sliders,
            seen_msgs: 0,
            roster_key: String::new(),
            focus: cx.focus_handle(),
            dark: true,
            _subs: subs,
        }
    }

    // --- the model ---------------------------------------------------------------------------

    fn set_graph(&mut self, raw: Vec<GNode>, edges: Vec<(String, String)>) {
        let prev_links = self.links.len();
        let before: Vec<String> = self.nodes.iter().map(|n| n.id.clone()).collect();
        let prev: HashMap<String, (usize, f32)> = self.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), (i, n.hl))).collect();
        let total = raw.len();
        let mut sim_nodes = Vec::with_capacity(total);
        let mut nodes = Vec::with_capacity(total);
        for (i, mut n) in raw.into_iter().enumerate() {
            let old = prev.get(&n.id).map(|(j, hl)| (self.sim_nodes[*j].clone(), *hl));
            let pinned = old.as_ref().is_some_and(|(o, _)| o.pinned);
            let (x, y) = if self.mode == Mode::Agents && !pinned {
                ring_position(i, total)
            } else if let Some((o, _)) = &old {
                (o.x, o.y)
            } else {
                seed_position(i, total)
            };
            n.hl = old.as_ref().map(|(_, hl)| *hl).unwrap_or(1.);
            n.deg = 0;
            sim_nodes.push(SimNode { x, y, vx: 0., vy: 0., r: 4., pinned });
            nodes.push(n);
        }
        self.by_id = nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();
        self.links = edges.iter().filter_map(|(a, b)| match (self.by_id.get(a), self.by_id.get(b)) {
            (Some(&s), Some(&t)) if s != t => Some(SimLink { s, t }),
            _ => None,
        }).collect();
        self.adj = vec![HashSet::new(); nodes.len()];
        for l in &self.links {
            self.adj[l.s].insert(l.t);
            self.adj[l.t].insert(l.s);
            nodes[l.s].deg += 1;
            nodes[l.t].deg += 1;
        }
        for (i, n) in nodes.iter().enumerate() {
            sim_nodes[i].r = if self.mode == Mode::Agents { 22. } else { 4. + (n.deg as f64).sqrt() * 2.4 };
        }
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by(|a, b| sim_nodes[*b].r.total_cmp(&sim_nodes[*a].r));
        self.label_order = order;
        let keep = |i: Option<usize>, by: &HashMap<String, usize>| i.and_then(|i| before.get(i)).and_then(|id| by.get(id).copied());
        self.selected = keep(self.selected, &self.by_id);
        self.hover = keep(self.hover, &self.by_id);
        self.dragging = keep(self.dragging, &self.by_id);
        self.last_focus = None;
        let changed = nodes.len() != prev.len() || self.links.len() != prev_links || nodes.iter().any(|n| !prev.contains_key(&n.id));
        self.nodes = nodes;
        self.sim_nodes = sim_nodes;
        self.reheat(if changed { 1. } else { 0.06 });
        let term = self.search_term.clone();
        self.set_search(&term);
    }

    fn recolor(&mut self, t: &Tokens) {
        if self.mode != Mode::Project {
            return;
        }
        let groups = [t.agents[0], t.agents[1], t.agents[2], t.agents[3], t.agents[4], t.agents[5], t.primary, t.info];
        let mut gi: HashMap<String, Hsla> = HashMap::new();
        for n in &mut self.nodes {
            let k = gi.len();
            let c = *gi.entry(n.group.clone()).or_insert(groups[k % groups.len()]);
            n.color = c;
        }
    }

    fn groups(&self) -> Vec<(String, Hsla, usize)> {
        let mut m: Vec<(String, Hsla, usize)> = Vec::new();
        for n in &self.nodes {
            match m.iter_mut().find(|g| g.0 == n.group) {
                Some(g) => g.2 += 1,
                None => m.push((n.group.clone(), n.color, 1)),
            }
        }
        m.sort_by_key(|g| std::cmp::Reverse(g.2));
        m
    }

    fn set_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        self.selected = None;
        self.hover = None;
        self.pulses.clear();
        self.fitted = false;
        self.set_graph(Vec::new(), Vec::new());
        self.roster_key.clear();
        // Back to the project: lay out the graph already fetched (the epoch hasn't moved, so
        // sync won't fetch it again).
        if m == Mode::Project && self.graph.is_some() {
            self.apply_project(cx);
        }
        self.search.update(cx, |_, _| {});
        cx.notify();
    }

    fn set_search(&mut self, term: &str) -> usize {
        self.search_term = term.trim().to_lowercase();
        self.search_hits = if self.search_term.is_empty() {
            HashSet::new()
        } else {
            self.nodes.iter().enumerate().filter(|(_, n)| n.label.to_lowercase().contains(&self.search_term) || n.id.to_lowercase().contains(&self.search_term)).map(|(i, _)| i).collect()
        };
        self.search_hits.len()
    }

    fn fly_to_search(&mut self) {
        if let Some(best) = self.search_hits.iter().copied().max_by_key(|i| self.nodes[*i].deg) {
            self.focus_index(best);
        }
    }

    fn focus_node(&mut self, id: &str) {
        if let Some(&i) = self.by_id.get(id) {
            self.focus_index(i);
        }
    }

    fn focus_index(&mut self, i: usize) {
        self.selected = Some(i);
        self.auto_fit = false;
        self.glide = None;
        let k = self.cam.k.max(1.4);
        self.centre_on(self.sim_nodes[i].x, self.sim_nodes[i].y, k);
    }

    fn reheat(&mut self, v: f64) {
        self.sim.alpha = self.sim.alpha.max(v);
    }

    fn unpin_all(&mut self) {
        for n in &mut self.sim_nodes {
            n.pinned = false;
        }
        self.reheat(0.5);
        self.fit(true);
    }

    fn fit(&mut self, animate: bool) {
        if self.nodes.is_empty() {
            return;
        }
        self.glide = None;
        self.fit_target();
        self.auto_fit = true;
        if !animate {
            self.cam.cx = self.cam.tcx;
            self.cam.cy = self.cam.tcy;
            self.cam.k = self.cam.tk;
        }
    }

    fn zoom_by(&mut self, f: f64) {
        self.zoom_at(self.w as f64 / 2., self.h as f64 / 2., f);
    }

    // --- the camera --------------------------------------------------------------------------

    fn to_screen(&self, wx: f64, wy: f64) -> (f64, f64) {
        ((wx - self.cam.cx) * self.cam.k + self.w as f64 / 2., (wy - self.cam.cy) * self.cam.k + self.h as f64 / 2.)
    }
    fn to_world(&self, sx: f64, sy: f64) -> (f64, f64) {
        (self.cam.cx + (sx - self.w as f64 / 2.) / self.cam.k, self.cam.cy + (sy - self.h as f64 / 2.) / self.cam.k)
    }
    /// The free area the camera frames, clear of the floating toolbars.
    fn free(&self) -> (f64, f64, f64, f64) {
        let (t, r, b, l) = (70., 20., 20., 20.);
        (l, t, (l + 120.0f64).max(self.w as f64 - r), (t + 120.0f64).max(self.h as f64 - b))
    }
    fn centre_on(&mut self, wx: f64, wy: f64, k: f64) {
        let (x0, y0, x1, y1) = self.free();
        self.cam.tk = k;
        self.cam.tcx = wx + (self.w as f64 / 2. - (x0 + x1) / 2.) / k;
        self.cam.tcy = wy + (self.h as f64 / 2. - (y0 + y1) / 2.) / k;
    }
    fn fit_target(&mut self) {
        let (mut a, mut b, mut c, mut d) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for n in &self.sim_nodes {
            a = a.min(n.x - n.r);
            b = b.min(n.y - n.r - 4.);
            c = c.max(n.x + n.r);
            d = d.max(n.y + n.r + 18.);
        }
        let (x0, y0, x1, y1) = self.free();
        let vw = (x1 - x0).max(120.);
        let vh = (y1 - y0).max(120.);
        let span = |v: f64| if v == 0. { 1. } else { v };
        let k = (0.88 * (vw / span(c - a)).min(vh / span(d - b))).max(0.04).min(if self.mode == Mode::Agents { 1.6 } else { 4. });
        self.centre_on((a + c) / 2., (b + d) / 2., k);
    }
    fn zoom_at(&mut self, sx: f64, sy: f64, factor: f64) {
        self.auto_fit = false;
        self.glide = None;
        let k0 = self.cam.tk;
        let k1 = (k0 * factor).clamp(0.04, 8.);
        if k1 == k0 {
            return;
        }
        let wx = self.cam.tcx + (sx - self.w as f64 / 2.) / k0;
        let wy = self.cam.tcy + (sy - self.h as f64 / 2.) / k0;
        self.cam.tk = k1;
        self.cam.tcx = wx - (sx - self.w as f64 / 2.) / k1;
        self.cam.tcy = wy - (sy - self.h as f64 / 2.) / k1;
    }
    fn cam_settled(&self) -> bool {
        let c = self.cam;
        c.cx == c.tcx && c.cy == c.tcy && c.k == c.tk
    }

    // --- the frame loop ----------------------------------------------------------------------

    /// Advances physics, the camera and the fades. True while something still moves.
    fn step(&mut self) -> bool {
        let now = Instant::now();
        let dt = self.last_t.map(|l| (now - l).as_secs_f64() * 1000.).unwrap_or(STEP).min(64.);
        self.last_t = Some(now);
        self.phys_acc += dt;
        let mut steps = 0;
        let mut moved = false;
        while self.phys_acc >= STEP && steps < 4 {
            if self.mode == Mode::Agents {
                for p in &mut self.sim_nodes {
                    p.vx = 0.;
                    p.vy = 0.;
                }
                self.sim.alpha = 0.;
            } else {
                moved |= tick(&mut self.sim_nodes, &self.links, &mut self.sim, self.dragging);
            }
            self.phys_acc -= STEP;
            steps += 1;
        }
        if steps == 4 {
            self.phys_acc = 0.;
        }
        if let Some((gx, gy)) = self.glide {
            self.cam.cx += gx * dt;
            self.cam.cy += gy * dt;
            self.cam.tcx = self.cam.cx;
            self.cam.tcy = self.cam.cy;
            let dd = (-dt / 260.).exp();
            let (nx, ny) = (gx * dd, gy * dd);
            self.glide = if nx.hypot(ny) * self.cam.k < 0.02 { None } else { Some((nx, ny)) };
        }
        let s = ease(dt, 90.);
        let c = &mut self.cam;
        c.cx += (c.tcx - c.cx) * s;
        c.cy += (c.tcy - c.cy) * s;
        c.k += (c.tk - c.k) * s;
        if (c.tk - c.k).abs() < c.tk * 2e-4 {
            c.k = c.tk;
        }
        if (c.tcx - c.cx).abs() * c.k < 0.02 {
            c.cx = c.tcx;
        }
        if (c.tcy - c.cy).abs() * c.k < 0.02 {
            c.cy = c.tcy;
        }
        if self.auto_fit && !self.nodes.is_empty() {
            self.fit_target();
            if self.sim.alpha == 0. && self.cam_settled() {
                self.auto_fit = false;
            }
        }
        self.update_fades(dt);
        self.pulses.retain(|p| p.born.elapsed().as_millis() < 1600);
        let working = self.mode == Mode::Agents && self.nodes.iter().any(|n| n.status == Some(AgentStatus::Working));
        moved || self.sim.alpha != 0. || self.dragging.is_some() || self.auto_fit || self.fading || !self.pulses.is_empty() || !self.cam_settled() || self.glide.is_some() || working
    }

    fn update_fades(&mut self, dt: f64) {
        let s = ease(dt, 60.) as f32;
        let focus = self.selected.or(self.hover);
        if focus.is_some() {
            self.last_focus = focus;
        }
        let dim_t = if focus.is_some() || !self.search_hits.is_empty() { 1. } else { 0. };
        self.fading = (dim_t - self.dim_amt).abs() > 0.002;
        self.dim_amt = if self.fading { self.dim_amt + (dim_t - self.dim_amt) * s } else { dim_t };
        for i in 0..self.nodes.len() {
            let near = focus.map(|f| f == i || self.adj[f].contains(&i)).unwrap_or(true);
            let want = if near && (self.search_hits.is_empty() || self.search_hits.contains(&i)) { 1. } else { 0. };
            let n = &mut self.nodes[i];
            let d = want - n.hl;
            if d.abs() > 0.002 {
                n.hl += d * s;
                self.fading = true;
            } else {
                n.hl = want;
            }
        }
    }

    fn mini_rect(&self) -> Option<(f32, f32, f64, f64, f64)> {
        if self.nodes.len() < 12 || self.mode != Mode::Project {
            return None;
        }
        let x = self.w - MINI_W - 14.;
        let y = self.h - 20. - MINI_H;
        let (mut a, mut b, mut c, mut d) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for n in &self.sim_nodes {
            a = a.min(n.x);
            b = b.min(n.y);
            c = c.max(n.x);
            d = d.max(n.y);
        }
        let span = |v: f64| if v == 0. { 1. } else { v };
        let sc = ((MINI_W - MINI_PAD * 2.) as f64 / span(c - a)).min((MINI_H - MINI_PAD * 2.) as f64 / span(d - b));
        Some((x, y, a, b, sc))
    }
    fn in_mini(&self, sx: f32, sy: f32) -> bool {
        self.mini_rect().is_some_and(|(x, y, ..)| sx >= x && sx <= x + MINI_W && sy >= y && sy <= y + MINI_H)
    }
    fn mini_to_world(&self, sx: f32, sy: f32) -> Option<(f64, f64)> {
        let (x, y, a, b, sc) = self.mini_rect()?;
        Some((a + (sx - x - MINI_PAD) as f64 / sc, b + (sy - y - MINI_PAD) as f64 / sc))
    }

    fn pick(&self, sx: f32, sy: f32) -> Option<usize> {
        let (wx, wy) = self.to_world(sx as f64, sy as f64);
        let mut best = None;
        let mut bd = f64::INFINITY;
        for (i, n) in self.sim_nodes.iter().enumerate() {
            let d = (n.x - wx).hypot(n.y - wy);
            if d < n.r + 6. / self.cam.k && d < bd {
                bd = d;
                best = Some(i);
            }
        }
        best
    }

    fn local(&self, p: Point<Pixels>) -> Point<f32> {
        let o = self.bounds.get().origin;
        point((p.x - o.x).as_f32(), (p.y - o.y).as_f32())
    }

    // --- input -------------------------------------------------------------------------------

    fn on_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let p = self.local(e.position);
        self.auto_fit = false;
        self.glide = None;
        if e.click_count == 2 {
            if self.in_mini(p.x, p.y) {
                return;
            }
            match self.pick(p.x, p.y) {
                Some(h) => {
                    self.sim_nodes[h].pinned = false;
                    self.reheat(0.3);
                }
                None => self.fit(true),
            }
            return cx.notify();
        }
        if self.in_mini(p.x, p.y) {
            self.mini_drag = true;
            self.hover = None;
            if let Some((wx, wy)) = self.mini_to_world(p.x, p.y) {
                let k = self.cam.tk;
                self.centre_on(wx, wy, k);
            }
            return cx.notify();
        }
        match self.pick(p.x, p.y) {
            Some(hit) => {
                let (wx, wy) = self.to_world(p.x as f64, p.y as f64);
                self.dragging = Some(hit);
                self.selected = Some(hit);
                self.grab = (self.sim_nodes[hit].x - wx, self.sim_nodes[hit].y - wy);
                self.sim_nodes[hit].pinned = true;
                let a = self.sim.drag_alpha;
                self.reheat(a);
            }
            None => {
                self.selected = None;
                self.pan_last = Some(p);
                self.pan_v = (0., 0.);
                self.pan_t = Instant::now();
            }
        }
        cx.notify();
    }

    fn on_move(&mut self, e: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let p = self.local(e.position);
        self.pub_hover_pos = p;
        if self.mini_drag {
            if let Some((wx, wy)) = self.mini_to_world(p.x, p.y) {
                let k = self.cam.tk;
                self.centre_on(wx, wy, k);
                self.cam.cx = self.cam.tcx;
                self.cam.cy = self.cam.tcy;
            }
            return cx.notify();
        }
        if let Some(d) = self.dragging {
            let (wx, wy) = self.to_world(p.x as f64, p.y as f64);
            let n = &mut self.sim_nodes[d];
            n.x = wx + self.grab.0;
            n.y = wy + self.grab.1;
            n.vx = 0.;
            n.vy = 0.;
            let a = self.sim.drag_alpha;
            self.reheat(a);
            return cx.notify();
        }
        if let Some(last) = self.pan_last {
            let (dx, dy) = ((p.x - last.x) as f64, (p.y - last.y) as f64);
            self.cam.cx -= dx / self.cam.k;
            self.cam.cy -= dy / self.cam.k;
            self.cam.tcx = self.cam.cx;
            self.cam.tcy = self.cam.cy;
            self.pan_last = Some(p);
            let dt = (self.pan_t.elapsed().as_secs_f64() * 1000.).max(1.);
            self.pan_t = Instant::now();
            self.pan_v = (self.pan_v.0 * 0.6 + dx / dt * 0.4, self.pan_v.1 * 0.6 + dy / dt * 0.4);
            return cx.notify();
        }
        let over = self.in_mini(p.x, p.y);
        let changed = over != self.over_mini;
        self.over_mini = over;
        let h = if over { None } else { self.pick(p.x, p.y) };
        if h != self.hover || changed || h.is_some() {
            self.hover = h;
            cx.notify();
        }
    }

    fn on_up(&mut self, _e: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.pan_last.is_some() && self.pan_t.elapsed().as_millis() < 90 && self.pan_v.0.hypot(self.pan_v.1) > 0.06 {
            self.glide = Some((-self.pan_v.0 / self.cam.k, -self.pan_v.1 / self.cam.k));
        }
        self.dragging = None;
        self.pan_last = None;
        self.mini_drag = false;
        cx.notify();
    }

    fn on_wheel(&mut self, e: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let p = self.local(e.position);
        let dy = match e.delta {
            ScrollDelta::Pixels(d) => d.y.as_f32() as f64,
            ScrollDelta::Lines(l) => l.y as f64 * 16.,
        };
        // Wheel up zooms in, around the cursor; a trackpad pinch arrives with control held.
        let rate = if e.modifiers.control { 0.01 } else { 0.0015 };
        self.zoom_at(p.x as f64, p.y as f64, (dy * rate).exp());
        cx.notify();
    }

    // --- data in -------------------------------------------------------------------------------

    fn sync(&mut self, ws: &GraphInput, t: &Tokens, cx: &mut Context<Self>) {
        if self.dark != t.dark {
            self.dark = t.dark;
            self.recolor(t);
        }
        match self.mode {
            Mode::Project => {
                if self.epoch != Some(ws.file_epoch) {
                    self.epoch = Some(ws.file_epoch);
                    let api = ws.api.clone();
                    let task = cx.background_executor().spawn(async move { api.graph() });
                    cx.spawn(async move |this, cx| {
                        let r = task.await;
                        let _ = this.update(cx, |g, cx| {
                            g.loading = false;
                            match r {
                                Ok(fg) => {
                                    g.err = None;
                                    g.graph = Some(fg);
                                    g.apply_project(cx);
                                }
                                Err(e) => g.err = Some(e.to_string()),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            Mode::Agents => {
                // Message edges, both directions as one; the lead at the hub of a star until real
                // traffic draws its own.
                let order: Vec<String> = ws.agents.iter().map(|a| a.0.clone()).collect();
                let known: HashSet<&String> = order.iter().collect();
                let lead = ws.lead.clone().or(order.first().cloned()).unwrap_or_default();
                let mut set: Vec<(String, String)> = Vec::new();
                let mut seen = HashSet::new();
                for m in &ws.messages {
                    let tos: Vec<String> = if m.to == "*" { order.iter().filter(|id| **id != m.from).cloned().collect() } else { vec![m.to.clone()] };
                    for to in tos {
                        if !known.contains(&m.from) || !known.contains(&to) {
                            continue;
                        }
                        let k = if m.from < to { format!("{}\0{}", m.from, to) } else { format!("{}\0{}", to, m.from) };
                        if seen.insert(k) {
                            set.push((m.from.clone(), to));
                        }
                    }
                }
                let edges = if set.is_empty() { order.iter().filter(|id| **id != lead).map(|id| (lead.clone(), id.clone())).collect() } else { set };
                let key = format!("{}|{:?}|{lead}|{}", order.join(","), edges, t.dark);
                if key != self.roster_key {
                    self.roster_key = key;
                    let raw: Vec<GNode> = ws.agents.iter().map(|(id, role, index, status)| GNode { id: id.clone(), label: role.clone(), group: "agent".into(), color: t.agent(*index), deg: 0, hl: 1., slot: *index, status: Some(*status), lead: *id == lead }).collect();
                    self.set_graph(raw, edges);
                    if !self.fitted {
                        self.fitted = true;
                        self.fit(false);
                    }
                }
                for n in &mut self.nodes {
                    if let Some(a) = ws.agents.iter().find(|a| a.0 == n.id) {
                        n.status = Some(a.3);
                    }
                }
                // New messages → pulses.
                let fresh: Vec<_> = ws.messages.iter().skip(self.seen_msgs).cloned().collect();
                self.seen_msgs = ws.messages.len();
                for m in fresh {
                    let tos: Vec<String> = if m.to == "*" { order.iter().filter(|id| **id != m.from).cloned().collect() } else { vec![m.to.clone()] };
                    for to in tos {
                        if self.by_id.contains_key(&m.from) && self.by_id.contains_key(&to) {
                            self.pulses.push(Pulse { a: m.from.clone(), b: to, color: message_color(&m.kind, t), born: Instant::now() });
                        }
                    }
                }
            }
        }
    }

    fn apply_project(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.graph.clone() else { return };
        let re = regex::Regex::new(r"\.(ts|tsx|js|jsx|mjs|cjs|py|go)$").expect("static regex");
        let raw: Vec<GNode> = g.nodes.iter().map(|n| GNode { id: n.id.clone(), label: re.replace(&n.label, "").to_string(), group: n.group.clone(), color: transparent_black(), deg: 0, hl: 1., slot: 0, status: None, lead: false }).collect();
        let edges = g.edges.iter().map(|e| (e.from.clone(), e.to.clone())).collect();
        self.set_graph(raw, edges);
        let t = tokens(cx).clone();
        self.recolor(&t);
        if !self.fitted {
            self.fitted = true;
            // Let a few frames of layout happen before the first framing.
            self.auto_fit = true;
        }
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        if let Some(ws) = self.ws.upgrade() {
            let input = GraphInput::from(ws.read(cx));
            self.sync(&input, &t, cx);
        }
        let live = self.step();
        if live {
            window.request_animation_frame();
        }
        let b = self.bounds.get();
        self.w = b.size.width.as_f32().max(1.);
        self.h = b.size.height.as_f32().max(1.);

        let scene = self.scene(&t);
        let bounds_cell = self.bounds.clone();
        let canvas_el = canvas(
            move |bounds, _, _| bounds_cell.set(bounds),
            move |bounds, _, window, cx| paint(&scene, bounds, window, cx),
        )
        .absolute()
        .inset_0();

        // Agents mode draws the mascots as images over the canvas.
        let mut mascots = div().absolute().inset_0();
        if self.mode == Mode::Agents {
            for (i, n) in self.nodes.iter().enumerate() {
                let (sx, sy) = self.to_screen(self.sim_nodes[i].x, self.sim_nodes[i].y);
                let size = (self.sim_nodes[i].r * 2.1 * self.cam.k) as f32;
                let alpha = 1. - (1. - n.hl) * 0.84;
                mascots = mascots.child(div().absolute().left(px(sx as f32 - size / 2.)).top(px(sy as f32 - size / 2.)).size(px(size)).opacity(alpha).child(kit::avatar(n.slot, size, false, false, None, cx)));
            }
        }
        let me = cx.entity().downgrade();
        let me2 = me.clone();
        let mode_toggle = kit::segmented(
            "graph-mode",
            &[("Project", Some("waypoints")), ("Agents", Some("users"))],
            if self.mode == Mode::Agents { 1 } else { 0 },
            190.,
            move |i, _, cx| {
                let _ = me.update(cx, |g, cx| g.set_mode(if i == 0 { Mode::Project } else { Mode::Agents }, cx));
            },
            cx,
        );
        let q = self.search.read(cx).value().to_string();
        let stats_text = if !q.is_empty() {
            let n = self.search_hits.len();
            format!("{n} match{}", if n == 1 { "" } else { "es" })
        } else {
            format!("{} {} · {} {}", self.nodes.len(), if self.mode == Mode::Project { "files" } else { "agents" }, self.links.len(), if self.mode == Mode::Project { "imports" } else { "links" })
        };
        let toolbar = kit::card(&t)
            .absolute()
            .left(px(12.))
            .top(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(6.))
            .rounded(px(R_XL - 4.))
            .shadow_lg()
            .child(mode_toggle)
            .child(div().w(px(192.)).child(Input::new(&self.search).small().prefix(icon("search", 14., t.muted_fg)).suffix(kit::kbd("/", &t))))
            .child(div().px(px(6.)).whitespace_nowrap().text_size(px(11.)).text_color(t.muted_fg).child(stats_text));

        let controls = kit::card(&t)
            .absolute()
            .right(px(12.))
            .top(px(12.))
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(R_XL - 4.))
            .shadow_lg()
            .child(Button::new("g-out").ghost().small().icon(ic("minus")).tooltip("Zoom out").on_click(cx.listener(|g, _, _, cx| {
                g.zoom_by(1. / 1.3);
                cx.notify();
            })))
            .child(Button::new("g-in").ghost().small().icon(ic("add")).tooltip("Zoom in").on_click(cx.listener(|g, _, _, cx| {
                g.zoom_by(1.3);
                cx.notify();
            })))
            .child(Button::new("g-fit").ghost().small().icon(ic("crosshair")).tooltip("Fit to view  F").on_click(cx.listener(|g, _, _, cx| {
                g.fit(true);
                cx.notify();
            })))
            .child(Button::new("g-reset").ghost().small().icon(ic("rotate-ccw")).tooltip("Unpin everything and relax the layout").on_click(cx.listener(|g, _, _, cx| {
                g.unpin_all();
                cx.notify();
            })))
            .child(Button::new("g-forces").ghost().small().icon(ic("sliders")).tooltip("Layout").toggled(self.forces_open).on_click(cx.listener(|g, _, _, cx| {
                g.forces_open = !g.forces_open;
                cx.notify();
            })));

        let forces = self.forces_open.then(|| {
            let mut col = kit::card(&t).absolute().right(px(12.)).top(px(60.)).w(px(256.)).p(px(16.)).flex().flex_col().gap(px(16.)).rounded(px(R_LG + 2.)).shadow_lg();
            for (key, st) in &self.sliders {
                let label = match *key {
                    "link" => "Link distance",
                    "charge" => "Repulsion",
                    _ => "Gravity",
                };
                let v = match *key {
                    "link" => self.sim.link,
                    "charge" => self.sim.charge,
                    _ => self.sim.gravity,
                };
                col = col.child(div().flex().flex_col().gap(px(8.)).child(div().flex().justify_between().text_size(px(12.)).child(label).child(div().text_color(t.muted_fg).child(format!("{v}")))).child(Slider::new(st).disabled(self.mode == Mode::Agents)));
            }
            col.child(div().flex().items_center().justify_between().text_size(px(12.)).child("Labels").child(Switch::new("g-labels").small().checked(self.show_labels).on_click(cx.listener(|g, v: &bool, _, cx| {
                g.show_labels = *v;
                cx.notify();
            }))))
        });

        let legend: Option<Div> = match self.mode {
            Mode::Project => {
                let gs = self.groups();
                (!gs.is_empty()).then(|| {
                    let mut row = div().flex().flex_wrap().gap_x(px(12.)).gap_y(px(4.));
                    for (label, color, count) in gs.into_iter().take(14) {
                        row = row.child(div().flex().items_center().gap(px(6.)).text_size(px(11.)).child(div().size(px(8.)).rounded_full().bg(color)).child(label).child(div().text_color(t.muted_fg).child(count.to_string())));
                    }
                    legend_card("Directories", row, &t).max_w(px(560.))
                })
            }
            Mode::Agents => {
                let mut row = div().flex().flex_wrap().gap_x(px(12.)).gap_y(px(4.));
                for k in ["question", "answer", "handoff", "review", "note"] {
                    row = row.child(div().flex().items_center().gap(px(6.)).text_size(px(11.)).child(div().size(px(8.)).rounded_full().bg(message_color(k, &t))).child(k));
                }
                Some(legend_card("Messages", row, &t))
            }
        };

        let tip = self.hover.filter(|_| self.selected.is_none() && !self.over_mini).map(|i| {
            let n = &self.nodes[i];
            let mut neigh: Vec<String> = self.adj[i].iter().map(|j| self.nodes[*j].label.clone()).collect();
            neigh.sort();
            let left = (self.pub_hover_pos.x + 16.).min(self.w - 260.);
            let sub = if self.mode == Mode::Project { n.id.clone() } else { status_word(n.status).to_string() };
            let mut card = kit::card(&t).absolute().left(px(left)).top(px(self.pub_hover_pos.y + 18.)).w(px(240.)).flex().flex_col().gap(px(4.)).rounded(px(R_LG - 2.)).px(px(12.)).py(px(8.)).shadow_xl().child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(n.label.clone())).child(div().truncate().font_family(MONO).text_size(px(10.5)).text_color(t.muted_fg).child(format!("{sub} · {} link{}", n.deg, if n.deg == 1 { "" } else { "s" })));
            if !neigh.is_empty() {
                let mut list = div().mt(px(4.)).pt(px(6.)).border_t_1().border_color(t.border).flex().flex_col().gap(px(2.));
                for x in neigh.iter().take(8) {
                    list = list.child(div().truncate().font_family(MONO).text_size(px(10.5)).text_color(t.muted_fg).child(format!("↔ {x}")));
                }
                if neigh.len() > 8 {
                    list = list.child(div().text_size(px(10.5)).text_color(t.muted_fg).child(format!("+{} more", neigh.len() - 8)));
                }
                card = card.child(list);
            }
            card
        });

        let selection = self.selected.map(|i| self.selection_card(i, cx));

        let state: Option<Div> = (self.mode == Mode::Project && (self.loading || self.err.is_some() || self.graph.as_ref().is_some_and(|g| g.nodes.is_empty()))).then(|| {
            let text = if self.loading { "Mapping the project…".to_string() } else if let Some(e) = &self.err { e.clone() } else { "No source files with imports found yet.".into() };
            div().absolute().inset_0().flex().items_center().justify_center().child(
                kit::card(&t)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .px(px(24.))
                    .py(px(20.))
                    .shadow_lg()
                    .text_size(px(14.))
                    .when(self.err.is_some(), |d| d.text_color(t.destructive))
                    .child(if self.loading { kit::spinner("graph-load", t.muted_fg, cx) } else { icon("waypoints", 20., t.muted_fg).into_any_element() })
                    .child(text),
            )
        });

        let cursor = if self.dragging.is_some() || self.pan_last.is_some() { CursorStyle::ClosedHand } else if self.hover.is_some() || self.over_mini { CursorStyle::PointingHand } else { CursorStyle::OpenHand };
        let _ = me2;
        div()
            .id("graph")
            .key_context("Graph")
            .track_focus(&self.focus)
            .on_action(cx.listener(|g, _: &FocusSearch, window, cx| g.search.update(cx, |s, cx| s.focus(window, cx))))
            .on_action(cx.listener(|g, _: &Fit, _, cx| {
                g.fit(true);
                cx.notify();
            }))
            .on_action(cx.listener(|g, _: &ProjectMode, _, cx| g.set_mode(Mode::Project, cx)))
            .on_action(cx.listener(|g, _: &AgentsMode, _, cx| g.set_mode(Mode::Agents, cx)))
            .on_action(cx.listener(|g, _: &ClearGraph, window, cx| {
                g.selected = None;
                g.search.update(cx, |s, cx| s.set_value("", window, cx));
                g.set_search("");
                cx.notify();
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .child(
                div()
                    .id("graph-canvas")
                    .absolute()
                    .inset_0()
                    .cursor(cursor)
                    .child(canvas_el)
                    .child(mascots)
                    .on_mouse_down(MouseButton::Left, cx.listener(|g, e, window, cx| g.on_down(e, window, cx)))
                    .on_mouse_move(cx.listener(|g, e, window, cx| g.on_move(e, window, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(|g, e, window, cx| g.on_up(e, window, cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|g, e, window, cx| g.on_up(e, window, cx)))
                    .on_scroll(cx.listener(|g, e, window, cx| g.on_wheel(e, window, cx))),
            )
            // The overlays occlude the canvas: a click in the search box must not also land on
            // the canvas (which takes focus back), nor a scroll in a card pan the graph.
            .child(toolbar.occlude())
            .child(controls.occlude())
            .children(forces.map(|f| f.occlude()))
            .children(legend.map(|l| div().absolute().left(px(12.)).bottom(px(12.)).occlude().child(l)))
            .children(tip)
            .children(selection.map(|s| s.occlude()))
            .children(state)
    }
}

/// What the graph reads from the session each frame: a small copy, not the transcripts.
struct GraphInput {
    file_epoch: u64,
    api: crate::core::api::Api,
    agents: Vec<(String, String, usize, AgentStatus)>,
    lead: Option<String>,
    messages: Vec<crate::core::types::AgentMessage>,
}

impl From<&Workspace> for GraphInput {
    fn from(w: &Workspace) -> Self {
        GraphInput { file_epoch: w.s.file_epoch, api: w.api.clone(), agents: w.s.ordered().map(|a| (a.id.clone(), a.cfg.role.clone(), a.index, a.status)).collect(), lead: w.s.lead_id.clone(), messages: w.s.messages.clone() }
    }
}

fn status_word(s: Option<AgentStatus>) -> &'static str {
    match s {
        Some(AgentStatus::Working) => "working",
        Some(AgentStatus::Done) => "done",
        Some(AgentStatus::Failed) => "failed",
        _ => "idle",
    }
}

fn legend_card(title: &str, body: Div, t: &Tokens) -> Div {
    kit::card(t).flex().flex_col().gap(px(6.)).rounded(px(R_XL - 4.)).px(px(12.)).py(px(8.)).shadow_lg().child(kit::eyebrow(title.to_string(), t)).child(body)
}

impl GraphView {
    fn selection_card(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx).clone();
        let n = self.nodes[i].clone();
        let ws = self.ws.upgrade();
        let agent = if self.mode == Mode::Agents { ws.as_ref().and_then(|w| w.read(cx).s.agent(&n.id).cloned()) } else { None };
        let imports: Vec<String> = self.graph.as_ref().map(|g| g.edges.iter().filter(|e| e.from == n.id).map(|e| e.to.clone()).collect()).unwrap_or_default();
        let imported_by: Vec<String> = self.graph.as_ref().map(|g| g.edges.iter().filter(|e| e.to == n.id).map(|e| e.from.clone()).collect()).unwrap_or_default();
        let neighbour_list = |title: String, ic_name: &str, items: Vec<String>, cx: &mut Context<Self>| {
            let col = div().flex().flex_col().child(div().mb(px(4.)).flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child(icon(ic_name, 12., t.muted_fg)).child(title));
            let mut list = div().id(SharedString::from(format!("nl-{ic_name}"))).max_h(px(112.)).overflow_y_scroll().flex().flex_col().gap(px(2.));
            for it in items {
                let id = it.clone();
                list = list.child(kit::row(SharedString::from(format!("nb-{ic_name}-{it}")), &t).h(px(20.)).px(px(4.)).font_family(MONO).text_size(px(11.)).child(div().truncate().child(it)).on_click(cx.listener(move |g, _, _, cx| {
                    g.focus_node(&id);
                    cx.notify();
                })));
            }
            col.child(list)
        };
        let ws_weak = self.ws.clone();
        let id = n.id.clone();
        let body: AnyElement = match &agent {
            Some(a) => {
                let metric = |l: &str, v: String| div().flex_1().rounded(px(R_LG - 2.)).bg(t.muted.opacity(0.5)).px(px(8.)).py(px(6.)).text_center().child(div().text_size(px(10.)).text_color(t.muted_fg).child(l.to_string())).child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(v));
                div().flex().gap(px(8.)).child(metric("Status", status_word(Some(a.status)).into())).child(metric("Tokens", fmt_tokens(a.usage.input_tokens + a.usage.output_tokens))).child(metric("Calls", format!("{}", a.usage.calls))).into_any_element()
            }
            None => div().flex().flex_col().gap(px(8.)).child(neighbour_list(format!("Imports {}", imports.len()), "arrow-right", imports, cx)).child(neighbour_list(format!("Imported by {}", imported_by.len()), "arrow-left", imported_by, cx)).into_any_element(),
        };
        let lead = n.lead;
        kit::card(&t)
            .id("graph-sel")
            .absolute()
            .right(px(12.))
            .top(px(64.))
            .w(px(288.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(R_XL - 4.))
            .p(px(16.))
            .shadow_xl()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(match &agent {
                        Some(a) => kit::avatar(a.index, 36., false, lead, Some(a.status), cx).into_any_element(),
                        None => div().size(px(32.)).rounded(px(R_LG - 2.)).bg(tint(n.color, 18.)).flex().items_center().justify_center().child(icon("file-code", 16., n.color)).into_any_element(),
                    })
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(n.label.clone())).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(match &agent {
                        Some(a) => format!("{}/{}", a.cfg.provider, a.cfg.model),
                        None => n.id.clone(),
                    })))
                    .child(Button::new("sel-close").ghost().xsmall().icon(ic("x")).on_click(cx.listener(|g, _, _, cx| {
                        g.selected = None;
                        cx.notify();
                    }))),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .when(agent.is_some(), |d| {
                        let (w, id) = (ws_weak.clone(), id.clone());
                        d.child(Button::new("sel-open-agent").primary().small().flex_1().icon(ic("messages")).label("Open transcript").on_click(move |_, _, cx| {
                            let _ = w.update(cx, |ws, cx| {
                                ws.focus_agent(Some(id.clone()), cx);
                                ws.go(Page::Session, cx);
                            });
                        }))
                    })
                    .when(agent.is_none(), |d| {
                        let (w, id2, id3) = (ws_weak.clone(), id.clone(), id.clone());
                        d.child(Button::new("sel-open-file").primary().small().flex_1().icon(ic("file-code")).label("Open file").on_click(move |_, _, cx| {
                            let _ = w.update(cx, |ws, cx| ws.view_file(&id2, cx));
                        }))
                        .child(Button::new("sel-focus").outline().small().icon(ic("focus")).on_click(cx.listener(move |g, _, _, cx| {
                            g.focus_node(&id3);
                            cx.notify();
                        })))
                    }),
            )
            .with_animation(SharedString::from(format!("sel-{}", n.id)), Animation::new(std::time::Duration::from_millis(160)).with_easing(ease_out_quint()), |d, p| d.opacity(p).right(px(12. - (1. - p) * 12.)))
            .into_any_element()
            .into_div()
    }

    /// Everything the paint closure needs, copied out of the view.
    fn scene(&self, t: &Tokens) -> Scene {
        let focus = self.selected.or(self.hover);
        let fx = focus.or(if self.dim_amt > 0.01 { self.last_focus.filter(|f| *f < self.nodes.len()) } else { None });
        Scene {
            nodes: self.nodes.iter().zip(&self.sim_nodes).map(|(n, s)| SceneNode { x: s.x, y: s.y, r: s.r, color: n.color, hl: n.hl, pinned: s.pinned, label: n.label.clone(), working: n.status == Some(AgentStatus::Working), status: n.status, lead: n.lead }).collect(),
            links: self.links.clone(),
            label_order: self.label_order.clone(),
            cam: self.cam,
            fx,
            hover: self.hover,
            selected: self.selected,
            hits: self.search_hits.clone(),
            dim: self.dim_amt,
            agents: self.mode == Mode::Agents,
            show_labels: self.show_labels,
            pulses: self.pulses.iter().filter_map(|p| Some((*self.by_id.get(&p.a)?, *self.by_id.get(&p.b)?, p.color, p.born.elapsed().as_secs_f32() * 1000.))).collect(),
            mini: self.mini_rect(),
            over_mini: self.over_mini,
            t: t.clone(),
            now: Instant::now(),
        }
    }
}

trait IntoDiv {
    fn into_div(self) -> Div;
}
impl IntoDiv for AnyElement {
    fn into_div(self) -> Div {
        div().child(self)
    }
}

struct SceneNode {
    x: f64,
    y: f64,
    r: f64,
    color: Hsla,
    hl: f32,
    pinned: bool,
    label: String,
    working: bool,
    status: Option<AgentStatus>,
    lead: bool,
}

struct Scene {
    nodes: Vec<SceneNode>,
    links: Vec<SimLink>,
    label_order: Vec<usize>,
    cam: Cam,
    fx: Option<usize>,
    hover: Option<usize>,
    selected: Option<usize>,
    hits: HashSet<usize>,
    dim: f32,
    agents: bool,
    show_labels: bool,
    pulses: Vec<(usize, usize, Hsla, f32)>,
    mini: Option<(f32, f32, f64, f64, f64)>,
    over_mini: bool,
    t: Tokens,
    now: Instant,
}

fn paint(s: &Scene, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let t = &s.t;
    let (w, h) = (bounds.size.width.as_f32() as f64, bounds.size.height.as_f32() as f64);
    let o = bounds.origin;
    let cam = s.cam;
    let sp = |x: f64, y: f64| point(o.x + px(((x - cam.cx) * cam.k + w / 2.) as f32), o.y + px(((y - cam.cy) * cam.k + h / 2.) as f32));
    let k = cam.k as f32;

    // Edges, batched in three strokes by role, and arrows.
    let mut pd = PathBuilder::stroke(px(if s.agents { 1.5 } else { 1. }));
    let mut pn = PathBuilder::stroke(px(if s.agents { 1.5 } else { 1. }));
    let mut pf = PathBuilder::stroke(px(1. + 0.6 * s.dim));
    let mut pa = PathBuilder::fill();
    let (mut nd, mut nn, mut nf, mut na) = (0, 0, 0, 0);
    let want_arrows = !s.agents && cam.k > 1.05;
    for l in &s.links {
        let (a, b) = (&s.nodes[l.s], &s.nodes[l.t]);
        let on = s.fx.is_some_and(|f| l.s == f || l.t == f);
        let normal = (s.fx.is_none() && s.hits.is_empty()) || s.hits.contains(&l.s) || s.hits.contains(&l.t);
        let (p, n) = if on { (&mut pf, &mut nf) } else if normal { (&mut pn, &mut nn) } else { (&mut pd, &mut nd) };
        p.move_to(sp(a.x, a.y));
        p.line_to(sp(b.x, b.y));
        *n += 1;
        if !s.agents && (on || (want_arrows && normal)) {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let d = dx.hypot(dy).max(1e-6);
            let (ux, uy) = (dx / d, dy / d);
            let ax = b.x - ux * (b.r + 2. / cam.k);
            let ay = b.y - uy * (b.r + 2. / cam.k);
            let al = 5. / cam.k;
            pa.move_to(sp(ax, ay));
            pa.line_to(sp(ax - ux * al - uy * al * 0.6, ay - uy * al + ux * al * 0.6));
            pa.line_to(sp(ax - ux * al + uy * al * 0.6, ay - uy * al - ux * al * 0.6));
            pa.close();
            na += 1;
        }
    }
    let muted = t.muted_fg;
    if nd > 0
        && let Ok(p) = pd.build() {
            window.paint_path(p, muted.opacity(0.3 - 0.22 * s.dim));
        }
    if nn > 0
        && let Ok(p) = pn.build() {
            window.paint_path(p, muted.opacity(if s.agents { 0.4 } else { 0.3 }));
        }
    if nf > 0
        && let Ok(p) = pf.build() {
            window.paint_path(p, if s.dim > 0.5 { t.primary } else { muted }.opacity(0.3 + 0.4 * s.dim));
        }
    if na > 0
        && let Ok(p) = pa.build() {
            window.paint_path(p, t.primary.opacity(0.5));
        }

    // Pulses travelling along message edges.
    for (a, b, color, age) in &s.pulses {
        let tt = (age / 1600.).min(1.);
        let e = 1. - (1. - tt).powi(3);
        let (na, nb) = (&s.nodes[*a], &s.nodes[*b]);
        let c = sp(na.x + (nb.x - na.x) * e as f64, na.y + (nb.y - na.y) * e as f64);
        window.paint_quad(fill(Bounds::centered_at(c, size(px(9.), px(9.))), color.opacity(1. - tt * tt)).corner_radii(px(4.5)));
    }

    // Nodes.
    let v0 = (cam.cx + (-40. - w / 2.) / cam.k, cam.cy + (-40. - h / 2.) / cam.k);
    let v1 = (cam.cx + (w + 40. - w / 2.) / cam.k, cam.cy + (h + 40. - h / 2.) / cam.k);
    let vis = |n: &SceneNode| n.x + n.r > v0.0 && n.x - n.r < v1.0 && n.y + n.r > v0.1 && n.y - n.r < v1.1;
    let pulse_phase = (s.now.elapsed().as_millis() as f32 + (crate::core::types::now_ms() % 1200) as f32) % 1200. / 1200.;
    for (i, n) in s.nodes.iter().enumerate() {
        if !vis(n) {
            continue;
        }
        let alpha = 1. - (1. - n.hl) * 0.84;
        let c = sp(n.x, n.y);
        let r = n.r as f32 * k;
        if Some(i) == s.hover || Some(i) == s.selected || s.hits.contains(&i) {
            let rr = r + 4.;
            window.paint_quad(fill(Bounds::centered_at(c, size(px(rr * 2.), px(rr * 2.))), t.primary.opacity(0.2 * alpha)).corner_radii(px(rr)));
        }
        if s.agents {
            let st = match n.status {
                Some(AgentStatus::Working) => t.info,
                Some(AgentStatus::Failed) => t.destructive,
                Some(AgentStatus::Done) => t.success,
                _ => t.muted_fg,
            };
            let dc = point(c.x + px(r * 0.72), c.y + px(r * 0.72));
            window.paint_quad(fill(Bounds::centered_at(dc, size(px(13.), px(13.))), t.background).corner_radii(px(6.5)));
            window.paint_quad(fill(Bounds::centered_at(dc, size(px(9.), px(9.))), st.opacity(alpha)).corner_radii(px(4.5)));
            if n.lead {
                paint_text("★", point(c.x + px(r * 0.85 - 5.), c.y - px(r * 0.85 + 8.)), 12., t.warning, FONT, FontWeight::NORMAL, window, cx);
            }
        } else {
            window.paint_quad(fill(Bounds::centered_at(c, size(px(r * 2.), px(r * 2.))), n.color.opacity(alpha)).corner_radii(px(r)));
            if n.pinned {
                window.paint_quad(PaintQuad { bounds: Bounds::centered_at(c, size(px(r * 2.), px(r * 2.))), corner_radii: Corners::all(px(r)), background: transparent_black().into(), border_widths: Edges::all(px(1.)), border_color: t.foreground.opacity(0.45), border_style: BorderStyle::Solid });
            }
        }
        if n.working {
            let rr = r + 2. + pulse_phase * 9.;
            window.paint_quad(PaintQuad { bounds: Bounds::centered_at(c, size(px(rr * 2.), px(rr * 2.))), corner_radii: Corners::all(px(rr)), background: transparent_black().into(), border_widths: Edges::all(px(2.)), border_color: t.info.opacity((1. - pulse_phase) * alpha), border_style: BorderStyle::Solid });
        }
    }

    // Labels: biggest first, highlighted ones first, never overlapping another unless forced.
    if s.show_labels {
        let zoom_a = if s.agents { 1. } else { ((cam.k - 0.62) / 0.28).clamp(0., 1.) as f32 };
        let fs = if s.agents { 12.5 } else { 11. };
        let mut boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
        for pass in [true, false] {
            for &i in &s.label_order {
                let n = &s.nodes[i];
                if (n.hl > 0.5) != pass || !vis(n) {
                    continue;
                }
                let forced = Some(i) == s.hover || Some(i) == s.selected;
                let a = (1. - (1. - n.hl) * 0.84) * if forced || n.r > 8. { 1. } else { zoom_a };
                if a < 0.03 {
                    continue;
                }
                let c = sp(n.x, n.y);
                let wl = n.label.chars().count() as f32 * if s.agents { 7.4 } else { 6.7 };
                let top = (c.y - o.y).as_f32() + (n.r as f32 + 3.) * k + if s.agents { 3. } else { 0. };
                let cxl = (c.x - o.x).as_f32();
                let b = (cxl - wl / 2., top, cxl + wl / 2., top + 14.);
                if !forced && boxes.iter().any(|q| b.0 < q.2 && b.2 > q.0 && b.1 < q.3 && b.3 > q.1) {
                    continue;
                }
                boxes.push(b);
                let origin = point(o.x + px(b.0), o.y + px(top));
                paint_text(&n.label, point(origin.x + px(0.6), origin.y + px(0.6)), fs, t.background.opacity(0.85 * a), if s.agents { FONT } else { MONO }, if s.agents { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }, window, cx);
                paint_text(&n.label, origin, fs, t.foreground.opacity(a), if s.agents { FONT } else { MONO }, if s.agents { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }, window, cx);
            }
        }
    }

    // The minimap: every node as a dot, and the viewport.
    if let Some((x, y, a, b, sc)) = s.mini {
        let mb = Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(MINI_W), px(MINI_H)));
        window.paint_quad(PaintQuad { bounds: mb, corner_radii: Corners::all(px(8.)), background: t.background.opacity(0.9).into(), border_widths: Edges::all(px(1.)), border_color: if s.over_mini { t.primary.opacity(0.8) } else { t.border }, border_style: BorderStyle::Solid });
        for n in &s.nodes {
            let p = point(o.x + px(x + MINI_PAD + ((n.x - a) * sc) as f32 - 0.8), o.y + px(y + MINI_PAD + ((n.y - b) * sc) as f32 - 0.8));
            window.paint_quad(fill(Bounds::new(p, size(px(1.8), px(1.8))), n.color.opacity(0.6)));
        }
        let tl = (cam.cx - w / 2. / cam.k, cam.cy - h / 2. / cam.k);
        let br = (cam.cx + w / 2. / cam.k, cam.cy + h / 2. / cam.k);
        let vx = x + MINI_PAD + ((tl.0 - a) * sc) as f32;
        let vy = y + MINI_PAD + ((tl.1 - b) * sc) as f32;
        let vw = ((br.0 - tl.0) * sc) as f32;
        let vh = ((br.1 - tl.1) * sc) as f32;
        // Clip the viewport box to the minimap.
        let x0 = vx.max(x);
        let y0 = vy.max(y);
        let x1 = (vx + vw).min(x + MINI_W);
        let y1 = (vy + vh).min(y + MINI_H);
        if x1 > x0 && y1 > y0 {
            window.paint_quad(PaintQuad { bounds: Bounds::new(point(o.x + px(x0), o.y + px(y0)), size(px(x1 - x0), px(y1 - y0))), corner_radii: Corners::default(), background: t.primary.opacity(0.1).into(), border_widths: Edges::all(px(1.)), border_color: t.primary.opacity(0.8), border_style: BorderStyle::Solid });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(text: &str, origin: Point<Pixels>, size_px: f32, color: Hsla, family: &str, weight: FontWeight, window: &mut Window, cx: &mut App) {
    let run = TextRun { len: text.len(), font: Font { family: family.to_string().into(), weight, ..Font::default() }, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(SharedString::from(text.to_string()), px(size_px), &[run], None);
    let _ = line.paint(origin, px(size_px * 1.25), TextAlign::Left, None, window, cx);
}

// --- the page --------------------------------------------------------------------------------

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let view = match ws.pages.get(&Page::Graph) {
        Some(v) => v.clone(),
        None => {
            let me = cx.entity().downgrade();
            let v: AnyView = cx.new(|cx| GraphView::new(me, window, cx)).into();
            ws.pages.insert(Page::Graph, v.clone());
            v
        }
    };
    view.into_any_element()
}

/// The checks show the Agents view too.
pub fn set_mode_for_harness(ws: &mut Workspace, agents: bool, cx: &mut Context<Workspace>) {
    if let Some(v) = ws.pages.get(&Page::Graph)
        && let Ok(g) = v.clone().downcast::<GraphView>() {
            g.update(cx, |g, cx| g.set_mode(if agents { Mode::Agents } else { Mode::Project }, cx));
        }
}

/// For the checks: the graph's mode, its node count and the current search's hits.
pub fn probe_for_harness(ws: &Workspace, cx: &App) -> Option<(bool, usize, usize)> {
    let g = ws.pages.get(&Page::Graph)?.clone().downcast::<GraphView>().ok()?;
    let g = g.read(cx);
    Some((g.mode == Mode::Agents, g.nodes.len(), g.search_hits.len()))
}

/// For the checks: type into the search box, as a person would.
pub fn search_for_harness(ws: &mut Workspace, term: &str, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(v) = ws.pages.get(&Page::Graph)
        && let Ok(g) = v.clone().downcast::<GraphView>() {
            let term = term.to_string();
            g.update(cx, |g, cx| {
                g.search.update(cx, |s, cx| s.set_value(term.clone(), window, cx));
                // set_value doesn't emit the change typing does; run the search it would.
                g.set_search(&term);
                cx.notify();
            });
        }
}

//! The shell around the pages (niti-app/.../features/shell): the title bar, the nav rail, the
//! page in a rounded inset, the status bar, and the overlays every page shares.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::Sizable as _;

use super::app::{OpenFolder, drag_area, open_window, prefs, theme_toggle};
use super::kit::{self, ic, icon, motion, spring};
use super::theme::{MONO, R_LG, R_MD, R_SM, tint, tokens};
use super::workspace::*;
use crate::core::types::AwakeState;
use crate::state::format::{basename, fmt_cost, fmt_tokens, short_path};
use crate::state::reducer::AgentStatus;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.flush_toasts(window, cx);
        // Focus outside the workspace (an overlay's input just closed, a page was swapped out):
        // the workspace takes it back, so Esc, ⇧⇥ and the ⌘ keys keep working without a click.
        if !self.focus_handle.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        let t = tokens(cx).clone();
        let page = self.page;
        let content: AnyElement = match page {
            Page::Session => super::session::render(self, window, cx),
            Page::Tasks => super::tasks::render(self, window, cx),
            Page::Tokens => super::tokens_page::render(self, window, cx),
            Page::Graph => super::graph::render(self, window, cx),
            Page::Dashboard => super::dashboard::render(self, window, cx),
            Page::Models => super::models::render(self, window, cx),
            Page::Settings => super::settings::render(self, window, cx),
        };
        let mut root = div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.sidebar)
            .font_family(super::theme::FONT)
            .text_color(t.foreground)
            .on_action(cx.listener(|w, _: &GoSession, _, cx| w.go(Page::Session, cx)))
            .on_action(cx.listener(|w, _: &GoTasks, _, cx| w.go(Page::Tasks, cx)))
            .on_action(cx.listener(|w, _: &GoTokens, _, cx| w.go(Page::Tokens, cx)))
            .on_action(cx.listener(|w, _: &GoGraph, _, cx| w.go(Page::Graph, cx)))
            .on_action(cx.listener(|w, _: &GoDashboard, _, cx| w.go(Page::Dashboard, cx)))
            .on_action(cx.listener(|w, _: &GoModels, _, cx| w.go(Page::Models, cx)))
            .on_action(cx.listener(|w, _: &GoSettings, _, cx| w.go(Page::Settings, cx)))
            .on_action(cx.listener(|w, _: &TogglePalette, window, cx| super::palette::toggle(w, None, window, cx)))
            .on_action(cx.listener(|w, _: &PromptHistory, window, cx| super::palette::toggle(w, Some("history: "), window, cx)))
            .on_action(cx.listener(|w, _: &ToggleSidebar, _, cx| w.toggle_sidebar(cx)))
            .on_action(cx.listener(|w, _: &ToggleFocusMode, _, cx| {
                w.focus_mode = !w.focus_mode;
                cx.notify();
            }))
            .on_action(cx.listener(|w, _: &ToggleShortcuts, _, cx| {
                w.shortcuts_open = !w.shortcuts_open;
                cx.notify();
            }))
            .on_action(cx.listener(|w, _: &ModelPicker, window, cx| super::palette::open_model_picker(w, window, cx)))
            .on_action(cx.listener(|w, _: &ToggleMode, _, cx| {
                w.mode = if w.mode == Mode::Build { Mode::Plan } else { Mode::Build };
                cx.notify();
            }))
            .on_action(cx.listener(|w, _: &CloseProject, _, cx| w.close(cx)))
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| open_window(None, cx)))
            .on_action(cx.listener(|w, _: &OpenFolder, window, cx| {
                let app = w.app.clone();
                let _ = app.update(cx, |a, cx| a.pick_folder(window, cx));
            }))
            .on_action(cx.listener(|w, _: &Dismiss, _, cx| w.dismiss(cx)))
            .on_action(cx.listener(|w, _: &FocusAgent1, _, cx| w.focus_nth(0, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent2, _, cx| w.focus_nth(1, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent3, _, cx| w.focus_nth(2, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent4, _, cx| w.focus_nth(3, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent5, _, cx| w.focus_nth(4, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent6, _, cx| w.focus_nth(5, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent7, _, cx| w.focus_nth(6, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent8, _, cx| w.focus_nth(7, cx)))
            .on_action(cx.listener(|w, _: &FocusAgent9, _, cx| w.focus_nth(8, cx)))
            .on_drop(cx.listener(|w, paths: &ExternalPaths, window, cx| {
                if let Some(p) = paths.paths().iter().find(|p| p.is_dir()).cloned() {
                    let app = w.app.clone();
                    let _ = app.update(cx, |a, cx| a.open(p, window, cx));
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!self.focus_mode, |d| d.child(self.nav_rail(cx)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(self.titlebar(cx))
                            .child(
                                // The page: a raised panel set into the rail (the navbar reference).
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .mr(px(8.))
                                    .when(self.focus_mode, |d| d.ml(px(8.)))
                                    .overflow_hidden()
                                    .rounded(px(R_LG + 2.))
                                    .border_1()
                                    .border_color(t.sidebar_border)
                                    .bg(t.panel)
                                    .shadow(kit::soft_shadow(&t))
                                    .child(kit::fade_in(SharedString::from(format!("page-{page:?}")), div().absolute().inset_0().child(content), cx)),
                            )
                            .child(self.status_bar(cx)),
                    ),
            );
        root = root.children(super::approvals::render(self, window, cx));
        if self.palette_open {
            root = root.child(super::palette::render(self, window, cx));
        }
        if self.model_picker_open {
            root = root.child(super::palette::render_model_picker(self, window, cx));
        }
        if self.shortcuts_open {
            root = root.child(self.shortcuts_dialog(cx));
        }
        if self.output.is_some() {
            root = root.child(self.output_sheet(cx));
        }
        if self.confirm.is_some() {
            root = root.child(self.confirm_dialog(cx));
        }
        if self.core_exit.is_some() {
            root = root.child(self.core_exit_dialog(cx));
        }
        root
    }
}

impl Workspace {
    fn focus_nth(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.s.order.get(i).cloned() {
            self.page = Page::Session;
            let next = if self.focused_agent.as_deref() == Some(&id) { None } else { Some(id) };
            self.focus_agent(next, cx);
        }
    }

    /// Esc: the topmost overlay closes; with none, a running goal stops (the composer's rule).
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            self.confirm = None;
        } else if self.output.is_some() {
            self.output = None;
        } else if self.palette_open {
            self.palette_open = false;
        } else if self.model_picker_open {
            self.model_picker_open = false;
        } else if self.shortcuts_open {
            self.shortcuts_open = false;
        } else {
            return cx.propagate();
        }
        cx.notify();
    }

    fn titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let root = self.s.root.clone();
        let c = self.s.task_counts();
        let approvals = self.s.approvals.len();
        let plan = self.mode == Mode::Plan;

        let center: AnyElement = if self.s.active {
            let goal = if self.s.goal.is_empty() { "Working".to_string() } else { self.s.goal.clone() };
            div()
                .id("run-pill")
                .relative()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .max_w(px(520.))
                .px(px(12.))
                .rounded_full()
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|s| s.bg(t.accent))
                .child(kit::spinner("title-spin", t.info, cx))
                .child(div().truncate().child(goal))
                .when(c.total > 0, |d| d.child(div().flex().items_center().gap(px(4.)).font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(icon("list-checks", 12., t.muted_fg)).child(format!("{}/{}", c.done, c.total))))
                .on_click(cx.listener(|w, _, _, cx| w.go(Page::Tasks, cx)))
                .into_any_element()
        } else if !self.s.status.is_empty() {
            div().relative().truncate().text_size(px(12.)).text_color(t.muted_fg).child(self.s.status.clone()).into_any_element()
        } else {
            div().into_any_element()
        };

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            .pl(px(if self.focus_mode { 84. } else if self.sidebar_collapsed { 20. } else { 8. }))
            .pr(px(10.))
            .child(drag_area())
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    // The sidebar's toggle has one place, collapsed or not: first in the top bar.
                    .when(!self.focus_mode, |d| {
                        d.child(
                            div()
                                .id("collapse")
                                .size(px(28.))
                                .mr(px(2.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(R_SM))
                                .cursor_pointer()
                                .hover(|s| s.bg(t.sidebar_accent))
                                .active(|s| s.opacity(0.7))
                                .child(icon(if self.sidebar_collapsed { "panel-left-open" } else { "panel-left-close" }, 16., t.muted_fg))
                                .tooltip(kit::tip(if self.sidebar_collapsed { "Expand sidebar  ⌘B" } else { "Collapse sidebar  ⌘B" }))
                                .on_click(cx.listener(|w, _, _, cx| w.toggle_sidebar(cx))),
                        )
                    })
                    .child(div().text_color(t.muted_fg).child(basename(&root)))
                    .child(icon("chevron-right", 12., t.muted_fg.opacity(0.6)))
                    .child(div().font_weight(FontWeight::MEDIUM).child(self.page.title())),
            )
            .child(div().flex().flex_1().min_w_0().justify_center().child(center))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(approvals > 0, |d| {
                        d.child(
                            div()
                                .id("approvals-waiting")
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .h(px(28.))
                                .px(px(11.))
                                .rounded_full()
                                .border_1()
                                .border_color(t.warning.opacity(0.35))
                                .bg(tint(t.warning, 10.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.warning)
                                .cursor_pointer()
                                .hover(|s| s.bg(tint(t.warning, 15.)))
                                .child(icon("bell", 14., t.warning))
                                .child(format!("{approvals} waiting"))
                                .on_click(cx.listener(|w, _, _, cx| w.show_approvals(cx))),
                        )
                    })
                    .child(
                        div()
                            .id("mode")
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .h(px(28.))
                            .px(px(11.))
                            .rounded_full()
                            .border_1()
                            .border_color(t.sidebar_border)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if plan { t.plan } else { t.primary })
                            .cursor_pointer()
                            .hover(|s| s.bg(t.accent))
                            .child(icon(if plan { "list-checks" } else { "hammer" }, 14., if plan { t.plan } else { t.primary }))
                            .child(if plan { "Plan" } else { "Build" })
                            .tooltip(kit::tip(if plan { "Plan mode: the lead plans without running  ⇧⇥" } else { "Build mode: plan and run  ⇧⇥" }))
                            .on_click(cx.listener(|w, _, _, cx| {
                                w.mode = if w.mode == Mode::Plan { Mode::Build } else { Mode::Plan };
                                cx.notify();
                            })),
                    )
                    .child(theme_toggle("ws-theme", cx)),
            )
    }

    /// The workspace switcher at the top of the rail: niti's mark, the project, a menu of the
    /// project's actions and the recent ones (the main reference's team switcher).
    fn switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let collapsed = self.sidebar_collapsed;
        let root = self.s.root.clone();
        let recents: Vec<_> = prefs(cx).recents.iter().filter(|r| r.root != root).take(6).cloned().collect();
        let me = cx.entity().downgrade();
        // Collapsed, the project is its first letter on a tile; the same menu opens from it.
        let letter = basename(&root).chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        let tile = div().flex_none().size(px(28.)).rounded(px(8.)).bg(t.muted).border_1().border_color(t.sidebar_border).flex().items_center().justify_center().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.foreground).child(letter);
        let trigger = if collapsed { div().w_full().flex().justify_center().child(tile) } else { div() }
            .when(!collapsed, |d| d
            .flex()
            .items_center()
            .gap(px(10.))
            .w_full()
            .pl(px(4.))
            .child(div().flex().flex_col().flex_1().min_w_0().items_start().child(div().w_full().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.foreground).child(basename(&root))).child(div().w_full().truncate().text_size(px(11.5)).text_color(t.muted_fg).child(format!("{} agents · {}", self.s.order.len(), if self.s.online { "local core" } else { "offline" }))))
            .child(icon("chevrons-up-down", 14., t.muted_fg)));
        let project = {
            let (root2, me2) = (root.clone(), me.clone());
            Button::new("project-menu").ghost().w_full().h(px(44.)).px(px(if collapsed { 0. } else { 6. })).child(trigger).dropdown_menu(move |menu, _, _| {
                let (r1, me3, me4) = (root2.clone(), me2.clone(), me2.clone());
                let mut m = menu.label(short_path(&root2)).item(PopupMenuItem::new("Reveal in Finder").icon(ic("folder")).on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&r1)))).separator().item(PopupMenuItem::new("Open folder…").icon(ic("folder-open")).on_click(move |_, w, cx| {
                    let _ = me3.update(cx, |ws, cx| {
                        let app = ws.app.clone();
                        let _ = app.update(cx, |a, cx| a.pick_folder(w, cx));
                    });
                }))
                .item(PopupMenuItem::new("New window").icon(ic("app-window")).on_click(|_, _, cx| open_window(None, cx)));
                if !recents.is_empty() {
                    m = m.separator().label("Recent");
                    for r in recents.clone() {
                        let p = std::path::PathBuf::from(&r.root);
                        m = m.item(PopupMenuItem::new(r.name.clone()).icon(ic("folder")).on_click(move |_, _, cx| open_window(Some(p.clone()), cx)));
                    }
                }
                m.separator().item(PopupMenuItem::new("Close project").icon(ic("folder-x")).on_click(move |_, _, cx| {
                    let _ = me4.update(cx, |ws, cx| ws.close(cx));
                }))
            })
        };

        project.into_any_element()
    }

    /// The rail: Search, the pages, the team, Settings. Collapsed it is an icon column (64px) with
    /// tooltips; the labels fade with the width so the icons never move.
    fn nav_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let collapsed = self.sidebar_collapsed;
        let running = self.s.task_counts().running;
        let approvals = self.s.approvals.len();
        let downloading = self.s.downloads.values().filter(|d| matches!(d.state.as_str(), "downloading" | "queued" | "verifying")).count();
        // Collapsed, every icon's centre sits on the rail's centre line: 10 (rail) + 14 (item) + 8.
        let width = if collapsed { 64. } else { 232. };
        let item_h = 32.;
        let gap = 2.;
        let active_i = NAV.iter().position(|(p, ..)| *p == self.page);

        let search = div()
            .id("rail-search")
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(32.))
            .px(px(14.))
            .mb(px(10.))
            .rounded(px(R_SM + 1.))
            .bg(if t.dark { t.sidebar_accent } else { t.card })
            .border_1()
            .border_color(t.sidebar_border)
            .text_size(px(13.))
            .text_color(t.muted_fg)
            .cursor_pointer()
            .hover(|s| s.border_color(t.input).text_color(t.foreground))
            .child(icon("search", 16., t.muted_fg))
            .child(self.rail_label("search", "Search", cx))
            .child(self.rail_fade("search-k", div().ml_auto().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg.opacity(0.8)).child("⌘K"), cx))
            .when(collapsed, |d| d.tooltip(kit::tip("Search or run  ⌘K")))
            .on_click(cx.listener(|w, _, window, cx| super::palette::toggle(w, None, window, cx)));

        let mut items = div().relative().flex().flex_col().gap(px(gap));
        if let Some(i) = active_i {
            items = items.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(px(item_h))
                    .rounded(px(R_MD))
                    .bg(if t.dark { t.sidebar_accent } else { t.card })
                    .when(!t.dark, |d| d.border_1().border_color(t.sidebar_border.opacity(0.7)).shadow(kit::soft_shadow(&t)))
                    .with_spring("nav-active", spring(motion::SNAPPY, px(i as f32 * (item_h + gap)), cx), |d, y| d.top(y)),
            );
        }
        for (p, ic_name, key) in NAV {
            let on = *p == self.page;
            let badge = match p {
                Page::Tasks if running > 0 => running,
                Page::Session if approvals > 0 => approvals,
                Page::Models if downloading > 0 => downloading,
                _ => 0,
            };
            items = items.child(self.nav_item(*p, ic_name, key, on, badge, collapsed, cx));
        }

        let mut team = div().flex().flex_col().gap(px(2.));
        for a in self.s.ordered() {
            let id = a.id.clone();
            let lead = self.s.lead_id.as_deref() == Some(&a.id);
            let (status, sc) = match a.status {
                AgentStatus::Idle => ("idle", t.muted_fg.opacity(0.7)),
                AgentStatus::Working => ("working", t.info),
                AgentStatus::Done => ("done", t.success),
                AgentStatus::Failed => ("failed", t.destructive),
            };
            let tip = format!("{}  {}", a.cfg.role, status);
            team = team.child(
                div()
                    .id(SharedString::from(format!("nav-agent-{}", a.id)))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(R_MD))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.sidebar_accent))
                    .child(kit::avatar(a.index, 20., a.status == AgentStatus::Working, lead, Some(a.status), cx))
                    .child(self.rail_fade(SharedString::from(format!("agent-l-{}", a.id)), div().flex_1().min_w_0().truncate().text_size(px(13.)).child(a.cfg.role.clone()), cx))
                    .child(self.rail_fade(SharedString::from(format!("agent-s-{}", a.id)), div().flex_none().font_family(MONO).text_size(px(10.)).text_color(sc).child(status), cx))
                    .when(collapsed, |d| d.tooltip(kit::tip(tip.clone())))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.page = Page::Session;
                        w.focus_agent(Some(id.clone()), cx);
                    })),
            );
        }
        let has_team = !self.s.order.is_empty();

        div()
            .flex()
            .flex_col()
            .flex_none()
            .overflow_hidden()
            .px(px(10.))
            .pb(px(10.))
            .with_spring("nav-width", spring(motion::RAIL, px(width), cx), |d, w| d.w(w))
            .child(
                // The traffic lights. row: the window drags from here.
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .h(px(44.))
                    .child(drag_area())
            )
            .child(div().mb(px(8.)).child(self.switcher(cx)))
            .child(search)
            .child(items)
            .when(has_team, |d| {
                d.child(div().mt(px(16.)).mb(px(8.)).mx(px(10.)).h(px(1.)).bg(t.sidebar_border))
                    .child(div().h(px(18.)).px(px(14.)).child(self.rail_fade("team-eyebrow", kit::eyebrow("Team", &t), cx)))
                    .child(team)
            })
            .child(div().mt_auto().flex().flex_col().gap(px(8.)).when(!collapsed, |d| d.child(self.budget_card(cx))).child(self.nav_item(Page::Settings, "settings", ",", self.page == Page::Settings, 0, collapsed, cx)))
    }

    /// The session's spend at the foot of the rail (the reference's "Monthly budget"): tokens and
    /// cost, a stacked bar of each agent's share, the deepest context.
    fn budget_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let total = s.totals.input_tokens + s.totals.output_tokens;
        let segs: Vec<(f64, Hsla)> = s.ordered().map(|a| (a.usage.input_tokens + a.usage.output_tokens, t.agent(a.index))).collect();
        let ctx = s.deepest_context().map(|(_, p)| p).unwrap_or(0.0);
        div()
            .id("budget")
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(R_LG))
            .bg(if t.dark { t.sidebar_accent } else { t.card })
            .border_1()
            .border_color(t.sidebar_border)
            .cursor_pointer()
            .hover(|st| st.border_color(t.input))
            .child(div().flex().items_center().text_size(px(12.)).text_color(t.muted_fg).child("This session").child(div().ml_auto().font_family(MONO).text_size(px(11.)).child(format!("ctx {}%", ctx.round()))))
            .child(kit::stack_bar("budget-bar", &segs, 5., cx))
            .child(div().flex().items_baseline().gap(px(4.)).text_size(px(12.)).child(div().font_weight(FontWeight::MEDIUM).child(format!("{} tok", fmt_tokens(total)))).child(div().ml_auto().text_color(t.muted_fg).child(fmt_cost(s.cost, s.cost_known))))
            .on_click(cx.listener(|w, _, _, cx| w.go(Page::Tokens, cx)))
    }

    /// A rail label: it stays in the layout and fades with the rail's width, so collapsing never
    /// moves the icons (the references' navbar).
    fn rail_label(&self, id: &str, text: &str, cx: &mut Context<Self>) -> impl IntoElement {
        self.rail_fade(SharedString::from(format!("lbl-{id}")), div().flex_1().min_w_0().whitespace_nowrap().child(text.to_string()), cx)
    }

    fn rail_fade(&self, id: impl Into<ElementId>, el: Div, cx: &mut Context<Self>) -> AnyElement {
        let target = if self.sidebar_collapsed { 0.0f32 } else { 1.0 };
        el.with_spring(id, spring(motion::RAIL, target, cx), |d, v| d.opacity(v.clamp(0.0, 1.0))).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_item(&self, p: Page, ic_name: &str, key: &str, on: bool, badge: usize, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let settings_on = p == Page::Settings && on;
        div()
            .id(SharedString::from(format!("nav-{}", p.title())))
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(32.))
            .px(px(14.))
            .rounded(px(R_MD))
            .text_size(px(13.))
            .font_weight(if on { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(if on { t.foreground } else { t.muted_fg })
            .cursor_pointer()
            .when(!on, |d| d.hover(|s| s.bg(t.sidebar_accent).text_color(t.foreground)))
            .when(settings_on, |d| d.bg(if t.dark { t.sidebar_accent } else { t.card }).when(!t.dark, |d| d.border_1().border_color(t.sidebar_border.opacity(0.7)).shadow(kit::soft_shadow(&t))))
            .child(icon(ic_name, 16., if on { t.foreground } else { t.muted_fg }))
            .child(self.rail_label(p.title(), p.title(), cx))
            .when(badge > 0, |d| {
                let live = if p == Page::Session { t.warning } else { t.success };
                let b = div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child(div().size(px(6.)).rounded_full().bg(live)).child(badge.to_string());
                if collapsed { d.child(div().absolute().left(px(26.)).top(px(5.)).size(px(7.)).rounded_full().bg(live).border_1().border_color(t.sidebar)) } else { d.child(div().flex_none().child(b)) }
            })
            .when(collapsed, |d| d.tooltip(kit::tip(format!("{}  ⌘{key}", p.title()))))
            .on_click(cx.listener(move |w, _, _, cx| w.go(p, cx)))
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let lost = !s.online;
        let auto = s.auto;
        let ctx = s.deepest_context().filter(|(_, p)| *p > 0.0).map(|(id, p)| (s.agent(&id).map(|a| (a.cfg.role.clone(), a.ctx_limit)).unwrap_or_default(), p));
        let small = |id: &'static str| div().id(id).flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(4.)).cursor_pointer().hover(|st| st.bg(t.accent));
        let total = s.totals.input_tokens + s.totals.output_tokens;
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(30.))
            .px(px(14.))
            .text_size(px(11.))
            .text_color(t.muted_fg)
            .child(div().flex().items_center().gap(px(6.)).px(px(6.)).when(lost, |d| d.text_color(t.destructive)).child(if lost { icon("wifi-off", 12., t.destructive).into_any_element() } else { div().size(px(6.)).rounded_full().bg(t.success).into_any_element() }).child(if lost { "reconnecting…" } else { "connected" }))
            .child(
                small("auto")
                    .child(icon(if auto { "zap" } else { "shield-check" }, 12., if auto { t.warning } else { t.muted_fg }))
                    .child(if auto { "auto-approve" } else { "manual" })
                    .tooltip(kit::tip(if auto { "Writes and shell run without asking (risky ones still confirm). Click for manual." } else { "Writes and shell ask first. Click for auto-approve." }))
                    .on_click(cx.listener(move |w, _, _, cx| w.set_auto(!auto, cx))),
            );
        if let Some(g) = &s.goal_status {
            let running = g.state == "running";
            let tip = format!("{}{}. While it is live, what you type is a note to it. Click for details.", g.objective, if g.reason.is_empty() { String::new() } else { format!(" — {}", g.reason) });
            bar = bar.child(
                small("goal")
                    .text_color(if running { t.primary } else { t.muted_fg })
                    .child(icon("target", 12., if running { t.primary } else { t.muted_fg }))
                    .child(if running { format!("goal {}/{}", g.round, g.max_rounds) } else { format!("goal {}", g.state) })
                    .tooltip(kit::tip(tip))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.call(cx, |api| api.run_command("goal", "status"), |w, r, cx| match r {
                            Ok(r) => w.toast(super::app::ToastKind::Info, r.message, None, cx),
                            Err(e) => w.toast(super::app::ToastKind::Error, e.to_string(), None, cx),
                        });
                    })),
            );
        }
        if let Some(r) = s.remote.as_ref().filter(|r| r.signed_in && r.enabled && r.link != "off") {
            let watching = r.phones.iter().filter(|p| p.online).count();
            let up = r.link == "up";
            bar = bar.child(
                div()
                    .id("remote")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .text_color(if up { t.success } else { t.muted_fg })
                    .child(icon("smartphone", 12., if up { t.success } else { t.muted_fg }))
                    .child(if up { if watching > 0 { format!("{watching} watching") } else { "remote".into() } } else { "remote · connecting".into() })
                    .tooltip(kit::tip("Phones paired with this Mac can control this project. /remote lists them, /remote pair adds one, /remote revoke signs one out.")),
            );
        }
        if s.awake != AwakeState::Off {
            let lid = s.awake == AwakeState::Lid;
            bar = bar.child(
                small("awake")
                    .text_color(t.warning)
                    .child(icon("coffee", 12., t.warning))
                    .child(if lid { "awake" } else { "awake · lid open" })
                    .tooltip(kit::tip(if lid { "The Mac stays awake, lid closed too, until the run finishes. Click to restore normal sleep now." } else { "The Mac stays awake until the run finishes, but closing the lid will still sleep it. Click to restore normal sleep now." }))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.call(cx, |api| api.run_command("awake", "off"), |w, r, cx| match r {
                            Ok(r) => w.toast(super::app::ToastKind::Success, r.message, None, cx),
                            Err(e) => w.toast(super::app::ToastKind::Error, e.to_string(), None, cx),
                        });
                    })),
            );
        }
        if let Some(((role, limit), pct)) = ctx {
            let c = if pct >= 80.0 { t.destructive } else if pct >= 60.0 { t.warning } else { t.muted_fg };
            bar = bar.child(div().id("ctx").flex().items_center().gap(px(4.)).px(px(6.)).text_color(c).child(icon("gauge", 12., c)).child(format!("ctx {}%", pct.round())).tooltip(kit::tip(format!("Deepest context: {role} at {}% of {}", pct.round(), fmt_tokens(limit)))));
        }
        let mcp = self.info.mcp.len();
        let lsp = self.info.lsp.iter().filter(|l| l.running).count();
        if mcp + lsp > 0 {
            let parts: Vec<String> = [(mcp > 0).then(|| format!("{mcp} mcp")), (lsp > 0).then(|| format!("{lsp} lsp"))].into_iter().flatten().collect();
            bar = bar.child(div().flex().items_center().gap(px(4.)).px(px(6.)).child(icon("cpu", 12., t.muted_fg)).child(parts.join(" · ")));
        }
        let cost_known = s.cost_known;
        bar.child(
            div().ml_auto().child(
                small("tokens")
                    .gap(px(6.))
                    .child(icon("coins", 12., t.muted_fg))
                    .child(kit::rolling("status-tokens", total, fmt_tokens, cx))
                    .child("tok")
                    .child(div().text_color(t.border).child("·"))
                    .child(div().child(fmt_cost(s.cost, cost_known)))
                    .on_click(cx.listener(|w, _, _, cx| w.go(Page::Tokens, cx))),
            ),
        )
    }

    fn scrim(&self, id: &'static str, cx: &mut Context<Self>, on_click: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static) -> Stateful<Div> {
        let t = tokens(cx);
        div().id(id).absolute().inset_0().occlude().bg(t.scrim).on_click(cx.listener(move |w, _, _, cx| {
            on_click(w, cx);
            cx.notify();
        }))
    }

    /// The TUI's pager as a sheet: command results, help, shell output.
    fn output_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let Some(o) = &self.output else { return div() };
        let (title, body, mono) = (o.title.clone(), o.body.clone(), o.mono);
        let copy = body.to_string();
        div().absolute().inset_0().child(self.scrim("out-scrim", cx, |w, _| w.output = None)).child(
            div()
                .id("out-sheet")
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(720.))
                .max_w(relative(0.92))
                .bg(t.background)
                .border_l_1()
                .border_color(t.border)
                .shadow_2xl()
                .flex()
                .flex_col()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(20.))
                        .h(px(56.))
                        .border_b_1()
                        .border_color(t.border)
                        .child(div().flex_1().truncate().font_family(MONO).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(Button::new("out-copy").ghost().small().icon(ic("copy")).tooltip("Copy").on_click(cx.listener(move |w, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            w.toast(super::app::ToastKind::Success, "Copied", None, cx);
                        })))
                        .child(Button::new("out-close").ghost().small().icon(ic("x")).on_click(cx.listener(|w, _, _, cx| {
                            w.output = None;
                            cx.notify();
                        }))),
                )
                .child(
                    div()
                        .id("out-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .text_size(px(12.5))
                        .line_height(relative(1.6))
                        .when(mono, |d| d.font_family(MONO))
                        .children(body.split('\n').map(|l| div().min_h(px(20.)).child(l.to_string())).collect::<Vec<_>>()),
                )
                .with_animation("out-in", Animation::new(std::time::Duration::from_millis(200)).with_easing(ease_out_quint()), |d, p| d.right(px(-(1.0 - p) * 60.)).opacity(p)),
        )
    }

    fn dialog_frame(&self, id: &'static str, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = tokens(cx).clone();
        div().id(id).w(px(width)).max_w(relative(0.94)).bg(t.popover).rounded(px(super::theme::R_XL + 2.)).border_1().border_color(t.border).shadow_2xl().p(px(24.)).flex().flex_col().gap(px(16.)).on_click(|_, _, cx| cx.stop_propagation())
    }

    fn shortcuts_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        #[allow(clippy::type_complexity)]
        let groups: [(&str, &[(&str, &[&str])]); 3] = [
            (
                "Everywhere",
                &[
                    ("Command palette", &["⌘", "K"]),
                    ("Session · Tasks · Tokens · Graph · Dashboard", &["⌘", "1–5"]),
                    ("Settings", &["⌘", ","]),
                    ("Switch a model", &["⌘", "L"]),
                    ("Prompt history", &["⌘", "R"]),
                    ("Focus agent N", &["⌥", "1–9"]),
                    ("Toggle sidebar", &["⌘", "B"]),
                    ("Focus mode", &["⌘", "."]),
                    ("Open folder", &["⌘", "O"]),
                    ("New window", &["⇧", "⌘", "N"]),
                ],
            ),
            (
                "Composer",
                &[("Send to the team", &["⏎"]), ("New line", &["⇧", "⏎"]), ("Build ⇄ Plan", &["⇧", "⇥"]), ("Use the suggestion", &["⇥"]), ("Stop the run", &["esc"]), ("Browse history", &["↑", "↓"]), ("Command · file · shell", &["/", "@", "!"])],
            ),
            ("Approvals", &[("Allow", &["Y"]), ("Always for this agent", &["A"]), ("Deny", &["N"]), ("Edit before allowing", &["E"]), ("Deny and tell", &["T"])]),
        ];
        let group = |title: &str, items: &[(&str, &[&str])]| {
            let mut col = div().flex().flex_col().gap(px(6.)).child(div().mb(px(4.)).child(kit::eyebrow(title.to_string(), &t)));
            for (label, keys) in items {
                let mut k = div().flex().gap(px(4.));
                for key in *keys {
                    k = k.child(kit::kbd(key.to_string(), &t));
                }
                col = col.child(div().flex().items_center().justify_between().gap(px(12.)).text_size(px(13.)).child(label.to_string()).child(k));
            }
            col
        };
        div().absolute().inset_0().flex().items_center().justify_center().child(self.scrim("sc-scrim", cx, |w, _| w.shortcuts_open = false)).child(
            self.dialog_frame("shortcuts", 760., cx)
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("Keyboard shortcuts"))
                .child(div().flex().gap(px(24.)).child(div().flex_1().child(group(groups[0].0, groups[0].1))).child(div().flex_1().flex().flex_col().gap(px(24.)).child(group(groups[1].0, groups[1].1)).child(group(groups[2].0, groups[2].1)))),
        )
    }

    fn confirm_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let Some(c) = &self.confirm else { return div() };
        let (title, desc, confirm, alt, destructive) = (c.title.clone(), c.description.clone(), c.confirm.clone(), c.alt.clone(), c.destructive);
        let answer = |a: Answer| {
            move |w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
                if let Some(c) = w.confirm.take() {
                    (c.on_answer)(a, w, window, cx);
                }
                cx.notify();
            }
        };
        let (a1, a2, a3) = (answer(Answer::Cancel), answer(Answer::Alt), answer(Answer::Confirm));
        div().absolute().inset_0().flex().items_center().justify_center().child(self.scrim("cf-scrim", cx, |w, _| w.confirm = None)).child(
            self.dialog_frame("confirm", 440., cx)
                .child(div().flex().flex_col().gap(px(6.)).child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_size(px(14.)).text_color(t.muted_fg).child(desc)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(Button::new("cf-cancel").outline().label("Cancel").on_click(cx.listener(move |w, _, window, cx| a1(w, window, cx))))
                        .when_some(alt, |d, label| d.child(Button::new("cf-alt").outline().label(label).on_click(cx.listener(move |w, _, window, cx| a2(w, window, cx)))))
                        .child({
                            let b = Button::new("cf-ok").label(confirm);
                            let b = if destructive { b.danger() } else { b.primary() };
                            b.on_click(cx.listener(move |w, _, window, cx| a3(w, window, cx)))
                        }),
                ),
        )
    }

    /// The core went away mid-session: say so, show why, offer the restart.
    fn core_exit_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let Some(e) = &self.core_exit else { return div() };
        let log = if e.log_tail.is_empty() { "(empty)".to_string() } else { e.log_tail.clone() };
        let code = e.code.map(|c| format!(" with code {c}")).unwrap_or_default();
        div().absolute().inset_0().occlude().bg(t.scrim).flex().items_center().justify_center().child(
            self.dialog_frame("core-exit", 672., cx)
                .child(div().flex().flex_col().gap(px(6.)).child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("niti-core stopped")).child(div().text_size(px(14.)).text_color(t.muted_fg).child(format!("The engine exited{code}. Running agents stopped with it. The end of .niti/core.log:"))))
                .child(div().id("exit-log").h(px(224.)).overflow_y_scroll().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.4)).p(px(12.)).font_family(MONO).text_size(px(11.)).line_height(relative(1.6)).text_color(t.muted_fg).child(log))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(Button::new("exit-close").outline().icon(ic("folder-x")).label("Close project").on_click(cx.listener(|w, _, window, cx| w.close_now(window, cx))))
                        .child(Button::new("exit-restart").primary().icon(ic("rotate-cw")).label("Restart niti-core").on_click(cx.listener(|w, _, window, cx| {
                            w.core_exit = None;
                            w.restart_core(window, cx);
                        }))),
                ),
        )
    }
}

pub use super::kit::empty_state;

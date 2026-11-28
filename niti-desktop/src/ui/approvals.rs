//! The approval center (niti-app/.../features/approvals/approval-center.tsx): the queue's front,
//! answered the way the TUI's approval screens do: y allow · a always for this agent · n deny ·
//! e edit before allowing · t deny and tell it why. "Later" hides it until a different request
//! reaches the front.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::{Disableable as _, Sizable as _};
use std::time::Duration;

use super::app::ToastKind;
use super::kit::{self, ic, icon};
use super::theme::{MONO, R_LG, R_XL, tokens};
use super::workspace::Workspace;
use crate::core::types::{ApprovalRequest, now_ms};
use crate::state::diff::parse_unified;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    View,
    Edit,
    Tell,
}

pub struct ApprovalUi {
    pub hidden_for: Option<String>,
    key: String,
    mode: Mode,
    draft: Entity<TextareaState>,
    shown_at: i64,
    busy: bool,
    focus: FocusHandle,
    _sub: Subscription,
}

actions!(niti_approval, [Allow, Always, Deny, EditIt, Tell]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("y", Allow, Some("Approval")),
        KeyBinding::new("a", Always, Some("Approval")),
        KeyBinding::new("n", Deny, Some("Approval")),
        KeyBinding::new("e", EditIt, Some("Approval")),
        KeyBinding::new("t", Tell, Some("Approval")),
    ]);
}

impl ApprovalUi {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> ApprovalUi {
        let draft = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        let sub = cx.subscribe_in(&draft, window, |w, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { secondary, shift } = ev
                && w.appr.mode == Mode::Tell && !shift && !secondary {
                    tell(w, window, cx);
                }
            cx.notify();
        });
        ApprovalUi { hidden_for: None, key: String::new(), mode: Mode::View, draft, shown_at: 0, busy: false, focus: cx.focus_handle(), _sub: sub }
    }
}

fn key_of(r: &ApprovalRequest) -> String {
    match r.id {
        Some(id) => id.to_string(),
        None => format!("{}|{}|{}", r.agent_id, r.tool, serde_json::Value::Object(r.input.clone()).to_string().chars().take(400).collect::<String>()),
    }
}

fn s(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        None | Some(serde_json::Value::Null) => String::new(),
        Some(other) => other.to_string(),
    }
}

pub fn describe(r: &ApprovalRequest) -> (String, String) {
    let i = &r.input;
    match r.tool.as_str() {
        "shell" | "bash" => {
            let mut parts = vec![s(i.get("command"))];
            if let Some(serde_json::Value::Array(a)) = i.get("args") {
                parts.extend(a.iter().filter_map(|x| x.as_str().map(String::from)));
            }
            ("run".into(), parts.join(" ").trim().to_string())
        }
        "write_file" => ("write".into(), s(i.get("path"))),
        "edit" => ("edit".into(), s(i.get("path"))),
        "web_fetch" => ("fetch".into(), s(i.get("url"))),
        "web_search" => ("search the web for".into(), s(i.get("query"))),
        "lookup" => (format!("look up on {}", s(i.get("source"))), s(i.get("query"))),
        other => (format!("use {other}"), s(i.get("path").or(i.get("query")))),
    }
}

impl Workspace {
    pub fn show_approvals(&mut self, cx: &mut Context<Self>) {
        self.appr.hidden_for = None;
        cx.notify();
    }
}

fn head(w: &Workspace) -> Option<ApprovalRequest> {
    w.s.approvals.first().cloned()
}

fn act(w: &mut Workspace, ok: bool, scope: Option<&'static str>, edited: Option<serde_json::Value>, cx: &mut Context<Workspace>) {
    let Some(h) = head(w) else { return };
    if w.appr.busy {
        return;
    }
    w.appr.busy = true;
    w.answer(ok, scope, edited, h.id, cx);
    // The core's next approval_request event clears the queue's front; the dialog re-arms then.
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_millis(600)).await;
        let _ = this.update(cx, |w, cx| {
            w.appr.busy = false;
            cx.notify();
        });
    })
    .detach();
}

fn recently_shown(w: &Workspace) -> bool {
    // The dialog opens on its own, often mid-sentence in the composer: a stray key typed in the
    // first moments must not answer a request nobody has read yet.
    now_ms() - w.appr.shown_at < 600
}

fn edit_field(r: &ApprovalRequest) -> Option<&'static str> {
    match r.tool.as_str() {
        "write_file" => Some("content"),
        "edit" => Some("newString"),
        _ => None,
    }
}

fn start_edit(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(h) = head(w) else { return };
    let Some(f) = edit_field(&h) else { return };
    let text = s(h.input.get(f));
    w.appr.draft.update(cx, |d, cx| {
        d.set_value(text, window, cx);
        d.focus(window, cx);
    });
    w.appr.mode = Mode::Edit;
    cx.notify();
}

fn start_tell(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    w.appr.draft.update(cx, |d, cx| {
        d.set_value("", window, cx);
        d.set_placeholder("Don't touch the lockfile — add the dependency with npm install instead.", window, cx);
        d.focus(window, cx);
    });
    w.appr.mode = Mode::Tell;
    cx.notify();
}

fn tell(w: &mut Workspace, _window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(h) = head(w) else { return };
    let note = w.appr.draft.read(cx).value().trim().to_string();
    let id = h.agent_id.clone();
    act(w, false, None, None, cx);
    // Said, not swallowed: if the agent has already stopped, the explanation didn't reach it.
    if !note.is_empty() {
        let id2 = id.clone();
        w.call(cx, move |api| api.message_agent(&id2, &note), move |w, r, cx| {
            if let Err(e) = r {
                w.toast(ToastKind::Error, format!("denied, but {id} didn't get your note: {e}"), None, cx);
            }
        });
    }
}

pub fn render(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let t = tokens(cx).clone();
    let h = head(w)?;
    let key = key_of(&h);
    if w.appr.hidden_for.as_deref() == Some(key.as_str()) {
        return None;
    }
    if w.appr.key != key {
        w.appr.key = key.clone();
        w.appr.mode = Mode::View;
        w.appr.busy = false;
        w.appr.shown_at = now_ms();
        window.focus(&w.appr.focus, cx);
    }
    let agent = w.s.agent(&h.agent_id).cloned();
    let (verb, target) = describe(&h);
    let is_shell = matches!(h.tool.as_str(), "shell" | "bash");
    let is_web = matches!(h.tool.as_str(), "web_fetch" | "web_search" | "lookup");
    let field = edit_field(&h);
    let n = w.s.approvals.len();
    let bulk = w.s.approvals.iter().filter(|r| !r.dangerous.unwrap_or(false)).count();
    let mode = w.appr.mode;
    let busy = w.appr.busy;
    let role = agent.as_ref().map(|a| a.cfg.role.clone()).unwrap_or(h.agent_id.clone());
    let color = agent.as_ref().map(|a| t.agent(a.index)).unwrap_or(t.foreground);

    let countdown = h.expires_at.map(|e| {
        let s = ((e - now_ms()) / 1000).max(0);
        format!("{}:{:02}", s / 60, s % 60)
    });
    let (added, removed) = h.input.get("diff").and_then(|d| d.as_str()).map(|d| {
        d.lines().fold((0, 0), |(a, r), l| if l.starts_with("+++") || l.starts_with("---") { (a, r) } else if l.starts_with('+') { (a + 1, r) } else if l.starts_with('-') { (a, r + 1) } else { (a, r) })
    }).unwrap_or((0, 0));

    let body: AnyElement = if mode == Mode::Edit {
        div()
            .p(px(16.))
            .child(div().mb(px(8.)).flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(icon("pencil", 14., t.muted_fg)).child(format!("Edit {} — your version is what gets written.", if field == Some("content") { "the file's new content" } else { "the replacement text" })))
            .child(div().h(px(380.)).rounded(px(R_LG - 2.)).border_1().border_color(t.border).font_family(MONO).text_size(px(12.)).p(px(8.)).child(Textarea::new(&w.appr.draft).appearance(false).h_full()))
            .into_any_element()
    } else if is_shell {
        let cwd = s(h.input.get("cwd"));
        div()
            .px(px(16.))
            .pt(px(14.))
            .child(
                div()
                    .rounded(px(R_LG))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.muted.opacity(0.5))
                    .overflow_hidden()
                    .child(div().flex().items_center().gap(px(8.)).border_b_1().border_color(t.border).px(px(12.)).py(px(6.)).text_size(px(11.)).text_color(t.muted_fg).child(icon("terminal", 14., t.muted_fg)).child("command").when(!cwd.is_empty(), |d| d.child(div().ml_auto().font_family(MONO).child(format!("in {cwd}")))))
                    .child(div().p(px(16.)).font_family(MONO).text_size(px(13.)).line_height(relative(1.6)).text_color(t.warning).child(target.clone())),
            )
            .child(div().mt(px(12.)).flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(icon("shield-alert", 14., t.muted_fg)).child("Runs in the project folder, inside the macOS sandbox. Network and paths outside the project always ask."))
            .into_any_element()
    } else if is_web {
        let url = s(h.input.get("url"));
        let host = match h.tool.as_str() {
            "web_fetch" => url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(&url).to_string(),
            "web_search" => "api.tavily.com".into(),
            _ => s(h.input.get("source")),
        };
        let what = if h.tool == "web_fetch" { url.clone() } else { s(h.input.get("query")) };
        let lead_in = match h.tool.as_str() {
            "web_fetch" => "fetch a page from",
            "web_search" => "search through",
            _ => "look up on",
        };
        div()
            .px(px(16.))
            .pt(px(14.))
            .child(
                div()
                    .rounded(px(R_LG))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.muted.opacity(0.5))
                    .overflow_hidden()
                    .child(div().flex().items_center().gap(px(8.)).border_b_1().border_color(t.border).px(px(12.)).py(px(6.)).text_size(px(11.)).text_color(t.muted_fg).child(icon("globe", 14., t.muted_fg)).child(lead_in).child(div().font_family(MONO).text_color(t.foreground).child(host)))
                    .child(div().p(px(16.)).font_family(MONO).text_size(px(13.)).text_color(t.info).child(what)),
            )
            .child(div().mt(px(12.)).flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(icon("shield-alert", 14., t.muted_fg)).child(format!(
                "{} Web calls ask even with auto-approve on; “always” covers this agent for the session.",
                if h.tool == "web_search" { "Sends this query to Tavily and uses one of your free monthly searches." } else { "Sends this request from your Mac. Private and local addresses are never fetched." }
            )))
            .into_any_element()
    } else {
        let hunks = h.input.get("diff").and_then(|d| d.as_str()).map(parse_unified).unwrap_or_default();
        if hunks.is_empty() {
            div().p(px(20.)).font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(serde_json::to_string_pretty(&serde_json::Value::Object(h.input.clone())).unwrap_or_default()).into_any_element()
        } else {
            let k = format!("appr-{key}");
            w.sess.open.insert(k.clone());
            div().px(px(16.)).pt(px(14.)).child(div().rounded(px(R_LG)).border_1().border_color(t.border).bg(t.muted.opacity(0.5)).overflow_hidden().child(super::session::diff_rows(w, &k, &hunks, 400, 0, cx))).into_any_element()
        }
    };

    let metric = |label: &str, value: AnyElement, first: bool| div().flex().flex_col().gap(px(3.)).flex_1().min_w_0().when(!first, |d| d.pl(px(14.)).border_l_1().border_color(t.border)).child(div().text_size(px(11.5)).text_color(t.muted_fg).child(label.to_string())).child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(value));
    let change: AnyElement = if is_shell {
        div().child("Project folder").into_any_element()
    } else if is_web {
        div().child("Outside the Mac").into_any_element()
    } else {
        div().flex().gap(px(6.)).font_family(MONO).child(div().text_color(t.success).child(format!("+{added}"))).child(div().text_color(t.destructive).child(format!("−{removed}"))).into_any_element()
    };
    let strip = (mode == Mode::View).then(|| {
        div()
            .mx(px(16.))
            .mt(px(12.))
            .flex()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(R_LG))
            .border_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.35))
            .child(metric("Agent", div().flex().items_center().gap(px(6.)).when_some(agent.as_ref().map(|a| a.index), |d, i| d.child(img(SharedString::from(format!("avatars/niti{}.png", i % 6 + 1))).size(px(14.)))).child(role.clone()).into_any_element(), true))
            .child(metric("Tool", div().font_family(MONO).text_size(px(12.)).child(h.tool.clone()).into_any_element(), false))
            .child(metric(if is_shell { "Runs in" } else if is_web { "Reaches" } else { "Change" }, change, false))
            .child(metric("Auto-deny in", div().text_color(t.warning).child(countdown.clone().unwrap_or_else(|| "never".into())).into_any_element(), false))
    });

    let tell_box = (mode == Mode::Tell).then(|| {
        div()
            .border_t_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.3))
            .p(px(16.))
            .child(div().mb(px(8.)).flex().items_center().gap(px(8.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(icon("message-warning", 14., t.warning)).child(format!("Deny, and tell {role} what to do instead")))
            .child(div().h(px(80.)).rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.card).p(px(8.)).text_size(px(13.)).child(Textarea::new(&w.appr.draft).appearance(false).h_full()))
    });

    let also = (n > 1 && mode == Mode::View).then(|| {
        let mut col = div().flex().flex_col().gap(px(4.));
        for r in w.s.approvals.iter().skip(1).take(5) {
            let a = w.s.agent(&r.agent_id);
            let (v, tg) = describe(r);
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .when_some(a.map(|a| a.index), |d, i| d.child(img(SharedString::from(format!("avatars/niti{}.png", i % 6 + 1))).size(px(14.))))
                    .child(div().text_color(t.muted_fg).child(a.map(|a| a.cfg.role.clone()).unwrap_or(r.agent_id.clone())))
                    .child(v)
                    .child(div().truncate().font_family(MONO).text_color(t.muted_fg).child(tg)),
            );
        }
        div().mx(px(16.)).mt(px(12.)).child(div().mb(px(6.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child("Also waiting")).child(col)
    });

    let footer = match mode {
        Mode::Edit => div()
            .flex()
            .justify_between()
            .child(Button::new("ap-cancel").ghost().label("Cancel").on_click(cx.listener(|w, _, _, cx| {
                w.appr.mode = Mode::View;
                cx.notify();
            })))
            .child(Button::new("ap-edit-ok").primary().icon(ic("check")).label("Allow with my edit").disabled(busy).on_click(cx.listener(move |w, _, _, cx| {
                let Some(f) = head(w).and_then(|h| edit_field(&h)) else { return };
                let text = w.appr.draft.read(cx).value().to_string();
                act(w, true, None, Some(serde_json::json!({ f: text })), cx);
            }))),
        Mode::Tell => div()
            .flex()
            .justify_between()
            .child(Button::new("ap-back").ghost().label("Back").on_click(cx.listener(|w, _, _, cx| {
                w.appr.mode = Mode::View;
                cx.notify();
            })))
            .child(Button::new("ap-tell-ok").danger().icon(ic("x")).label("Deny and send").disabled(busy).on_click(cx.listener(|w, _, window, cx| tell(w, window, cx)))),
        Mode::View => div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(Button::new("ap-deny").ghost().icon(ic("x")).label("Deny").child(kit::kbd("N", &t)).disabled(busy).on_click(cx.listener(|w, _, _, cx| act(w, false, None, None, cx))))
                    .child(Button::new("ap-tell").ghost().icon(ic("message-warning")).label("Deny & tell").child(kit::kbd("T", &t)).disabled(busy).on_click(cx.listener(|w, _, window, cx| start_tell(w, window, cx))))
                    .when(field.is_some(), |d| d.child(Button::new("ap-edit").ghost().icon(ic("pencil")).label("Edit").child(kit::kbd("E", &t)).disabled(busy).on_click(cx.listener(|w, _, window, cx| start_edit(w, window, cx))))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .when(bulk > 1, |d| d.child(Button::new("ap-all").ghost().icon(ic("check-check")).label(format!("Allow all {bulk}")).disabled(busy).on_click(cx.listener(|w, _, _, cx| w.approve_all(cx)))))
                    .child(Button::new("ap-always").outline().label(format!("Always for {role}")).child(kit::kbd("A", &t)).disabled(busy).on_click(cx.listener(|w, _, _, cx| act(w, true, Some("agent"), None, cx))))
                    .child(Button::new("ap-allow").primary().icon(ic("check")).label("Allow").child(kit::kbd("Y", &t).bg(t.ink_fg.opacity(0.08)).border_color(t.ink_fg.opacity(0.15)).text_color(t.ink_fg.opacity(0.7))).disabled(busy).on_click(cx.listener(|w, _, _, cx| act(w, true, None, None, cx)))),
            ),
    };

    let hide_key = key.clone();
    let view_keys = mode == Mode::View;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(div().id("ap-scrim").absolute().inset_0().bg(t.scrim).on_click(cx.listener(move |w, _, _, cx| {
                w.appr.hidden_for = Some(hide_key.clone());
                cx.notify();
            })))
            .child(
                div()
                    .id("approval")
                    .key_context(if view_keys { "Approval" } else { "ApprovalTyping" })
                    .track_focus(&w.appr.focus)
                    .on_action(cx.listener(|w, _: &Allow, _, cx| {
                        if !recently_shown(w) {
                            act(w, true, None, None, cx)
                        }
                    }))
                    .on_action(cx.listener(|w, _: &Always, _, cx| {
                        if !recently_shown(w) {
                            act(w, true, Some("agent"), None, cx)
                        }
                    }))
                    .on_action(cx.listener(|w, _: &Deny, _, cx| {
                        if !recently_shown(w) {
                            act(w, false, None, None, cx)
                        }
                    }))
                    .on_action(cx.listener(|w, _: &EditIt, window, cx| {
                        if !recently_shown(w) {
                            start_edit(w, window, cx)
                        }
                    }))
                    .on_action(cx.listener(|w, _: &Tell, window, cx| {
                        if !recently_shown(w) {
                            start_tell(w, window, cx)
                        }
                    }))
                    .relative()
                    .w(px(760.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.86))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(R_XL + 1.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.popover)
                    .shadow_2xl()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        // The reference's dialog head: an icon tile, the action and a status chip,
                        // who is asking under it, Later on the right.
                        div()
                            .flex()
                            .items_start()
                            .gap(px(12.))
                            .border_b_1()
                            .border_color(t.border)
                            .px(px(16.))
                            .py(px(14.))
                            .child(div().flex_none().size(px(34.)).rounded(px(9.)).border_1().border_color(t.border).bg(t.muted.opacity(0.6)).flex().items_center().justify_center().child(icon(if is_shell { "terminal" } else if is_web { "globe" } else { "file-pen" }, 16., t.foreground)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(3.))
                                    .child(div().flex().items_center().gap(px(8.)).min_w_0().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(div().flex_none().child(capitalize(&verb))).when(!is_shell, |d| d.child(div().min_w_0().truncate().font_family(MONO).text_size(px(13.5)).child(target.clone()))).child(kit::dot_chip("Needs you", t.warning, &t)))
                                    .child(div().flex().items_center().gap(px(6.)).text_size(px(12.5)).text_color(t.muted_fg).child(div().text_color(color).child(role.clone())).child(format!("is asking · {}", h.tool)).when(n > 1, |d| d.child(format!("· 1 of {n} waiting")))),
                            )
                            .child(Button::new("ap-later").ghost().small().icon(ic("clock")).label("Later").on_click(cx.listener(move |w, _, _, cx| {
                                w.appr.hidden_for = Some(key.clone());
                                cx.notify();
                            }))),
                    )
                    .child(div().id("ap-body").flex_1().min_h_0().overflow_y_scroll().pb(px(14.)).child(body).children(strip).children(tell_box).children(also))
                    .child(div().border_t_1().border_color(t.border).px(px(16.)).py(px(12.)).child(footer))
                    .with_animation(SharedString::from(format!("ap-in-{}", w.appr.key)), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1.0 - p) * 12.))),
            )
            .into_any_element(),
    )
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

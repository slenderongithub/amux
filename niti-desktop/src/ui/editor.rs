//! Files open as tabs in the session's centre (niti-app/.../features/editor and store/editor.ts):
//! a code editor with highlighting, the agents' changed lines marked, ⌘S to save through the
//! project jail, read-only while an agent holds the file's write lock, and a banner when the file
//! changes on disk under unsaved edits (reload theirs or keep yours).

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Editor, EditorState, InputEvent};
use gpui_component::Disableable as _;
use gpui_component::Sizable as _;
use std::collections::HashMap;

use super::kit::{self, ic, icon};
use super::theme::{MONO, tint, tokens};
use super::workspace::{Answer, Confirm, Workspace};
use crate::core::fsjail;

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Ready,
    Error(String),
}

pub struct Buf {
    status: Status,
    saved: String,
    mtime: f64,
    disk_changed: bool,
    disk_mtime: Option<f64>,
    state: Option<Entity<EditorState>>,
    epoch: u64,
    _sub: Option<Subscription>,
}

#[derive(Default)]
pub struct Editors {
    bufs: HashMap<String, Buf>,
}

actions!(niti_editor, [SaveFile]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-s", SaveFile, Some("FileEditor"))]);
}

impl Editors {
    pub fn is_dirty(&self, path: &str, cx: &App) -> bool {
        self.bufs.get(path).is_some_and(|b| b.status == Status::Ready && b.state.as_ref().is_some_and(|s| s.read(cx).value().as_ref() != b.saved))
    }
    pub fn any_dirty(&self, cx: &App) -> Vec<String> {
        self.bufs.keys().filter(|p| self.is_dirty(p, cx)).cloned().collect()
    }
    pub fn text(&self, path: &str, cx: &App) -> Option<String> {
        self.bufs.get(path).and_then(|b| b.state.as_ref()).map(|s| s.read(cx).value().to_string())
    }
}

/// The highlighter's language for a file name.
fn language(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "json" => "json",
        "css" => "css",
        "html" | "htm" => "html",
        "py" => "python",
        "go" => "go",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" | "markdown" => "markdown",
        "sh" | "bash" | "zsh" => "bash",
        _ => "text",
    }
}

fn language_name(path: &str) -> &'static str {
    match language(path) {
        "rust" => "Rust",
        "typescript" => "TypeScript",
        "tsx" => "TSX",
        "javascript" => "JavaScript",
        "json" => "JSON",
        "css" => "CSS",
        "html" => "HTML",
        "python" => "Python",
        "go" => "Go",
        "toml" => "TOML",
        "yaml" => "YAML",
        "markdown" => "Markdown",
        "bash" => "Shell",
        _ => "Plain text",
    }
}

impl Workspace {
    fn editor_load(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.editors.bufs.contains_key(path) {
            return;
        }
        self.editors.bufs.insert(path.to_string(), Buf { status: Status::Loading, saved: String::new(), mtime: 0.0, disk_changed: false, disk_mtime: None, state: None, epoch: self.s.file_epoch, _sub: None });
        let root = self.core.root.clone();
        let p = path.to_string();
        let task = cx.background_executor().spawn(async move { fsjail::read(&root, &p) });
        let p = path.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |w, window, cx| {
                let lang = language(&p);
                let Some(b) = w.editors.bufs.get_mut(&p) else { return };
                match r {
                    Ok(read) => {
                        let content = read.content.clone();
                        let state = cx.new(|cx| EditorState::new(window, cx).language(lang).line_number(true).default_value(content));
                        let sub = cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify());
                        b.saved = read.content;
                        b.mtime = read.mtime_ms;
                        b.status = Status::Ready;
                        b.state = Some(state.clone());
                        b._sub = Some(sub);
                        state.update(cx, |s, cx| s.focus(window, cx));
                    }
                    Err(e) => b.status = Status::Error(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A file the agents (or anything else) changed: reload it if you haven't touched it; flag it
    /// if you have.
    fn editor_notice(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let epoch = self.s.file_epoch;
        let Some(b) = self.editors.bufs.get_mut(path) else { return };
        if b.status != Status::Ready || b.epoch == epoch {
            return;
        }
        b.epoch = epoch;
        let root = self.core.root.clone();
        let p = path.to_string();
        let task = cx.background_executor().spawn(async move { fsjail::read(&root, &p) });
        let p = path.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(r) = task.await else { return };
            let _ = this.update_in(cx, |w, window, cx| {
                let dirty = w.editors.is_dirty(&p, cx);
                let Some(b) = w.editors.bufs.get_mut(&p) else { return };
                if (r.mtime_ms - b.mtime).abs() <= 1.0 && r.content == b.saved {
                    return;
                }
                if !dirty {
                    b.saved = r.content.clone();
                    b.mtime = r.mtime_ms;
                    if let Some(s) = b.state.clone() {
                        s.update(cx, |s, cx| s.set_value(r.content, window, cx));
                    }
                } else {
                    b.disk_changed = true;
                    b.disk_mtime = Some(r.mtime_ms);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn editor_save(&mut self, path: &str, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.s.locks.contains_key(path) {
            return;
        }
        let Some(text) = self.editors.text(path, cx) else { return };
        let expected = if force { None } else { self.editors.bufs.get(path).map(|b| b.mtime) };
        let root = self.core.root.clone();
        let (p, t2) = (path.to_string(), text.clone());
        let task = cx.background_executor().spawn(async move { fsjail::write(&root, &p, &t2, expected) });
        let p = path.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |w, _window, cx| match r {
                Ok(fsjail::Write::Ok { mtime_ms }) => {
                    if let Some(b) = w.editors.bufs.get_mut(&p) {
                        b.saved = text;
                        b.mtime = mtime_ms;
                        b.disk_changed = false;
                    }
                    cx.notify();
                }
                Ok(fsjail::Write::Conflict { .. }) => {
                    let name = p.rsplit('/').next().unwrap_or(&p).to_string();
                    let p2 = p.clone();
                    w.ask(
                        Confirm {
                            title: format!("{name} changed on disk").into(),
                            description: "An agent or another program changed this file after you opened it. Overwrite their change with yours, or reload theirs and lose your edits?".into(),
                            confirm: "Overwrite".into(),
                            alt: Some("Reload theirs".into()),
                            destructive: true,
                            on_answer: Box::new(move |a, w, window, cx| match a {
                                Answer::Confirm => w.editor_save(&p2, true, window, cx),
                                Answer::Alt => w.editor_reload(&p2, window, cx),
                                Answer::Cancel => {}
                            }),
                        },
                        cx,
                    );
                }
                Err(e) => w.toast(super::app::ToastKind::Error, format!("Couldn't save {p}"), Some(e.to_string()), cx),
            });
        })
        .detach();
    }

    pub fn editor_reload(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.core.root.clone();
        let p = path.to_string();
        let task = cx.background_executor().spawn(async move { fsjail::read(&root, &p) });
        let p = path.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |w, window, cx| {
                let Some(b) = w.editors.bufs.get_mut(&p) else { return };
                match r {
                    Ok(read) => {
                        b.saved = read.content.clone();
                        b.mtime = read.mtime_ms;
                        b.disk_changed = false;
                        if let Some(s) = b.state.clone() {
                            s.update(cx, |s, cx| s.set_value(read.content, window, cx));
                        }
                    }
                    Err(e) => b.status = Status::Error(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Closing a tab with unsaved edits asks first.
pub fn close_tab(w: &mut Workspace, path: &str, _window: &mut Window, cx: &mut Context<Workspace>) {
    if w.editors.is_dirty(path, cx) {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let p = path.to_string();
        return w.ask(
            Confirm {
                title: format!("Save changes to {name}?").into(),
                description: "Your changes will be lost if you don't save them.".into(),
                confirm: "Save".into(),
                alt: Some("Don't save".into()),
                destructive: false,
                on_answer: Box::new(move |a, w, window, cx| match a {
                    Answer::Confirm => {
                        w.editor_save(&p, false, window, cx);
                        w.close_file(&p, cx);
                        w.editors.bufs.remove(&p);
                    }
                    Answer::Alt => {
                        w.close_file(&p, cx);
                        w.editors.bufs.remove(&p);
                    }
                    Answer::Cancel => {}
                }),
            },
            cx,
        );
    }
    w.close_file(path, cx);
    w.editors.bufs.remove(path);
}

pub fn render(w: &mut Workspace, path: &str, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    w.editor_load(path, window, cx);
    w.editor_notice(path, window, cx);
    let Some(b) = w.editors.bufs.get(path) else { return div().into_any_element() };
    match &b.status {
        Status::Loading => return div().size_full().flex().items_center().justify_center().child(kit::spinner("ed-load", t.muted_fg, cx)).into_any_element(),
        Status::Error(e) => return div().size_full().p(px(24.)).child(kit::empty_state("file-warning", "Can't open this file here", Some(e.clone().into()), false, &t)).into_any_element(),
        Status::Ready => {}
    }
    let Some(state) = b.state.clone() else { return div().into_any_element() };
    let lock = w.s.locks.get(path).cloned();
    let locked_by = lock.as_ref().map(|l| w.s.agent(l).map(|a| a.cfg.role.clone()).unwrap_or(l.clone()));
    let readonly = lock.is_some();
    state.update(cx, |s, cx| s.set_disabled(readonly, cx));
    let dirty = w.editors.is_dirty(path, cx);
    let disk_changed = b.disk_changed;
    let changed = w.s.changed_lines.get(path).map(|v| v.len()).unwrap_or(0);
    let (line, col) = {
        let s = state.read(cx);
        let p = s.cursor_position();
        (p.line + 1, p.character + 1)
    };
    let abs = w.core.root.join(path);
    let (p1, p2, p3, p4) = (path.to_string(), path.to_string(), path.to_string(), path.to_string());
    let (abs1, abs2) = (abs.clone(), abs);
    div()
        .key_context("FileEditor")
        .on_action(cx.listener(move |w, _: &SaveFile, window, cx| w.editor_save(&p4, false, window, cx)))
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .when(disk_changed, |d| {
            d.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(t.border)
                    .bg(tint(t.warning, 10.))
                    .text_size(px(12.5))
                    .text_color(t.warning)
                    .child(icon("refresh", 14., t.warning))
                    .child(div().flex_1().child("This file changed on disk while you were editing it."))
                    .child(Button::new("ed-reload").outline().small().label("Reload theirs").on_click(cx.listener(move |w, _, window, cx| w.editor_reload(&p1, window, cx))))
                    .child(Button::new("ed-keep").ghost().small().label("Keep mine").on_click(cx.listener(move |w, _, _, cx| {
                        if let Some(b) = w.editors.bufs.get_mut(&p2) {
                            b.disk_changed = false;
                            b.mtime = b.disk_mtime.unwrap_or(b.mtime);
                        }
                        cx.notify();
                    }))),
            )
        })
        .when_some(locked_by, |d, who| d.child(div().flex().flex_none().items_center().gap(px(8.)).h(px(40.)).px(px(16.)).border_b_1().border_color(t.border).bg(tint(t.info, 10.)).text_size(px(12.5)).text_color(t.info).child(icon("lock", 14., t.info)).child(format!("{who} is writing this file — read-only until it's done."))))
        .child(div().flex_1().min_h_0().font_family(MONO).text_size(px(12.5)).child(Editor::new(&state).h_full()))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .h(px(32.))
                .px(px(16.))
                .border_t_1()
                .border_color(t.border)
                .text_size(px(11.))
                .text_color(t.muted_fg)
                .child(div().truncate().font_family(MONO).child(path.to_string()))
                .when(changed > 0, |d| d.child(div().flex().items_center().gap(px(4.)).text_color(t.success).child(div().w(px(3.)).h(px(10.)).rounded_full().bg(t.success)).child(format!("{changed} lines changed by agents"))))
                .child(div().ml_auto().child(format!("Ln {line}, Col {col}")))
                .child(div().child(language_name(path)))
                .child(if dirty {
                    div().flex().items_center().gap(px(4.)).text_color(t.warning).child(div().size(px(6.)).rounded_full().bg(t.warning)).child("Unsaved").child(kit::kbd("⌘S", &t)).into_any_element()
                } else {
                    div().text_color(t.success).child("Saved").into_any_element()
                })
                .child(Button::new("ed-save").ghost().xsmall().icon(ic("save")).tooltip("Save (⌘S)").disabled(!dirty || readonly).on_click(cx.listener(move |w, _, window, cx| w.editor_save(&p3, false, window, cx))))
                .child(Button::new("ed-open").ghost().xsmall().icon(ic("external-link")).tooltip("Open in default app").on_click(move |_, _, cx| cx.open_with_system(&abs1)))
                .child(Button::new("ed-reveal").ghost().xsmall().icon(ic("folder-search")).tooltip("Reveal in Finder").on_click(move |_, _, cx| cx.reveal_path(&abs2))),
        )
        .into_any_element()
}

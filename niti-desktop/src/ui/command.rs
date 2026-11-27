//! A filterable, keyboard-driven list: shadcn's Command (cmdk), which the Electron app uses for
//! setup's provider and model pickers, the command palette and the model switcher. Type to
//! filter, ↑↓ to move, ⏎ to pick; groups keep their order.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use std::rc::Rc;

use super::kit::{self, icon};
use super::theme::{MONO, R_MD, R_SM, tokens};

#[derive(Clone, Default)]
pub struct Item {
    pub group: SharedString,
    pub value: SharedString,
    pub label: SharedString,
    /// Right-aligned, monospace (an id, a shortcut).
    pub detail: Option<SharedString>,
    pub icon: Option<&'static str>,
    pub icon_color: Option<Hsla>,
    pub mono: bool,
    /// Extra words the filter matches on.
    pub keywords: String,
    pub checked: bool,
}

impl Item {
    pub fn new(group: impl Into<SharedString>, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Item {
        Item { group: group.into(), value: value.into(), label: label.into(), ..Item::default() }
    }
    pub fn detail(mut self, d: impl Into<SharedString>) -> Self {
        self.detail = Some(d.into());
        self
    }
    pub fn icon(mut self, name: &'static str, color: Option<Hsla>) -> Self {
        self.icon = Some(name);
        self.icon_color = color;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn keywords(mut self, k: impl Into<String>) -> Self {
        self.keywords = k.into();
        self
    }
    pub fn checked(mut self, c: bool) -> Self {
        self.checked = c;
        self
    }
}

type PickFn = Rc<dyn Fn(&Item, &mut Window, &mut App)>;
/// Given the query, an item to offer when nothing matches exactly ("Use <typed>").
type CustomFn = Rc<dyn Fn(&str) -> Option<Item>>;

pub struct CommandList {
    pub input: Entity<InputState>,
    items: Vec<Item>,
    selected: usize,
    empty: SharedString,
    loading: bool,
    on_pick: PickFn,
    custom: Option<CustomFn>,
    scroll: ScrollHandle,
    _sub: Subscription,
}

actions!(niti_command, [SelectPrev, SelectNext, Pick]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, Some("CommandList > Input")),
        KeyBinding::new("down", SelectNext, Some("CommandList > Input")),
        KeyBinding::new("ctrl-p", SelectPrev, Some("CommandList > Input")),
        KeyBinding::new("ctrl-n", SelectNext, Some("CommandList > Input")),
    ]);
}

impl CommandList {
    pub fn new(placeholder: &str, on_pick: impl Fn(&Item, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Context<Self>) -> CommandList {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_string()));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.selected = 0;
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.pick(window, cx),
            _ => {}
        });
        CommandList { input, items: Vec::new(), selected: 0, empty: "No results.".into(), loading: false, on_pick: Rc::new(on_pick), custom: None, scroll: ScrollHandle::new(), _sub: sub }
    }

    pub fn set_items(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        self.items = items;
        self.loading = false;
        self.selected = self.selected.min(self.visible(cx).len().saturating_sub(1));
        cx.notify();
    }

    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        cx.notify();
    }

    pub fn set_empty(&mut self, s: impl Into<SharedString>) {
        self.empty = s.into();
    }

    pub fn with_custom(mut self, f: impl Fn(&str) -> Option<Item> + 'static) -> Self {
        self.custom = Some(Rc::new(f));
        self
    }

    /// Selects the item with this value, if it's shown.
    pub fn select_value(&mut self, value: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.visible(cx).iter().position(|it| it.value.as_ref() == value) {
            self.selected = i;
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |i, cx| i.focus(window, cx));
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_value("", window, cx));
        self.selected = 0;
    }

    fn visible(&self, cx: &App) -> Vec<Item> {
        let q = self.query(cx).to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut out: Vec<Item> = Vec::new();
        if let Some(custom) = &self.custom
            && let Some(it) = custom(q.trim()) {
                out.push(it);
            }
        out.extend(
            self.items
                .iter()
                .filter(|it| {
                    let hay = format!("{} {} {}", it.label, it.value, it.keywords).to_lowercase();
                    words.iter().all(|w| hay.contains(w))
                })
                .cloned(),
        );
        out
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vis = self.visible(cx);
        if let Some(it) = vis.get(self.selected).cloned() {
            (self.on_pick)(&it, window, cx);
        }
    }

    fn step(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.visible(cx).len();
        if n == 0 {
            return;
        }
        self.selected = ((self.selected as isize + d).rem_euclid(n as isize)) as usize;
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }
}

impl Render for CommandList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let vis = self.visible(cx);
        let mut list = div().id("cmd-list").track_scroll(&self.scroll).flex_1().min_h_0().overflow_y_scroll().p(px(4.));
        if self.loading {
            list = list.child(div().py(px(40.)).flex().justify_center().child(kit::spinner("cmd-loading", t.muted_fg, cx)));
        } else if vis.is_empty() {
            list = list.child(div().py(px(24.)).text_center().text_size(px(13.)).text_color(t.muted_fg).child(self.empty.clone()));
        }
        let mut last_group: Option<SharedString> = None;
        for (i, it) in vis.iter().enumerate() {
            if !self.loading && last_group.as_ref() != Some(&it.group) && !it.group.is_empty() {
                list = list.child(div().px(px(8.)).pt(px(if i == 0 { 4. } else { 10. })).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(it.group.clone()));
            }
            last_group = Some(it.group.clone());
            if self.loading {
                continue;
            }
            let on = i == self.selected;
            let item = it.clone();
            let pick = self.on_pick.clone();
            list = list.child(
                div()
                    .id(("cmd-item", i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(34.))
                    .px(px(8.))
                    .rounded(px(R_SM - 2.))
                    .text_size(px(13.5))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.accent))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.selected != i {
                            this.selected = i;
                            cx.notify();
                        }
                    }))
                    .on_click(move |_, w, cx| pick(&item, w, cx))
                    .child(div().size(px(16.)).flex_none().flex().items_center().justify_center().when_some(it.icon, |d, n| d.child(icon(n, 15., it.icon_color.unwrap_or(t.muted_fg)))))
                    .child(div().flex_1().min_w_0().truncate().when(it.mono, |d| d.font_family(MONO).text_size(px(13.))).child(it.label.clone()))
                    .when_some(it.detail.clone(), |d, s| d.child(div().flex_none().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(s)))
                    .when(it.checked, |d| d.child(icon("check", 15., t.primary))),
            );
        }
        div()
            .key_context("CommandList")
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Pick, window, cx| this.pick(window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(44.))
                    .px(px(12.))
                    .border_b_1()
                    .border_color(t.border)
                    .child(icon("search", 15., t.muted_fg))
                    .child(div().flex_1().child(Input::new(&self.input).appearance(false).cleanable(false))),
            )
            .child(list)
            .rounded(px(R_MD))
    }
}

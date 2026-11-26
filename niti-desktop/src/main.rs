use gpui::*;

struct Hello;
impl Render for Hello {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().child("niti")
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.open_window(WindowOptions::default(), |w, cx| {
            let view = cx.new(|_| Hello);
            cx.new(|cx| gpui_component::Root::new(view, w, cx))
        })
        .unwrap();
    });
}

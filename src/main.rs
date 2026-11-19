//! Telluma application entry point.

use gpui::{
    App, Bounds, Focusable, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, actions,
    point, prelude::*, px, size,
};

use telluma::model::Board;
use telluma::ui::{CanvasView, register_canvas_keybindings};

actions!(app, [Quit]);

fn initial_board() -> Board {
    #[cfg(debug_assertions)]
    {
        telluma::model::sample::sample_board()
    }
    #[cfg(not(debug_assertions))]
    {
        Board::empty(telluma::model::TemplateId::Beige)
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        register_canvas_keybindings(cx);

        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Telluma".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(16.0), px(18.0))),
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| CanvasView::new(initial_board(), cx));
                    window.focus(&view.focus_handle(cx), cx);
                    view
                },
            )
            .expect("failed to open Telluma window");

        let _ = window;
        cx.activate(true);
    });
}

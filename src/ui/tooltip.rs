//! Compact macOS-style hover tooltips wired through GPUI's native delayed `.tooltip(...)` API.
//!
//! Appears cleanly after GPUI's built-in 500ms hover dwell delay and dismisses automatically on
//! pointer leave or click—zero custom timers or manual coordinate hacks.

use gpui::{
    AnyView, App, BoxShadow, Context, FontWeight, SharedString, Window, div, point, prelude::*, px,
};

use crate::theme::UiTheme;

/// Minimal floating tooltip view matching Telluma's Light/Dark floating panel chrome.
pub struct HoverTooltip {
    label: SharedString,
    shortcut: Option<&'static str>,
    ui: UiTheme,
}

impl Render for HoverTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let shadows = vec![
            BoxShadow {
                color: gpui::black().opacity(if self.ui.is_dark() { 0.28 } else { 0.06 }),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(2.0),
                spread_radius: px(0.0),
                inset: false,
            },
            BoxShadow {
                color: gpui::black().opacity(if self.ui.is_dark() { 0.42 } else { 0.12 }),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(16.0),
                spread_radius: px(0.0),
                inset: false,
            },
        ];

        let mut row = div()
            .px(px(8.0))
            .py(px(4.5))
            .rounded(px(7.0))
            .bg(self.ui.panel.opacity(0.98))
            .border_1()
            .border_color(self.ui.border)
            .shadow(shadows)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(self.ui.text)
                    .whitespace_nowrap()
                    .child(self.label.clone()),
            );

        if let Some(sc) = self.shortcut {
            row = row.child(
                div()
                    .px(px(4.5))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(self.ui.hover)
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(self.ui.text_3)
                    .whitespace_nowrap()
                    .child(sc),
            );
        }

        // Offset slightly away from the hovered cursor / button so the tip never sits under the pointer.
        div().pl(px(6.0)).pt(px(6.0)).child(row)
    }
}

/// Build a GPUI `.tooltip(...)` closure showing an idiomatic bilingual label and optional shortcut.
pub fn hover_tooltip(
    label: impl Into<SharedString>,
    shortcut: Option<&'static str>,
    ui: UiTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label: SharedString = label.into();
    move |_window, cx| {
        let text = label.clone();
        cx.new(|_| HoverTooltip {
            label: text,
            shortcut,
            ui,
        })
        .into()
    }
}

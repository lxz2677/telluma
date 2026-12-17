//! Canvas overlays: creator signature watermark, shortcuts cheatsheet, and HTML export modal.

use super::*;

impl CanvasView {
    /// Render the lightweight top-center floating canvas search bar (`⌘F`, edit mode only).
    pub(super) fn render_search_bar_overlay(
        &self,
        viewport: Size2,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let search = self.search.as_ref()?;
        let ui = self.ui_theme;
        let hover_bg = ui.hover;
        let has_query = !search.query.trim().is_empty();
        let total = search.matches.len();
        let can_step = total > 1;
        let bar_w = (viewport.w - 32.0).clamp(220.0, 344.0);
        let bar_left = ((viewport.w - bar_w) * 0.5).clamp(16.0, (viewport.w - bar_w - 16.0).max(16.0));
        let bar_top = if viewport.w < 600.0 {
            84.0
        } else if viewport.w < 1080.0 {
            74.0
        } else {
            30.0
        };
        let bar_shadow = vec![
            BoxShadow {
                color: gpui::black().opacity(0.06),
                offset: point(px(0.0), px(2.0)),
                blur_radius: px(4.0),
                spread_radius: px(0.0),
                inset: false,
            },
            BoxShadow {
                color: gpui::black().opacity(0.12),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            },
        ];

        let mut bar = div()
            .id("canvas-search-bar")
            .absolute()
            .top(px(bar_top))
            .left(px(bar_left))
            .w(px(bar_w))
            .h(px(36.0))
            .px(px(10.0))
            .rounded(px(10.0))
            .bg(ui.panel.opacity(0.96))
            .border_1()
            .border_color(ui.border)
            .shadow(bar_shadow)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(icon_search(14.0, ui.text_3)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(40.0))
                    .overflow_hidden()
                    .child(search.field.clone()),
            );

        if has_query {
            let count_text = if total == 0 {
                "0 / 0".to_string()
            } else {
                format!("{} / {}", search.active_index + 1, total)
            };
            bar = bar.child(
                div()
                    .flex_shrink_0()
                    .px(px(4.0))
                    .font_family(self.template.fonts.mono)
                    .text_size(px(11.0))
                    .text_color(if total == 0 { ui.text_3 } else { ui.text_2 })
                    .whitespace_nowrap()
                    .child(count_text),
            );
        }

        bar = bar
            .child(
                div()
                    .id("canvas-search-prev")
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if can_step { 1.0 } else { 0.3 })
                    .cursor(if can_step {
                        CursorStyle::PointingHand
                    } else {
                        CursorStyle::Arrow
                    })
                    .when(can_step, |el| el.hover(move |s| s.bg(hover_bg)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if can_step {
                                this.step_search_match(-1, window, cx);
                            }
                        }),
                    )
                    .child(icon_chevron_left(13.0, ui.text_2)),
            )
            .child(
                div()
                    .id("canvas-search-next")
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if can_step { 1.0 } else { 0.3 })
                    .cursor(if can_step {
                        CursorStyle::PointingHand
                    } else {
                        CursorStyle::Arrow
                    })
                    .when(can_step, |el| el.hover(move |s| s.bg(hover_bg)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if can_step {
                                this.step_search_match(1, window, cx);
                            }
                        }),
                    )
                    .child(icon_chevron_right(13.0, ui.text_2)),
            )
            .child(
                div()
                    .id("canvas-search-close")
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.close_search(window, cx);
                        }),
                    )
                    .child(icon_close(12.5, ui.text_2)),
            );

        Some(bar)
    }

    /// Render the bottom floating Speaker Notes bar (`⌥⌘N`, edit mode only) with bidirectional
    /// step navigation and spacious multi-line editing.
    pub(super) fn render_speaker_notes_bar(
        &self,
        viewport: Size2,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let notes = self.notes.as_ref()?;
        let board = self.store.board();
        let total_steps = board.steps.len();
        if total_steps == 0 || notes.step_index >= total_steps {
            return None;
        }
        let step_idx = notes.step_index;
        let ui = self.ui_theme;
        let lang = current_lang(cx);
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let (bar_left, bar_w, _wrap_w) = self.notes_bar_layout(viewport);

        let custom_name = board.step_custom_name(step_idx);
        let step_title = if !custom_name.is_empty() {
            custom_name.to_string()
        } else {
            let group = &board.steps[step_idx];
            let first_name = group
                .first()
                .and_then(|&nid| board.node(nid))
                .map(|n| n.display_name())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| lang.notes_step_fallback(step_idx + 1));
            if group.len() > 1 {
                format!("{first_name} (+{})", group.len() - 1)
            } else {
                first_name
            }
        };
        let is_revisit = board.is_revisit_step(step_idx);
        let note_text = board.step_note(step_idx);
        let length_label = lang.notes_length_label(note_text);
        let can_prev = step_idx > 0;
        let can_next = step_idx + 1 < total_steps;

        let bar_shadow = vec![
            BoxShadow {
                color: gpui::black().opacity(0.06),
                offset: point(px(0.0), px(2.0)),
                blur_radius: px(4.0),
                spread_radius: px(0.0),
                inset: false,
            },
            BoxShadow {
                color: gpui::black().opacity(0.14),
                offset: point(px(0.0), px(10.0)),
                blur_radius: px(28.0),
                spread_radius: px(0.0),
                inset: false,
            },
        ];

        let header = div()
            .px(px(14.0))
            .h(px(34.0))
            .border_b_1()
            .border_color(ui.separator)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(icon_notes(13.5, accent))
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(ui.accent_soft_bg())
                            .font_family(self.template.fonts.mono)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent)
                            .child(format!("{:02} / {:02}", step_idx + 1, total_steps)),
                    )
                    .when(is_revisit, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .child(icon_undo(11.0, ui.text_3)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(step_title),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .when(!length_label.is_empty(), |el| {
                        el.child(
                            div()
                                .pr(px(4.0))
                                .text_size(px(11.0))
                                .text_color(ui.text_3)
                                .whitespace_nowrap()
                                .child(length_label),
                        )
                    })
                    .child(
                        div()
                            .id("notes-bar-prev")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(if can_prev { 1.0 } else { 0.3 })
                            .cursor(if can_prev {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .when(can_prev, |el| el.hover(move |s| s.bg(hover_bg)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    if can_prev {
                                        this.step_speaker_notes(-1, window, cx);
                                    }
                                }),
                            )
                            .child(icon_chevron_left(13.0, ui.text_2)),
                    )
                    .child(
                        div()
                            .id("notes-bar-next")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(if can_next { 1.0 } else { 0.3 })
                            .cursor(if can_next {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .when(can_next, |el| el.hover(move |s| s.bg(hover_bg)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    if can_next {
                                        this.step_speaker_notes(1, window, cx);
                                    }
                                }),
                            )
                            .child(icon_chevron_right(13.0, ui.text_2)),
                    )
                    .child(
                        div()
                            .id("notes-bar-close")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.close_speaker_notes(window, cx);
                                }),
                            )
                            .child(icon_close(12.5, ui.text_2)),
                    ),
            );

        let body = div()
            .id("notes-bar-body-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.0))
            .py(px(10.0))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if let Some(n) = &this.notes {
                        let fh = n.field.focus_handle(cx);
                        window.focus(&fh, cx);
                    }
                }),
            )
            .child(notes.field.clone());

        Some(
            div()
                .id("canvas-speaker-notes-bar")
                .absolute()
                .bottom(px(18.0))
                .left(px(bar_left))
                .w(px(bar_w))
                .h(px(154.0))
                .rounded(px(12.0))
                .bg(ui.panel.opacity(0.96))
                .border_1()
                .border_color(ui.border)
                .shadow(bar_shadow)
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(header)
                .child(body),
        )
    }

    /// Toggle the centered keyboard-shortcuts cheatsheet overlay (`⌘/` or `帮助 › 快捷键`).
    pub fn toggle_shortcuts_modal(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.active_menu = None;
        self.signature_popover_open = false;
        self.export_modal_open = false;
        self.shortcuts_modal_open = !self.shortcuts_modal_open;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();
    }

    pub(super) fn on_toggle_shortcuts(
        &mut self,
        _: &ToggleShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_shortcuts_modal(window, cx);
    }

    /// Decode any custom logo files referenced by global `AppSettings::signature` into GPU cache.
    pub(super) fn sync_signature_custom_icons(&mut self, cx: &mut Context<Self>) {
        let Some(store) = global_settings(cx) else {
            return;
        };
        let items = store.read(cx).settings().signature.items.clone();
        let svg_renderer = cx.svg_renderer();
        for item in &items {
            let Some(path) = &item.custom_icon else {
                continue;
            };
            if self.signature_custom_icons.contains_key(path) {
                continue;
            }
            if let Some(img) = decode_icon_file(path, svg_renderer.clone()) {
                self.signature_custom_icons.insert(path.clone(), img);
            }
        }
    }

    /// Render the screen-corner creator signature watermark (and in Edit mode, its clickable
    /// per-canvas visibility & corner override popover).
    pub(super) fn render_signature_overlay(
        &self,
        is_playing: bool,
        viewport: Size2,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let sig_settings = global_settings(cx)?.read(cx).settings().signature.clone();
        let active_items: Vec<_> = sig_settings
            .items
            .iter()
            .filter(|i| i.enabled && (!i.name.trim().is_empty() || !i.handle.trim().is_empty()))
            .collect();
        if active_items.is_empty() {
            return None;
        }

        let board = self.store.board();
        let board_sig = board.signature;
        if is_playing && !board_sig.visible {
            return None;
        }

        let corner = board_sig.position.unwrap_or(sig_settings.default_position);
        let m = SignatureMetrics::for_viewport(sig_settings.size, viewport);
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let tmpl = &self.template;
        let ink = tmpl.signature_text;
        let sub_ink = tmpl.signature_text_2;

        // Build the signature items stack (column by default, or horizontal row per Settings).
        let is_column = sig_settings.layout == SignatureLayout::Column;
        let has_any_icon = active_items.iter().any(|it| match it.platform {
            SignaturePlatform::TextOnly => false,
            SignaturePlatform::Custom => it
                .custom_icon
                .as_ref()
                .is_some_and(|p| self.signature_custom_icons.contains_key(p)),
            _ => true,
        });
        let mut badge_row = div()
            .id("canvas-signature-overlay")
            .px(px(m.pad_x))
            .py(px(m.pad_y))
            .rounded(px((8.0 * m.scale).round()))
            .flex();
        badge_row = if is_column {
            badge_row.flex_col().items_start().gap(px(m.col_gap))
        } else {
            badge_row.flex_row().items_center().gap(px(m.row_gap))
        };

        if !is_playing {
            let pill_bg = ui.canvas_pill_bg;
            badge_row = badge_row
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(pill_bg))
                .when(self.signature_popover_open, |el| {
                    el.bg(ui.panel.opacity(0.92))
                        .border_1()
                        .border_color(ui.border)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.active_menu = None;
                        this.template_popover_open = false;
                        this.signature_popover_open = !this.signature_popover_open;
                        cx.notify();
                    }),
                );
        }

        if board_sig.visible {
            let name_lh = (m.font_px * 1.25).round();
            let handle_lh = (m.handle_px * 1.25).round();
            for it in &active_items {
                let mut item_el = div().flex().flex_row().items_center().gap(px(m.icon_gap));
                let icon_opt = if it.platform == SignaturePlatform::Custom {
                    it.custom_icon
                        .as_ref()
                        .and_then(|p| self.signature_custom_icons.get(p))
                        .cloned()
                        .map(|img| render_icon_image(img, m.icon_px))
                } else if it.platform != SignaturePlatform::TextOnly {
                    Some(icon_platform(it.platform, m.icon_px))
                } else {
                    None
                };
                if is_column && has_any_icon {
                    let mut slot = div()
                        .w(px(m.icon_slot_w))
                        .h(px(m.icon_px))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center();
                    if let Some(icon) = icon_opt {
                        slot = slot.child(icon);
                    }
                    item_el = item_el.child(slot);
                } else if let Some(icon) = icon_opt {
                    item_el = item_el.child(icon);
                }

                let name = it.name.trim();
                let handle = it.handle.trim();
                let mut text_group = div().flex().flex_row().items_center().gap(px(m.text_gap));
                if !name.is_empty() {
                    text_group = text_group.child(
                        div()
                            .text_size(px(m.font_px))
                            .line_height(px(name_lh))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .whitespace_nowrap()
                            .child(name.to_string()),
                    );
                }
                if !handle.is_empty() {
                    text_group = text_group.child(
                        div()
                            .text_size(px(m.handle_px))
                            .line_height(px(handle_lh))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(sub_ink)
                            .whitespace_nowrap()
                            .child(handle.to_string()),
                    );
                }
                item_el = item_el.child(text_group);
                badge_row = badge_row.child(item_el);
            }
        } else {
            let lang = current_lang(cx);
            badge_row = badge_row
                .bg(ui.canvas_pill_bg)
                .border_1()
                .border_color(ui.border)
                .text_size(px(12.0))
                .text_color(ui.text_3)
                .child(lang.sig_hidden_badge());
        }

        // Compute screen-corner anchor (offset away from Edit-mode toolbars and the play-mode
        // top chapter progress bar; scales smoothly with 16:9 viewport size).
        let left_inset = if !is_playing && self.order_panel_open {
            (ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 16.0).max(m.inset_x)
        } else {
            m.inset_x
        };
        let right_inset = m.inset_x;
        let bottom_inset = m.inset_y;
        let top_inset = if is_playing {
            if board.has_visible_progress() {
                let cp = ChapterProgressMetrics::for_viewport(viewport);
                match corner {
                    Corner::TopLeft => (cp.top_inset + (6.0 * m.scale).round()).max(m.inset_y),
                    Corner::TopRight => {
                        (cp.track_bottom_y + (8.0 * m.scale).round()).max(m.inset_y)
                    }
                    _ => m.inset_y,
                }
            } else {
                m.inset_y
            }
        } else {
            let narrow_edit = viewport.w < 600.0;
            match corner {
                Corner::TopLeft => (if narrow_edit { 124.0_f32 } else { 92.0_f32 }).max(m.inset_y),
                Corner::TopRight => (if narrow_edit { 86.0_f32 } else { 76.0_f32 }).max(m.inset_y),
                _ => m.inset_y,
            }
        };
        let mut container = div().absolute().flex().flex_col().gap(px(8.0));
        container = match corner {
            Corner::BottomLeft => container
                .left(px(left_inset))
                .bottom(px(bottom_inset))
                .items_start(),
            Corner::BottomRight => container
                .right(px(right_inset))
                .bottom(px(bottom_inset))
                .items_end(),
            Corner::TopLeft => container
                .left(px(left_inset))
                .top(px(top_inset))
                .items_start(),
            Corner::TopRight => container
                .right(px(right_inset))
                .top(px(top_inset))
                .items_end(),
        };

        // Optional Edit-mode per-canvas signature popover.
        let popover = if !is_playing && self.signature_popover_open {
            let pop_shadow = vec![BoxShadow {
                color: gpui::black().opacity(0.14),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }];

            let vis_on = board_sig.visible;
            let toggle_vis = div()
                .id("sig-pop-vis")
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .bg(if vis_on { accent } else { ui.border })
                .p(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .when(vis_on, |el| el.justify_end())
                .when(!vis_on, |el| el.justify_start())
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.store.set_signature_visible(!vis_on);
                        this.sync_autosave(cx);
                        cx.notify();
                    }),
                )
                .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()));

            let lang = current_lang(cx);
            let pos_opts: [(&str, Option<Corner>); 5] = [
                (lang.corner_default(), None),
                (lang.corner_short_bottom_left(), Some(Corner::BottomLeft)),
                (lang.corner_short_bottom_right(), Some(Corner::BottomRight)),
                (lang.corner_short_top_left(), Some(Corner::TopLeft)),
                (lang.corner_short_top_right(), Some(Corner::TopRight)),
            ];
            let mut pos_row = div()
                .w_full()
                .p(px(2.0))
                .rounded(px(8.0))
                .bg(ui.window_bg)
                .flex()
                .flex_row()
                .gap(px(2.0));
            for (idx, (lbl, pos_opt)) in pos_opts.into_iter().enumerate() {
                let active = board_sig.position == pos_opt;
                pos_row = pos_row.child(
                    div()
                        .id(("sig-pop-pos", idx))
                        .flex_1()
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                        .when(!active, |el| el.text_color(ui.text_2))
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.store.set_signature_position(pos_opt);
                                this.sync_autosave(cx);
                                cx.notify();
                            }),
                        )
                        .child(lbl),
                );
            }

            Some(
                div()
                    .id("canvas-signature-popover")
                    .w(px(252.0))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(pop_shadow)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.sig_popover_show_on_board()),
                            )
                            .child(toggle_vis),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .child(lang.sig_popover_board_corner()),
                            )
                            .child(pos_row),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .id("sig-pop-edit-global")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(accent)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.signature_popover_open = false;
                                    open_settings_window(SettingsTab::Signature, cx);
                                    cx.notify();
                                }),
                            )
                            .child(lang.sig_popover_edit_content()),
                    ),
            )
        } else {
            None
        };

        let is_bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
        if is_bottom {
            if let Some(pop) = popover {
                container = container.child(pop);
            }
            container = container.child(badge_row);
        } else {
            container = container.child(badge_row);
            if let Some(pop) = popover {
                container = container.child(pop);
            }
        }

        Some(container)
    }

    /// Render the centered keyboard-shortcuts cheatsheet modal (`⌘/` or `帮助 › 快捷键一览`).
    pub(super) fn render_shortcuts_overlay(
        &self,
        viewport: Size2,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = self.ui_theme;
        let hover_bg = ui.hover;
        let modal_shadow = vec![BoxShadow {
            color: gpui::black().opacity(0.20),
            offset: point(px(0.0), px(18.0)),
            blur_radius: px(48.0),
            spread_radius: px(0.0),
            inset: false,
        }];

        let render_section = |title: &'static str, rows: &[(&'static str, &'static str)]| {
            let mut col = div().flex().flex_col().gap(px(7.0)).child(
                div()
                    .mb(px(2.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ui.text_3)
                    .child(title),
            );
            for (label, keys) in rows {
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(ui.text)
                                .child(*label),
                        )
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .font_family(self.template.fonts.mono)
                                .text_size(px(11.0))
                                .text_color(ui.text_2)
                                .flex_shrink_0()
                                .child(*keys),
                        ),
                );
            }
            col
        };

        let lang = current_lang(cx);
        let edit_rows: [(&str, &str); 13] = [
            (lang.sc_select_tool(), "V"),
            (lang.sc_new_cards(), "T / I / C / S"),
            (lang.sc_edit_card(), "⏎ (⌘⏎)"),
            (lang.sc_marquee_select(), lang.sc_marquee_select_keys()),
            (lang.sc_search_board(), "⌘F"),
            (lang.sc_connect_order(), "L"),
            (lang.sc_group_step(), "G"),
            (lang.sc_lock_group(), "⌘G / ⇧⌘G"),
            (lang.sc_copy_duplicate(), lang.sc_copy_duplicate_keys()),
            (lang.sc_smart_paste(), "⌘V"),
            (lang.sc_undo_redo(), "⌘Z / ⇧⌘Z"),
            (lang.sc_select_all_delete(), "⌘A / ⌫"),
            (lang.sc_disable_snap(), lang.sc_hold_cmd()),
        ];

        let play_rows: [(&str, &str); 12] = [
            (lang.sc_play_start(), "⌘⏎"),
            (lang.sc_play_selected(), "⌥⌘⏎"),
            (lang.sc_next_step(), lang.sc_next_step_keys()),
            (lang.sc_prev_step(), "← / ⌫"),
            (lang.sc_toggle_overview(), lang.sc_tap_f()),
            (lang.sc_hold_overview(), lang.sc_hold_f()),
            (lang.sc_toggle_presenter(), "P"),
            (lang.sc_play_video_pause_replay(), "K / R"),
            (lang.sc_play_video_mute(), "M"),
            (lang.sc_play_zoom_reset(), "+ / − / 0"),
            (lang.sc_home_end(), "Home / End"),
            (lang.sc_exit_play(), "Esc"),
        ];

        let view_rows: [(&str, &str); 8] = [
            (lang.sc_zoom(), "⌘+ / ⌘−"),
            (lang.sc_fit_all(), "⇧1"),
            (lang.sc_toggle_order(), "⌘\\"),
            (lang.sc_toggle_notes(), "⌥⌘N"),
            (lang.sc_max_16_9(), "⌥⌘R"),
            (lang.sc_max_9_16(), "⇧⌥⌘R"),
            (lang.sc_fullscreen(), "⌃⌘F"),
            (lang.sc_toggle_shortcuts(), "⌘/"),
        ];

        let file_rows: [(&str, &str); 8] = [
            (lang.sc_new_board(), "⌘N"),
            (lang.sc_open_board(), "⌘O"),
            (lang.sc_save_as(), "⌘S / ⇧⌘S"),
            (lang.sc_export_html(), "⇧⌘E"),
            (lang.sc_close_window(), "⌘W"),
            (lang.menu_welcome(), "⇧⌘H"),
            (lang.sc_open_settings(), "⌘,"),
            (lang.sc_quit(), "⌘Q"),
        ];

        let narrow_modal = viewport.w < 680.0;
        let modal_w = (viewport.w - 32.0).clamp(320.0, 740.0);
        let modal_max_h = (viewport.h - 48.0).max(260.0);

        div()
            .id("shortcuts-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(ui.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.shortcuts_modal_open = false;
                    this.sync_play_cursor_visibility(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("shortcuts-modal-card")
                    .w(px(modal_w))
                    .max_w(px(modal_w))
                    .max_h(px(modal_max_h))
                    .overflow_hidden()
                    .rounded(px(14.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(modal_shadow)
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .px(px(22.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text)
                                            .child(lang.shortcuts_modal_title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(5.0))
                                            .bg(ui.window_bg)
                                            .border_1()
                                            .border_color(ui.border)
                                            .font_family(self.template.fonts.mono)
                                            .text_size(px(11.0))
                                            .text_color(ui.text_3)
                                            .child("⌘/"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("shortcuts-modal-close")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.shortcuts_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_close(14.0, ui.text_2)),
                            ),
                    )
                    // 2x2 Grid Body (stacks into a clean scrollable column on narrow portrait windows)
                    .child(
                        div()
                            .id("shortcuts-modal-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(22.0))
                            .flex()
                            .flex_col()
                            .gap(px(20.0))
                            .when(!narrow_modal, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(28.0))
                                        .child(div().flex_1().child(render_section(lang.shortcuts_sec_edit(), &edit_rows)))
                                        .child(div().w(px(1.0)).bg(ui.separator))
                                        .child(div().flex_1().child(render_section(lang.shortcuts_sec_play(), &play_rows))),
                                )
                                .child(div().w_full().h(px(1.0)).bg(ui.separator))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(28.0))
                                        .child(div().flex_1().child(render_section(lang.shortcuts_sec_view(), &view_rows)))
                                        .child(div().w(px(1.0)).bg(ui.separator))
                                        .child(div().flex_1().child(render_section(lang.shortcuts_sec_file(), &file_rows))),
                                )
                            })
                            .when(narrow_modal, |el| {
                                el.child(render_section(lang.shortcuts_sec_edit(), &edit_rows))
                                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                                    .child(render_section(lang.shortcuts_sec_play(), &play_rows))
                                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                                    .child(render_section(lang.shortcuts_sec_view(), &view_rows))
                                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                                    .child(render_section(lang.shortcuts_sec_file(), &file_rows))
                            }),
                    ),
            )
    }

    /// 渲染单文件播放模式 HTML 导出确认弹窗（`文件 › 导出为 HTML 演示…` / `⇧⌘E`）。
    pub(super) fn render_export_html_modal(
        &self,
        viewport: Size2,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let lang = current_lang(cx);
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let has_configured_sig = self.has_configured_signature(cx);
        let include_sig = has_configured_sig && self.export_include_signature;
        let has_notes = self.store.board().has_any_notes();
        let include_notes = has_notes && self.export_include_notes;
        let open_browser = self.export_open_in_browser;

        let modal_shadow = vec![BoxShadow {
            color: gpui::black().opacity(0.20),
            offset: point(px(0.0), px(18.0)),
            blur_radius: px(48.0),
            spread_radius: px(0.0),
            inset: false,
        }];

        let render_switch = |id: &'static str, on: bool, enabled: bool| {
            div()
                .id(id)
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .bg(if on { accent } else { ui.border })
                .p(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .when(on, |el| el.justify_end())
                .when(!on, |el| el.justify_start())
                .opacity(if enabled { 1.0 } else { 0.45 })
                .flex_shrink_0()
                .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()))
        };

        let sig_row = div()
            .id("export-opt-sig")
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(9.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .when(has_configured_sig, |el| {
                el.cursor(CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.export_include_signature = !this.export_include_signature;
                            cx.notify();
                        }),
                    )
            })
            .when(!has_configured_sig, |el| el.opacity(0.6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.export_include_sig_title()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(if has_configured_sig {
                                lang.export_include_sig_desc()
                            } else {
                                lang.export_include_sig_unconfigured()
                            }),
                    ),
            )
            .child(render_switch("export-sig-switch", include_sig, has_configured_sig));

        let notes_row = has_notes.then(|| {
            div()
                .id("export-opt-notes")
                .w_full()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(9.0))
                .bg(ui.window_bg)
                .border_1()
                .border_color(ui.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.export_include_notes = !this.export_include_notes;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ui.text)
                                .child(lang.export_include_notes_title()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(ui.text_3)
                                .child(lang.export_include_notes_desc()),
                        ),
                )
                .child(render_switch("export-notes-switch", include_notes, true))
        });

        let open_row = div()
            .id("export-opt-open")
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(9.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.export_open_in_browser = !this.export_open_in_browser;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.export_open_browser_title()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(lang.export_open_browser_desc()),
                    ),
            )
            .child(render_switch("export-open-switch", open_browser, true));

        div()
            .id("export-html-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(ui.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.export_modal_open = false;
                    this.sync_play_cursor_visibility(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("export-html-modal-card")
                    .w(px((viewport.w - 32.0).clamp(320.0, 440.0)))
                    .max_w(px((viewport.w - 32.0).clamp(320.0, 440.0)))
                    .rounded(px(14.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(modal_shadow)
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text)
                                            .child(lang.export_modal_title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(5.0))
                                            .bg(ui.window_bg)
                                            .border_1()
                                            .border_color(ui.border)
                                            .font_family(self.template.fonts.mono)
                                            .text_size(px(11.0))
                                            .text_color(ui.text_3)
                                            .child("⇧⌘E"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("export-modal-close")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.export_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_close(14.0, ui.text_2)),
                            ),
                    )
                    // Body
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(ui.text_2)
                                    .child(lang.export_modal_desc()),
                            )
                            .child(sig_row)
                            .when_some(notes_row, |el, row| el.child(row))
                            .child(open_row),
                    )
                    // Footer
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(12.0))
                            .border_t_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("export-modal-cancel")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .border_1()
                                    .border_color(ui.border)
                                    .text_size(px(13.0))
                                    .text_color(ui.text)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.export_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(lang.btn_cancel()),
                            )
                            .child(
                                div()
                                    .id("export-modal-confirm")
                                    .px(px(16.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(accent)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(gpui::white())
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(accent.opacity(0.90)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.perform_export_html(window, cx);
                                        }),
                                    )
                                    .child(lang.btn_export()),
                            ),
                    ),
            )
    }

    pub(super) fn has_configured_signature(&self, cx: &App) -> bool {
        global_settings(cx).is_some_and(|store| {
            store
                .read(cx)
                .settings()
                .signature
                .items
                .iter()
                .any(|i| i.enabled && (!i.name.trim().is_empty() || !i.handle.trim().is_empty()))
        })
    }

}

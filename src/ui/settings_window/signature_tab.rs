//! Signature settings tab: platform items, custom icon picker, and layout/corner selectors.

use super::*;

impl SettingsView {
    /// Decode any custom signature icon files referenced by settings into cached GPU textures.
    pub(super) fn ensure_custom_icons_loaded(&mut self, cx: &mut Context<Self>) {
        let items = self.current_settings(cx).signature.items;
        let svg_renderer = cx.svg_renderer();
        for item in &items {
            let Some(path) = &item.custom_icon else {
                continue;
            };
            if self.custom_icons.contains_key(path) {
                continue;
            }
            if let Some(img) = decode_icon_file(path, svg_renderer.clone()) {
                self.custom_icons.insert(path.clone(), img);
            }
        }
    }

    /// Open the native file picker to upload a custom signature logo for item `id`.
    pub(super) fn pick_custom_icon(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        self.open_platform_dropdown = None;
        self.sig_error = None;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_pick_signature_icon().into()),
        });
        self._icon_picker_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(source) = paths.into_iter().next() else {
                return;
            };
            let result = import_signature_icon_for(&source, lang);
            let _ = this.update(cx, |view, cx| match result {
                Ok(managed_path) => {
                    view.sig_error = None;
                    view.mutate_settings(cx, |cfg| {
                        if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                            it.platform = SignaturePlatform::Custom;
                            it.custom_icon = Some(managed_path);
                        }
                    });
                    view.ensure_custom_icons_loaded(cx);
                    cx.notify();
                }
                Err(err) => {
                    view.sig_error = Some(err);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Keep `TextField` entities aligned 1-to-1 with `AppSettings::signature.items`.
    pub(super) fn sync_signature_rows(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let items = self.current_settings(cx).signature.items;
        let existing_ids: Vec<Uuid> = self.sig_rows.iter().map(|r| r.id).collect();
        let target_ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
        if existing_ids == target_ids {
            for row in &self.sig_rows {
                row.name_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_name_placeholder(), cx));
                row.handle_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_handle_placeholder(), cx));
            }
            return;
        }

        let ui = self.ui_theme;
        let mut old: std::collections::HashMap<Uuid, SignatureRowFields> =
            self.sig_rows.drain(..).map(|r| (r.id, r)).collect();

        for item in items {
            if let Some(row) = old.remove(&item.id) {
                row.name_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_name_placeholder(), cx));
                row.handle_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_handle_placeholder(), cx));
                self.sig_rows.push(row);
            } else {
                let id = item.id;
                let make_cfg = |placeholder: &'static str| TextFieldConfig {
                    placeholder: placeholder.into(),
                    multiline: false,
                    enter_mode: EnterMode::EmitEvent,
                    tab_spaces: None,
                    font_family: ".SystemUIFont",
                    font_size_px: 12.5,
                    font_weight: FontWeight::NORMAL,
                    line_height_ratio: 1.35,
                    text_color: ui.text,
                    placeholder_color: ui.text_3,
                    accent_color: ui.accent,
                    borderless: false,
                    field_bg: ui.control_bg,
                    field_border: ui.border,
                    wrap_width_px: None,
                    markdown_theme: None,
                };
                let name_field = cx.new(|cx| {
                    TextField::new(item.name, make_cfg(lang.sig_name_placeholder()), cx)
                });
                let handle_field = cx.new(|cx| {
                    TextField::new(item.handle, make_cfg(lang.sig_handle_placeholder()), cx)
                });

                let sub_name = cx.subscribe(&name_field, move |this, _field, ev, cx| {
                    if let TextFieldEvent::Changed(val) = ev {
                        let val = val.clone();
                        this.mutate_settings(cx, move |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.name = val;
                            }
                        });
                    }
                });
                let sub_handle = cx.subscribe(&handle_field, move |this, _field, ev, cx| {
                    if let TextFieldEvent::Changed(val) = ev {
                        let val = val.clone();
                        this.mutate_settings(cx, move |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.handle = val;
                            }
                        });
                    }
                });

                self.sig_rows.push(SignatureRowFields {
                    id,
                    name_field,
                    handle_field,
                    _subs: vec![sub_name, sub_handle],
                });
            }
        }
    }

    pub(super) fn render_signature_tab(
        &self,
        settings: &AppSettings,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let sig = &settings.signature;

        // 1. Signature items card
        let mut items_list = div().flex().flex_col().gap(px(8.0));
        if sig.items.is_empty() {
            items_list = items_list.child(
                div()
                    .py(px(14.0))
                    .text_size(px(12.5))
                    .text_color(ui.text_3)
                    .child(lang.sig_empty_hint()),
            );
        } else {
            let total = sig.items.len();
            for (idx, item) in sig.items.iter().enumerate() {
                let id = item.id;
                let enabled = item.enabled;
                let row_fields = self.sig_rows.iter().find(|r| r.id == id);

                let move_up = div()
                    .id(("sig-up", idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(if idx > 0 { ui.text_2 } else { ui.text_3.opacity(0.35) })
                    .when(idx > 0, |el| {
                        el.cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.mutate_settings(cx, |cfg| {
                                        if idx > 0 && idx < cfg.signature.items.len() {
                                            cfg.signature.items.swap(idx, idx - 1);
                                        }
                                    });
                                    this.sync_signature_rows(cx);
                                }),
                            )
                    })
                    .child("↑");

                let move_down = div()
                    .id(("sig-down", idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(if idx + 1 < total {
                        ui.text_2
                    } else {
                        ui.text_3.opacity(0.35)
                    })
                    .when(idx + 1 < total, |el| {
                        el.cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.mutate_settings(cx, |cfg| {
                                        if idx + 1 < cfg.signature.items.len() {
                                            cfg.signature.items.swap(idx, idx + 1);
                                        }
                                    });
                                    this.sync_signature_rows(cx);
                                }),
                            )
                    })
                    .child("↓");

                let custom_img = item
                    .custom_icon
                    .as_ref()
                    .and_then(|p| self.custom_icons.get(p))
                    .cloned();

                // Clickable icon preview badge (clicking directly opens the custom icon picker).
                let icon_badge = div()
                    .id(("sig-icon-badge", idx))
                    .w(px(30.0))
                    .h(px(26.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(
                        item.platform == SignaturePlatform::Custom && custom_img.is_some(),
                        |el| {
                            let img = custom_img.clone().unwrap();
                            el.bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .overflow_hidden()
                                .child(render_icon_image(img, 20.0))
                        },
                    )
                    .when(
                        item.platform == SignaturePlatform::Custom && custom_img.is_none(),
                        |el| {
                            el.bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .hover(move |s| s.bg(hover_bg))
                                .child(icon_upload(14.0, ui.text_2))
                        },
                    )
                    .when(item.platform == SignaturePlatform::TextOnly, |el| {
                        el.bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.separator)
                            .text_size(px(11.0))
                            .text_color(ui.text_3)
                            .hover(move |s| s.bg(hover_bg))
                            .child("—")
                    })
                    .when(
                        !matches!(
                            item.platform,
                            SignaturePlatform::Custom | SignaturePlatform::TextOnly
                        ),
                        |el| {
                            el.hover(move |s| s.bg(hover_bg))
                                .child(icon_platform(item.platform, 20.0))
                        },
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.pick_custom_icon(id, cx);
                        }),
                    );

                let dropdown_open = self.open_platform_dropdown == Some(id);
                let dropdown_trigger = div()
                    .id(("sig-platform", idx))
                    .w(px(108.0))
                    .h(px(28.0))
                    .px(px(9.0))
                    .rounded(px(7.0))
                    .bg(ui.control_bg)
                    .border_1()
                    .border_color(if dropdown_open { accent } else { ui.border })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_platform_dropdown =
                                if this.open_platform_dropdown == Some(id) {
                                    None
                                } else {
                                    Some(id)
                                };
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(item.platform.label_for(lang)),
                    )
                    .child(icon_chevron_down(12.0, ui.text_3));

                let mut platform_cell = div().relative().flex_shrink_0().child(dropdown_trigger);
                if dropdown_open {
                    let menu_shadow = vec![BoxShadow {
                        color: gpui::black().opacity(0.14),
                        offset: point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }];
                    let mut menu = div()
                        .id(("sig-platform-menu", idx))
                        .absolute()
                        .top(px(32.0))
                        .left_0()
                        .w(px(148.0))
                        .py(px(4.0))
                        .rounded(px(9.0))
                        .bg(ui.panel)
                        .border_1()
                        .border_color(ui.border)
                        .shadow(menu_shadow)
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        });

                    for (p_idx, platform) in SignaturePlatform::ALL.into_iter().enumerate() {
                        let is_selected = item.platform == platform;
                        menu = menu.child(
                            div()
                                .id(("sig-plat-opt", idx * 16 + p_idx))
                                .mx(px(4.0))
                                .px(px(8.0))
                                .h(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .text_size(px(12.5))
                                .text_color(if is_selected { accent } else { ui.text })
                                .font_weight(if is_selected {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.open_platform_dropdown = None;
                                        this.mutate_settings(cx, |cfg| {
                                            if let Some(it) =
                                                cfg.signature.items.iter_mut().find(|i| i.id == id)
                                            {
                                                it.platform = platform;
                                            }
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .w(px(20.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(
                                                    platform != SignaturePlatform::TextOnly,
                                                    |el| el.child(icon_platform(platform, 14.0)),
                                                )
                                                .when(
                                                    platform == SignaturePlatform::TextOnly,
                                                    |el| {
                                                        el.text_size(px(11.0))
                                                            .text_color(ui.text_3)
                                                            .child("—")
                                                    },
                                                ),
                                        )
                                        .child(platform.label_for(lang)),
                                )
                                .when(is_selected, |el| el.child("✓")),
                        );
                    }

                    let is_custom = item.platform == SignaturePlatform::Custom;
                    menu = menu
                        .child(div().my(px(4.0)).w_full().h(px(1.0)).bg(ui.separator))
                        .child(
                            div()
                                .id(("sig-plat-upload", idx))
                                .mx(px(4.0))
                                .px(px(8.0))
                                .h(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .text_size(px(12.5))
                                .text_color(accent)
                                .font_weight(FontWeight::MEDIUM)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.pick_custom_icon(id, cx);
                                    }),
                                )
                                .child(if is_custom && item.custom_icon.is_some() {
                                    lang.sig_replace_icon()
                                } else {
                                    lang.sig_upload_icon()
                                })
                                .when(is_custom, |el| el.child("✓")),
                        );

                    platform_cell = platform_cell.child(deferred(menu).with_priority(10));
                }

                let toggle_btn = render_toggle_switch(
                    ("sig-toggle", idx),
                    enabled,
                    accent,
                    ui.border,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.mutate_settings(cx, |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.enabled = !it.enabled;
                            }
                        });
                    }),
                );

                let delete_btn = div()
                    .id(("sig-del", idx))
                    .w(px(26.0))
                    .h(px(26.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(ui.danger.opacity(0.14)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            if this.open_platform_dropdown == Some(id) {
                                this.open_platform_dropdown = None;
                            }
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.items.retain(|i| i.id != id);
                            });
                            this.sync_signature_rows(cx);
                        }),
                    )
                    .child(icon_trash(14.0, ui.danger));

                let mut row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .opacity(if enabled { 1.0 } else { 0.45 })
                    .child(div().flex().flex_row().gap(px(2.0)).child(move_up).child(move_down))
                    .child(icon_badge)
                    .child(platform_cell);

                if let Some(rf) = row_fields {
                    row = row
                        .child(div().flex_1().min_w_0().child(rf.name_field.clone()))
                        .child(div().w(px(136.0)).flex_shrink_0().child(rf.handle_field.clone()));
                }

                row = row.child(toggle_btn).child(delete_btn);
                items_list = items_list.child(row);
            }
        }

        let add_btn = div()
            .id("sig-add-item")
            .mt(px(6.0))
            .h(px(30.0))
            .px(px(12.0))
            .rounded(px(7.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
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
                    this.mutate_settings(cx, |cfg| {
                        cfg.signature.items.push(SignatureItem::new_default());
                    });
                    this.sync_signature_rows(cx);
                }),
            )
            .child(lang.sig_add_item());

        // 2. Default position & size controls
        let corners = [
            (lang.corner_bottom_left(), Corner::BottomLeft),
            (lang.corner_bottom_right(), Corner::BottomRight),
            (lang.corner_top_left(), Corner::TopLeft),
            (lang.corner_top_right(), Corner::TopRight),
        ];
        let mut corner_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, corner)) in corners.into_iter().enumerate() {
            let active = sig.default_position == corner;
            corner_seg = corner_seg.child(
                div()
                    .id(("sig-corner", idx))
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.0))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.default_position = corner;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        let sizes = [
            (lang.size_small(), TextSize::S),
            (lang.size_medium(), TextSize::M),
            (lang.size_large(), TextSize::L),
        ];
        let mut size_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, sz)) in sizes.into_iter().enumerate() {
            let active = sig.size == sz;
            size_seg = size_seg.child(
                div()
                    .id(("sig-size", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.size = sz;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        let layouts = [
            (lang.sig_layout_column(), SignatureLayout::Column),
            (lang.sig_layout_row(), SignatureLayout::Row),
        ];
        let mut layout_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, lo)) in layouts.into_iter().enumerate() {
            let active = sig.layout == lo;
            layout_seg = layout_seg.child(
                div()
                    .id(("sig-layout", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.layout = lo;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .text_color(ui.text_2)
                    .child(lang.sig_intro()),
            )
            .child(
                settings_card(ui)
                    .child(items_list)
                    .child(div().flex().justify_start().child(add_btn))
                    .when_some(self.sig_error.clone(), |el, msg| {
                        el.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(ui.danger)
                                .child(msg),
                        )
                    }),
            )
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.sig_default_corner()),
                            )
                            .child(corner_seg),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.sig_size()),
                            )
                            .child(size_seg),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.sig_layout()),
                            )
                            .child(layout_seg),
                    ),
            )
    }

}

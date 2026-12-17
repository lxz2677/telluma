//! Inline card/free/edge text editing and playback order panel coordination.

use super::*;

impl CanvasView {
    pub(super) fn toggle_order_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_order_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        self.order_panel_open = !self.order_panel_open;
        cx.notify();
    }

    /// Insert a revisit step immediately after `after_step` (staying inside the same chapter)
    /// and exit revisit-target pick mode.
    pub(super) fn insert_revisit_after(
        &mut self,
        after_step: usize,
        node_ids: &[NodeId],
        cx: &mut Context<Self>,
    ) {
        let before_ch = self
            .store
            .board()
            .chapters
            .iter()
            .position(|c| c.start_step >= after_step + 1);
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        if let Some(idx) = self.store.add_revisit_step(node_ids, after_step + 1, before_ch) {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_added_revisit(idx + 1), cx);
        }
        cx.notify();
    }

    /// Hit-test visible canvas cards at `screen_pos` for revisit picking (ignores points over the
    /// left playback order panel).
    pub(super) fn hit_test_revisit_canvas_node(&self, screen_pos: Point<Pixels>) -> Option<NodeId> {
        if self.order_panel_open
            && let Some(panel) = self.order_layout.borrow().panel_bounds
            && panel.contains(&screen_pos)
        {
            return None;
        }
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        for node in self.store.board().nodes.iter().rev() {
            let Some(&rect) = self.node_rects_cache.get(&node.id) else {
                continue;
            };
            if rect.contains(world) {
                return Some(node.id);
            }
        }
        None
    }

    pub(super) fn is_node_eligible_revisit_target(&self, after_step: usize, nid: NodeId) -> bool {
        let board = self.store.board();
        board.rank(nid).is_some_and(|r| r <= after_step) && !board.is_node_in_step(after_step, nid)
    }

    pub(super) fn on_toggle_order_panel(
        &mut self,
        _: &ToggleOrderPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_order_panel(window, cx);
    }

    pub(super) fn start_order_edit(
        &mut self,
        target: OrderEditTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        self.commit_title_rename(window, cx);
        self.stop_edit_video_preview();
        self.commit_inline_edit(window, cx);
        self.commit_order_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;

        let lang = current_lang(cx);
        let (initial, placeholder) = match target {
            OrderEditTarget::Step(step_idx) => {
                if step_idx >= self.store.board().steps.len() {
                    return;
                }
                (
                    self.store.board().step_custom_name(step_idx).to_string(),
                    lang.order_step_name_placeholder(),
                )
            }
            OrderEditTarget::Chapter(ch_id) => {
                let Some(ch) = self.store.board().chapters.iter().find(|c| c.id == ch_id) else {
                    return;
                };
                (ch.title.clone(), lang.order_chapter_placeholder())
            }
        };

        let ui = self.ui_theme;
        let cfg = TextFieldConfig {
            placeholder: placeholder.into(),
            multiline: false,
            enter_mode: EnterMode::EmitEvent,
            tab_spaces: None,
            font_family: ".SystemUIFont",
            font_size_px: 12.0,
            font_weight: match target {
                OrderEditTarget::Chapter(_) => FontWeight::SEMIBOLD,
                OrderEditTarget::Step(_) => FontWeight::MEDIUM,
            },
            line_height_ratio: 1.3,
            text_color: ui.text,
            placeholder_color: ui.text_3,
            accent_color: ui.accent,
            borderless: false,
            field_bg: ui.control_bg,
            field_border: ui.accent,
            wrap_width_px: None,
            markdown_theme: None,
        };
        let field = cx.new(|cx| {
            let mut tf = TextField::new(initial, cfg, cx);
            tf.select_all(cx);
            tf
        });
        let sub = cx.subscribe_in(&field, window, |this, _tf, ev, window, cx| match ev {
            TextFieldEvent::SubmitEnter | TextFieldEvent::SubmitShiftEnter => {
                this.commit_order_edit(window, cx);
            }
            TextFieldEvent::CommitEdit => {
                this.cancel_order_edit(window, cx);
            }
            TextFieldEvent::Changed(_) => {}
        });
        let fh = field.focus_handle(cx);
        let blur_sub = cx.on_blur(&fh, window, |this, window, cx| {
            this.commit_order_edit(window, cx);
        });
        self.order_edit = Some((target, field, vec![sub, blur_sub]));
        window.focus(&fh, cx);
        cx.notify();
    }

    pub(super) fn cancel_order_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.order_edit.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(super) fn commit_order_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((target, field, _subs)) = self.order_edit.take() else {
            return false;
        };
        window.focus(&self.focus_handle, cx);
        let text = field.read(cx).text().trim().to_string();
        match target {
            OrderEditTarget::Step(step_idx) => {
                self.store.set_step_name(step_idx, text);
            }
            OrderEditTarget::Chapter(ch_id) => {
                self.store.rename_chapter(ch_id, text);
            }
        }
        cx.notify();
        true
    }

    pub(super) fn add_chapter_from_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_order_edit(window, cx);
        let board = self.store.board();
        if board.steps.is_empty() {
            return;
        }
        // Place the new chapter above the earliest selected step; otherwise at step 0 if no
        // chapter exists yet, else right after the last chapter's first step (or at the last step).
        let selected_step = self
            .editor
            .selected
            .iter()
            .filter_map(|item| match *item {
                Selectable::Node(nid) => board.rank(nid),
                Selectable::Free(_) => None,
            })
            .min();
        let start_step = if let Some(s) = selected_step {
            s
        } else if board.chapters.is_empty() {
            0
        } else {
            let last_start = board.chapters.last().map(|c| c.start_step).unwrap_or(0);
            (last_start + 1).min(board.steps.len().saturating_sub(1))
        };
        let default_title = current_lang(cx).order_default_chapter_title().to_string();
        let ch_id = self.store.add_chapter(default_title, start_step);
        self.start_order_edit(OrderEditTarget::Chapter(ch_id), window, cx);
    }

    // =========================================================================
    // Inline text editing (cards, labels, frame titles, and edge labels)
    // =========================================================================

    pub(super) fn on_edit_text(&mut self, _: &EditText, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_modal_open {
            self.perform_export_html(window, cx);
            return;
        }
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        if let Some(eid) = self.editor.selected_edge {
            self.begin_inline_edit_edge(eid, window, cx);
        } else if let Some(nid) = self.editor.single_selected_node() {
            self.begin_inline_edit_node(nid, window, cx);
        } else if let Some(fid) = self.editor.single_selected_free() {
            self.begin_inline_edit_free(fid, window, cx);
        }
    }

    pub(super) fn subscribe_simple_field(
        &self,
        field: &Entity<TextField>,
        commit_on_enter: bool,
        next_focus: Option<Entity<TextField>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(field, window, move |view, _entity, event, window, cx| {
            match event {
                TextFieldEvent::Changed(_) => {
                    view.sync_inline_edit_to_store(cx);
                }
                TextFieldEvent::SubmitEnter | TextFieldEvent::SubmitShiftEnter => {
                    if let Some(next) = &next_focus {
                        let fh = next.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                    } else if commit_on_enter {
                        view.commit_inline_edit(window, cx);
                    }
                }
                TextFieldEvent::CommitEdit => {
                    view.commit_inline_edit(window, cx);
                }
            }
        })
    }

    pub(super) fn begin_inline_edit_node(
        &mut self,
        nid: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_edit_video_preview();
        self.commit_inline_edit(window, cx);
        self.finish_notes_tx();
        self.search = None;
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_only(Selectable::Node(nid));

        let Some(node) = self.store.board().node(nid).cloned() else {
            return;
        };
        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        let mono = self.template.fonts.mono;

        self.store.begin_edit();

        let (fields, subs, focus_target) = match &node.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. } => {
                let Some((inner_w_world, md_theme)) =
                    markdown_card_metrics(&node, s, &self.template)
                else {
                    return;
                };
                let is_dark = match &node.content {
                    NodeContent::Text { surface, .. } => {
                        let surf = self.template.resolve_text_surface(&node.style, *surface);
                        surf.is_dark_surface || surf.is_accent_solid
                    }
                    _ => {
                        let style = self.template.card_style(&node.style);
                        style.bg.l < 0.35 || style.id.as_str() == StyleId::ACCENT_ID
                    }
                };
                let lang = current_lang(cx);
                let placeholder = match &node.content {
                    NodeContent::Image { .. } => lang.placeholder_image_caption(),
                    NodeContent::Sticky { .. } => lang.placeholder_sticky(),
                    _ => lang.placeholder_text_card(),
                };

                let md_field = cx.new(|cx| {
                    TextField::new(
                        markdown.clone(),
                        make_inline_field_config(
                            placeholder,
                            true,
                            EnterMode::Newline,
                            None,
                            sans,
                            md_theme.body_size_px,
                            FontWeight::MEDIUM,
                            md_theme.body_line_height,
                            md_theme.body_color,
                            is_dark,
                            accent,
                            Some(inner_w_world * s),
                            Some(md_theme),
                        ),
                        cx,
                    )
                });
                let sub = self.subscribe_simple_field(&md_field, false, None, window, cx);
                let focus = md_field.clone();
                (
                    InlineEditFields::MarkdownCard {
                        node_id: nid,
                        markdown: md_field,
                    },
                    vec![sub],
                    focus,
                )
            }
            NodeContent::Code {
                title, file, code, ..
            } => {
                let lang = current_lang(cx);
                let ct = &self.template.code_theme;

                let title_f = cx.new(|cx| {
                    TextField::new(
                        title.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_title(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            ct.title_size * s,
                            FontWeight::MEDIUM,
                            1.3,
                            ct.title_color,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let file_f = cx.new(|cx| {
                    TextField::new(
                        file.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_file(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            mono,
                            ct.file_size * s,
                            FontWeight::NORMAL,
                            1.3,
                            ct.file_color,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let code_f = cx.new(|cx| {
                    TextField::new(
                        code.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_body(),
                            true,
                            EnterMode::Newline,
                            Some(4),
                            mono,
                            ct.font_size * s,
                            FontWeight::NORMAL,
                            ct.line_height_ratio,
                            ct.colors.default,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let subs = vec![
                    self.subscribe_simple_field(&title_f, false, Some(file_f.clone()), window, cx),
                    self.subscribe_simple_field(&file_f, false, Some(code_f.clone()), window, cx),
                    self.subscribe_simple_field(&code_f, false, None, window, cx),
                ];
                let focus = code_f.clone();
                (
                    InlineEditFields::Code {
                        node_id: nid,
                        title: title_f,
                        file: file_f,
                        code: code_f,
                    },
                    subs,
                    focus,
                )
            }
            NodeContent::Stat { label, value, note } => {
                let lang = current_lang(cx);
                let style = self.template.card_style(&node.style);
                let is_accent = style.id.as_str() == StyleId::ACCENT_ID;
                let is_dark = style.bg.l < 0.35 || is_accent;
                let inner_w = (node.w - 52.0).max(60.0) * s;
                let label_color = if is_accent {
                    style.text.opacity(0.84)
                } else {
                    style.tag
                };
                let note_color = if is_accent {
                    style.text.opacity(0.86)
                } else {
                    style.body
                };
                let val_sz = crate::model::stat_value_font_size(value, node.w);

                let label_f = cx.new(|cx| {
                    TextField::new(
                        label.clone(),
                        make_inline_field_config(
                            lang.placeholder_stat_label(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            13.0 * s,
                            FontWeight::SEMIBOLD,
                            1.35,
                            label_color,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let value_f = cx.new(|cx| {
                    TextField::new(
                        value.clone(),
                        make_inline_field_config(
                            lang.placeholder_stat_value(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            val_sz * s,
                            FontWeight::BOLD,
                            1.08,
                            style.text,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let note_f = cx.new(|cx| {
                    TextField::new(
                        note.clone(),
                        make_inline_field_config(
                            lang.placeholder_stat_note(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            13.5 * s,
                            FontWeight::NORMAL,
                            1.45,
                            note_color,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let subs = vec![
                    self.subscribe_simple_field(&label_f, false, Some(value_f.clone()), window, cx),
                    self.subscribe_simple_field(&value_f, false, Some(note_f.clone()), window, cx),
                    self.subscribe_simple_field(&note_f, true, None, window, cx),
                ];
                let focus = value_f.clone();
                (
                    InlineEditFields::Stat {
                        node_id: nid,
                        label: label_f,
                        value: value_f,
                        note: note_f,
                    },
                    subs,
                    focus,
                )
            }
            NodeContent::Bar { title, items } => {
                let lang = current_lang(cx);
                let style = self.template.card_style(&node.style);
                let is_accent = style.id.as_str() == StyleId::ACCENT_ID;
                let is_dark = style.bg.l < 0.35 || is_accent;
                let inner_w = (node.w - 48.0).max(80.0) * s;

                let title_f = cx.new(|cx| {
                    TextField::new(
                        title.clone(),
                        make_inline_field_config(
                            lang.placeholder_bar_title(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            16.0 * s,
                            FontWeight::SEMIBOLD,
                            1.35,
                            style.text,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let items_f = cx.new(|cx| {
                    TextField::new(
                        crate::model::format_bar_lines(items),
                        make_inline_field_config(
                            lang.placeholder_bar_items(),
                            true,
                            EnterMode::Newline,
                            None,
                            sans,
                            13.5 * s,
                            FontWeight::MEDIUM,
                            1.6,
                            style.text,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let subs = vec![
                    self.subscribe_simple_field(&title_f, false, Some(items_f.clone()), window, cx),
                    self.subscribe_simple_field(&items_f, false, None, window, cx),
                ];
                let focus = items_f.clone();
                (
                    InlineEditFields::Bar {
                        node_id: nid,
                        title: title_f,
                        items: items_f,
                    },
                    subs,
                    focus,
                )
            }
            NodeContent::Stamp { text } => {
                let lang = current_lang(cx);
                let style = self.template.card_style(&node.style);
                let is_accent = style.id.as_str() == StyleId::ACCENT_ID;
                let is_dark = style.bg.l < 0.35 || is_accent;
                let inner_w = (node.w - 36.0).max(40.0) * s;

                let text_f = cx.new(|cx| {
                    TextField::new(
                        text.clone(),
                        make_inline_field_config(
                            lang.placeholder_stamp_text(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            14.5 * s,
                            FontWeight::BOLD,
                            1.25,
                            style.text,
                            is_dark,
                            accent,
                            Some(inner_w),
                            None,
                        ),
                        cx,
                    )
                });
                let sub = self.subscribe_simple_field(&text_f, true, None, window, cx);
                let focus = text_f.clone();
                (
                    InlineEditFields::Stamp {
                        node_id: nid,
                        text: text_f,
                    },
                    vec![sub],
                    focus,
                )
            }
            NodeContent::Video {
                asset,
                frame,
                markdown,
                ..
            } => {
                if *frame == VideoFrame::Seamless {
                    self.store.cancel_edit();
                    if asset.is_none() {
                        self.pick_video_for_node(nid, window, cx);
                    } else {
                        self.toggle_edit_video_preview(nid, cx);
                    }
                    return;
                }
                let Some((inner_w_world, md_theme)) =
                    markdown_card_metrics(&node, s, &self.template)
                else {
                    self.store.cancel_edit();
                    return;
                };
                let style = self.template.card_style(&node.style);
                let is_dark = style.bg.l < 0.35 || style.id.as_str() == StyleId::ACCENT_ID;
                let lang = current_lang(cx);
                let md_field = cx.new(|cx| {
                    TextField::new(
                        markdown.clone(),
                        make_inline_field_config(
                            lang.placeholder_video_caption(),
                            true,
                            EnterMode::Newline,
                            None,
                            sans,
                            md_theme.body_size_px,
                            FontWeight::MEDIUM,
                            md_theme.body_line_height,
                            md_theme.body_color,
                            is_dark,
                            accent,
                            Some(inner_w_world * s),
                            Some(md_theme),
                        ),
                        cx,
                    )
                });
                let sub = self.subscribe_simple_field(&md_field, false, None, window, cx);
                let focus = md_field.clone();
                (
                    InlineEditFields::MarkdownCard {
                        node_id: nid,
                        markdown: md_field,
                    },
                    vec![sub],
                    focus,
                )
            }
        };

        let fh = focus_target.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields,
            subscriptions: subs,
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    pub(super) fn begin_inline_edit_free(
        &mut self,
        fid: FreeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(free) = self.store.board().free(fid).cloned() else {
            return;
        };
        if !matches!(
            free.content,
            FreeContent::Label { .. } | FreeContent::Frame { .. }
        ) {
            return;
        }
        self.stop_edit_video_preview();
        self.commit_inline_edit(window, cx);
        self.finish_notes_tx();
        self.search = None;
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_only(Selectable::Free(fid));

        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        self.store.begin_edit();

        let lang = current_lang(cx);
        let (fields, field) = match &free.content {
            FreeContent::Label { text } => {
                let f = cx.new(|cx| {
                    TextField::new(
                        text.clone(),
                        make_inline_field_config(
                            lang.placeholder_free_label(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            self.template.free_label_size * s,
                            FontWeight::SEMIBOLD,
                            1.3,
                            self.template.free_label_text,
                            false,
                            accent,
                            Some(420.0 * s),
                            None,
                        ),
                        cx,
                    )
                });
                (
                    InlineEditFields::FreeLabel {
                        free_id: fid,
                        text: f.clone(),
                    },
                    f,
                )
            }
            FreeContent::Frame { title, style } => {
                let fs = self.template.frame_style(style);
                let f = cx.new(|cx| {
                    TextField::new(
                        title.clone(),
                        make_inline_field_config(
                            lang.placeholder_frame_title(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            13.0 * s,
                            FontWeight::MEDIUM,
                            1.35,
                            fs.label_text,
                            false,
                            accent,
                            Some(200.0 * s),
                            None,
                        ),
                        cx,
                    )
                });
                (
                    InlineEditFields::FreeFrame {
                        free_id: fid,
                        title: f.clone(),
                    },
                    f,
                )
            }
            FreeContent::Shape { .. } => return,
        };

        let sub = self.subscribe_simple_field(&field, true, None, window, cx);
        let fh = field.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields,
            subscriptions: vec![sub],
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    pub(super) fn begin_inline_edit_edge(
        &mut self,
        eid: EdgeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edge) = self.store.board().edge(eid).cloned() else {
            return;
        };
        self.stop_edit_video_preview();
        self.commit_inline_edit(window, cx);
        self.finish_notes_tx();
        self.search = None;
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_edge(eid);

        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        self.store.begin_edit();

        let lang = current_lang(cx);
        let field = cx.new(|cx| {
            TextField::new(
                edge.label.clone(),
                make_inline_field_config(
                    lang.placeholder_edge_label(),
                    false,
                    EnterMode::EmitEvent,
                    None,
                    sans,
                    (13.0 * s).clamp(11.0, 20.0),
                    FontWeight::MEDIUM,
                    1.3,
                    self.ui_theme.text,
                    false,
                    accent,
                    Some(160.0),
                    None,
                ),
                cx,
            )
        });
        let sub = self.subscribe_simple_field(&field, true, None, window, cx);
        let fh = field.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields: InlineEditFields::EdgeLabel {
                edge_id: eid,
                label: field,
            },
            subscriptions: vec![sub],
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    pub(super) fn sync_inline_edit_to_store(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.inline_edit else {
            return;
        };
        match &session.fields {
            InlineEditFields::MarkdownCard { node_id, markdown } => {
                let nid = *node_id;
                let md = markdown.read(cx).text().to_string();
                self.store.set_node_markdown(nid, md);
            }
            InlineEditFields::Code {
                node_id,
                title,
                file,
                code,
            } => {
                let nid = *node_id;
                let title_s = title.read(cx).text().to_string();
                let file_s = file.read(cx).text().to_string();
                let code_s = code.read(cx).text().to_string();
                self.store.set_code_fields(nid, title_s, file_s, code_s);
            }
            InlineEditFields::Stat {
                node_id,
                label,
                value,
                note,
            } => {
                let nid = *node_id;
                let label_s = label.read(cx).text().to_string();
                let value_s = value.read(cx).text().to_string();
                let note_s = note.read(cx).text().to_string();
                self.store.set_stat_fields(nid, label_s, value_s, note_s);
            }
            InlineEditFields::Bar {
                node_id,
                title,
                items,
            } => {
                let nid = *node_id;
                let title_s = title.read(cx).text().to_string();
                let raw_items = items.read(cx).text().to_string();
                let parsed = crate::model::parse_bar_lines(&raw_items);
                self.store.set_bar_fields(nid, title_s, parsed);
            }
            InlineEditFields::Stamp { node_id, text } => {
                let nid = *node_id;
                let text_s = text.read(cx).text().to_string();
                self.store.set_stamp_text(nid, text_s);
            }
            InlineEditFields::FreeLabel { free_id, text } => {
                let fid = *free_id;
                let text_s = text.read(cx).text().to_string();
                self.store.set_free_text(fid, text_s);
            }
            InlineEditFields::FreeFrame { free_id, title } => {
                let fid = *free_id;
                let title_s = title.read(cx).text().to_string();
                self.store.set_free_text(fid, title_s);
            }
            InlineEditFields::EdgeLabel { edge_id, label } => {
                let eid = *edge_id;
                let label_s = label.read(cx).text().to_string();
                self.store.set_edge_label(eid, label_s);
            }
        }
        cx.notify();
    }

    pub(super) fn commit_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.inline_edit.take().is_none() {
            return false;
        }
        self.store.finish_edit();
        window.focus(&self.focus_handle, cx);
        cx.notify();
        true
    }

    pub(super) fn select_and_focus_step(
        &mut self,
        step_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.store.board().steps.get(step_idx).cloned() else {
            return;
        };
        if group.is_empty() {
            return;
        }
        self.editor.set_tool(EditTool::Select);
        self.editor.clear_selection();
        for &nid in &group {
            self.editor.selected.push(Selectable::Node(nid));
        }
        self.sync_notes_to_step(step_idx, window, cx);
        self.focus_nodes_in_edit_mode(&group, window, cx);
    }

}

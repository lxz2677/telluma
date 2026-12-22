//! Context menus, floating selection toolbar, alignment/distribution, and lock groups.

use super::*;

impl CanvasView {
    /// Build the menu entries for the currently open floating popup / context menu.
    pub(super) fn build_active_menu_entries(
        &self,
        menu: ActiveMenu,
        cx: &Context<Self>,
    ) -> (Point2, Vec<MenuEntry>) {
        let entity = cx.entity().downgrade();
        let make_action = |id: &'static str,
                           label: &'static str,
                           shortcut: Option<&'static str>,
                           danger: bool,
                           f: Box<dyn Fn(&mut CanvasView, &mut Window, &mut Context<CanvasView>)>|
         -> MenuEntry {
            let weak = entity.clone();
            MenuEntry::Action {
                id,
                label,
                shortcut,
                danger,
                on_click: Box::new(move |window, cx| {
                    let _ = weak.update(cx, |view, cx| f(view, window, cx));
                }),
            }
        };

        let lang = current_lang(cx);
        match menu {
            ActiveMenu::NewAndConnect {
                from_node,
                from_side,
                screen_pos,
                world_pos,
            } => {
                let entries = vec![
                    MenuEntry::Header(lang.ctx_new_and_connect()),
                    make_action(
                        "menu-nc-text",
                        lang.card_text_short(),
                        Some("T"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Text,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-image",
                        lang.card_image_short(),
                        Some("I"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Image,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-code",
                        lang.card_code_short(),
                        Some("C"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Code,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-sticky",
                        lang.card_sticky_short(),
                        Some("S"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Sticky,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                ];
                (screen_pos, entries)
            }
            ActiveMenu::ContextEmpty {
                screen_pos,
                world_pos,
            } => {
                let entries = vec![
                    MenuEntry::Header(lang.ctx_new_header()),
                    make_action(
                        "menu-new-text",
                        lang.card_text_short(),
                        Some("T"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Text, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-image",
                        lang.card_image_short(),
                        Some("I"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Image, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-code",
                        lang.card_code_short(),
                        Some("C"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Code, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-sticky",
                        lang.card_sticky_short(),
                        Some("S"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Sticky, world_pos, window, cx);
                        }),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-new-label",
                        lang.free_label_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Label, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-frame",
                        lang.free_frame_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Frame, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-shape",
                        lang.free_shape_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Shape, world_pos, window, cx);
                        }),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-paste",
                        lang.menu_paste(),
                        Some("⌘V"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.active_menu = None;
                            v.paste_at_world(world_pos, cx);
                        }),
                    ),
                    make_action(
                        "menu-fit-window",
                        lang.menu_fit_to_window(),
                        Some("⇧1"),
                        false,
                        Box::new(|v, window, cx| {
                            v.active_menu = None;
                            v.on_fit_to_window(&FitToWindow, window, cx);
                        }),
                    ),
                ];
                (screen_pos, entries)
            }
            ActiveMenu::ContextSelection { screen_pos } => {
                let mut entries = Vec::new();
                if let Some(edge_id) = self.editor.selected_edge {
                    let has_label = self
                        .store
                        .board()
                        .edge(edge_id)
                        .is_some_and(|e| !e.label.is_empty());
                    entries.push(make_action(
                        "menu-edge-edit-label",
                        if has_label {
                            lang.ctx_edit_label()
                        } else {
                            lang.ctx_add_label()
                        },
                        Some("⏎"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.begin_inline_edit_edge(edge_id, window, cx);
                        }),
                    ));
                    entries.push(make_action(
                        "menu-edge-reverse",
                        lang.ctx_reverse_edge(),
                        None,
                        false,
                        Box::new(move |v, _, cx| {
                            v.active_menu = None;
                            if !v.store.reverse_edge(edge_id) {
                                let lang = current_lang(cx);
                                v.show_toast(lang.toast_reverse_edge_exists(), cx);
                            } else {
                                cx.notify();
                            }
                        }),
                    ));
                    entries.push(MenuEntry::Separator);
                    entries.push(make_action(
                        "menu-edge-delete",
                        lang.ctx_delete_edge(),
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                } else {
                    let selected_nodes = self.editor.selected_nodes();
                    let selected_frees = self.editor.selected_frees();
                    if selected_nodes.len() == 1 && selected_frees.is_empty() {
                        let nid = selected_nodes[0];
                        match self.store.board().node(nid).map(|n| &n.content) {
                            Some(NodeContent::Video { frame, .. }) => {
                                entries.push(make_action(
                                    "menu-replace-video",
                                    lang.ctx_replace_video(),
                                    None,
                                    false,
                                    Box::new(move |v, window, cx| {
                                        v.active_menu = None;
                                        v.pick_video_for_node(nid, window, cx);
                                    }),
                                ));
                                if *frame != VideoFrame::Seamless {
                                    entries.push(make_action(
                                        "menu-edit-node-text",
                                        lang.ctx_edit_text(),
                                        Some("⏎"),
                                        false,
                                        Box::new(move |v, window, cx| {
                                            v.begin_inline_edit_node(nid, window, cx);
                                        }),
                                    ));
                                }
                            }
                            _ => {
                                entries.push(make_action(
                                    "menu-edit-node-text",
                                    lang.ctx_edit_text(),
                                    Some("⏎"),
                                    false,
                                    Box::new(move |v, window, cx| {
                                        v.begin_inline_edit_node(nid, window, cx);
                                    }),
                                ));
                            }
                        }
                    } else if selected_nodes.is_empty()
                        && selected_frees.len() == 1
                        && self.store.board().free(selected_frees[0]).is_some_and(|f| {
                            matches!(
                                f.content,
                                FreeContent::Label { .. } | FreeContent::Frame { .. }
                            )
                        })
                    {
                        let fid = selected_frees[0];
                        entries.push(make_action(
                            "menu-edit-free-text",
                            lang.ctx_edit_text(),
                            Some("⏎"),
                            false,
                            Box::new(move |v, window, cx| {
                                v.begin_inline_edit_free(fid, window, cx);
                            }),
                        ));
                    }

                    if !selected_nodes.is_empty() {
                        entries.push(make_action(
                            "menu-play-here",
                            lang.ctx_play_from_here(),
                            Some("⌥⌘⏎"),
                            false,
                            Box::new(|v, window, cx| {
                                v.on_play_from_selected(&PlayFromSelected, window, cx);
                            }),
                        ));
                    }

                    if selected_nodes.len() == 1 && self.editor.selected_frees().is_empty() {
                        let nid = selected_nodes[0];
                        let board = self.store.board();
                        let can_split = board
                            .rank(nid)
                            .is_some_and(|step| board.steps[step].len() > 1);
                        if can_split {
                            entries.push(make_action(
                                "menu-split-step",
                                lang.ctx_split_step(),
                                None,
                                false,
                                Box::new(move |v, _, cx| {
                                    v.active_menu = None;
                                    v.store.split_node_to_own_step(nid);
                                    let lang = current_lang(cx);
                                    v.show_toast(lang.toast_split_step(), cx);
                                }),
                            ));
                        }
                        entries.push(make_action(
                            "menu-add-revisit",
                            lang.ctx_add_revisit(),
                            None,
                            false,
                            Box::new(move |v, _, cx| {
                                v.active_menu = None;
                                let end = v.store.board().steps.len();
                                if let Some(idx) = v.store.add_revisit_step(&[nid], end, None) {
                                    let lang = current_lang(cx);
                                    v.show_toast(lang.toast_added_revisit(idx + 1), cx);
                                }
                            }),
                        ));
                    } else if selected_nodes.len() >= 2 {
                        let connect_targets = self.resolve_connect_targets();
                        let is_connected = connect_targets.len() >= 2
                            && are_nodes_connected_chain(self.store.board(), &connect_targets);
                        let is_same_step =
                            are_nodes_in_same_step(self.store.board(), &selected_nodes);
                        entries.push(MenuEntry::Separator);
                        entries.push(make_action(
                            "menu-connect-chain",
                            if is_connected {
                                lang.ctx_disconnect_edges()
                            } else {
                                lang.ctx_connect_in_order()
                            },
                            Some("L"),
                            false,
                            Box::new(|v, _, cx| v.connect_selected_nodes(cx)),
                        ));
                        entries.push(make_action(
                            "menu-merge-step",
                            if is_same_step {
                                lang.ctx_unmerge_step()
                            } else {
                                lang.ctx_combine_step()
                            },
                            Some("G"),
                            false,
                            Box::new(|v, _, cx| v.merge_selected_into_step(cx)),
                        ));
                        let group_ids = selected_nodes.clone();
                        entries.push(make_action(
                            "menu-add-revisit-group",
                            lang.ctx_add_revisit_group(),
                            None,
                            false,
                            Box::new(move |v, _, cx| {
                                v.active_menu = None;
                                let end = v.store.board().steps.len();
                                if let Some(idx) = v.store.add_revisit_step(&group_ids, end, None) {
                                    let lang = current_lang(cx);
                                    v.show_toast(lang.toast_added_revisit(idx + 1), cx);
                                }
                            }),
                        ));
                    }

                    if !entries.is_empty() {
                        entries.push(MenuEntry::Separator);
                    }
                    entries.push(make_action(
                        "menu-copy-sel",
                        lang.menu_copy(),
                        Some("⌘C"),
                        false,
                        Box::new(|v, _, cx| {
                            v.active_menu = None;
                            v.copy_selected_to_clipboard(cx);
                        }),
                    ));
                    entries.push(make_action(
                        "menu-duplicate-sel",
                        lang.menu_duplicate(),
                        Some("⌘D"),
                        false,
                        Box::new(|v, _, cx| v.duplicate_selected(cx)),
                    ));
                    entries.push(MenuEntry::Separator);
                    entries.push(make_action(
                        "menu-delete-sel",
                        lang.menu_delete(),
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                }
                (screen_pos, entries)
            }
        }
    }

    /// Build the floating selection toolbar if edit-mode selection is active and not dragging.
    pub(super) fn selected_item_rects(&self) -> Vec<(Selectable, Rect)> {
        let board = self.store.board();
        self.editor
            .selected
            .iter()
            .filter_map(|&item| match item {
                Selectable::Node(nid) => self
                    .node_rects_cache
                    .get(&nid)
                    .copied()
                    .map(|r| (item, r)),
                Selectable::Free(fid) => board
                    .free(fid)
                    .map(|f| (item, Rect::new(f.x, f.y, f.w, f.h))),
            })
            .collect()
    }

    pub(super) fn align_selected(&mut self, axis: AlignAxis, cx: &mut Context<Self>) {
        let items = self.selected_item_rects();
        let deltas = compute_align_deltas(&items, axis);
        if self.store.apply_item_deltas(&deltas) {
            self.sync_autosave(cx);
            cx.notify();
        }
    }

    pub(super) fn distribute_selected(&mut self, axis: DistributeAxis, cx: &mut Context<Self>) {
        let items = self.selected_item_rects();
        let deltas = compute_distribute_deltas(&items, axis);
        if self.store.apply_item_deltas(&deltas) {
            self.sync_autosave(cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_lock_selected(&mut self, cx: &mut Context<Self>) {
        if self.editor.selected.len() < 2 {
            return;
        }
        let lang = current_lang(cx);
        let selected = self.editor.selected.clone();
        if selection_shared_group(self.store.board(), &selected).is_some() {
            if self.store.ungroup_items(&selected) {
                self.sync_autosave(cx);
                self.show_toast(lang.toast_unlocked(), cx);
                cx.notify();
            }
        } else if self.store.group_items(&selected).is_some() {
            self.sync_autosave(cx);
            self.show_toast(lang.toast_locked(), cx);
            cx.notify();
        }
    }

    pub(super) fn unlock_selected(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let selected = self.editor.selected.clone();
        if self.store.ungroup_items(&selected) {
            self.sync_autosave(cx);
            self.show_toast(lang.toast_unlocked(), cx);
            cx.notify();
        }
    }

    pub(super) fn on_toggle_lock_group(
        &mut self,
        _: &ToggleLockGroup,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        self.toggle_lock_selected(cx);
    }

    pub(super) fn on_unlock_group(
        &mut self,
        _: &UnlockGroup,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        self.unlock_selected(cx);
    }

    pub(super) fn build_floating_toolbar(
        &self,
        cam: Camera,
        viewport: Size2,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let is_moving = self.is_dragging_selection();
        let is_resizing = self.is_resizing();
        let is_wiring = matches!(
            self.drag,
            Some(DragSession::ConnectWire { started: true, .. })
        );
        let is_panning = matches!(self.drag, Some(DragSession::Pan { .. }));
        let is_marqueeing = matches!(self.drag, Some(DragSession::Marquee { started: true, .. }));
        if self.play.is_some()
            || self.inline_edit.is_some()
            || self.active_menu.is_some()
            || self.revisit_pick_after.is_some()
            || self.order_drag.as_ref().is_some_and(|d| d.started)
            || is_moving
            || is_resizing
            || is_wiring
            || is_panning
            || is_marqueeing
        {
            return None;
        }

        let board = self.store.board();
        let (world_bounds, kind) = if let Some(edge_id) = self.editor.selected_edge {
            let edge = board.edge(edge_id)?;
            let geo = self.edge_cache.iter().find(|g| g.edge_id == edge_id)?;
            let anchor_rect = Rect::new(
                geo.label_center.x - 16.0,
                geo.label_center.y - 16.0,
                32.0,
                32.0,
            );
            (
                anchor_rect,
                FloatingToolbarKind::Edge {
                    edge_id,
                    from_side: edge.from_side,
                    to_side: edge.to_side,
                    has_label: !edge.label.is_empty(),
                },
            )
        } else if self.editor.selected.is_empty() {
            return None;
        } else {
            let bounds = self.editor.selection_bounds(board, &self.node_rects_cache)?;
            let kind = if self.editor.selected.len() == 1 {
                match self.editor.selected[0] {
                    Selectable::Node(nid) => {
                        let node = board.node(nid)?;
                        match &node.content {
                            NodeContent::Text {
                                size,
                                surface,
                                align,
                                ..
                            } => FloatingToolbarKind::SingleText {
                                node_id: nid,
                                style: node.style.clone(),
                                size: *size,
                                surface: *surface,
                                align: *align,
                                rotation: node.rotation,
                            },
                            NodeContent::Sticky { .. }
                            | NodeContent::Stat { .. }
                            | NodeContent::Bar { .. }
                            | NodeContent::Stamp { .. } => FloatingToolbarKind::SingleStyledCard {
                                node_id: nid,
                                style: node.style.clone(),
                                rotation: node.rotation,
                            },
                            NodeContent::Video {
                                asset,
                                duration_ms,
                                frame,
                                playback,
                                speed,
                                trim_start_ms,
                                trim_end_ms,
                                muted,
                                ..
                            } => {
                                let is_previewing =
                                    self.edit_video_preview.as_ref().is_some_and(|v| {
                                        v.node_id == nid
                                            && !v.player.is_paused()
                                            && !v.player.has_ended()
                                    });
                                FloatingToolbarKind::SingleVideo {
                                    node_id: nid,
                                    style: node.style.clone(),
                                    frame: *frame,
                                    playback: *playback,
                                    speed: *speed,
                                    muted: *muted,
                                    has_asset: asset.is_some(),
                                    can_trim: asset.is_some() && *duration_ms > 0,
                                    is_trimmed: is_video_trimmed(
                                        *duration_ms,
                                        *trim_start_ms,
                                        *trim_end_ms,
                                    ),
                                    is_trimming: self.trimming_video_node == Some(nid),
                                    is_previewing,
                                }
                            }
                            NodeContent::Image { frame, .. } => FloatingToolbarKind::SingleImage {
                                node_id: nid,
                                style: node.style.clone(),
                                frame: *frame,
                                rotation: node.rotation,
                            },
                            NodeContent::Code {
                                lang, line_numbers, ..
                            } => FloatingToolbarKind::SingleCode {
                                node_id: nid,
                                lang: *lang,
                                line_numbers: *line_numbers,
                                rotation: node.rotation,
                            },
                        }
                    }
                    Selectable::Free(fid) => {
                        let free = board.free(fid)?;
                        match &free.content {
                            FreeContent::Frame { style, .. } => FloatingToolbarKind::SingleFrame {
                                free_id: fid,
                                style: style.clone(),
                            },
                            _ => return None,
                        }
                    }
                }
            } else {
                let selected_nodes = self.editor.selected_nodes();
                let node_count = selected_nodes.len();
                let is_locked = selection_shared_group(board, &self.editor.selected).is_some();
                let connect_targets = self.resolve_connect_targets();
                let is_connected = connect_targets.len() >= 2
                    && are_nodes_connected_chain(board, &connect_targets);
                let is_same_step =
                    node_count >= 2 && are_nodes_in_same_step(board, &selected_nodes);
                FloatingToolbarKind::Multi {
                    count: self.editor.selected.len(),
                    node_count,
                    is_locked,
                    is_connected,
                    is_same_step,
                }
            };
            (bounds, kind)
        };

        let target_screen = cam.world_rect_to_screen(world_bounds);
        // Leave clearance above the top floating connection port whenever ports are visible
        // (single selected card or single selected lock-group).
        let port_clearance =
            if active_port_source(board, &self.node_rects_cache, &self.editor).is_some() {
                crate::engine::port_outset_screen_px(cam.s)
                    + crate::engine::port_diameter_screen_px(cam.s) * 0.5
                    + 6.0
            } else if matches!(kind, FloatingToolbarKind::SingleFrame { .. }) {
                (14.0 * cam.s + 10.0).max(16.0)
            } else {
                10.0
            };
        let entity = cx.entity().downgrade();
        let e_style = entity.clone();
        let e_frame_style = entity.clone();
        let e_size = entity.clone();
        let e_surface = entity.clone();
        let e_text_align = entity.clone();
        let e_img_frame = entity.clone();
        let e_tilt = entity.clone();
        let e_pick_img = entity.clone();
        let e_pick_vid = entity.clone();
        let e_vid_frame = entity.clone();
        let e_vid_playback = entity.clone();
        let e_vid_speed = entity.clone();
        let e_vid_mute = entity.clone();
        let e_vid_trim = entity.clone();
        let e_vid_preview = entity.clone();
        let e_lang = entity.clone();
        let e_ln = entity.clone();
        let e_sides = entity.clone();
        let e_edge_lbl = entity.clone();
        let e_rev = entity.clone();
        let e_align = entity.clone();
        let e_dist = entity.clone();
        let e_lock = entity.clone();
        let e_conn = entity.clone();
        let e_merge = entity.clone();
        let e_play = entity;

        let ui_lang = current_lang(cx);
        Some(render_floating_toolbar(
            target_screen,
            port_clearance,
            viewport,
            kind,
            &self.template,
            &self.ui_theme,
            ui_lang,
            ToolbarCallbacks {
                on_set_style: Box::new(move |nid, style, _window, cx| {
                    let _ = e_style.update(cx, |view, cx| {
                        view.store.set_node_style(nid, style);
                        cx.notify();
                    });
                }),
                on_set_frame_style: Box::new(move |fid, style, _window, cx| {
                    let _ = e_frame_style.update(cx, |view, cx| {
                        view.store.set_frame_style(fid, style);
                        cx.notify();
                    });
                }),
                on_set_text_size: Box::new(move |nid, size, _window, cx| {
                    let _ = e_size.update(cx, |view, cx| {
                        view.store.set_text_size(nid, size);
                        cx.notify();
                    });
                }),
                on_set_text_surface: Box::new(move |nid, surface, _window, cx| {
                    let _ = e_surface.update(cx, |view, cx| {
                        view.store.set_text_surface(nid, surface);
                        cx.notify();
                    });
                }),
                on_set_text_align: Box::new(move |nid, align, _window, cx| {
                    let _ = e_text_align.update(cx, |view, cx| {
                        view.store.set_text_align(nid, align);
                        cx.notify();
                    });
                }),
                on_set_image_frame: Box::new(move |nid, frame, _window, cx| {
                    let _ = e_img_frame.update(cx, |view, cx| {
                        view.store.set_image_frame(nid, frame);
                        cx.notify();
                    });
                }),
                on_cycle_tilt: Box::new(move |nid, _window, cx| {
                    let _ = e_tilt.update(cx, |view, cx| {
                        if let Some(cur) = view.store.board().node(nid).map(|n| n.rotation) {
                            let next = crate::model::next_micro_tilt(cur);
                            view.store.set_node_rotation(nid, next);
                            cx.notify();
                        }
                    });
                }),
                on_pick_image: Box::new(move |nid, window, cx| {
                    let _ = e_pick_img.update(cx, |view, cx| {
                        view.pick_image_for_node(nid, window, cx);
                    });
                }),
                on_pick_video: Box::new(move |nid, window, cx| {
                    let _ = e_pick_vid.update(cx, |view, cx| {
                        view.pick_video_for_node(nid, window, cx);
                    });
                }),
                on_set_video_frame: Box::new(move |nid, frame, _window, cx| {
                    let _ = e_vid_frame.update(cx, |view, cx| {
                        view.store.set_video_frame(nid, frame);
                        cx.notify();
                    });
                }),
                on_set_video_playback: Box::new(move |nid, playback, _window, cx| {
                    let _ = e_vid_playback.update(cx, |view, cx| {
                        view.store.set_video_playback(nid, playback);
                        view.sync_edit_video_preview_settings(nid);
                        cx.notify();
                    });
                }),
                on_set_video_speed: Box::new(move |nid, speed, _window, cx| {
                    let _ = e_vid_speed.update(cx, |view, cx| {
                        view.store.set_video_speed(nid, speed);
                        view.sync_edit_video_preview_settings(nid);
                        cx.notify();
                    });
                }),
                on_set_video_muted: Box::new(move |nid, muted, _window, cx| {
                    let _ = e_vid_mute.update(cx, |view, cx| {
                        view.store.set_video_muted(nid, muted);
                        view.sync_edit_video_preview_settings(nid);
                        cx.notify();
                    });
                }),
                on_toggle_video_trim: Box::new(move |nid, _window, cx| {
                    let _ = e_vid_trim.update(cx, |view, cx| {
                        view.toggle_video_trim_bar(nid, cx);
                    });
                }),
                on_toggle_video_preview: Box::new(move |nid, _window, cx| {
                    let _ = e_vid_preview.update(cx, |view, cx| {
                        view.toggle_edit_video_preview(nid, cx);
                    });
                }),
                on_set_code_lang: Box::new(move |nid, lang, _window, cx| {
                    let _ = e_lang.update(cx, |view, cx| {
                        view.store.set_code_lang(nid, lang);
                        cx.notify();
                    });
                }),
                on_toggle_line_numbers: Box::new(move |nid, show, _window, cx| {
                    let _ = e_ln.update(cx, |view, cx| {
                        view.store.set_code_line_numbers(nid, show);
                        cx.notify();
                    });
                }),
                on_set_edge_sides: Box::new(move |eid, from_side, to_side, _window, cx| {
                    let _ = e_sides.update(cx, |view, cx| {
                        view.store.set_edge_sides(eid, from_side, to_side);
                        cx.notify();
                    });
                }),
                on_edit_edge_label: Box::new(move |eid, window, cx| {
                    let _ = e_edge_lbl.update(cx, |view, cx| {
                        view.begin_inline_edit_edge(eid, window, cx);
                    });
                }),
                on_reverse_edge: Box::new(move |eid, _window, cx| {
                    let _ = e_rev.update(cx, |view, cx| {
                        if !view.store.reverse_edge(eid) {
                            let lang = current_lang(cx);
                            view.show_toast(lang.toast_reverse_edge_exists(), cx);
                        } else {
                            cx.notify();
                        }
                    });
                }),
                on_align: Box::new(move |axis, _window, cx| {
                    let _ = e_align.update(cx, |view, cx| {
                        view.align_selected(axis, cx);
                    });
                }),
                on_distribute: Box::new(move |axis, _window, cx| {
                    let _ = e_dist.update(cx, |view, cx| {
                        view.distribute_selected(axis, cx);
                    });
                }),
                on_toggle_lock: Box::new(move |_window, cx| {
                    let _ = e_lock.update(cx, |view, cx| {
                        view.toggle_lock_selected(cx);
                    });
                }),
                on_connect_chain: Box::new(move |_window, cx| {
                    let _ = e_conn.update(cx, |view, cx| {
                        view.connect_selected_nodes(cx);
                    });
                }),
                on_merge_step: Box::new(move |_window, cx| {
                    let _ = e_merge.update(cx, |view, cx| {
                        view.merge_selected_into_step(cx);
                    });
                }),
                on_play_from_here: Box::new(move |window, cx| {
                    let _ = e_play.update(cx, |view, cx| {
                        view.on_play_from_selected(&PlayFromSelected, window, cx);
                    });
                }),
            },
        ))
    }

    pub(super) fn build_video_trim_bar(
        &self,
        cam: Camera,
        viewport: Size2,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let nid = self.trimming_video_node?;
        if self.play.is_some()
            || self.inline_edit.is_some()
            || self.active_menu.is_some()
            || self.is_dragging_selection()
            || self.is_resizing()
        {
            return None;
        }
        // Only remain visible while this single video card is actively selected.
        if self.editor.selected.as_slice() != [Selectable::Node(nid)] {
            return None;
        }
        let board = self.store.board();
        let node = board.node(nid)?;
        let NodeContent::Video {
            asset: Some(_),
            duration_ms,
            trim_start_ms,
            trim_end_ms,
            ..
        } = &node.content
        else {
            return None;
        };
        if *duration_ms == 0 {
            return None;
        }
        let world_bounds = *self.node_rects_cache.get(&nid)?;
        let target_screen = cam.world_rect_to_screen(world_bounds);

        let (start_ms, end_ms) = if let Some(drag) = &self.video_trim_drag
            && drag.node_id == nid
        {
            (drag.cur_start_ms, drag.cur_end_ms)
        } else {
            effective_video_trim_range(*duration_ms, *trim_start_ms, *trim_end_ms)
        };
        let is_trimmed = start_ms > 0 || end_ms < *duration_ms;

        let (is_previewing, playhead_ms) = match &self.edit_video_preview {
            Some(v) if v.node_id == nid && !v.player.is_paused() && !v.player.has_ended() => {
                (true, Some(v.player.current_time_ms()))
            }
            _ => (false, None),
        };

        let entity = cx.entity().downgrade();
        let e_drag = entity.clone();
        let e_preview = entity.clone();
        let e_reset = entity.clone();
        let e_done = entity;
        let ui_lang = current_lang(cx);

        Some(render_video_trim_bar(
            target_screen,
            viewport,
            self.notes.is_some(),
            *duration_ms,
            start_ms,
            end_ms,
            playhead_ms,
            is_previewing,
            is_trimmed,
            self.video_trim_track_bounds.clone(),
            &self.ui_theme,
            ui_lang,
            VideoTrimBarCallbacks {
                on_start_drag: Box::new(move |handle, px_x, _window, cx| {
                    let _ = e_drag.update(cx, |view, cx| {
                        view.start_video_trim_drag(nid, handle, px_x, cx);
                    });
                }),
                on_toggle_preview: Box::new(move |_window, cx| {
                    let _ = e_preview.update(cx, |view, cx| {
                        view.toggle_edit_video_preview(nid, cx);
                    });
                }),
                on_reset: Box::new(move |_window, cx| {
                    let _ = e_reset.update(cx, |view, cx| {
                        view.store.set_video_trim(nid, 0, 0);
                        view.sync_edit_video_preview_settings(nid);
                        if view
                            .edit_video_preview
                            .as_ref()
                            .is_some_and(|v| v.node_id == nid && v.player.is_paused())
                        {
                            view.scrub_edit_video_to_ms(nid, 0, true);
                        }
                        view.refresh_video_poster_async(nid, cx);
                        cx.notify();
                    });
                }),
                on_done: Box::new(move |_window, cx| {
                    let _ = e_done.update(cx, |view, cx| {
                        view.close_video_trim_bar();
                        cx.notify();
                    });
                }),
            },
        ))
    }
}

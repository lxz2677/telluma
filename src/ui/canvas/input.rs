//! Edit commands, keyboard/scroll/pinch/pointer gestures, and drag completion.

use super::*;

impl CanvasView {
    pub(super) fn on_select_all(&mut self, _: &SelectAll, _window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some()
            || self.inline_edit.is_some()
            || self.title_rename_field.is_some()
            || self.order_edit.is_some()
        {
            return;
        }
        self.active_menu = None;
        self.signature_popover_open = false;
        let items: Vec<Selectable> = self
            .store
            .board()
            .nodes
            .iter()
            .map(|n| Selectable::Node(n.id))
            .chain(self.store.board().frees.iter().map(|f| Selectable::Free(f.id)))
            .collect();
        self.editor.select_many(items);
        cx.notify();
    }

    // =========================================================================
    // Actions & keyboard events
    // =========================================================================

    pub(super) fn zoom_by_step(&mut self, factor: f32, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let vp = Self::viewport_size2(window);
        let center = Point2::new(vp.w * 0.5, vp.h * 0.5);
        let target = self.camera.sample(now).zoom_around(center, factor);
        self.camera.animate_to_viewport(
            target,
            vp,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
    }

    pub(super) fn on_zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by_step(1.25, window, cx);
    }

    pub(super) fn on_zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by_step(0.8, window, cx);
    }

    pub(super) fn on_fit_to_window(&mut self, _: &FitToWindow, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let vp = Self::viewport_size2(window);
        let target = self.compute_fit_camera(vp);
        self.camera.animate_to_viewport(
            target,
            vp,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
    }

    pub(super) fn on_resize_max_16_9(
        &mut self,
        _: &ResizeMax16By9,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        if window.is_fullscreen() {
            self.show_toast(lang.toast_fullscreen_no_16_9(), cx);
            return;
        }
        if let Some((w, h)) = platform::resize_window_to_max_16_9(window) {
            self.show_toast(lang.toast_resized_16_9(w, h), cx);
        }
    }

    pub(super) fn on_resize_max_9_16(
        &mut self,
        _: &ResizeMax9By16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        if window.is_fullscreen() {
            self.show_toast(lang.toast_fullscreen_no_9_16(), cx);
            return;
        }
        if let Some((w, h)) = platform::resize_window_to_max_9_16(window) {
            self.show_toast(lang.toast_resized_9_16(w, h), cx);
        }
    }

    pub(super) fn on_toggle_fullscreen(
        &mut self,
        _: &ToggleFullscreen,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        window.toggle_fullscreen();
    }

    pub(super) fn perform_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_edit_video_preview();
        self.video_trim_drag = None;
        self.invalidate_video_poster_generations();
        self.commit_inline_edit(window, cx);
        self.finish_notes_tx();
        if self.store.undo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            self.prune_video_trim_state();
            self.sync_decoded_images(cx);
            self.refresh_notes_after_board_change(window, cx);
            let lang = current_lang(cx);
            self.show_toast(lang.toast_undone(), cx);
        }
    }

    pub(super) fn perform_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_edit_video_preview();
        self.video_trim_drag = None;
        self.invalidate_video_poster_generations();
        self.commit_inline_edit(window, cx);
        self.finish_notes_tx();
        if self.store.redo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            self.prune_video_trim_state();
            self.sync_decoded_images(cx);
            self.refresh_notes_after_board_change(window, cx);
            let lang = current_lang(cx);
            self.show_toast(lang.toast_redone(), cx);
        }
    }

    pub(super) fn on_edit_undo(&mut self, _: &EditUndo, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_undo(window, cx);
    }

    pub(super) fn on_edit_redo(&mut self, _: &EditRedo, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_redo(window, cx);
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.stop_edit_video_preview();
        self.active_menu = None;
        self.order_drag = None;
        if let Some(edge_id) = self.editor.selected_edge.take() {
            if self.store.delete_edge(edge_id) {
                cx.notify();
            }
            return;
        }
        let node_ids = self.editor.selected_nodes();
        let free_ids = self.editor.selected_frees();
        if node_ids.is_empty() && free_ids.is_empty() {
            return;
        }
        self.store.begin_edit();
        if !node_ids.is_empty() {
            self.store.delete_nodes(&node_ids);
        }
        if !free_ids.is_empty() {
            self.store.delete_frees(&free_ids);
        }
        self.store.finish_edit();
        self.editor.clear_selection();
        self.prune_video_trim_state();
        self.snap_guides.clear();
        cx.notify();
    }

    pub(super) fn on_edit_delete(&mut self, _: &EditDelete, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_notes_tx();
        self.delete_selected(cx);
        self.refresh_notes_after_board_change(window, cx);
    }

    pub(super) fn on_edit_escape(&mut self, _: &EditEscape, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_modal_open {
            self.export_modal_open = false;
            cx.notify();
            return;
        }
        if self.shortcuts_modal_open {
            self.shortcuts_modal_open = false;
            cx.notify();
            return;
        }
        if self.search.is_some() {
            self.close_search(window, cx);
            return;
        }
        if self.notes.is_some() {
            self.close_speaker_notes(window, cx);
            return;
        }
        if self.signature_popover_open {
            self.signature_popover_open = false;
            cx.notify();
            return;
        }
        if self.widgets_popover_open {
            self.widgets_popover_open = false;
            cx.notify();
            return;
        }
        if self.template_popover_open {
            self.template_popover_open = false;
            cx.notify();
            return;
        }
        if self.revisit_pick_after.take().is_some() {
            self.revisit_hover_node = None;
            cx.notify();
            return;
        }
        if self.order_drag.take().is_some() {
            cx.notify();
            return;
        }
        if self.active_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.trimming_video_node.is_some() {
            self.close_video_trim_bar();
            cx.notify();
            return;
        }
        if self.stop_edit_video_preview() {
            cx.notify();
            return;
        }
        if self.editor.escape() {
            cx.notify();
        }
    }

    pub(super) fn set_edit_tool(&mut self, tool: EditTool, cx: &mut Context<Self>) {
        self.active_menu = None;
        self.widgets_popover_open = false;
        self.template_popover_open = false;
        if self.editor.tool != tool {
            self.editor.set_tool(tool);
            if tool.is_creation_tool() {
                self.editor.hovered_port = None;
                self.editor.hovered_resize = None;
            }
        }
        cx.notify();
    }

    pub(super) fn set_board_template(&mut self, template: TemplateId, cx: &mut Context<Self>) {
        self.template_popover_open = false;
        if self.store.board().template != template {
            self.store.set_template(template);
        }
        cx.notify();
    }

    pub(super) fn on_set_template_beige(
        &mut self,
        _: &SetTemplateBeige,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_board_template(TemplateId::Beige, cx);
    }

    pub(super) fn on_set_template_slate(
        &mut self,
        _: &SetTemplateSlate,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_board_template(TemplateId::Slate, cx);
    }

    pub(super) fn on_set_template_editorial(
        &mut self,
        _: &SetTemplateEditorial,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_board_template(TemplateId::Editorial, cx);
    }

    pub(super) fn on_tool_select(&mut self, _: &ToolSelect, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Select, cx);
    }

    pub(super) fn on_tool_text(&mut self, _: &ToolText, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Text, cx);
    }

    pub(super) fn on_tool_image(&mut self, _: &ToolImage, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Image, cx);
    }

    pub(super) fn on_tool_code(&mut self, _: &ToolCode, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Code, cx);
    }

    pub(super) fn on_tool_sticky(&mut self, _: &ToolSticky, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Sticky, cx);
    }

    /// Resolve canonical target node IDs for multi-selection connecting/disconnecting:
    /// when a locked group is selected alongside other card(s)/group(s), collapse each locked
    /// group to its canonical anchor card so `L` links/unlinks whole groups cleanly.
    pub(super) fn resolve_connect_targets(&self) -> Vec<NodeId> {
        let raw_nodes = self.editor.selected_nodes();
        if raw_nodes.len() < 2 {
            return raw_nodes;
        }
        let board = self.store.board();
        let all_one_group = selection_shared_group(board, &self.editor.selected).is_some();
        if all_one_group {
            return raw_nodes;
        }
        let mut seen_groups = std::collections::HashSet::new();
        let mut collapsed = Vec::with_capacity(raw_nodes.len());
        for nid in raw_nodes {
            if let Some(gid) = board.node(nid).and_then(|n| n.group_id) {
                if seen_groups.insert(gid) {
                    collapsed.push(lock_group_anchor_node(board, gid).unwrap_or(nid));
                }
            } else {
                collapsed.push(nid);
            }
        }
        collapsed
    }

    pub(super) fn connect_selected_nodes(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        self.active_menu = None;
        let nodes = self.resolve_connect_targets();
        if nodes.len() < 2 {
            self.show_toast(lang.toast_connect_need_two(), cx);
            return;
        }
        if are_nodes_connected_chain(self.store.board(), &nodes) {
            let removed = self.store.disconnect_between_nodes(&nodes);
            if removed > 0 {
                self.show_toast(lang.toast_disconnected_edges(removed), cx);
                cx.notify();
            }
            return;
        }
        let created = self.store.connect_chain(&nodes);
        if created.is_empty() {
            self.show_toast(lang.toast_edge_already_exists(), cx);
        } else {
            self.show_toast(lang.toast_connected_edges(created.len()), cx);
            cx.notify();
        }
    }

    pub(super) fn merge_selected_into_step(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        self.active_menu = None;
        let nodes = self.editor.selected_nodes();
        if nodes.len() < 2 {
            self.show_toast(lang.toast_group_need_two(), cx);
            return;
        }
        if are_nodes_in_same_step(self.store.board(), &nodes) {
            if self.store.unmerge_nodes_to_separate_steps(&nodes) {
                self.show_toast(lang.toast_unmerged_step(), cx);
                cx.notify();
            }
            return;
        }
        let rev_before = self.store.revision();
        self.store.merge_into_one_step(&nodes);
        if self.store.revision() != rev_before {
            self.show_toast(lang.toast_grouped_step(), cx);
            cx.notify();
        } else {
            self.show_toast(lang.toast_already_same_step(), cx);
        }
    }

    pub(super) fn on_connect_selected(
        &mut self,
        _: &ConnectSelected,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connect_selected_nodes(cx);
    }

    pub(super) fn on_merge_selected_step(
        &mut self,
        _: &MergeSelectedStep,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.merge_selected_into_step(cx);
    }

    /// Place a new node or free element for `tool` centered at `world_pt`, then return to Select
    /// and enter inline text editing immediately when the created type is text-editable (`docs/edit-mode.md`).
    pub(super) fn place_tool_at(
        &mut self,
        tool: EditTool,
        world_pt: Point2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_edit_video_preview();
        self.active_menu = None;
        self.editor.set_tool(EditTool::Select);
        if let Some(node) = default_node_for_tool(tool, world_pt, true) {
            let is_video = matches!(node.content, NodeContent::Video { .. });
            let should_edit = !matches!(node.content, NodeContent::Image { .. } | NodeContent::Video { .. });
            let id = self.store.add_node(node);
            self.editor.select_only(Selectable::Node(id));
            if should_edit {
                self.begin_inline_edit_node(id, window, cx);
                return;
            }
            if is_video {
                self.pick_video_for_node(id, window, cx);
            }
        } else if let Some(free) = default_free_for_tool(tool, world_pt) {
            let should_edit = matches!(
                free.content,
                FreeContent::Label { .. } | FreeContent::Frame { .. }
            );
            let id = self.store.add_free(free);
            self.editor.select_only(Selectable::Free(id));
            if should_edit {
                self.begin_inline_edit_free(id, window, cx);
                return;
            }
        }
        cx.notify();
    }

    /// Create a new node at `world_pt` (top edge 30px above `world_pt`) and connect `from_node` to it
    /// in a single undo step, then enter inline text editing for text-editable card types.
    pub(super) fn create_and_connect_node(
        &mut self,
        from_node: NodeId,
        from_side: Side,
        tool: EditTool,
        world_pt: Point2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_menu = None;
        let Some(node) = default_node_for_tool(tool, world_pt, false) else {
            return;
        };
        let should_edit = !matches!(node.content, NodeContent::Image { .. } | NodeContent::Video { .. });
        self.store.begin_edit();
        let new_id = self.store.add_node(node);
        self.store
            .add_edge(from_node, new_id, String::new(), from_side, Side::Auto);
        self.store.finish_edit();
        self.editor.select_only(Selectable::Node(new_id));
        self.editor.set_tool(EditTool::Select);
        if should_edit {
            self.begin_inline_edit_node(new_id, window, cx);
        } else {
            cx.notify();
        }
    }

    /// Handle `F` key down for short-press overview vs hold >= 450ms preview-all.
    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_none() {
            return;
        }
        let m = &event.keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return;
        }
        if event.keystroke.key.eq_ignore_ascii_case("f") {
            cx.stop_propagation();
            if event.is_held {
                return;
            }
            let hold_secs = self.template.motion.f_hold_threshold_secs;
            let viewport = Self::viewport_size2(window);
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(hold_secs))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    let now = view.now_secs();
                    let motion = view.template.motion;
                    let board = view.store.board();
                    if let Some(play) = &mut view.play
                        && play.f_down
                    {
                        play.f_hold_triggered = true;
                        if play.player.enter_preview_all() {
                            play.anim.sync(
                                board,
                                &view.node_rects_cache,
                                &play.player,
                                now,
                                &motion,
                            );
                            let target = play.player.target_camera(
                                board,
                                &view.node_rects_cache,
                                viewport,
                            );
                            let current = view.camera.sample(now);
                            let duration = current.recommended_play_duration(
                                target,
                                viewport,
                                motion.camera_play_secs,
                            );
                            view.camera.animate_to_viewport(
                                target,
                                viewport,
                                now,
                                duration,
                                motion.camera_easing,
                            );
                            view.stop_all_play_videos();
                            view.sync_presenter_window(false, cx);
                            cx.notify();
                        }
                    }
                });
            });

            if let Some(play) = &mut self.play {
                play.f_down = true;
                play.f_hold_triggered = false;
                play.f_hold_task = Some(task);
            }
        }
    }

    pub(super) fn on_key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_none() || !event.keystroke.key.eq_ignore_ascii_case("f") {
            return;
        }
        cx.stop_propagation();
        let should_sync = if let Some(play) = &mut self.play {
            if !play.f_down {
                false
            } else {
                play.f_down = false;
                play.f_hold_task = None;
                if play.f_hold_triggered {
                    // Long-press `F` latches preview-all: releasing `F` leaves the full canvas
                    // overview open so the user can freely click any card or short-press `F` back.
                    play.f_hold_triggered = false;
                    false
                } else {
                    play.player.toggle_overview();
                    true
                }
            }
        } else {
            false
        };
        if should_sync {
            self.sync_playback(window, cx);
        }
    }

    // =========================================================================
    // Pointer events (edit selection/drag/pan vs playback peek/jump/HUD trigger)
    // =========================================================================

    pub(super) fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts_modal_open || self.export_modal_open {
            return;
        }
        if let Some(play) = &mut self.play {
            let current = self.camera.sample(self.epoch.elapsed().as_secs_f64());
            let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
            let next = if event.modifiers.platform || event.modifiers.control {
                let factor = match event.delta {
                    ScrollDelta::Pixels(delta) => (f32::from(delta.y) * 0.008).exp(),
                    ScrollDelta::Lines(delta) => (delta.y * 0.12).exp(),
                };
                current.zoom_around(anchor, factor)
            } else {
                match event.delta {
                    // External mouse wheel zooms smoothly around the pointer (1:1 with HTML player).
                    ScrollDelta::Lines(delta) => {
                        current.zoom_around(anchor, (delta.y * 0.12).exp())
                    }
                    // Trackpad two-finger swipe pans freely without spoiling unrevealed cards.
                    ScrollDelta::Pixels(delta) => {
                        current.pan(f32::from(delta.x), f32::from(delta.y))
                    }
                }
            };
            play.player.enter_free_camera();
            self.camera.snap_to(next);
            cx.notify();
            return;
        }
        self.active_menu = None;
        let current = self.current_camera();

        let next = if event.modifiers.platform || event.modifiers.control {
            let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
            let factor = match event.delta {
                ScrollDelta::Pixels(delta) => (f32::from(delta.y) * 0.008).exp(),
                ScrollDelta::Lines(delta) => (delta.y * 0.12).exp(),
            };
            current.zoom_around(anchor, factor)
        } else {
            let delta = event.delta.pixel_delta(px(24.0));
            current.pan(f32::from(delta.x), f32::from(delta.y))
        };

        self.camera.snap_to(next);
        cx.notify();
    }

    pub(super) fn on_pinch(&mut self, event: &PinchEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts_modal_open || self.export_modal_open {
            return;
        }
        if let Some(play) = &mut self.play {
            let current = self.camera.sample(self.epoch.elapsed().as_secs_f64());
            let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
            let factor = event.delta.exp();
            let next = current.zoom_around(anchor, factor);
            play.player.enter_free_camera();
            self.camera.snap_to(next);
            cx.notify();
            return;
        }
        self.active_menu = None;
        let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let factor = event.delta.exp();
        let next = self.current_camera().zoom_around(anchor, factor);
        self.camera.snap_to(next);
        cx.notify();
    }

    /// Hit-test the edit-mode bottom-right video preview pill (`▶ 6.0s` / `⏸ 6.0s`) on a specific
    /// top-most video node, sharing the exact visibility threshold used by GPU painting.
    pub(super) fn hit_test_video_preview_badge_for_node(
        &mut self,
        nid: NodeId,
        screen_pt: Point2,
    ) -> bool {
        if self.play.is_some() {
            return false;
        }
        let cam = self.current_camera();
        let Some(node) = self.store.board().node(nid) else {
            return false;
        };
        let NodeContent::Video {
            asset: Some(_),
            duration_ms,
            ..
        } = &node.content
        else {
            return false;
        };
        let Some(&rect) = self.node_rects_cache.get(&nid) else {
            return false;
        };
        let Some((media_slot, _)) = self.card_cache.node_image_slot(nid) else {
            return false;
        };
        let is_previewing = self.edit_video_preview.as_ref().is_some_and(|v| {
            v.node_id == nid && !v.player.is_paused() && !v.player.has_ended()
        });
        let label = video_preview_badge_label(*duration_ms, is_previewing);
        let Some(tex) = self.card_cache.get_or_bake_label(
            &label,
            true,
            11.5,
            FontWeight::MEDIUM,
            1.2,
            gpui::white(),
            RasterTier::Standard,
        ) else {
            return false;
        };
        let Some(pill) = video_preview_badge_screen_rect(
            node.x,
            node.y,
            rect.w,
            rect.h,
            0.0,
            media_slot,
            cam,
            tex.world_w,
            tex.world_h,
        ) else {
            return false;
        };
        let hit = Rect::new(pill.x - 3.0, pill.y - 3.0, pill.w + 6.0, pill.h + 6.0);
        hit.contains(screen_pt)
    }

    /// 命中检测画布卡片内的可点击 Markdown 链接，返回目标 URL（自动支持旋转卡片）。
    pub(super) fn hit_test_card_link(&self, screen_pos: Point<Pixels>, revealed_only: bool) -> Option<String> {
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        let board = self.store.board();

        for node in board.nodes.iter().rev() {
            if revealed_only
                && let Some(play) = &self.play
                && !play.player.is_node_revealed(board, node.id)
            {
                continue;
            }
            let links = self.card_cache.node_links(node.id);
            if links.is_empty() {
                continue;
            }
            let Some(&rect) = self.node_rects_cache.get(&node.id) else {
                continue;
            };
            let local = if node.rotation.abs() > 0.01 {
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let dx = world.x - cx;
                let dy = world.y - cy;
                let (sin_a, cos_a) = node.rotation.to_radians().sin_cos();
                Point2::new(
                    dx * cos_a + dy * sin_a + rect.w * 0.5,
                    -dx * sin_a + dy * cos_a + rect.h * 0.5,
                )
            } else {
                Point2::new(world.x - rect.x, world.y - rect.y)
            };
            for (hit_rect, url) in links {
                if hit_rect.contains(local) {
                    return Some(url.clone());
                }
            }
        }
        None
    }

    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle, cx);

        if self.play.is_some() {
            // 播放态：双击空白直接丝滑归位；其余按住拖出阈值后自由平移，纯点击则触发链接或卡片窥视/跳转
            let in_preview_all = self.play.as_ref().is_some_and(|p| p.player.preview_all);
            let hit_link = if !in_preview_all {
                self.hit_test_card_link(event.position, true)
            } else {
                None
            };
            let hit_node = self.hit_test_play_node(event.position);
            if event.click_count == 2 && hit_node.is_none() && hit_link.is_none() {
                if self.play.as_ref().is_some_and(|p| p.player.free_camera) {
                    self.reset_play_camera(window, cx);
                }
                return;
            }
            if let Some(play) = &mut self.play {
                play.drag = Some(PlayDragState {
                    start_screen: event.position,
                    last_screen: event.position,
                    dragging: false,
                    hit_node,
                    hit_link,
                    was_preview_all: in_preview_all,
                });
            }
            return;
        }

        // Clicking outside an active titlebar rename, order panel rename, or inline editor commits cleanly.
        if self.commit_title_rename(window, cx) {
            return;
        }
        if self.commit_order_edit(window, cx) {
            return;
        }
        if self.commit_inline_edit(window, cx) {
            return;
        }
        // Clicking back onto the canvas checkpoints any active speaker-notes typing batch.
        self.finish_notes_tx();

        // Clicking outside an open signature popover, widgets popover, or popup menu simply dismisses it.
        if self.signature_popover_open {
            self.signature_popover_open = false;
            cx.notify();
            return;
        }
        if self.widgets_popover_open {
            self.widgets_popover_open = false;
            cx.notify();
            return;
        }
        if self.template_popover_open {
            self.template_popover_open = false;
            cx.notify();
            return;
        }
        if self.active_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.trimming_video_node.is_some() {
            self.close_video_trim_bar();
            cx.notify();
            return;
        }

        // Active revisit-target pick mode: clicking an earlier canvas card inserts a revisit step
        // right after `after_step`; clicking empty space exits pick mode.
        if let Some(after_step) = self.revisit_pick_after {
            if let Some(nid) = self.hit_test_revisit_canvas_node(event.position) {
                if self.is_node_eligible_revisit_target(after_step, nid) {
                    self.insert_revisit_after(after_step, &[nid], cx);
                } else {
                    let lang = current_lang(cx);
                    self.show_toast(lang.toast_revisit_pick_earlier_only(), cx);
                }
            } else {
                self.revisit_pick_after = None;
                self.revisit_hover_node = None;
                cx.notify();
            }
            return;
        }

        // 编辑态：按住 ⌘ 点击卡片内的 Markdown 链接直接用默认浏览器打开
        if event.modifiers.platform
            && !self.editor.tool.is_creation_tool()
            && let Some(url) = self.hit_test_card_link(event.position, false)
        {
            platform::open_url(&url);
            let lang = current_lang(cx);
            self.show_toast(lang.toast_opened_link(), cx);
            return;
        }

        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));

        // Active creation tool: one click places the new element and switches back to Select.
        if self.editor.tool.is_creation_tool() {
            let world_pt = cam.screen_to_world(screen_pt);
            self.place_tool_at(self.editor.tool, world_pt, window, cx);
            return;
        }

        // Edit mode hit-testing (top-most target first so covered cards never hijack clicks).
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );

        let shift = event.modifiers.shift;
        let alt = event.modifiers.alt;
        match target {
            HitTarget::Port(nid, side) => {
                self.stop_edit_video_preview();
                self.drag = Some(DragSession::ConnectWire {
                    from_node: nid,
                    from_side: side,
                    start_screen: event.position,
                    current_screen: event.position,
                    started: false,
                    hover_target: None,
                });
            }
            HitTarget::Resize(item, handle) => {
                self.stop_edit_video_preview();
                self.begin_resize_press(item, handle, event.position);
            }
            HitTarget::Node(id) => {
                if !event.modifiers.platform
                    && !shift
                    && self.hit_test_video_preview_badge_for_node(id, screen_pt)
                {
                    if !self.editor.is_node_selected(id) {
                        self.editor.select_only(Selectable::Node(id));
                    }
                    self.toggle_edit_video_preview(id, cx);
                    return;
                }
                if self
                    .edit_video_preview
                    .as_ref()
                    .is_some_and(|v| v.node_id != id)
                {
                    self.stop_edit_video_preview();
                }
                if event.click_count == 2 && !shift {
                    if let Some(Node {
                        content: NodeContent::Video { asset, frame, .. },
                        ..
                    }) = self.store.board().node(id)
                    {
                        if asset.is_none() {
                            self.editor.select_only(Selectable::Node(id));
                            self.pick_video_for_node(id, window, cx);
                            cx.notify();
                            return;
                        }
                        if *frame == VideoFrame::Seamless {
                            self.editor.select_only(Selectable::Node(id));
                            self.toggle_edit_video_preview(id, cx);
                            return;
                        }
                    }
                    self.begin_inline_edit_node(id, window, cx);
                    return;
                }
                self.begin_selectable_press(Selectable::Node(id), event.position, shift, alt);
                if let Some(cur_step) = self.notes.as_ref().map(|n| n.step_index)
                    && !self.store.board().is_node_in_step(cur_step, id)
                    && let Some(rank) = self.store.board().rank(id)
                {
                    self.sync_notes_to_step(rank, window, cx);
                }
            }
            HitTarget::Free(id) => {
                self.stop_edit_video_preview();
                if event.click_count == 2
                    && !shift
                    && self.store.board().free(id).is_some_and(|f| {
                        matches!(
                            f.content,
                            FreeContent::Label { .. } | FreeContent::Frame { .. }
                        )
                    })
                {
                    self.begin_inline_edit_free(id, window, cx);
                    return;
                }
                self.begin_selectable_press(Selectable::Free(id), event.position, shift, alt);
            }
            HitTarget::Edge(eid) => {
                self.stop_edit_video_preview();
                if event.click_count == 2 {
                    self.begin_inline_edit_edge(eid, window, cx);
                    return;
                }
                self.editor.select_edge(eid);
                self.drag = None;
            }
            HitTarget::Empty => {
                self.stop_edit_video_preview();
                if event.click_count == 2 && !shift {
                    // Double-click empty canvas creates a new text card at the pointer and edits it.
                    let world_pt = cam.screen_to_world(screen_pt);
                    self.drag = None;
                    self.place_tool_at(EditTool::Text, world_pt, window, cx);
                    return;
                }
                if shift {
                    self.drag = Some(DragSession::Marquee {
                        start_screen: event.position,
                        current_screen: event.position,
                        base_selected: self.editor.selected.clone(),
                        started: false,
                    });
                } else {
                    self.editor.clear_selection();
                    self.drag = Some(DragSession::Pan {
                        last_screen: event.position,
                    });
                }
            }
        }
        cx.notify();
    }

    pub(super) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        if self.revisit_pick_after.take().is_some() {
            self.revisit_hover_node = None;
            cx.notify();
            return;
        }
        self.commit_inline_edit(window, cx);
        window.focus(&self.focus_handle, cx);
        if self.store.is_editing_transaction() {
            self.store.cancel_edit();
        }
        self.drag = None;
        self.snap_guides.clear();

        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let world_pt = cam.screen_to_world(screen_pt);
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );

        match target {
            HitTarget::Node(nid)
            | HitTarget::Port(nid, _)
            | HitTarget::Resize(Selectable::Node(nid), _) => {
                if !self.editor.is_node_selected(nid) {
                    let grp = expand_item_group(self.store.board(), Selectable::Node(nid));
                    self.editor.select_many(grp);
                }
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Free(fid) | HitTarget::Resize(Selectable::Free(fid), _) => {
                if !self.editor.is_free_selected(fid) {
                    let grp = expand_item_group(self.store.board(), Selectable::Free(fid));
                    self.editor.select_many(grp);
                }
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Edge(eid) => {
                self.editor.select_edge(eid);
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Empty => {
                self.active_menu = Some(ActiveMenu::ContextEmpty {
                    screen_pos: screen_pt,
                    world_pos: world_pt,
                });
            }
        }
        cx.notify();
    }

    pub(super) fn begin_resize_press(
        &mut self,
        item: Selectable,
        handle: ResizeHandle,
        start_screen: Point<Pixels>,
    ) {
        let (initial_rect, initial_min_h) = match item {
            Selectable::Node(nid) => (
                self.node_rects_cache.get(&nid).copied(),
                self.store.board().node(nid).map_or(0.0, |n| n.min_h),
            ),
            Selectable::Free(fid) => (
                self.store
                    .board()
                    .free(fid)
                    .map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0))),
                0.0,
            ),
        };
        if let Some(rect) = initial_rect {
            self.drag = Some(DragSession::Resize {
                target: item,
                handle,
                start_screen,
                initial_rect: rect,
                initial_min_h,
                started_tx: false,
            });
        }
    }

    pub(super) fn begin_selectable_press(
        &mut self,
        item: Selectable,
        screen_pos: Point<Pixels>,
        shift_held: bool,
        alt_clone: bool,
    ) {
        let group_members = expand_item_group(self.store.board(), item);
        let all_in_selection = group_members.iter().all(|m| self.editor.selected.contains(m));
        let was_multi = self.editor.selected.len() > group_members.len() && all_in_selection;
        if shift_held {
            self.editor.selected_edge = None;
            if all_in_selection {
                self.editor.selected.retain(|s| !group_members.contains(s));
            } else {
                for m in group_members {
                    if !self.editor.selected.contains(&m) {
                        self.editor.selected.push(m);
                    }
                }
            }
        } else if !all_in_selection {
            self.editor.select_many(group_members);
        }

        if let Some(bounds) = self
            .editor
            .selection_bounds(self.store.board(), &self.node_rects_cache)
            && self.editor.selected.contains(&item)
        {
            self.drag = Some(DragSession::MoveSelection {
                start_screen: screen_pos,
                initial_bounds: bounds,
                clicked_item: item,
                was_multi_before_click: was_multi,
                shift_held,
                alt_clone,
                last_applied_dx: 0.0,
                last_applied_dy: 0.0,
                started_tx: false,
            });
        } else {
            self.drag = None;
        }
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_pointer_screen = Some(event.position);
        if self.video_trim_drag.is_some() {
            if !event.dragging() {
                self.finish_video_trim_drag(cx);
            } else {
                self.update_video_trim_drag(f32::from(event.position.x), cx);
            }
            return;
        }
        if self.play.is_some() {
            if self.playback_always_hide_cursor(cx) {
                self.sync_play_cursor_visibility(window, cx);
            }
            // Left-button drag to freely pan in playback mode (matches offline HTML player).
            if self.play.as_ref().is_some_and(|p| p.drag.is_some()) {
                if !event.dragging() {
                    if let Some(play) = &mut self.play {
                        play.drag = None;
                    }
                    cx.notify();
                } else {
                    let cam = self.current_camera();
                    let mut panned = None;
                    if let Some(play) = &mut self.play
                        && let Some(drag) = &mut play.drag
                    {
                        if !drag.dragging {
                            let dx = f32::from(event.position.x - drag.start_screen.x);
                            let dy = f32::from(event.position.y - drag.start_screen.y);
                            if dx.hypot(dy) >= DRAG_MOVE_THRESHOLD_SCREEN_PX {
                                drag.dragging = true;
                            }
                        }
                        if drag.dragging {
                            let dx = f32::from(event.position.x - drag.last_screen.x);
                            let dy = f32::from(event.position.y - drag.last_screen.y);
                            drag.last_screen = event.position;
                            play.player.enter_free_camera();
                            panned = Some(cam.pan(dx, dy));
                        }
                    }
                    if let Some(next_cam) = panned {
                        self.camera.snap_to(next_cam);
                        cx.notify();
                        return;
                    }
                }
            }

            let vh = f32::from(window.viewport_size().height);
            let near_bottom = f32::from(event.position.y) >= (vh - HUD_TRIGGER_BOTTOM_PX);
            let hovering_node = self.hit_test_play_node(event.position).is_some();

            let mut needs_notify = false;
            if let Some(play) = &mut self.play {
                if play.pointer_near_bottom != near_bottom {
                    play.pointer_near_bottom = near_bottom;
                    needs_notify = true;
                }
                if play.hovering_clickable_node != hovering_node {
                    play.hovering_clickable_node = hovering_node;
                    needs_notify = true;
                }
            }
            self.refresh_hud_visibility(cx);
            if needs_notify {
                cx.notify();
            }
            return;
        }

        // Active revisit-target pick mode: track hovered eligible canvas card & move cursor pill.
        if let Some(after_step) = self.revisit_pick_after {
            let hovered = self
                .hit_test_revisit_canvas_node(event.position)
                .filter(|&nid| self.is_node_eligible_revisit_target(after_step, nid));
            self.revisit_hover_node = hovered;
            cx.notify();
            return;
        }

        // Active pointer-driven drag inside the left Playback Order panel.
        if self.order_drag.is_some() {
            if !event.dragging() {
                self.finish_order_drag(window, cx);
                return;
            }
            let step_lens: Vec<usize> = self
                .store
                .board()
                .steps
                .iter()
                .map(|group| group.len())
                .collect();
            let chapter_count = self.store.board().chapters.len();
            if let Some(drag) = &mut self.order_drag {
                drag.current_pos = event.position;
                drag.copy_revisit = event.modifiers.alt
                    && !matches!(drag.kind, OrderDragKind::Chapter { .. });
                if !drag.started {
                    let dx = f32::from(event.position.x - drag.start_pos.x);
                    let dy = f32::from(event.position.y - drag.start_pos.y);
                    if dx.hypot(dy) >= ORDER_DRAG_THRESHOLD_PX {
                        drag.started = true;
                    }
                }
                if drag.started {
                    drag.target = self.order_layout.borrow().resolve_drop_target(
                        &drag.kind,
                        event.position,
                        &step_lens,
                        chapter_count,
                    );
                }
            }
            cx.notify();
            return;
        }

        // Active edit drag (pan, multi-selection move with snapping, or port wire connect).
        if self.drag.is_some() {
            if !event.dragging() {
                self.finish_active_drag(cx);
                cx.notify();
                return;
            }

            let cam = self.current_camera();
            match self.drag.as_mut() {
                Some(DragSession::Pan { last_screen }) => {
                    let dx = f32::from(event.position.x - last_screen.x);
                    let dy = f32::from(event.position.y - last_screen.y);
                    *last_screen = event.position;
                    let next = cam.pan(dx, dy);
                    self.camera.snap_to(next);
                    cx.notify();
                }
                Some(DragSession::Marquee {
                    start_screen,
                    current_screen,
                    base_selected,
                    started,
                }) => {
                    *current_screen = event.position;
                    if !*started {
                        let dx = f32::from(event.position.x - start_screen.x);
                        let dy = f32::from(event.position.y - start_screen.y);
                        if dx.hypot(dy) >= DRAG_MOVE_THRESHOLD_SCREEN_PX {
                            *started = true;
                        }
                    }
                    if *started {
                        let w0 = cam.screen_to_world(Point2::new(
                            f32::from(start_screen.x),
                            f32::from(start_screen.y),
                        ));
                        let w1 = cam.screen_to_world(Point2::new(
                            f32::from(current_screen.x),
                            f32::from(current_screen.y),
                        ));
                        let marquee_world = Rect::from_points(w0, w1);
                        let hits = hit_test_marquee(
                            self.store.board(),
                            &self.node_rects_cache,
                            marquee_world,
                        );
                        let merged = merge_additive_selection(base_selected, &hits);
                        self.editor.select_many(merged);
                    }
                    cx.notify();
                }
                Some(DragSession::MoveSelection {
                    start_screen,
                    initial_bounds,
                    alt_clone,
                    last_applied_dx,
                    last_applied_dy,
                    started_tx,
                    ..
                }) => {
                    let screen_dx = f32::from(event.position.x - start_screen.x);
                    let screen_dy = f32::from(event.position.y - start_screen.y);
                    if !*started_tx
                        && screen_dx.hypot(screen_dy) < DRAG_MOVE_THRESHOLD_SCREEN_PX
                    {
                        return;
                    }
                    if !*started_tx {
                        self.store.begin_edit();
                        if *alt_clone || event.modifiers.alt {
                            let cloned = self
                                .store
                                .duplicate_selection(&self.editor.selected, 0.0, 0.0);
                            if !cloned.is_empty() {
                                self.editor.select_many(cloned);
                                self.highlight_cache = build_highlight_cache(self.store.board());
                                self.node_rects_cache = self.card_cache.node_rects(
                                    self.store.board(),
                                    &self.template,
                                    &self.highlight_cache,
                                    &self.image_dims,
                                );
                                self.edge_cache =
                                    compute_edges(self.store.board(), &self.node_rects_cache);
                                self.caches_rev = self.store.revision();
                            }
                        }
                        *started_tx = true;
                    }
                    if let Some(inst) = self.edit_video_preview.take() {
                        if let Some(img) = inst.latest_frame {
                            self.pending_drop_images.push(img);
                        }
                    }

                    let raw_dx = screen_dx / cam.s;
                    let raw_dy = screen_dy / cam.s;
                    let proposed = Rect::new(
                        initial_bounds.x + raw_dx,
                        initial_bounds.y + raw_dy,
                        initial_bounds.w,
                        initial_bounds.h,
                    );
                    let snap = compute_snap(
                        self.store.board(),
                        &self.node_rects_cache,
                        &self.editor.selected,
                        proposed,
                        cam.s,
                        event.modifiers.platform,
                    );
                    let total_dx = raw_dx + snap.dx;
                    let total_dy = raw_dy + snap.dy;
                    let step_dx = total_dx - *last_applied_dx;
                    let step_dy = total_dy - *last_applied_dy;
                    *last_applied_dx = total_dx;
                    *last_applied_dy = total_dy;

                    self.snap_guides = snap.guides;
                    if step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4 {
                        let nodes = self.editor.selected_nodes();
                        let frees = self.editor.selected_frees();
                        self.store.move_elements(&nodes, &frees, step_dx, step_dy);
                        self.refresh_positions_only();
                    }
                    cx.notify();
                }
                Some(DragSession::ConnectWire {
                    from_node,
                    start_screen,
                    current_screen,
                    started,
                    hover_target,
                    ..
                }) => {
                    *current_screen = event.position;
                    let dist = f32::from(event.position.x - start_screen.x)
                        .hypot(f32::from(event.position.y - start_screen.y));
                    if !*started && dist >= PORT_DRAG_THRESHOLD_SCREEN_PX {
                        *started = true;
                    }
                    if *started {
                        let world_pt = cam.screen_to_world(Point2::new(
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                        ));
                        let board = self.store.board();
                        let src = *from_node;
                        let src_gid = board.node(src).and_then(|n| n.group_id);
                        let node_hit = board
                            .nodes
                            .iter()
                            .rev()
                            .find(|n| {
                                n.id != src
                                    && !(src_gid.is_some() && n.group_id == src_gid)
                                    && self.node_rects_cache.get(&n.id).is_some_and(|&r| {
                                        point_in_rotated_rect(world_pt, r, n.rotation)
                                    })
                            })
                            .map(|n| {
                                n.group_id
                                    .and_then(|gid| lock_group_anchor_node(board, gid))
                                    .unwrap_or(n.id)
                            });
                        // Also allow dropping anywhere inside a locked group's union box or Frame title pill.
                        *hover_target = node_hit.or_else(|| {
                            let mut seen_groups = std::collections::HashSet::new();
                            for f in board.frees.iter().rev() {
                                let Some(gid) = f.group_id else {
                                    continue;
                                };
                                if Some(gid) == src_gid {
                                    continue;
                                }
                                if matches!(f.content, FreeContent::Frame { .. })
                                    && crate::engine::frame_title_pill_rect(f)
                                        .is_some_and(|p| p.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                                if seen_groups.insert(gid)
                                    && lock_group_bounds(board, &self.node_rects_cache, gid)
                                        .is_some_and(|gb| gb.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                            }
                            for n in board.nodes.iter().rev() {
                                let Some(gid) = n.group_id else {
                                    continue;
                                };
                                if Some(gid) == src_gid || !seen_groups.insert(gid) {
                                    continue;
                                }
                                if lock_group_bounds(board, &self.node_rects_cache, gid)
                                    .is_some_and(|gb| gb.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                            }
                            None
                        });
                    }
                    cx.notify();
                }
                Some(DragSession::Resize {
                    target,
                    handle,
                    start_screen,
                    initial_rect,
                    initial_min_h,
                    started_tx,
                }) => {
                    let screen_dx = f32::from(event.position.x - start_screen.x);
                    let screen_dy = f32::from(event.position.y - start_screen.y);
                    if !*started_tx
                        && screen_dx.hypot(screen_dy) < DRAG_MOVE_THRESHOLD_SCREEN_PX
                    {
                        return;
                    }
                    if !*started_tx {
                        self.store.begin_edit();
                        *started_tx = true;
                    }

                    let target_item = *target;
                    let active_handle = *handle;
                    let init_rect = *initial_rect;
                    let init_min_h = *initial_min_h;
                    let (min_w, min_h, max_w) = match target_item {
                        Selectable::Node(nid) => {
                            let content_h = self
                                .card_cache
                                .node_content_height(nid)
                                .unwrap_or(100.0)
                                .max(60.0);
                            match self.store.board().node(nid) {
                                Some(n) if matches!(n.content, NodeContent::Sticky { .. }) => {
                                    (200.0, content_h, Some(600.0))
                                }
                                _ => (240.0, content_h, Some(960.0)),
                            }
                        }
                        Selectable::Free(fid) => match self.store.board().free(fid) {
                            Some(f) if matches!(f.content, FreeContent::Frame { .. }) => {
                                (160.0, 100.0, None)
                            }
                            _ => (40.0, 40.0, None),
                        },
                    };

                    let proposed = compute_resized_rect(
                        init_rect,
                        active_handle,
                        screen_dx / cam.s,
                        screen_dy / cam.s,
                        min_w,
                        min_h,
                        max_w,
                    );
                    let (snapped, guides) = compute_resize_snap(
                        self.store.board(),
                        &self.node_rects_cache,
                        target_item,
                        active_handle,
                        proposed,
                        min_w,
                        min_h,
                        max_w,
                        cam.s,
                        event.modifiers.platform,
                    );
                    self.snap_guides = guides;
                    match target_item {
                        Selectable::Node(nid) => {
                            let new_min_h =
                                if active_handle.moves_top() || active_handle.moves_bottom() {
                                    if snapped.h <= min_h + 1.0 {
                                        0.0
                                    } else {
                                        snapped.h
                                    }
                                } else {
                                    init_min_h
                                };
                            self.store.set_node_geometry(
                                nid, snapped.x, snapped.y, snapped.w, new_min_h,
                            );
                        }
                        Selectable::Free(fid) => {
                            self.store.set_free_geometry(
                                fid, snapped.x, snapped.y, snapped.w, snapped.h,
                            );
                        }
                    }
                    cx.notify();
                }
                None => {}
            }
            return;
        }

        // Hover tracking in edit mode (highlights hovered port/edge and lights up border resize pill).
        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );
        let (new_edge, new_port, new_resize) = match target {
            HitTarget::Port(nid, side) => (None, Some((nid, side)), None),
            HitTarget::Resize(item, handle) => (None, None, Some((item, handle))),
            HitTarget::Edge(eid) => (Some(eid), None, None),
            _ => (None, None, None),
        };
        if self.editor.hovered_edge != new_edge
            || self.editor.hovered_port != new_port
            || self.editor.hovered_resize != new_resize
        {
            self.editor.hovered_edge = new_edge;
            self.editor.hovered_port = new_port;
            self.editor.hovered_resize = new_resize;
            cx.notify();
        }
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.video_trim_drag.is_some() {
            self.finish_video_trim_drag(cx);
            return;
        }
        if self.play.is_some() {
            let Some(drag) = self.play.as_mut().and_then(|p| p.drag.take()) else {
                return;
            };
            if drag.dragging {
                cx.notify();
                return;
            }
            if let Some(url) = drag.hit_link {
                platform::open_url(&url);
                return;
            }
            let changed = if let Some(play) = &mut self.play {
                match drag.hit_node {
                    Some(node_id) => play.player.click_node(self.store.board(), node_id),
                    None => play.player.click_empty(),
                }
            } else {
                false
            };
            if changed {
                if drag.was_preview_all && drag.hit_node.is_some() {
                    self.sync_playback_jump(window, cx);
                } else {
                    self.sync_playback(window, cx);
                }
            }
            return;
        }
        if let Some(drag) = &mut self.order_drag {
            drag.copy_revisit = event.modifiers.alt
                && !matches!(drag.kind, OrderDragKind::Chapter { .. });
            self.finish_order_drag(window, cx);
            return;
        }
        if self.finish_active_drag(cx) {
            cx.notify();
        }
    }

    pub(super) fn finish_order_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.order_drag.take() else {
            return;
        };

        if !drag.started {
            // Pure click without dragging selects the node / step / chapter's first step.
            match drag.kind {
                OrderDragKind::Node { node_id, from_step } => {
                    self.editor.set_tool(EditTool::Select);
                    self.editor.select_only(Selectable::Node(node_id));
                    self.sync_notes_to_step(from_step, window, cx);
                    self.focus_nodes_in_edit_mode(&[node_id], window, cx);
                }
                OrderDragKind::Step { from_step } => {
                    self.select_and_focus_step(from_step, window, cx);
                }
                OrderDragKind::Chapter { from_chapter } => {
                    if let Some((start, end)) = self.store.board().chapter_step_range(from_chapter)
                        && start < end
                    {
                        self.select_and_focus_step(start, window, cx);
                    }
                }
            }
            return;
        }

        let Some(target) = drag.target else {
            cx.notify();
            return;
        };

        let rev_before = self.store.revision();
        let lang = current_lang(cx);
        match (drag.kind, target) {
            (
                OrderDragKind::Node { node_id, from_step },
                OrderDropTarget::NewStepAt(slot),
            ) => {
                if drag.copy_revisit {
                    if let Some(idx) = self.store.add_revisit_step(
                        &[node_id],
                        slot.step_idx,
                        slot.before_chapter_idx,
                    ) {
                        self.show_toast(lang.toast_added_revisit(idx + 1), cx);
                    }
                } else {
                    let was_multi = self
                        .store
                        .board()
                        .steps
                        .get(from_step)
                        .is_some_and(|g| g.len() > 1);
                    self.store.move_node_from_step_to_new_step_at_slot(
                        from_step,
                        node_id,
                        slot.step_idx,
                        slot.before_chapter_idx,
                    );
                    if self.store.revision() != rev_before {
                        self.show_toast(
                            if was_multi {
                                lang.toast_split_step()
                            } else {
                                lang.toast_reordered_steps()
                            },
                            cx,
                        );
                    }
                }
            }
            (
                OrderDragKind::Node { node_id, from_step },
                OrderDropTarget::IntoStep { step, insert_pos },
            ) => {
                if drag.copy_revisit {
                    if self.store.add_revisit_into_step(node_id, step, insert_pos) {
                        self.show_toast(lang.toast_added_revisit(step + 1), cx);
                    }
                } else {
                    self.store
                        .move_node_from_step_into_step(from_step, node_id, step, insert_pos);
                    if self.store.revision() != rev_before {
                        self.show_toast(
                            if from_step == step {
                                lang.toast_reordered_in_step()
                            } else {
                                lang.toast_merged_into_step()
                            },
                            cx,
                        );
                    }
                }
            }
            (OrderDragKind::Step { from_step }, OrderDropTarget::MoveStepTo(slot)) => {
                if drag.copy_revisit {
                    let group = self
                        .store
                        .board()
                        .steps
                        .get(from_step)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(idx) = self.store.add_revisit_step(
                        &group,
                        slot.step_idx,
                        slot.before_chapter_idx,
                    ) {
                        self.show_toast(lang.toast_added_revisit(idx + 1), cx);
                    }
                } else {
                    self.store
                        .move_step_to_slot(from_step, slot.step_idx, slot.before_chapter_idx);
                    if self.store.revision() != rev_before {
                        self.show_toast(lang.toast_reordered_steps(), cx);
                    }
                }
            }
            (
                OrderDragKind::Chapter { from_chapter },
                OrderDropTarget::MoveChapterBefore(before_ch),
            ) => {
                self.store.move_chapter(from_chapter, before_ch);
                if self.store.revision() != rev_before {
                    self.show_toast(lang.toast_reordered_steps(), cx);
                }
            }
            _ => {}
        }
        self.refresh_notes_after_board_change(window, cx);
        cx.notify();
    }

    pub(super) fn finish_active_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.drag.take() else {
            return false;
        };
        self.snap_guides.clear();
        match session {
            DragSession::Pan { .. } | DragSession::Marquee { .. } => {}
            DragSession::MoveSelection {
                clicked_item,
                was_multi_before_click,
                shift_held,
                started_tx,
                ..
            } => {
                if started_tx {
                    self.store.finish_edit();
                } else if was_multi_before_click && !shift_held {
                    // Pure click without dragging on an already-selected multi-selection narrows to the clicked item/group.
                    let grp = expand_item_group(self.store.board(), clicked_item);
                    self.editor.select_many(grp);
                }
            }
            DragSession::ConnectWire {
                from_node,
                from_side,
                current_screen,
                started,
                hover_target,
                ..
            } => {
                if !started {
                    // Pure click on a port without dragging keeps the node (or its locked group) selected.
                    let grp = expand_item_group(self.store.board(), Selectable::Node(from_node));
                    self.editor.select_many(grp);
                } else if let Some(target_id) = hover_target {
                    if self
                        .store
                        .add_edge(from_node, target_id, String::new(), from_side, Side::Auto)
                        .is_none()
                    {
                        let lang = current_lang(cx);
                        self.show_toast(lang.toast_two_nodes_already_connected(), cx);
                    }
                } else {
                    let screen_pos = Point2::new(
                        f32::from(current_screen.x),
                        f32::from(current_screen.y),
                    );
                    let world_pos = self.current_camera().screen_to_world(screen_pos);
                    self.active_menu = Some(ActiveMenu::NewAndConnect {
                        from_node,
                        from_side,
                        screen_pos,
                        world_pos,
                    });
                }
            }
            DragSession::Resize { started_tx, .. } => {
                if started_tx {
                    self.store.finish_edit();
                }
            }
        }
        true
    }

}

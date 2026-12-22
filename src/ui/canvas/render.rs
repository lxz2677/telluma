//! Main GPUI `Render` implementation composing world layers, playback HUD, edit chrome, and overlays.

use super::*;

impl Render for CanvasView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_caches(window, cx);
        self.sync_autosave(cx);

        let viewport = Self::viewport_size2(window);
        if !self.camera_initialized {
            self.camera_initialized = true;
            self.last_viewport = viewport;
            let initial = self.compute_fit_camera(viewport);
            self.camera.snap_to(initial);
        } else if (self.last_viewport.w - viewport.w).abs() > 0.5
            || (self.last_viewport.h - viewport.h).abs() > 0.5
        {
            let prev_viewport = self.last_viewport;
            self.last_viewport = viewport;
            if let Some(play) = &self.play {
                if play.player.free_camera {
                    let now = self.now_secs();
                    let rescaled = self
                        .camera
                        .sample(now)
                        .scale_for_viewport_resize(prev_viewport, viewport);
                    self.camera.snap_to(rescaled);
                } else {
                    let target = play.player.target_camera(
                        self.store.board(),
                        &self.node_rects_cache,
                        viewport,
                    );
                    self.camera.snap_to(target);
                }
            } else {
                let now = self.now_secs();
                let rescaled = self
                    .camera
                    .sample(now)
                    .scale_for_viewport_resize(prev_viewport, viewport);
                self.camera.snap_to(rescaled);
            }
        }
        if self.play.is_some() && self.presenter_window.is_some() {
            let now_portrait = viewport.h > viewport.w;
            if now_portrait != self.presenter_stage_portrait {
                self.presenter_stage_portrait = now_portrait;
                self.presenter_snapshot_dirty = true;
            }
        }
        if self.presenter_snapshot_dirty {
            self.presenter_snapshot_dirty = false;
            self.sync_presenter_window(true, cx);
        }

        let now = self.now_secs();
        let video_anim_active = self.tick_active_videos(now, window);
        let cam = self.camera.sample(now);
        let motion = self.template.motion;
        let is_playing = self.play.is_some();

        let anim_running = self.camera.is_animating(now)
            || self
                .play
                .as_ref()
                .is_some_and(|p| p.anim.is_animating(now, &motion))
            || video_anim_active;
        if anim_running {
            window.request_animation_frame();
        }

        let bg = self.template.canvas_bg;
        let dot_color = self.template.dot_color;
        let dot_tile = self.dot_tile.clone();
        let grid_opacity = cam.dot_grid().opacity;
        let zoom_percent = (cam.s * 100.0).round() as i32;
        let is_panning = matches!(self.drag, Some(DragSession::Pan { .. }));
        let want_high_zoom = cam.s > HIGH_ZOOM_THRESHOLD;
        let tier = if !anim_running && want_high_zoom {
            RasterTier::HighZoom
        } else {
            RasterTier::Standard
        };
        let is_marqueeing = matches!(self.drag, Some(DragSession::Marquee { started: true, .. }));
        let is_dragging_cards = self.is_dragging_selection();
        let is_inline_editing = self.inline_edit.is_some()
            || self.title_rename_field.is_some()
            || self.order_edit.is_some();
        let accent = self.ui_theme.accent;

        // Keep active inline-editing & speaker-notes wrap widths synced to live viewport / zoom.
        if let Some(session) = &self.inline_edit {
            session.sync_scale(self.store.board(), cam, &self.template, cx);
        }
        if self.notes.is_some() {
            let (_, _, wrap_w) = self.notes_bar_layout(viewport);
            if let Some(notes) = &mut self.notes
                && (notes.last_wrap_w - wrap_w).abs() > 1.0
            {
                notes.last_wrap_w = wrap_w;
                notes.field.update(cx, |f, _cx| {
                    f.sync_metrics(13.5, Some(wrap_w), None);
                });
            }
        }
        let editing_node_id = self
            .inline_edit
            .as_ref()
            .and_then(|s| s.editing_node_id());
        let editing_free_label_id = self.inline_edit.as_ref().and_then(|s| match &s.fields {
            InlineEditFields::FreeLabel { free_id, .. } => Some(*free_id),
            _ => None,
        });
        let editing_frame_id = self.inline_edit.as_ref().and_then(|s| match &s.fields {
            InlineEditFields::FreeFrame { free_id, .. } => Some(*free_id),
            _ => None,
        });
        let editing_edge_id = self
            .inline_edit
            .as_ref()
            .and_then(|s| s.editing_edge_id());

        let board = self.store.board();

        let cull_margin = 180.0;
        let is_rect_visible = |world_rect: Rect| -> bool {
            let sr = cam.world_rect_to_screen(world_rect);
            sr.right() >= -cull_margin
                && sr.x <= viewport.w + cull_margin
                && sr.bottom() >= -cull_margin
                && sr.y <= viewport.h + cull_margin
        };

        // 1. Background & foreground free elements (pure GPU canvas layers).
        let visible_frees: Vec<_> = board
            .frees
            .iter()
            .filter(|f| {
                editing_free_label_id != Some(f.id)
                    && is_rect_visible(Rect::new(f.x, f.y, f.w, f.h))
            })
            .map(|f| {
                let op = self
                    .play
                    .as_ref()
                    .map_or(1.0, |p| p.anim.free_opacity(f.id, now, &motion));
                let sel = !is_playing && !is_inline_editing && self.editor.is_free_selected(f.id);
                (f, op, sel)
            })
            .collect();
        let frames_layer = render_frames_layer(
            &visible_frees,
            editing_frame_id,
            cam,
            tier,
            &self.template,
            accent,
            &mut self.card_cache,
        );
        let fg_frees_layer = render_fg_frees_layer(
            &visible_frees,
            cam,
            tier,
            &self.template,
            accent,
            &mut self.card_cache,
        );

        // 2. Visible board cards (unified single-source Retina textures in GPU canvas).
        //    Main thread NEVER blocks on `HighZoom` rasterization: cached `HighZoom` surfaces paint
        //    immediately, while missing zoomed-in cards paint `Standard (2x)` and sharpen on a
        //    background worker thread once motion settles.
        let mut visible_missing_hz = Vec::new();
        let mut high_zoom_jobs = Vec::new();
        let mut paintable_cards = Vec::with_capacity(board.nodes.len());
        for node in &board.nodes {
            if editing_node_id == Some(node.id) {
                continue;
            }
            let world_rect = self
                .node_rects_cache
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(1.0)));
            if !is_rect_visible(world_rect) {
                continue;
            }

            let (opacity, offset_y, play_visual, highlight_strength) =
                if let Some(play) = &self.play {
                    let visual = play.player.node_visual(board, node.id);
                    let (op, oy) = play.anim.node_transform(node.id, visual, now, &motion);
                    if op <= 0.005 {
                        continue;
                    }
                    let ghost_active = play.anim.ghost_factor(now, &motion) > 0.005;
                    let effective_visual =
                        if visual == crate::engine::NodePlayVisual::Hidden && ghost_active {
                            crate::engine::NodePlayVisual::Ghost
                        } else {
                            visual
                        };
                    let hl = play.anim.node_highlight_strength(node.id, now, &motion);
                    (op, oy, Some(effective_visual), hl)
                } else {
                    (1.0, 0.0, None, 0.0)
                };

            let static_media_overlay = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                }
                | NodeContent::Video {
                    poster: Some(key), ..
                } => self
                    .decoded_images
                    .get(key)
                    .map(|d| (d.image.clone(), d.pixel_w, d.pixel_h)),
                _ => None,
            };

            let live_video_frame = if let Some(play) = &self.play {
                play.active_videos
                    .iter()
                    .find(|v| v.node_id == node.id)
                    .and_then(|v| {
                        v.latest_frame
                            .as_ref()
                            .map(|img| (img.clone(), v.frame_w, v.frame_h))
                    })
            } else {
                self.edit_video_preview
                    .as_ref()
                    .filter(|v| v.node_id == node.id)
                    .and_then(|v| {
                        v.latest_frame
                            .as_ref()
                            .map(|img| (img.clone(), v.frame_w, v.frame_h))
                    })
            };

            let baked = if want_high_zoom
                && let Some(cached_hz) = self
                    .card_cache
                    .get_cached_card(node.id, RasterTier::HighZoom)
                    .cloned()
            {
                cached_hz
            } else {
                if want_high_zoom && !anim_running {
                    visible_missing_hz.push(node.id);
                    if !self.is_high_zoom_pending(node.id)
                        && let Some(job) = self.card_cache.prepare_high_zoom_job(
                            node,
                            &self.template,
                            &self.highlight_cache,
                            &self.image_dims,
                            static_media_overlay.as_ref().map(|(img, _, _)| img),
                        )
                    {
                        high_zoom_jobs.push(job);
                    }
                }
                let Some(std_baked) = self
                    .card_cache
                    .get_or_bake_card(
                        node,
                        RasterTier::Standard,
                        &self.template,
                        &self.highlight_cache,
                        &self.image_dims,
                        static_media_overlay.as_ref().map(|(img, _, _)| img),
                    )
                    .cloned()
                else {
                    continue;
                };
                std_baked
            };

            let image_overlay = live_video_frame.or(static_media_overlay);

            let selected = !is_playing
                && (self.editor.is_node_selected(node.id)
                    || self.revisit_hover_node == Some(node.id));
            let dragging = self.revisit_pick_after.is_none() && selected && is_dragging_cards;
            let step_badge = if !is_playing && self.order_panel_open {
                let steps = board.node_steps(node.id);
                let badge_text = match steps.len() {
                    0 => None,
                    1 => Some(format!("{}", steps[0] + 1)),
                    2..=3 => Some(
                        steps
                            .iter()
                            .map(|s| (s + 1).to_string())
                            .collect::<Vec<_>>()
                            .join("·"),
                    ),
                    n => Some(format!("{}·{}…({n})", steps[0] + 1, steps[1] + 1)),
                };
                badge_text.and_then(|text| {
                    self.card_cache
                        .get_or_bake_label(
                            &text,
                            false,
                            14.0,
                            FontWeight::SEMIBOLD,
                            1.15,
                            gpui::white(),
                            RasterTier::Standard,
                        )
                        .cloned()
                })
            } else {
                None
            };
            let video_badge = if !is_playing
                && let NodeContent::Video {
                    asset: Some(_),
                    duration_ms,
                    ..
                } = &node.content
            {
                let is_previewing = self.edit_video_preview.as_ref().is_some_and(|v| {
                    v.node_id == node.id && !v.player.is_paused() && !v.player.has_ended()
                });
                let label = video_preview_badge_label(*duration_ms, is_previewing);
                self.card_cache
                    .get_or_bake_label(
                        &label,
                        true,
                        11.5,
                        FontWeight::MEDIUM,
                        1.2,
                        gpui::white(),
                        RasterTier::Standard,
                    )
                    .cloned()
                    .map(|tex| (tex, is_previewing))
            } else {
                None
            };

            paintable_cards.push(PaintableCard {
                world_x: node.x,
                world_y: node.y + offset_y,
                opacity,
                play_visual,
                highlight_strength,
                focus_ring: self.template.node_focus_ring(node),
                selected,
                dragging,
                step_badge,
                video_badge,
                image_overlay,
                baked,
            });
        }
        self.card_cache.prune_high_zoom(window);
        let cards_layer = render_cards_layer(paintable_cards, cam, &self.template, &self.ui_theme);
        let gpu_prewarm_batch = (!self.pending_gpu_prewarm.is_empty())
            .then(|| std::mem::take(&mut self.pending_gpu_prewarm));

        // 3. Edges, notched arrowheads, and label pills in GPU canvas.
        let edge_specs: Vec<EdgeRenderSpec<'_>> = self
            .edge_cache
            .iter()
            .filter_map(|geo| {
                let edge = board.edge(geo.edge_id)?;
                if let Some(play) = &self.play {
                    let visual = play.player.edge_visual(board, edge);
                    let (draw, arrow, label) =
                        play.anim.edge_progress(edge.id, visual, now, &motion);
                    if draw <= 0.005 && arrow <= 0.005 && label <= 0.005 {
                        return None;
                    }
                    let ghost = play.anim.ghost_factor(now, &motion);
                    let is_ghost_edge = matches!(
                        visual,
                        EdgePlayVisual::PendingGhost
                            | EdgePlayVisual::Hidden
                    ) && ghost > 0.005;
                    let color = match visual {
                        EdgePlayVisual::Highlighted => self.template.highlight,
                        EdgePlayVisual::PendingGhost => {
                            self.template.edge_pending.opacity(0.55 * ghost)
                        }
                        EdgePlayVisual::Hidden if ghost > 0.005 => {
                            self.template.edge_pending.opacity(0.55 * ghost)
                        }
                        EdgePlayVisual::Revealed | EdgePlayVisual::Hidden => {
                            self.template.highlight.opacity(0.42)
                        }
                    };
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: &edge.label,
                        color,
                        stroke_width: EDGE_STROKE_WIDTH,
                        selected_glow: None,
                        dashed: is_ghost_edge,
                        draw_progress: draw,
                        arrow_opacity: arrow,
                        label_opacity: label,
                    })
                } else {
                    let is_selected = self.editor.is_edge_selected(edge.id);
                    let connected_to_selected = self.editor.is_node_selected(edge.from)
                        || self.editor.is_node_selected(edge.to);
                    let color = if is_selected || connected_to_selected {
                        accent
                    } else {
                        self.template.edge
                    };
                    let label_str = if editing_edge_id == Some(edge.id) {
                        ""
                    } else {
                        edge.label.as_str()
                    };
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: label_str,
                        color,
                        stroke_width: if is_selected { 3.0 } else { EDGE_STROKE_WIDTH },
                        selected_glow: is_selected.then(|| accent.opacity(0.22)),
                        dashed: false,
                        draw_progress: 1.0,
                        arrow_opacity: 1.0,
                        label_opacity: 1.0,
                    })
                }
            })
            .collect();
        let edges_layer = render_edges_layer(
            &edge_specs,
            cam,
            tier,
            &self.template,
            &mut self.card_cache,
        );

        // 4. Alignment snap guides layer (visible only during edit drag).
        let snap_layer = if !is_playing && !self.snap_guides.is_empty() {
            Some(render_snap_guides_layer(
                self.snap_guides.clone(),
                cam,
                self.ui_theme.guide,
            ))
        } else {
            None
        };

        // 5. Outer floating connection ports & drag-out wire preview (edit mode only).
        let is_resizing = self.is_resizing();
        let is_wiring = matches!(
            self.drag,
            Some(DragSession::ConnectWire { started: true, .. })
        );
        let ports_layer = if !is_playing
            && !is_inline_editing
            && !is_dragging_cards
            && !is_resizing
            && !is_wiring
            && self.editor.tool == EditTool::Select
        {
            let mut ports = Vec::new();
            if let Some((anchor_id, rect, rotation)) =
                active_port_source(board, &self.node_rects_cache, &self.editor)
            {
                for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                    let pos = node_port_world_pos(rect, rotation, side, cam.s);
                    let hovered = self.editor.hovered_port == Some((anchor_id, side));
                    ports.push((pos, hovered));
                }
            }
            (!ports.is_empty()).then(|| render_ports_layer(ports, cam, accent))
        } else {
            None
        };

        let wire_preview_layer = if !is_playing
            && let Some(DragSession::ConnectWire {
                from_node,
                from_side,
                current_screen,
                started: true,
                hover_target,
                ..
            }) = self.drag
            && let Some(src_node) = board.node(from_node)
            && let Some(&raw_src_rect) = self.node_rects_cache.get(&from_node)
        {
            let (src_rect, src_rot) = src_node
                .group_id
                .and_then(|gid| lock_group_bounds(board, &self.node_rects_cache, gid))
                .map_or((raw_src_rect, src_node.rotation), |gb| (gb, 0.0));
            let from_world = node_port_world_pos(src_rect, src_rot, from_side, cam.s);
            let to_screen = Point2::new(f32::from(current_screen.x), f32::from(current_screen.y));
            let target_info = hover_target.and_then(|tid| {
                let tnode = board.node(tid)?;
                if let Some(tgid) = tnode.group_id
                    && tnode.group_id != src_node.group_id
                    && let Some(gb) = lock_group_bounds(board, &self.node_rects_cache, tgid)
                {
                    return Some((gb, 0.0, 12.0));
                }
                let trect = *self.node_rects_cache.get(&tid)?;
                let radius = match tnode.content {
                    NodeContent::Code { .. } => self.template.code_theme.outer_radius,
                    NodeContent::Stamp { .. } => (trect.h * 0.5).min(22.0),
                    NodeContent::Video {
                        frame: VideoFrame::Seamless,
                        ..
                    } => seamless_video_corner_radius(&self.template, &tnode.style),
                    _ => self.template.card_style(&tnode.style).radius,
                };
                Some((trect, tnode.rotation, radius))
            });
            Some(render_wire_preview_layer(
                from_world,
                to_screen,
                target_info,
                cam,
                accent,
            ))
        } else {
            None
        };

        let resize_affordance_layer = if !is_playing
            && !is_inline_editing
            && self.active_menu.is_none()
            && !is_panning
            && !is_dragging_cards
            && !is_wiring
        {
            let target_and_handle = match self.drag {
                Some(DragSession::Resize { target, handle, .. }) => Some((target, handle, true)),
                None => self.editor.hovered_resize.map(|(t, h)| (t, h, false)),
                _ => None,
            };
            target_and_handle.and_then(|(item, handle, active)| {
                let (rect, rotation) = match item {
                    Selectable::Node(nid) => {
                        let node = board.node(nid)?;
                        (*self.node_rects_cache.get(&nid)?, node.rotation)
                    }
                    Selectable::Free(fid) => {
                        let free = board.free(fid)?;
                        (
                            Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0)),
                            0.0,
                        )
                    }
                };
                Some(render_resize_affordance_layer(
                    rect, rotation, handle, active, cam, accent,
                ))
            })
        } else {
            None
        };

        let marquee_layer = if !is_playing
            && let Some(DragSession::Marquee {
                start_screen,
                current_screen,
                started: true,
                ..
            }) = self.drag
        {
            let rect_screen = Rect::from_points(
                Point2::new(f32::from(start_screen.x), f32::from(start_screen.y)),
                Point2::new(f32::from(current_screen.x), f32::from(current_screen.y)),
            );
            Some(render_marquee_layer(rect_screen, accent))
        } else {
            None
        };

        let cursor = if is_playing {
            if self
                .play
                .as_ref()
                .is_some_and(|p| p.drag.as_ref().is_some_and(|d| d.dragging))
            {
                CursorStyle::ClosedHand
            } else if self
                .play
                .as_ref()
                .is_some_and(|p| p.hovering_clickable_node)
            {
                CursorStyle::PointingHand
            } else {
                CursorStyle::Arrow
            }
        } else if is_panning
            || is_dragging_cards
            || self.order_drag.as_ref().is_some_and(|d| d.started)
        {
            CursorStyle::ClosedHand
        } else if self.revisit_pick_after.is_some()
            || self.editor.tool.is_creation_tool()
            || is_wiring
            || is_marqueeing
            || self.editor.hovered_port.is_some()
        {
            CursorStyle::Crosshair
        } else if self.editor.hovered_edge.is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        };

        let search_focused = self
            .search
            .as_ref()
            .is_some_and(|s| s.field.focus_handle(cx).is_focused(window));
        let notes_focused = self
            .notes
            .as_ref()
            .is_some_and(|n| n.field.focus_handle(cx).is_focused(window));

        let mut root = div()
            .id("telluma-canvas-root")
            .key_context(if is_playing {
                "Canvas Play"
            } else if is_inline_editing || search_focused || notes_focused {
                "Canvas"
            } else {
                "Canvas Edit"
            })
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(bg)
            .font_family(self.template.fonts.sans)
            .cursor(cursor)
            .on_action(cx.listener(Self::on_new_board))
            .on_action(cx.listener(Self::on_open_board))
            .on_action(cx.listener(Self::on_save_board))
            .on_action(cx.listener(Self::on_save_board_as))
            .on_action(cx.listener(Self::on_rename_board))
            .on_action(cx.listener(Self::on_export_html))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_fit_to_window))
            .on_action(cx.listener(Self::on_play_from_start))
            .on_action(cx.listener(Self::on_play_from_selected))
            .on_action(cx.listener(Self::on_resize_max_16_9))
            .on_action(cx.listener(Self::on_resize_max_9_16))
            .on_action(cx.listener(Self::on_toggle_fullscreen))
            .on_action(cx.listener(Self::on_toggle_shortcuts))
            .on_action(cx.listener(Self::on_set_template_beige))
            .on_action(cx.listener(Self::on_set_template_slate))
            .on_action(cx.listener(Self::on_set_template_editorial))
            .on_action(cx.listener(Self::on_edit_undo))
            .on_action(cx.listener(Self::on_edit_redo))
            .on_action(cx.listener(Self::on_edit_copy))
            .on_action(cx.listener(Self::on_edit_paste))
            .on_action(cx.listener(Self::on_edit_duplicate))
            .on_action(cx.listener(Self::on_edit_delete))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_open_search))
            .on_action(cx.listener(Self::on_edit_escape))
            .on_action(cx.listener(Self::on_edit_text))
            .on_action(cx.listener(Self::on_tool_select))
            .on_action(cx.listener(Self::on_tool_text))
            .on_action(cx.listener(Self::on_tool_image))
            .on_action(cx.listener(Self::on_tool_code))
            .on_action(cx.listener(Self::on_tool_sticky))
            .on_action(cx.listener(Self::on_connect_selected))
            .on_action(cx.listener(Self::on_merge_selected_step))
            .on_action(cx.listener(Self::on_toggle_lock_group))
            .on_action(cx.listener(Self::on_unlock_group))
            .on_action(cx.listener(Self::on_toggle_order_panel))
            .on_action(cx.listener(Self::on_toggle_speaker_notes))
            .on_action(cx.listener(Self::on_notes_prev_step))
            .on_action(cx.listener(Self::on_notes_next_step))
            .on_action(cx.listener(Self::on_play_next))
            .on_action(cx.listener(Self::on_play_prev))
            .on_action(cx.listener(Self::on_play_home))
            .on_action(cx.listener(Self::on_play_end))
            .on_action(cx.listener(Self::on_play_escape))
            .on_action(cx.listener(Self::on_play_zoom_in))
            .on_action(cx.listener(Self::on_play_zoom_out))
            .on_action(cx.listener(Self::on_play_reset_camera))
            .on_action(cx.listener(Self::on_play_video_replay))
            .on_action(cx.listener(Self::on_play_video_toggle_pause))
            .on_action(cx.listener(Self::on_play_video_toggle_mute))
            .on_action(cx.listener(Self::on_toggle_presenter_view))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_hover(cx.listener(|this, _hovered: &bool, window, cx| {
                this.sync_play_cursor_visibility(window, cx);
            }))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_drop::<ExternalPaths>(cx.listener(Self::on_drop_external_paths))
            // 1. Background dot-grid layer.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _cx| {
                        paint_dot_grid(bounds, cam, dot_color, &dot_tile, window);
                    },
                )
                .absolute()
                .inset_0()
                .opacity(grid_opacity),
            )
            // 2. Background free elements (grouping frames).
            .child(frames_layer)
            // 3. Directed Bezier edges, arrowheads, and label pills (underneath cards so lines
            //    never slash across card text when crossing other nodes).
            .child(edges_layer)
            // 4. Node cards (single unified Retina GPU surface layer + selection + step badges).
            .child(cards_layer)
            // 5. Foreground free elements (labels and shapes).
            .child(fg_frees_layer);

        if let Some(images) = gpu_prewarm_batch {
            root = root.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _cx| {
                        let tiny = Bounds::new(bounds.origin, size(px(1.0), px(1.0)));
                        for img in &images {
                            let _ = window.paint_image(
                                tiny,
                                tiny,
                                Corners::default(),
                                img.clone(),
                                0,
                                false,
                            );
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(1.0))
                .opacity(0.0),
            );
        }

        if let Some(guides) = snap_layer {
            root = root.child(guides);
        }
        if let Some(ports) = ports_layer {
            root = root.child(ports);
        }
        if let Some(affordance) = resize_affordance_layer {
            root = root.child(affordance);
        }
        if let Some(wire) = wire_preview_layer {
            root = root.child(wire);
        }
        if let Some(marquee) = marquee_layer {
            root = root.child(marquee);
        }
        if !is_playing
            && let Some(session) = &self.inline_edit
        {
            let active_image = session.editing_node_id().and_then(|nid| {
                let node = board.node(nid)?;
                let key = match &node.content {
                    NodeContent::Image {
                        asset: Some(key), ..
                    }
                    | NodeContent::Video {
                        poster: Some(key), ..
                    } => key,
                    _ => return None,
                };
                let decoded = self.decoded_images.get(key)?;
                let slot_h = self
                    .card_cache
                    .node_image_slot(nid)
                    .map_or(self.template.image_metrics.image_height, |(r, _)| r.h);
                Some((decoded.image.clone(), decoded.pixel_w, decoded.pixel_h, slot_h))
            });
            let lang = current_lang(cx);
            if let Some(editor_el) = render_inline_editor(
                session,
                board,
                &self.node_rects_cache,
                &self.edge_cache,
                active_image,
                cam,
                &self.template,
                &self.ui_theme,
                lang,
                window,
                cx,
            ) {
                root = root.child(editor_el);
            }
        }
        if !is_playing && board.nodes.is_empty() && board.frees.is_empty() {
            let lang = current_lang(cx);
            let hint_left = if self.order_panel_open {
                ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH
            } else {
                0.0
            };
            root = root.child(render_empty_canvas_hint(hint_left, &self.ui_theme, lang));
        }

        // 6. Mode-specific fixed screen-space chrome overlay.
        if let Some(play) = &self.play {
            if let Some(progress_snap) = board.playback_progress(play.player.step) {
                let anim_fills: Vec<f32> = progress_snap
                    .segments
                    .iter()
                    .map(|seg| play.anim.chapter_fill(seg.id, seg.fill, now, &motion))
                    .collect();
                let cp_jump_entity = cx.entity().downgrade();
                let cp_hover_entity = cx.entity().downgrade();
                root = root.child(render_play_chapter_progress(
                    &progress_snap,
                    &anim_fills,
                    play.hovered_chapter,
                    viewport,
                    &self.ui_theme,
                    &self.template,
                    ChapterProgressCallbacks {
                        on_jump: Rc::new(move |start_step, window, cx| {
                            let _ = cp_jump_entity.update(cx, |view, cx| {
                                view.jump_to_play_step(start_step, window, cx);
                            });
                        }),
                        on_hover: Rc::new(move |seg_idx, hovered, _window, cx| {
                            let _ = cp_hover_entity.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    let next = if hovered {
                                        Some(seg_idx)
                                    } else if p.hovered_chapter == Some(seg_idx) {
                                        None
                                    } else {
                                        p.hovered_chapter
                                    };
                                    if p.hovered_chapter != next {
                                        p.hovered_chapter = next;
                                        cx.notify();
                                    }
                                }
                            });
                        }),
                    },
                ));
            }
            let hud_op = play.anim.hud_opacity(now, &motion);
            if hud_op > 0.005 || play.player.free_camera {
                let entity = cx.entity().downgrade();
                let entity_prev = entity.clone();
                let entity_next = entity.clone();
                let entity_over = entity.clone();
                let entity_prog = entity.clone();
                let entity_pres = entity.clone();
                let entity_exit = entity.clone();
                let entity_reset = entity.clone();
                let entity_hover = entity.clone();

                let has_chapters = board.has_effective_chapters();
                let progress_visible = board.has_visible_progress();
                let presenter_open = self.presenter_window.is_some();
                let lang = current_lang(cx);
                let video_controls = if !play.player.overview
                    && !play.player.preview_all
                    && !play.player.ending_overview
                    && !play.active_videos.is_empty()
                {
                    let is_video_playing = play.active_videos.iter().any(|v| {
                        v.start_at_secs.is_some()
                            || (!v.player.is_paused() && !v.player.has_ended())
                    });
                    let is_video_muted = play.active_videos.iter().all(|v| v.player.is_muted());
                    let e_vp = entity.clone();
                    let e_vr = entity.clone();
                    let e_vm = entity.clone();
                    Some(PlayHudVideoState {
                        is_playing: is_video_playing,
                        is_muted: is_video_muted,
                        on_toggle_pause: Box::new(move |_window, cx| {
                            let _ = e_vp.update(cx, |view, cx| {
                                view.toggle_pause_active_play_videos(cx);
                            });
                        }),
                        on_replay: Box::new(move |_window, cx| {
                            let _ = e_vr.update(cx, |view, cx| {
                                view.replay_active_play_videos(cx);
                            });
                        }),
                        on_toggle_mute: Box::new(move |_window, cx| {
                            let _ = e_vm.update(cx, |view, cx| {
                                view.toggle_mute_active_play_videos(cx);
                            });
                        }),
                    })
                } else {
                    None
                };

                let hud = render_play_hud(
                    &play.player,
                    board.steps.len(),
                    has_chapters,
                    progress_visible,
                    presenter_open,
                    video_controls,
                    zoom_percent,
                    viewport.w,
                    hud_op,
                    &self.ui_theme,
                    lang,
                    &self.template,
                    HudCallbacks {
                        on_prev: Box::new(move |window, cx| {
                            let _ = entity_prev.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play
                                    && p.player.can_prev()
                                {
                                    p.player.prev();
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_next: Box::new(move |window, cx| {
                            let _ = entity_next.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.next(view.store.board());
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_overview: Box::new(move |window, cx| {
                            let _ = entity_over.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.toggle_overview();
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_toggle_progress: Box::new(move |window, cx| {
                            let _ = entity_prog.update(cx, |view, cx| {
                                let next = !view.store.board().show_progress;
                                view.store.set_show_progress(next);
                                if view.play.as_ref().is_some_and(|p| p.player.free_camera) {
                                    cx.notify();
                                } else {
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_toggle_presenter: Box::new(move |window, cx| {
                            let _ = entity_pres.update(cx, |view, cx| {
                                view.on_toggle_presenter_view(&TogglePresenterView, window, cx);
                            });
                        }),
                        on_exit: Box::new(move |window, cx| {
                            let _ = entity_exit.update(cx, |view, cx| {
                                view.exit_play_mode(window, cx);
                            });
                        }),
                        on_reset_zoom: Box::new(move |window, cx| {
                            let _ = entity_reset.update(cx, |view, cx| {
                                view.reset_play_camera(window, cx);
                            });
                        }),
                        on_hover: Rc::new(move |hovered, _window, cx| {
                            let _ = entity_hover.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.hud_hovered = hovered;
                                }
                                view.refresh_hud_visibility(cx);
                            });
                        }),
                    },
                );
                root = root.child(hud);
            }
        } else {
            let can_play = !board.steps.is_empty();
            let can_undo = self.store.can_undo();
            let can_redo = self.store.can_redo();
            let ui = self.ui_theme;
            let lang = current_lang(cx);
            let hover_bg = ui.hover;
            let pill_shadow = vec![BoxShadow {
                color: gpui::black().opacity(0.06),
                offset: point(px(0.0), px(2.0)),
                blur_radius: px(8.0),
                spread_radius: px(0.0),
                inset: false,
            }];

            let narrow_edit = viewport.w < 600.0;
            let order_panel_top = if narrow_edit {
                ORDER_PANEL_TOP_NARROW
            } else {
                ORDER_PANEL_TOP
            };
            let title_max_w = if narrow_edit {
                (viewport.w - 112.0).max(120.0)
            } else {
                (viewport.w - 460.0).max(140.0)
            };
            // Edit-mode transparent titlebar drag region + clickable rename title + top-right cluster.
            let title_el = if let Some((rename_tf, _)) = &self.title_rename_field {
                div()
                    .w(px(220.0_f32.min(title_max_w)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(rename_tf.clone())
                    .into_any_element()
            } else {
                div()
                    .id("titlebar-board-name")
                    .max_w(px(title_max_w))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ui.text_2)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.start_title_rename(window, cx);
                        }),
                    )
                    .child(self.doc_session.display_title_for(lang))
                    .into_any_element()
            };

            root = root
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(48.0))
                        .pl(px(80.0))
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(title_el),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(if narrow_edit { 44.0 } else { 32.0 }))
                        .right(px(if narrow_edit { 16.0 } else { 36.0 }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(if narrow_edit { 5.0 } else { 8.0 }))
                        // Undo / Redo pill group
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .p(px(2.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow.clone())
                                .child(
                                    div()
                                        .id("toolbar-undo-btn")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(if can_undo { 1.0 } else { 0.35 })
                                        .cursor(if can_undo {
                                            CursorStyle::PointingHand
                                        } else {
                                            CursorStyle::Arrow
                                        })
                                        .when(can_undo, |el| {
                                            el.hover(move |s| s.bg(hover_bg))
                                        })
                                        .tooltip(hover_tooltip(lang.tip_undo(), Some("⌘Z"), ui))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.perform_undo(window, cx);
                                            }),
                                        )
                                        .child(icon_undo(14.0, ui.text)),
                                )
                                .child(
                                    div()
                                        .id("toolbar-redo-btn")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(if can_redo { 1.0 } else { 0.35 })
                                        .cursor(if can_redo {
                                            CursorStyle::PointingHand
                                        } else {
                                            CursorStyle::Arrow
                                        })
                                        .when(can_redo, |el| {
                                            el.hover(move |s| s.bg(hover_bg))
                                        })
                                        .tooltip(hover_tooltip(lang.tip_redo(), Some("⇧⌘Z"), ui))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.perform_redo(window, cx);
                                            }),
                                        )
                                        .child(icon_redo(14.0, ui.text)),
                                ),
                        )
                        // Zoom (- / % / +) pill group
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .p(px(2.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow.clone())
                                .child(
                                    div()
                                        .id("toolbar-zoom-out")
                                        .w(px(26.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .tooltip(hover_tooltip(lang.tip_zoom_out(), Some("⌘-"), ui))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.zoom_by_step(0.8, window, cx);
                                            }),
                                        )
                                        .child(icon_minus(13.0, ui.text)),
                                )
                                .child(
                                    div()
                                        .id("toolbar-zoom-fit")
                                        .h(px(28.0))
                                        .px(px(6.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(self.template.fonts.mono)
                                        .text_size(px(11.5))
                                        .text_color(ui.text_2)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .tooltip(hover_tooltip(lang.tip_zoom_fit(), Some("⇧1"), ui))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.on_fit_to_window(&FitToWindow, window, cx);
                                            }),
                                        )
                                        .child(format!("{zoom_percent}%")),
                                )
                                .child(
                                    div()
                                        .id("toolbar-zoom-in")
                                        .w(px(26.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .tooltip(hover_tooltip(lang.tip_zoom_in(), Some("⌘+"), ui))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.zoom_by_step(1.25, window, cx);
                                            }),
                                        )
                                        .child(icon_plus(13.0, ui.text)),
                                ),
                        )
                        // Compact canvas template picker (`Beige` / `Slate` / `Editorial`) with 3-dot capsule popover
                        .child({
                            let active_tpl = board.template;
                            let tpl_open = self.template_popover_open;
                            let dot_border = if ui.is_dark() {
                                gpui::white().opacity(0.24)
                            } else {
                                gpui::black().opacity(0.20)
                            };
                            let mut anchor = div().relative().child(
                                div()
                                    .id("titlebar-template-btn")
                                    .w(px(32.0))
                                    .h(px(32.0))
                                    .rounded(px(9.0))
                                    .bg(ui.panel.opacity(0.95))
                                    .border_1()
                                    .border_color(if tpl_open { accent } else { ui.border })
                                    .shadow(pill_shadow.clone())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .tooltip(hover_tooltip(lang.tip_template_picker(), None, ui))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.active_menu = None;
                                            this.signature_popover_open = false;
                                            this.widgets_popover_open = false;
                                            this.template_popover_open = !this.template_popover_open;
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_palette(
                                        15.5,
                                        if tpl_open { accent } else { ui.text_2 },
                                    )),
                            );
                            if tpl_open {
                                let pop_shadows = vec![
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
                                        blur_radius: px(22.0),
                                        spread_radius: px(0.0),
                                        inset: false,
                                    },
                                ];
                                let mut pill = div()
                                    .id("titlebar-template-popover")
                                    .absolute()
                                    .top(px(38.0))
                                    .left(px(-33.0))
                                    .px(px(6.0))
                                    .py(px(5.0))
                                    .rounded_full()
                                    .bg(ui.panel.opacity(0.98))
                                    .border_1()
                                    .border_color(ui.border)
                                    .shadow(pop_shadows)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_mouse_down(MouseButton::Right, |_, _, cx| {
                                        cx.stop_propagation();
                                    });
                                for (idx, tpl_id) in TemplateId::ALL.into_iter().enumerate() {
                                    let is_active = active_tpl == tpl_id;
                                    let (c_surface, c_accent) = Template::swatch_pair(tpl_id);
                                    pill = pill.child(
                                        div()
                                            .id(("tpl-swatch-dot", idx))
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .when(is_active, |el| {
                                                el.border_2().border_color(accent)
                                            })
                                            .when(!is_active, |el| {
                                                el.hover(move |s| s.bg(hover_bg))
                                            })
                                            .tooltip(hover_tooltip(
                                                lang.template_name(tpl_id),
                                                None,
                                                ui,
                                            ))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.set_board_template(tpl_id, cx);
                                                }),
                                            )
                                            .child(icon_template_swatch(
                                                18.0,
                                                c_surface,
                                                c_accent,
                                                dot_border,
                                            )),
                                    );
                                }
                                anchor = anchor.child(pill);
                            }
                            anchor
                        })
                        // Quick appearance toggle button (Light ↔ Dark; edit mode only, hidden in Play)
                        .child(
                            div()
                                .id("titlebar-appearance-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow.clone())
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .tooltip(hover_tooltip(
                                    lang.tip_toggle_appearance(ui.is_dark()),
                                    None,
                                    ui,
                                ))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                    toggle_app_appearance(cx);
                                })
                                .child(if ui.is_dark() {
                                    icon_sun(15.0, ui.text_2)
                                } else {
                                    icon_moon(15.0, ui.text_2)
                                }),
                        )
                        // Settings button (`⌘,`)
                        .child(
                            div()
                                .id("titlebar-settings-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .tooltip(hover_tooltip(lang.tip_settings(), Some("⌘,"), ui))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                    open_settings_window(SettingsTab::General, cx);
                                })
                                .child(icon_settings(15.0, ui.text_2)),
                        )
                        // Play button (32x32 accent)
                        .child(
                            div()
                                .id("titlebar-play-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(8.0))
                                .bg(accent)
                                .shadow(vec![BoxShadow {
                                    color: accent.opacity(0.28),
                                    offset: point(px(0.0), px(2.0)),
                                    blur_radius: px(8.0),
                                    spread_radius: px(0.0),
                                    inset: false,
                                }])
                                .opacity(if can_play { 1.0 } else { 0.4 })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(if can_play {
                                    CursorStyle::PointingHand
                                } else {
                                    CursorStyle::Arrow
                                })
                                .when(can_play, |el| el.hover(move |s| s.bg(accent.opacity(0.88))))
                                .tooltip(hover_tooltip(lang.tip_play_start(), Some("⌘↩"), ui))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.enter_play_mode(0, window, cx);
                                    }),
                                )
                                .child(icon_play(14.0, gpui::white())),
                        ),
                );

            // Left vertically-centered creation tool strip (shifts right when order panel is open).
            let tool_strip_left = if self.order_panel_open {
                TOOL_STRIP_LEFT_OPEN
            } else {
                TOOL_STRIP_LEFT_CLOSED
            };
            let weak_tool = cx.entity().downgrade();
            let weak_widgets = cx.entity().downgrade();
            root = root.child(render_tool_strip(
                self.editor.tool,
                self.widgets_popover_open,
                tool_strip_left,
                &self.ui_theme,
                lang,
                move |tool, _window, cx| {
                    let _ = weak_tool.update(cx, |view, cx| {
                        view.set_edit_tool(tool, cx);
                    });
                },
                move |_window, cx| {
                    let _ = weak_widgets.update(cx, |view, cx| {
                        view.active_menu = None;
                        view.signature_popover_open = false;
                        view.template_popover_open = false;
                        view.widgets_popover_open = !view.widgets_popover_open;
                        cx.notify();
                    });
                },
            ));

            // Collapsible left Playback Order panel (`⌘\`) or compact top-left toggle pill.
            if self.order_panel_open {
                self.order_layout.borrow_mut().clear();
                let entity = cx.entity().downgrade();
                let e_close = entity.clone();
                let e_commit_edit = entity.clone();
                let e_add_ch = entity.clone();
                let e_toggle_prog = entity.clone();
                let e_toggle_notes = entity.clone();
                let e_open_notes = entity.clone();
                let e_click_step = entity.clone();
                let e_rename_step = entity.clone();
                let e_revisit_step = entity.clone();
                let e_pick_revisit = entity.clone();
                let e_cancel_revisit = entity.clone();
                let e_remove_step = entity.clone();
                let e_remove_node = entity.clone();
                let e_rename_ch = entity.clone();
                let e_del_ch = entity.clone();
                let e_press_step = entity.clone();
                let e_press_node = entity.clone();
                let e_press_ch = entity;
                let active_edit = self
                    .order_edit
                    .as_ref()
                    .map(|(target, field, _)| (*target, field.clone()));
                let active_notes_step = self.notes.as_ref().map(|n| n.step_index);

                let lang = current_lang(cx);
                root = root.child(render_order_panel(
                    board,
                    &self.editor,
                    self.order_drag.as_ref(),
                    active_edit,
                    active_notes_step,
                    self.revisit_pick_after,
                    order_panel_top,
                    self.order_layout.clone(),
                    &self.ui_theme,
                    lang,
                    OrderPanelCallbacks {
                        on_close: Box::new(move |window, cx| {
                            let _ = e_close.update(cx, |view, cx| {
                                view.toggle_order_panel(window, cx);
                            });
                        }),
                        on_commit_edit: Box::new(move |window, cx| {
                            let _ = e_commit_edit.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                            });
                        }),
                        on_add_chapter: Box::new(move |window, cx| {
                            let _ = e_add_ch.update(cx, |view, cx| {
                                view.add_chapter_from_panel(window, cx);
                            });
                        }),
                        on_toggle_progress: Box::new(move |show, window, cx| {
                            let _ = e_toggle_prog.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.store.set_show_progress(show);
                                cx.notify();
                            });
                        }),
                        on_toggle_notes: Box::new(move |window, cx| {
                            let _ = e_toggle_notes.update(cx, |view, cx| {
                                view.toggle_speaker_notes(window, cx);
                            });
                        }),
                        on_open_step_notes: Box::new(move |step_idx, window, cx| {
                            let _ = e_open_notes.update(cx, |view, cx| {
                                view.open_speaker_notes_at(Some(step_idx), true, true, window, cx);
                            });
                        }),
                        on_click_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_click_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.select_and_focus_step(step_idx, window, cx);
                            });
                        }),
                        on_rename_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_rename_step.update(cx, |view, cx| {
                                view.start_order_edit(OrderEditTarget::Step(step_idx), window, cx);
                            });
                        }),
                        on_revisit_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_revisit_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = None;
                                view.revisit_hover_node = None;
                                if view.revisit_pick_after == Some(step_idx) {
                                    view.revisit_pick_after = None;
                                } else if step_idx > 0 {
                                    view.revisit_pick_after = Some(step_idx);
                                }
                                cx.notify();
                            });
                        }),
                        on_pick_revisit_target: Box::new(move |node_ids, window, cx| {
                            let _ = e_pick_revisit.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                if let Some(after_step) = view.revisit_pick_after {
                                    view.insert_revisit_after(after_step, &node_ids, cx);
                                }
                            });
                        }),
                        on_cancel_revisit_pick: Box::new(move |_window, cx| {
                            let _ = e_cancel_revisit.update(cx, |view, cx| {
                                view.revisit_pick_after = None;
                                view.revisit_hover_node = None;
                                cx.notify();
                            });
                        }),
                        on_remove_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_remove_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                if view.store.remove_step_if_redundant(step_idx) {
                                    let lang = current_lang(cx);
                                    view.show_toast(lang.toast_removed_revisit(), cx);
                                }
                                cx.notify();
                            });
                        }),
                        on_remove_node_in_step: Box::new(move |step_idx, nid, window, cx| {
                            let _ = e_remove_node.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                if view.store.remove_node_from_step(step_idx, nid) {
                                    let lang = current_lang(cx);
                                    view.show_toast(lang.toast_removed_revisit(), cx);
                                }
                                cx.notify();
                            });
                        }),
                        on_rename_chapter: Box::new(move |ch_id, window, cx| {
                            let _ = e_rename_ch.update(cx, |view, cx| {
                                view.start_order_edit(OrderEditTarget::Chapter(ch_id), window, cx);
                            });
                        }),
                        on_delete_chapter: Box::new(move |ch_id, window, cx| {
                            let _ = e_del_ch.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.store.delete_chapter(ch_id);
                                cx.notify();
                            });
                        }),
                        on_press_step: Box::new(move |from_step, label, pos, alt, window, cx| {
                            let _ = e_press_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = Some(OrderDragState {
                                    kind: OrderDragKind::Step { from_step },
                                    label,
                                    start_pos: pos,
                                    current_pos: pos,
                                    started: false,
                                    target: None,
                                    copy_revisit: alt,
                                });
                                cx.notify();
                            });
                        }),
                        on_press_node: Box::new(
                            move |node_id, from_step, label, pos, alt, window, cx| {
                                let _ = e_press_node.update(cx, |view, cx| {
                                    view.commit_order_edit(window, cx);
                                    view.active_menu = None;
                                    view.order_drag = Some(OrderDragState {
                                        kind: OrderDragKind::Node { node_id, from_step },
                                        label,
                                        start_pos: pos,
                                        current_pos: pos,
                                        started: false,
                                        target: None,
                                        copy_revisit: alt,
                                    });
                                    cx.notify();
                                });
                            },
                        ),
                        on_press_chapter: Box::new(move |from_chapter, label, pos, window, cx| {
                            let _ = e_press_ch.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = Some(OrderDragState {
                                    kind: OrderDragKind::Chapter { from_chapter },
                                    label,
                                    start_pos: pos,
                                    current_pos: pos,
                                    started: false,
                                    target: None,
                                    copy_revisit: false,
                                });
                                cx.notify();
                            });
                        }),
                    },
                ));
            } else {
                let lang = current_lang(cx);
                let weak_open = cx.entity().downgrade();
                root = root.child(render_order_toggle_pill(
                    board.steps.len(),
                    order_panel_top,
                    &self.ui_theme,
                    lang,
                    move |window, cx| {
                        let _ = weak_open.update(cx, |view, cx| {
                            view.toggle_order_panel(window, cx);
                        });
                    },
                ));
            }

            // Floating selection toolbar (hidden while dragging, wiring, panning, or menu open).
            if let Some(toolbar) = self.build_floating_toolbar(cam, viewport, cx) {
                root = root.child(toolbar);
            }

            // Minimal non-destructive Start/End trim bar below the selected video card when open.
            if let Some(trim_bar) = self.build_video_trim_bar(cam, viewport, cx) {
                root = root.child(trim_bar);
            }

            // Lightweight floating canvas search bar (`⌘F`, edit mode only).
            if let Some(search_bar) = self.render_search_bar_overlay(viewport, cx) {
                root = root.child(search_bar);
            }

            // Bottom floating Speaker Notes bar (`⌥⌘N`, edit mode only).
            if let Some(notes_bar) = self.render_speaker_notes_bar(viewport, cx) {
                root = root.child(notes_bar);
            }

            // Floating popup / right-click context menu (clamped inside viewport).
            if let Some(menu) = self.active_menu {
                let (anchor, entries) = self.build_active_menu_entries(menu, cx);
                root = root.child(render_popup_menu(anchor, viewport, entries, &self.ui_theme));
            }

            // Floating ghost chip during active playback-order drag.
            if let Some(drag) = &self.order_drag
                && drag.started
            {
                root = root.child(render_order_drag_ghost(drag, &self.ui_theme));
            }

            // Floating crosshair hint pill while picking an earlier card to revisit.
            if self.revisit_pick_after.is_some()
                && let Some(pos) = self.last_pointer_screen
            {
                let lang = current_lang(cx);
                let hover_name = self
                    .revisit_hover_node
                    .and_then(|nid| board.node(nid))
                    .map(|n| n.display_name());
                root = root.child(render_revisit_pick_cursor(
                    pos,
                    hover_name.as_deref(),
                    &self.ui_theme,
                    lang,
                ));
            }
        }

        // 6b. Corner creator signature overlay (live-synced with global Settings + per-board override).
        if let Some(sig_layer) = self.render_signature_overlay(is_playing, viewport, cx) {
            root = root.child(sig_layer);
        }

        // 6c. Centered keyboard-shortcuts cheatsheet overlay (`⌘/` or `帮助 › 快捷键一览`).
        if self.shortcuts_modal_open {
            root = root.child(self.render_shortcuts_overlay(viewport, cx));
        }

        // 6d. Single-file HTML presentation export modal (`⇧⌘E` or `文件 › 导出为 HTML 演示…`).
        if self.export_modal_open {
            root = root.child(self.render_export_html_modal(viewport, cx));
        }

        // 7. Lightweight bottom-center toast notification (e.g. "已撤销" / "已重做").
        if let Some(msg) = &self.toast_message {
            let bottom_offset = if is_playing {
                96.0
            } else if self.notes.is_some() {
                186.0
            } else {
                28.0
            };
            root = root.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(bottom_offset))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded_full()
                            .bg(self.ui_theme.toolbar_dark.opacity(0.94))
                            .border_1()
                            .border_color(self.ui_theme.toolbar_border)
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(gpui::white())
                            .child(msg.clone()),
                    ),
            );
        }

        if !high_zoom_jobs.is_empty() || !self.high_zoom_queue.is_empty() {
            self.sync_high_zoom_jobs(&visible_missing_hz, high_zoom_jobs, cx);
        }

        root
    }
}


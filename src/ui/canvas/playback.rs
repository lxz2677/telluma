//! Playback mode lifecycle, camera focus sync, texture prewarming, and playback actions.

use super::*;

impl CanvasView {
    /// Pre-bake all board cards, free labels, frame titles, and edge labels at `Standard (2x)`
    /// right before entering playback and queue them for immediate GPU `MetalAtlas` upload so
    /// mid-flight card reveals never stall on first-time texture creation.
    pub(super) fn prewarm_standard_textures(&mut self) {
        let board = self.store.board();
        let mut gpu_batch = Vec::with_capacity(
            board.nodes.len() + board.frees.len() + board.edges.len() + self.decoded_images.len(),
        );
        for node in &board.nodes {
            let rotated_img = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                }
                | NodeContent::Video {
                    poster: Some(key), ..
                } => self.decoded_images.get(key).map(|d| &d.image),
                _ => None,
            };
            if let Some(baked) = self.card_cache.get_or_bake_card(
                node,
                RasterTier::Standard,
                &self.template,
                &self.highlight_cache,
                &self.image_dims,
                rotated_img,
            ) && let Some(full) = &baked.full
            {
                gpu_batch.push(full.image.clone());
            }
        }
        for decoded in self.decoded_images.values() {
            gpu_batch.push(decoded.image.clone());
        }
        for free in &board.frees {
            match &free.content {
                FreeContent::Frame { title, style } if !title.is_empty() => {
                    let fs = self.template.frame_style(style);
                    if let Some(tex) = self.card_cache.get_or_bake_label(
                        title,
                        false,
                        13.0,
                        FontWeight::MEDIUM,
                        1.35,
                        fs.label_text,
                        RasterTier::Standard,
                    ) {
                        gpu_batch.push(tex.image.clone());
                    }
                }
                FreeContent::Label { text } if !text.is_empty() => {
                    if let Some(tex) = self.card_cache.get_or_bake_label(
                        text,
                        false,
                        self.template.free_label_size,
                        FontWeight::SEMIBOLD,
                        1.3,
                        self.template.free_label_text,
                        RasterTier::Standard,
                    ) {
                        gpu_batch.push(tex.image.clone());
                    }
                }
                _ => {}
            }
        }
        for edge in &board.edges {
            if !edge.label.is_empty()
                && let Some(tex) = self.card_cache.get_or_bake_label(
                    &edge.label,
                    false,
                    14.0,
                    FontWeight::MEDIUM,
                    1.35,
                    self.template.frame_label_text,
                    RasterTier::Standard,
                )
            {
                gpu_batch.push(tex.image.clone());
            }
        }
        self.pending_gpu_prewarm = gpu_batch;
    }

    pub(super) fn playback_always_hide_cursor(&self, cx: &App) -> bool {
        global_settings(cx).is_some_and(|s| s.read(cx).settings().playback.always_hide_cursor)
    }

    pub(super) fn sync_play_cursor_visibility(&self, window: &Window, cx: &App) {
        let hide = self.play.is_some()
            && !self.shortcuts_modal_open
            && !self.export_modal_open
            && window.is_window_active()
            && self.playback_always_hide_cursor(cx)
            && platform::is_cursor_over_window(window);
        platform::set_cursor_always_hidden(hide);
    }

    pub(super) fn on_keyboard_play_flip(&self, cx: &App) {
        if !self.playback_always_hide_cursor(cx) {
            platform::hide_cursor_until_mouse_moves();
        }
    }

    // =========================================================================
    // Playback lifecycle & controls
    // =========================================================================

    pub(super) fn enter_play_mode(&mut self, start_step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        let Some(player) = PlayerState::start(self.store.board(), start_step) else {
            return;
        };

        // Commit any active inline text edit, stop edit video preview, and cancel any in-progress edit drag cleanly.
        self.close_video_trim_bar();
        self.stop_edit_video_preview();
        self.commit_title_rename(window, cx);
        self.commit_order_edit(window, cx);
        self.commit_inline_edit(window, cx);
        let saved_notes_step = self.notes.as_ref().map(|n| n.step_index);
        self.finish_notes_tx();
        self.finish_presenter_notes_tx();
        self.search = None;
        self.notes = None;
        if self.store.is_editing_transaction() {
            self.store.cancel_edit();
        }
        self.drag = None;
        self.order_drag = None;
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        self.active_menu = None;
        self.template_popover_open = false;
        self.signature_popover_open = false;
        self.shortcuts_modal_open = false;
        self.export_modal_open = false;
        self.snap_guides.clear();
        self.prewarm_standard_textures();

        let now = self.now_secs();
        let saved_edit_camera = self.camera.sample(now);
        let auto_resize_mode = global_settings(cx)
            .map(|s| s.read(cx).settings().playback.auto_resize_mode)
            .unwrap_or_default();
        let resized = match auto_resize_mode {
            crate::model::AutoResizeMode::Off => None,
            crate::model::AutoResizeMode::Landscape16By9 => {
                platform::resize_window_to_max_16_9(window)
            }
            crate::model::AutoResizeMode::Portrait9By16 => {
                platform::resize_window_to_max_9_16(window)
            }
        };
        let viewport = if let Some((w, h)) = resized {
            Size2::new(w as f32, h as f32)
        } else {
            Self::viewport_size2(window)
        };
        let target = player.target_camera(self.store.board(), &self.node_rects_cache, viewport);
        let mut anim = PlayAnimState::new(self.store.board(), &self.node_rects_cache, &player, now);

        window.set_native_titlebar_visibility(false);

        let pointer_near_bottom =
            f32::from(window.mouse_position().y) >= (viewport.h - HUD_TRIGGER_BOTTOM_PX);
        if pointer_near_bottom {
            anim.set_hud_visible(true, now, &self.template.motion);
        }

        self.play = Some(PlayRuntime {
            player,
            anim,
            saved_edit_camera,
            saved_notes_step,
            hud_hovered: false,
            pointer_near_bottom,
            f_down: false,
            f_hold_triggered: false,
            f_hold_task: None,
            hovering_clickable_node: false,
            drag: None,
            hovered_chapter: None,
            active_video_step: None,
            active_videos: Vec::new(),
            video_session_muted: None,
        });
        self.sync_play_cursor_visibility(window, cx);
        self.sync_play_videos(false);

        let duration = saved_edit_camera.recommended_play_duration(
            target,
            viewport,
            self.template.motion.camera_play_secs,
        );
        self.camera.animate_to_viewport(
            target,
            viewport,
            now,
            duration,
            self.template.motion.camera_easing,
        );
        window.focus(&self.focus_handle, cx);
        let auto_open_presenter = global_settings(cx)
            .is_some_and(|s| s.read(cx).settings().playback.auto_open_presenter_if_notes);
        if auto_open_presenter
            && self.store.board().has_any_notes()
            && !platform::is_window_on_mirrored_display(window)
        {
            self.open_presenter_view_with_portrait(Some(viewport.h > viewport.w), window, cx);
        }
        cx.notify();
    }

    pub(super) fn exit_play_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_all_play_videos();
        let Some(play) = self.play.take() else {
            return;
        };
        self.finish_presenter_notes_tx();
        self.close_presenter_window(cx);
        self.sync_autosave(cx);
        platform::set_cursor_always_hidden(false);
        window.set_native_titlebar_visibility(true);

        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        self.camera.animate_to_viewport(
            play.saved_edit_camera,
            viewport,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        if let Some(step_idx) = play.saved_notes_step
            && !self.store.board().steps.is_empty()
        {
            self.open_speaker_notes_at(Some(step_idx), false, false, window, cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Reconcile animation timelines and fly the camera after mutating `PlayerState`.
    pub(super) fn sync_playback(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sync_playback_inner(false, window, cx);
    }

    /// Snap all element visibility/reveal tracks immediately (zero intermediate card/edge animations)
    /// while flying the camera smoothly to the new target (used for direct jumps like long-press `F`
    /// click-jump, `Home`, and `End`).
    pub(super) fn sync_playback_jump(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sync_playback_inner(true, window, cx);
    }

    pub(super) fn sync_playback_inner(
        &mut self,
        instant_elements: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        let motion = self.template.motion;
        let board = self.store.board();

        let Some(play) = &mut self.play else {
            return;
        };
        if instant_elements {
            play.anim
                .snap_to_state(board, &self.node_rects_cache, &play.player);
        } else {
            play.anim
                .sync(board, &self.node_rects_cache, &play.player, now, &motion);
        }
        let target = play
            .player
            .target_camera(board, &self.node_rects_cache, viewport);
        let current = self.camera.sample(now);
        let duration =
            current.recommended_play_duration(target, viewport, motion.camera_play_secs);
        self.camera
            .animate_to_viewport(target, viewport, now, duration, motion.camera_easing);
        self.sync_play_videos(instant_elements);
        self.sync_presenter_window(false, cx);
        cx.notify();
    }

    /// Synchronize active play-mode `VideoPlayer` instances strictly to `NodeContent::Video` cards
    /// in the current playback step (never in overview, preview-all, or ending overview).
    pub(super) fn sync_play_videos(&mut self, instant_start: bool) {
        let Some(desired_step) = self.play.as_ref().map(|play| {
            if play.player.overview || play.player.preview_all || play.player.ending_overview {
                None
            } else {
                Some(play.player.step)
            }
        }) else {
            return;
        };
        if self
            .play
            .as_ref()
            .is_some_and(|play| play.active_video_step == desired_step)
        {
            return;
        }

        // Drop previous step's players and release their GPU frame textures cleanly,
        // preserving `play.video_session_muted` across steps within this playback session.
        let session_muted = self.play.as_ref().and_then(|play| play.video_session_muted);
        self.stop_all_play_videos();
        let now = self.now_secs();
        let step_videos: Vec<(NodeId, String, bool, bool, f32, u32, u32)> = desired_step
            .and_then(|step_idx| self.store.board().steps.get(step_idx))
            .map(|step_nodes| {
                step_nodes
                    .iter()
                    .filter_map(|&nid| {
                        let node = self.store.board().node(nid)?;
                        let NodeContent::Video {
                            asset: Some(key),
                            playback,
                            speed,
                            trim_start_ms,
                            trim_end_ms,
                            muted,
                            ..
                        } = &node.content
                        else {
                            return None;
                        };
                        Some((
                            nid,
                            key.clone(),
                            *playback == VideoPlayback::Loop,
                            session_muted.unwrap_or(*muted),
                            speed.rate(),
                            *trim_start_ms,
                            *trim_end_ms,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut next_videos = Vec::with_capacity(step_videos.len());
        for (nid, key, looped, effective_muted, rate, trim_start_ms, trim_end_ms) in step_videos {
            let Some(temp_path) = self.ensure_video_temp_file(&key) else {
                continue;
            };
            let Ok(mut player) =
                platform::VideoPlayer::from_file(&temp_path, looped, effective_muted)
            else {
                continue;
            };
            player.set_rate(rate);
            player.set_trim(trim_start_ms, trim_end_ms);
            // Populate the trimmed start frame immediately so the 200ms fade-in lead-in shows the
            // actual start frame instead of flashing the 95% end-frame poster.
            let (latest_frame, frame_w, frame_h) = match player.first_frame() {
                Some(img) => {
                    let sz = img.size(0);
                    (Some(img), sz.width.0.max(1) as u32, sz.height.0.max(1) as u32)
                }
                None => (None, 0, 0),
            };
            let start_at_secs = if instant_start {
                player.play_from_start();
                None
            } else {
                // Brief 200ms lead-in on normal reveal so card fade-in doesn't eat frame 0.
                Some(now + 0.20)
            };
            next_videos.push(ActiveVideoInstance {
                node_id: nid,
                player,
                start_at_secs,
                latest_frame,
                frame_w,
                frame_h,
            });
        }

        if let Some(play) = &mut self.play {
            play.active_video_step = desired_step;
            play.active_videos = next_videos;
        }
    }

    /// Replay all video card(s) in the current playback step from frame 0 (`R`).
    pub(super) fn replay_active_play_videos(&mut self, cx: &mut Context<Self>) {
        let Some(play) = &mut self.play else {
            return;
        };
        if play.player.overview
            || play.player.preview_all
            || play.player.ending_overview
            || play.active_videos.is_empty()
        {
            return;
        }
        for inst in &mut play.active_videos {
            inst.start_at_secs = None;
            inst.player.play_from_start();
        }
        cx.notify();
    }

    /// Toggle pause / resume across all video card(s) in the current playback step (`K`).
    pub(super) fn toggle_pause_active_play_videos(&mut self, cx: &mut Context<Self>) {
        let Some(play) = &mut self.play else {
            return;
        };
        if play.player.overview
            || play.player.preview_all
            || play.player.ending_overview
            || play.active_videos.is_empty()
        {
            return;
        }
        let any_running = play.active_videos.iter().any(|v| {
            v.start_at_secs.is_some() || (!v.player.is_paused() && !v.player.has_ended())
        });
        for inst in &mut play.active_videos {
            inst.start_at_secs = None;
            inst.player.set_paused(any_running);
        }
        cx.notify();
    }

    /// Toggle temporary session mute on active playback video(s) (`M`) without mutating `Board`.
    pub(super) fn toggle_mute_active_play_videos(&mut self, cx: &mut Context<Self>) {
        let Some(play) = &mut self.play else {
            return;
        };
        if play.player.overview
            || play.player.preview_all
            || play.player.ending_overview
            || play.active_videos.is_empty()
        {
            return;
        }
        let all_muted = play.active_videos.iter().all(|v| v.player.is_muted());
        let next_muted = !all_muted;
        play.video_session_muted = Some(next_muted);
        for inst in &mut play.active_videos {
            inst.player.set_muted(next_muted);
        }
        cx.notify();
    }

    pub(super) fn on_play_video_replay(
        &mut self,
        _: &PlayVideoReplay,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replay_active_play_videos(cx);
    }

    pub(super) fn on_play_video_toggle_pause(
        &mut self,
        _: &PlayVideoTogglePause,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_pause_active_play_videos(cx);
    }

    pub(super) fn on_play_video_toggle_mute(
        &mut self,
        _: &PlayVideoToggleMute,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_mute_active_play_videos(cx);
    }

    pub(super) fn refresh_hud_visibility(&mut self, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let motion = self.template.motion;
        if let Some(play) = &mut self.play {
            let should_show = play.hud_hovered || play.pointer_near_bottom;
            if play.anim.hud_visible() != should_show {
                play.anim.set_hud_visible(should_show, now, &motion);
                cx.notify();
            }
        }
    }

    pub(super) fn hit_test_play_node(&self, screen_pos: Point<Pixels>) -> Option<NodeId> {
        let play = self.play.as_ref()?;
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        let board = self.store.board();

        for node in board.nodes.iter().rev() {
            let clickable =
                play.player.preview_all || play.player.is_node_revealed(board, node.id);
            if clickable
                && let Some(&rect) = self.node_rects_cache.get(&node.id)
                && crate::engine::point_in_rotated_rect(world, rect, node.rotation)
            {
                return Some(node.id);
            }
        }
        None
    }

    pub(super) fn on_play_from_start(
        &mut self,
        _: &PlayFromStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enter_play_mode(0, window, cx);
    }

    pub(super) fn on_play_from_selected(
        &mut self,
        _: &PlayFromSelected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board = self.store.board();
        let start_step = self
            .editor
            .selected_nodes()
            .into_iter()
            .filter_map(|nid| board.rank(nid))
            .min()
            .unwrap_or(0);
        self.enter_play_mode(start_step, window, cx);
    }

    pub(super) fn on_play_next(&mut self, _: &PlayNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.next(self.store.board());
            self.on_keyboard_play_flip(cx);
            self.sync_playback(window, cx);
        }
    }

    pub(super) fn on_play_prev(&mut self, _: &PlayPrev, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play
            && play.player.can_prev()
        {
            play.player.prev();
            self.on_keyboard_play_flip(cx);
            self.sync_playback(window, cx);
        }
    }

    pub(super) fn play_zoom_by_step(
        &mut self,
        factor: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(play) = &mut self.play else {
            return;
        };
        play.player.enter_free_camera();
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

    pub(super) fn reset_play_camera(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        let motion = self.template.motion;
        let board = self.store.board();
        let Some(play) = &mut self.play else {
            return;
        };
        play.player.reset_free_camera();
        let target = play
            .player
            .target_camera(board, &self.node_rects_cache, viewport);
        let current = self.camera.sample(now);
        let duration =
            current.recommended_play_duration(target, viewport, motion.camera_play_secs);
        self.camera
            .animate_to_viewport(target, viewport, now, duration, motion.camera_easing);
        self.sync_presenter_window(false, cx);
        cx.notify();
    }

    pub(super) fn jump_to_play_step(
        &mut self,
        step: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let jumped = self
            .play
            .as_mut()
            .is_some_and(|p| p.player.jump_to_step(self.store.board(), step));
        if jumped {
            self.sync_playback_jump(window, cx);
        }
    }

    pub(super) fn on_play_zoom_in(
        &mut self,
        _: &PlayZoomIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.play_zoom_by_step(1.25, window, cx);
    }

    pub(super) fn on_play_zoom_out(
        &mut self,
        _: &PlayZoomOut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.play_zoom_by_step(0.8, window, cx);
    }

    pub(super) fn on_play_reset_camera(
        &mut self,
        _: &PlayResetCamera,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_play_camera(window, cx);
    }

    pub(super) fn on_play_home(&mut self, _: &PlayHome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_home();
            self.on_keyboard_play_flip(cx);
            self.sync_playback_jump(window, cx);
        }
    }

    pub(super) fn on_play_end(&mut self, _: &PlayEnd, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_end(self.store.board());
            self.on_keyboard_play_flip(cx);
            self.sync_playback_jump(window, cx);
        }
    }

    pub(super) fn on_play_escape(&mut self, _: &PlayEscape, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_modal_open {
            self.export_modal_open = false;
            self.sync_play_cursor_visibility(window, cx);
            cx.notify();
            return;
        }
        if self.shortcuts_modal_open {
            self.shortcuts_modal_open = false;
            self.sync_play_cursor_visibility(window, cx);
            cx.notify();
            return;
        }
        let outcome = self.play.as_mut().map(|p| p.player.escape());
        match outcome {
            Some(EscapeOutcome::Handled) => self.sync_playback(window, cx),
            Some(EscapeOutcome::ExitPlayMode) => self.exit_play_mode(window, cx),
            None => {}
        }
    }

    // =========================================================================
    // Independent Presenter Window (`Step C2`) — live bidirectional sync
    // =========================================================================

    pub(super) fn build_presenter_snapshot(&mut self) -> Arc<PresenterBoardSnapshot> {
        let board = self.store.board().clone();
        let mut baked_cards = HashMap::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let rotated_img = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                }
                | NodeContent::Video {
                    poster: Some(key), ..
                } => self.decoded_images.get(key).map(|d| &d.image),
                _ => None,
            };
            if let Some(baked) = self
                .card_cache
                .get_or_bake_card(
                    node,
                    RasterTier::Standard,
                    &self.template,
                    &self.highlight_cache,
                    &self.image_dims,
                    rotated_img,
                )
                .cloned()
            {
                baked_cards.insert(node.id, baked);
            }
        }
        let decoded_images = self
            .decoded_images
            .iter()
            .map(|(k, v)| (k.clone(), (v.image.clone(), v.pixel_w, v.pixel_h)))
            .collect();
        Arc::new(PresenterBoardSnapshot {
            board,
            node_rects: self.node_rects_cache.clone(),
            edge_geos: self.edge_cache.clone(),
            baked_cards,
            decoded_images,
            template: self.template.clone(),
            stage_portrait: self.presenter_stage_portrait,
        })
    }

    pub(super) fn open_presenter_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_presenter_view_inner(None, false, window, cx);
    }

    pub(super) fn open_presenter_view_with_portrait(
        &mut self,
        stage_portrait_override: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_presenter_view_inner(stage_portrait_override, false, window, cx);
    }

    pub(super) fn open_presenter_for_note_editing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_presenter_view_inner(None, true, window, cx);
    }

    fn open_presenter_view_inner(
        &mut self,
        stage_portrait_override: Option<bool>,
        start_editing_notes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self.play.as_ref().map(|p| p.player.clone()) else {
            return;
        };
        if let Some(existing) = self.presenter_window {
            let host_is_fullscreen = window.is_fullscreen();
            let host_display_id = window.display(cx).map(|d| d.id());
            let still_open = existing
                .update(cx, |presenter, win, cx| {
                    presenter.sync_host_display_state(host_is_fullscreen, host_display_id, win, cx);
                    if start_editing_notes {
                        if !presenter.enter_note_editing(win, cx) {
                            win.activate_window();
                        }
                    } else {
                        presenter.order_front_without_activating(win);
                    }
                })
                .is_ok();
            if still_open {
                return;
            }
            self.presenter_window = None;
        }

        if self.presenter_open_task.is_some() {
            return;
        }

        let Some(host_window) = window.window_handle().downcast::<CanvasView>() else {
            return;
        };
        let host_display_id = window.display(cx).map(|d| d.id());
        let host_is_fullscreen = window.is_fullscreen();
        let vp = Self::viewport_size2(window);
        self.presenter_stage_portrait = stage_portrait_override.unwrap_or(vp.h > vp.w);
        let snapshot = self.build_presenter_snapshot();
        let board_title = self.doc_session.display_title_for(current_lang(cx));

        self.presenter_open_task = Some(cx.spawn(async move |this, cx| {
            let open_task = cx.update(|cx| {
                let still_playing = this
                    .read_with(cx, |view, _| view.play.is_some())
                    .unwrap_or(false);
                if !still_playing {
                    return None;
                }
                Some(open_presenter_window(
                    host_window,
                    host_display_id,
                    host_is_fullscreen,
                    snapshot,
                    player,
                    board_title,
                    start_editing_notes,
                    cx,
                ))
            });
            let Some(open_task) = open_task else {
                let _ = this.update(cx, |view, _| {
                    view.presenter_open_task = None;
                });
                return;
            };
            let Ok(handle) = open_task.await else {
                let _ = this.update(cx, |view, _| {
                    view.presenter_open_task = None;
                });
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.presenter_open_task = None;
                if view.play.is_none() {
                    let _ = handle.update(cx, |presenter, win, _| {
                        presenter.mark_closed();
                        win.remove_window();
                    });
                    return;
                }
                view.presenter_window = Some(handle);
                cx.notify();
            });
        }));
    }

    pub(super) fn close_presenter_window(&mut self, cx: &mut Context<Self>) {
        self.presenter_open_task = None;
        if let Some(handle) = self.presenter_window.take() {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |presenter, win, cx| {
                    presenter.mark_closed();
                    presenter.flush_note_editor(cx);
                    presenter.save_compact_size_if_needed(win, cx);
                    win.remove_window();
                });
            });
            self.finish_presenter_notes_tx();
            self.sync_autosave(cx);
            cx.notify();
        }
    }

    pub(super) fn sync_presenter_host_display_state(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.presenter_window else {
            return;
        };
        let host_is_fullscreen = window.is_fullscreen();
        let host_display_id = window.display(cx).map(|d| d.id());
        let weak_self = cx.entity().downgrade();
        cx.defer(move |cx| {
            if handle
                .update(cx, |presenter, win, cx| {
                    presenter.sync_host_display_state(host_is_fullscreen, host_display_id, win, cx);
                })
                .is_err()
            {
                let _ = weak_self.update(cx, |this, cx| {
                    this.presenter_window = None;
                    cx.notify();
                });
            }
        });
    }

    pub(super) fn sync_presenter_window(&mut self, refresh_snapshot: bool, cx: &mut Context<Self>) {
        let (Some(handle), Some(play)) = (self.presenter_window, &self.play) else {
            return;
        };
        let player = play.player.clone();
        let board_title = self.doc_session.display_title_for(current_lang(cx));
        let snapshot = refresh_snapshot.then(|| self.build_presenter_snapshot());
        let weak_self = cx.entity().downgrade();
        cx.defer(move |cx| {
            if handle
                .update(cx, |presenter, win, cx| {
                    presenter.sync_from_host(player, snapshot, board_title, win, cx);
                })
                .is_err()
            {
                let _ = weak_self.update(cx, |this, cx| {
                    this.presenter_window = None;
                    cx.notify();
                });
            }
        });
    }

    pub(super) fn on_toggle_presenter_view(
        &mut self,
        _: &TogglePresenterView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            if self.presenter_window.is_some() {
                self.close_presenter_window(cx);
            } else {
                self.open_presenter_view(window, cx);
            }
        } else if !self.store.board().steps.is_empty() {
            self.enter_play_mode(0, window, cx);
            if self.play.is_some() && self.presenter_window.is_none() {
                self.open_presenter_view(window, cx);
            }
        }
    }

    /// Invoked when the user closes the linked Presenter window directly (red button, `⌘W`, or `P`).
    pub fn on_presenter_window_closed(&mut self, cx: &mut Context<Self>) {
        self.finish_presenter_notes_tx();
        self.sync_autosave(cx);
        if self.presenter_window.take().is_some() {
            cx.notify();
        }
    }

    /// Execute a live playback navigation or note-editing command originating from the linked Presenter window.
    pub fn handle_presenter_command(
        &mut self,
        cmd: PresenterCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            PresenterCommand::SetStepNote { step_index, text } => {
                let canonical = if text.trim().is_empty() {
                    ""
                } else {
                    text.as_str()
                };
                if self.store.board().step_note(step_index) != canonical {
                    let prev_rev = self.store.revision();
                    if !self.presenter_notes_tx {
                        self.store.begin_edit();
                        self.presenter_notes_tx = true;
                    }
                    self.store.set_step_note(step_index, text);
                    // Speaker notes do not alter card/edge geometry or GPU textures; keep derived
                    // caches aligned so live typing in PresenterWindow triggers zero canvas rebuilds.
                    if self.caches_rev == prev_rev {
                        self.caches_rev = self.store.revision();
                    }
                    if self.play.is_none() && self.notes.is_some() {
                        self.refresh_notes_after_board_change(window, cx);
                    }
                }
                self.sync_autosave(cx);
                return;
            }
            PresenterCommand::CommitStepNote => {
                self.finish_presenter_notes_tx();
                self.sync_autosave(cx);
                cx.notify();
                return;
            }
            _ => {}
        }

        if self.play.is_none() {
            return;
        }
        match cmd {
            PresenterCommand::Next => {
                if let Some(play) = &mut self.play {
                    play.player.next(self.store.board());
                }
                self.sync_playback(window, cx);
            }
            PresenterCommand::Prev => {
                if let Some(play) = &mut self.play
                    && play.player.can_prev()
                {
                    play.player.prev();
                    self.sync_playback(window, cx);
                }
            }
            PresenterCommand::ToggleOverview => {
                if let Some(play) = &mut self.play {
                    play.player.toggle_overview();
                }
                self.sync_playback(window, cx);
            }
            PresenterCommand::Home => {
                if let Some(play) = &mut self.play {
                    play.player.go_home();
                }
                self.sync_playback_jump(window, cx);
            }
            PresenterCommand::End => {
                if let Some(play) = &mut self.play {
                    play.player.go_end(self.store.board());
                }
                self.sync_playback_jump(window, cx);
            }
            PresenterCommand::Escape => {
                let outcome = self.play.as_mut().map(|p| p.player.escape());
                match outcome {
                    Some(EscapeOutcome::Handled) => self.sync_playback(window, cx),
                    Some(EscapeOutcome::ExitPlayMode) => self.exit_play_mode(window, cx),
                    None => {}
                }
            }
            PresenterCommand::ReplayVideo => self.replay_active_play_videos(cx),
            PresenterCommand::ToggleVideoPause => self.toggle_pause_active_play_videos(cx),
            PresenterCommand::ToggleVideoMute => self.toggle_mute_active_play_videos(cx),
            PresenterCommand::SetStepNote { .. } | PresenterCommand::CommitStepNote => {}
        }
    }
}

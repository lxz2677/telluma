//! Document persistence, autosave, external-reload detection, clipboard/image import, and file dialogs.

use super::*;

impl CanvasView {
    /// Flush any unsaved edits before closing the window (or discard untouched untitled drafts).
    pub fn flush_before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_video_trim_bar();
        self.video_poster_gen.clear();
        self.stop_edit_video_preview();
        self.stop_all_play_videos();
        platform::set_cursor_always_hidden(false);
        self.close_presenter_window(cx);
        self.commit_title_rename(window, cx);
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self._autosave_timer = None;
        self.clear_high_zoom_jobs();

        if self.doc_session.should_discard_on_close() {
            if self.doc_session.written_to_disk {
                let _ = std::fs::remove_file(&self.doc_session.path);
            }
            return;
        }
        let rev = self.store.revision();
        if self.doc_session.is_dirty(rev) {
            let current_disk = read_disk_fingerprint(&self.doc_session.path);
            if self.doc_session.check_external_change(rev, current_disk)
                != ExternalChangeStatus::ConflictDirty
            {
                let _ = self.persist_to_current_path(rev, cx);
            }
        } else if self.doc_session.written_to_disk {
            self.record_session_in_settings(cx);
        }
    }

    /// Detect external modifications to this window's backing `.telluma` file (e.g. from Telluma MCP)
    /// and reload cleanly as an undoable `⌘Z` step when there are no unsaved local edits.
    pub fn reload_if_changed_on_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.inline_edit.is_some()
            || self.title_rename_field.is_some()
            || self.order_edit.is_some()
            || self.notes.as_ref().is_some_and(|n| n.editing_tx)
            || self.drag.is_some()
            || self.order_drag.is_some()
            || self.video_trim_drag.is_some()
        {
            return false;
        }
        let rev = self.store.revision();
        let current_disk = read_disk_fingerprint(&self.doc_session.path);
        match self.doc_session.check_external_change(rev, current_disk) {
            ExternalChangeStatus::Unchanged => false,
            ExternalChangeStatus::ConflictDirty => {
                self._autosave_timer = None;
                self.last_autosave_scheduled_rev = rev;
                self.show_toast(current_lang(cx).toast_external_conflict(), cx);
                false
            }
            ExternalChangeStatus::ReloadClean => {
                let Ok(archive) = load_archive(&self.doc_session.path) else {
                    return false;
                };
                self.doc_session.refresh_disk_fingerprint();
                let template_changed = archive.board.template != self.store.board().template;
                if !self.store.replace_board_undoable(archive.board) {
                    return false;
                }
                if self.play.is_some() {
                    self.exit_play_mode(window, cx);
                }
                self.close_video_trim_bar();
                self.invalidate_video_poster_generations();
                self.stop_edit_video_preview();
                self.active_menu = None;
                self.snap_guides.clear();
                self.save_generation.fetch_add(1, Ordering::SeqCst);
                self._autosave_timer = None;
                self._autosave_write_task = None;
                self.autosave_in_flight = false;
                self.clear_high_zoom_jobs();
                self.dirty_since = None;
                self.assets.merge_from(&archive.assets);
                self.sync_decoded_images(cx);
                self.editor.clear_selection();
                if template_changed {
                    self.template =
                        Template::resolve(self.store.board().template, self.ui_theme.mode);
                    self.dot_tile = build_dot_grid_tile(self.template.dot_color);
                    self.card_cache.clear(window);
                }
                self.ensure_caches(window, cx);
                self.refresh_notes_after_board_change(window, cx);
                let new_rev = self.store.revision();
                self.doc_session.mark_saved(new_rev);
                self.last_autosave_scheduled_rev = new_rev;
                self.record_session_in_settings(cx);
                self.show_toast(current_lang(cx).toast_reloaded_external(), cx);
                cx.notify();
                true
            }
        }
    }

    /// Current display title for the window titlebar.
    pub fn window_title(&self) -> String {
        self.doc_session.display_title()
    }

    /// Backing `.telluma` file path when this canvas is tied to a saved document.
    pub fn document_path(&self) -> Option<&std::path::Path> {
        self.doc_session
            .written_to_disk
            .then_some(self.doc_session.path.as_path())
    }

    /// Mark this window's document as discarded so closing it won't flush deleted draft bytes back to disk.
    pub fn discard_without_saving(&mut self) {
        self.save_generation.fetch_add(1, Ordering::SeqCst);
        self._autosave_timer = None;
        self._autosave_write_task = None;
        self.autosave_in_flight = false;
        self.clear_high_zoom_jobs();
        self.dirty_since = None;
        self.doc_session.is_draft = true;
        self.doc_session.ever_modified = false;
        self.doc_session.written_to_disk = false;
    }

    pub(super) fn record_session_in_settings(&self, cx: &mut Context<Self>) {
        let Some(store) = global_settings(cx) else {
            return;
        };
        let path = self.doc_session.path.clone();
        let is_draft = self.doc_session.is_draft;
        let draft_label = self.doc_session.draft_label.clone();
        let name = self.doc_session.display_title();
        let steps = self.store.board().steps.len();
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                if is_draft {
                    cfg.record_draft(path, draft_label, steps);
                } else {
                    cfg.record_recent_file(path, name, steps);
                }
            });
        });
    }

    pub(super) fn persist_to_current_path(
        &mut self,
        rev: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::engine::StorageError> {
        // Supersede any queued background autosave and serialize against an in-flight write so
        // explicit `⌘S` / window-close saves are always synchronous, atomic, and newest on disk.
        self.save_generation.fetch_add(1, Ordering::SeqCst);
        self._autosave_timer = None;
        self._autosave_write_task = None;
        self.autosave_in_flight = false;

        {
            let _guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
            // Always persist a canonical Light-mode archive thumbnail regardless of transient Dark editing mode.
            let thumb_template = Template::resolve(self.store.board().template, ThemeMode::Light);
            let thumb = render_board_thumbnail_png(
                self.store.board(),
                &self.node_rects_cache,
                &self.edge_cache,
                &self.assets,
                &thumb_template,
            );
            save_archive(
                &self.doc_session.path,
                self.store.board(),
                &self.assets,
                thumb.as_deref(),
            )?;
        }
        self.doc_session.mark_saved(rev);
        self.dirty_since = None;
        self.last_autosave_scheduled_rev = rev;
        self.record_session_in_settings(cx);
        Ok(())
    }

    pub(super) fn try_background_autosave(&mut self, rev: u64, cx: &mut Context<Self>) {
        if self.autosave_in_flight {
            return;
        }
        let current_disk = read_disk_fingerprint(&self.doc_session.path);
        if self.doc_session.check_external_change(rev, current_disk)
            == ExternalChangeStatus::ConflictDirty
        {
            self._autosave_timer = None;
            self.last_autosave_scheduled_rev = rev;
            self.show_toast(current_lang(cx).toast_external_conflict(), cx);
            return;
        }

        // Snapshot board & zero-copy `Arc<[u8]>` assets, then render thumbnail + write ZIP off-thread.
        let path = self.doc_session.path.clone();
        let board = self.store.board().clone();
        let assets = self.assets.clone();
        let node_rects = self.node_rects_cache.clone();
        let edges = self.edge_cache.clone();
        let save_lock = self.save_lock.clone();
        let save_generation = self.save_generation.clone();
        let expected_gen = save_generation.load(Ordering::SeqCst);

        self.autosave_in_flight = true;
        self.last_autosave_scheduled_rev = rev;

        let path_for_write = path.clone();
        self._autosave_write_task = Some(cx.spawn(async move |this, cx| {
            let write_res = cx
                .background_executor()
                .spawn(async move {
                    let _guard = save_lock.lock().unwrap_or_else(|e| e.into_inner());
                    if save_generation.load(Ordering::SeqCst) != expected_gen {
                        return Ok(false);
                    }
                    let thumb_template = Template::resolve(board.template, ThemeMode::Light);
                    let thumb = render_board_thumbnail_png(
                        &board,
                        &node_rects,
                        &edges,
                        &assets,
                        &thumb_template,
                    );
                    save_archive(&path_for_write, &board, &assets, thumb.as_deref())?;
                    Ok::<bool, crate::engine::StorageError>(true)
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.autosave_in_flight = false;
                view._autosave_write_task = None;
                let still_current = view.save_generation.load(Ordering::SeqCst) == expected_gen
                    && view.doc_session.path == path;
                match write_res {
                    Ok(true) if still_current => {
                        view.doc_session.mark_saved(rev);
                        if !view.doc_session.is_dirty(view.store.revision()) {
                            view.dirty_since = None;
                        }
                        view.record_session_in_settings(cx);
                    }
                    Ok(_) => {}
                    Err(err) if still_current => {
                        let lang = current_lang(cx);
                        view.show_toast(lang.toast_autosave_failed(&err.to_string()), cx);
                    }
                    Err(_) => {}
                }
                // If further edits arrived while this write was in flight, schedule the next save.
                if view.doc_session.is_dirty(view.store.revision()) {
                    view.sync_autosave(cx);
                }
            });
        }));
    }

    /// Keep the 1s debounce / 10s max-latency autosave loop in sync with `BoardStore::revision()`.
    pub(super) fn sync_autosave(&mut self, cx: &mut Context<Self>) {
        let rev = self.store.revision();
        if !self.doc_session.is_dirty(rev) || self.store.is_editing_transaction() {
            return;
        }
        self.doc_session.ever_modified = true;
        let now = Instant::now();
        let dirty_start = *self.dirty_since.get_or_insert(now);

        if self.autosave_in_flight {
            return;
        }

        if now.duration_since(dirty_start).as_secs_f64() >= AUTOSAVE_MAX_DELAY_SECS {
            self._autosave_timer = None;
            self.try_background_autosave(rev, cx);
            return;
        }

        if self.last_autosave_scheduled_rev != rev {
            self.last_autosave_scheduled_rev = rev;
            self._autosave_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(AUTOSAVE_DEBOUNCE_SECS))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    if view.store.is_editing_transaction() || view.autosave_in_flight {
                        return;
                    }
                    let current_rev = view.store.revision();
                    if view.doc_session.is_dirty(current_rev) {
                        view.try_background_autosave(current_rev, cx);
                    }
                });
            }));
        }
    }

    /// Replace the active board, assets, and session in this window cleanly (used by `⌘N` / `⌘O`).
    pub(super) fn load_board_into_view(
        &mut self,
        board: Board,
        assets: AssetStore,
        mut session: DocumentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            self.exit_play_mode(window, cx);
        }
        self.close_video_trim_bar();
        self.video_poster_gen.clear();
        self.stop_edit_video_preview();
        self.clear_video_temp_files();
        self.inline_edit = None;
        self.search = None;
        self.notes = None;
        self.active_menu = None;
        self.drag = None;
        self.order_drag = None;
        self.snap_guides.clear();
        self.save_generation.fetch_add(1, Ordering::SeqCst);
        self._autosave_timer = None;
        self._autosave_write_task = None;
        self.autosave_in_flight = false;
        self.clear_high_zoom_jobs();
        self.dirty_since = None;

        self.template = Template::resolve(board.template, self.ui_theme.mode);
        self.last_theme_mode = self.template.mode;
        let old_dot_tile = std::mem::replace(
            &mut self.dot_tile,
            build_dot_grid_tile(self.template.dot_color),
        );
        let _ = window.drop_image(old_dot_tile);
        self.pending_gpu_prewarm.clear();
        self.store = BoardStore::new(board);
        self.assets = assets;
        for (_, decoded) in self.decoded_images.drain() {
            let _ = window.drop_image(decoded.image);
        }
        self.image_dims.clear();
        self.sync_decoded_images(cx);
        self.editor = EditorState::new();
        self.card_cache.clear(window);
        self.highlight_cache = build_highlight_cache(self.store.board());
        self.node_rects_cache = self.card_cache.node_rects(
            self.store.board(),
            &self.template,
            &self.highlight_cache,
            &self.image_dims,
        );
        self.edge_cache = compute_edges(self.store.board(), &self.node_rects_cache);
        self.caches_rev = self.store.revision();
        session.saved_revision = self.caches_rev;
        self.last_autosave_scheduled_rev = self.caches_rev;
        self.doc_session = session;

        let lang = current_lang(cx);
        let viewport = Self::viewport_size2(window);
        let fit = self.compute_fit_camera(viewport);
        self.camera.snap_to(fit);
        window.set_window_title(&self.doc_session.display_title_for(lang));
        cx.notify();
    }

    pub(super) fn flush_current_before_switch(&mut self, cx: &mut Context<Self>) {
        self.finish_notes_tx();
        self.finish_presenter_notes_tx();
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self._autosave_timer = None;
        let rev = self.store.revision();
        if self.doc_session.ever_modified && self.doc_session.is_dirty(rev) {
            let current_disk = read_disk_fingerprint(&self.doc_session.path);
            if self.doc_session.check_external_change(rev, current_disk)
                != ExternalChangeStatus::ConflictDirty
            {
                let _ = self.persist_to_current_path(rev, cx);
            }
        } else if self.doc_session.should_discard_on_close() && self.doc_session.written_to_disk {
            let _ = std::fs::remove_file(&self.doc_session.path);
        }
    }

    pub(super) fn on_new_board(&mut self, _: &NewBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        self.flush_current_before_switch(cx);
        let board = Board::empty(TemplateId::Beige);
        let session = DocumentSession::new_draft(0, None);
        self.load_board_into_view(board, AssetStore::new(), session, window, cx);
        let lang = current_lang(cx);
        self.show_toast(lang.toast_new_empty_board(), cx);
    }

    pub(super) fn on_open_board(&mut self, _: &OpenBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_open_board().into()),
        });
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let load_result = load_archive(&path);
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |view, cx| match load_result {
                    Ok(archive) => {
                        let lang = current_lang(cx);
                        view.flush_current_before_switch(cx);
                        let session = if is_draft_path(&path) {
                            let label = global_settings(cx)
                                .and_then(|s| s.read(cx).settings().draft_label_for(&path));
                            DocumentSession::open_existing_draft(path, label, 0)
                        } else {
                            DocumentSession::from_file(path, 0)
                        };
                        let title = session.display_title_for(lang);
                        view.load_board_into_view(
                            archive.board,
                            archive.assets,
                            session,
                            window,
                            cx,
                        );
                        view.record_session_in_settings(cx);
                        view.show_toast(lang.toast_opened(&title), cx);
                    }
                    Err(err) => {
                        view.show_toast(err.to_string(), cx);
                    }
                });
            });
        }));
    }

    pub(super) fn on_save_board(&mut self, _: &SaveBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        if self.doc_session.is_draft {
            self.prompt_save_as(window, cx);
            return;
        }
        let lang = current_lang(cx);
        let rev = self.store.revision();
        match self.persist_to_current_path(rev, cx) {
            Ok(()) => self.show_toast(lang.toast_saved(), cx),
            Err(err) => self.show_toast(lang.toast_save_failed(&err.to_string()), cx),
        }
    }

    pub(super) fn on_export_html(&mut self, _: &ExportHtml, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_title_rename(window, cx);
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        if self.store.board().steps.is_empty() {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_export_empty(), cx);
            return;
        }
        self.active_menu = None;
        self.template_popover_open = false;
        self.signature_popover_open = false;
        self.shortcuts_modal_open = false;
        let has_sig = self.has_configured_signature(cx);
        self.export_include_signature = has_sig && self.store.board().signature.visible;
        self.export_include_notes = self.store.board().has_any_notes();
        self.export_modal_open = true;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();
    }

    pub(super) fn perform_export_html(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.export_modal_open = false;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();

        let lang = current_lang(cx);
        let include_signature = self.has_configured_signature(cx) && self.export_include_signature;
        let include_notes = self.store.board().has_any_notes() && self.export_include_notes;
        let open_in_browser = self.export_open_in_browser;
        let start_dir = if !self.doc_session.is_draft {
            self.doc_session
                .path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(default_documents_dir)
        } else {
            default_documents_dir()
        };
        let display_title = self.doc_session.display_title_for(lang);
        let suggested = suggested_html_filename_for(&display_title, lang);
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let window_handle = window.window_handle();

        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else {
                return;
            };
            let target_path = ensure_html_extension(&chosen);
            let _ = window_handle.update(cx, |_, _window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    let signature = global_settings(cx)
                        .map(|s| s.read(cx).settings().signature.clone());
                    let rgba: Rgba = view.ui_theme.accent.into();
                    let accent_css = format!(
                        "#{:02X}{:02X}{:02X}",
                        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    );
                    let options = HtmlExportOptions {
                        title: display_title.clone(),
                        include_signature,
                        signature,
                        image_dims: view.image_dims.clone(),
                        accent_css,
                        lang,
                        theme_mode: None,
                        include_notes,
                    };
                    match write_board_html(&target_path, view.store.board(), &view.assets, &options)
                    {
                        Ok(()) => {
                            let file_name = target_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or_else(|| lang.export_fallback_filename());
                            view.show_toast(lang.toast_exported(file_name), cx);
                            if open_in_browser {
                                platform::open_file_in_browser(&target_path);
                            }
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_export_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
    }

    pub(super) fn on_save_board_as(&mut self, _: &SaveBoardAs, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self.prompt_save_as(window, cx);
    }

    pub(super) fn prompt_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let start_dir = if !self.doc_session.is_draft {
            self.doc_session
                .path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(default_documents_dir)
        } else {
            default_documents_dir()
        };
        let suggested = self.doc_session.suggested_save_filename_for(lang);
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else {
                return;
            };
            let target_path = ensure_telluma_extension(&chosen);
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    let rev = view.store.revision();
                    view.save_generation.fetch_add(1, Ordering::SeqCst);
                    view._autosave_timer = None;
                    view._autosave_write_task = None;
                    view.autosave_in_flight = false;
                    let save_res = {
                        let _guard = view.save_lock.lock().unwrap_or_else(|e| e.into_inner());
                        let thumb_template =
                            Template::resolve(view.store.board().template, ThemeMode::Light);
                        let thumb = render_board_thumbnail_png(
                            view.store.board(),
                            &view.node_rects_cache,
                            &view.edge_cache,
                            &view.assets,
                            &thumb_template,
                        );
                        save_archive(
                            &target_path,
                            view.store.board(),
                            &view.assets,
                            thumb.as_deref(),
                        )
                    };
                    match save_res {
                        Ok(()) => {
                            if let Some(old_draft) =
                                view.doc_session.switch_to_user_path(target_path, rev)
                            {
                                let _ = std::fs::remove_file(&old_draft);
                                if let Some(store) = global_settings(cx) {
                                    store.update(cx, |s, cx| {
                                        s.update_and_save(cx, |cfg| {
                                            cfg.remove_recent_file(&old_draft);
                                        });
                                    });
                                }
                            }
                            view.dirty_since = None;
                            view.last_autosave_scheduled_rev = rev;
                            view.record_session_in_settings(cx);
                            let title = view.doc_session.display_title_for(lang);
                            window.set_window_title(&title);
                            view.show_toast(lang.toast_saved_named(&title), cx);
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_save_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
    }

    /// Lazily decode any referenced embedded image assets (including video poster PNGs) into GPU
    /// [`RenderImage`] textures. Returns `true` if layout dimensions changed or a rotated media
    /// card needs its texture re-baked.
    pub(super) fn sync_decoded_images(&mut self, cx: &App) -> bool {
        let mut needs_resync = false;
        let svg_renderer = cx.svg_renderer();
        let mut active_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
        for node in &self.store.board().nodes {
            let media_key = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                }
                | NodeContent::Video {
                    poster: Some(key), ..
                } => Some(key),
                _ => None,
            };
            if let Some(key) = media_key {
                active_keys.insert(key.clone());
            }
            if let Some(key) = media_key
                && !self.decoded_images.contains_key(key)
                && let Some(bytes) = self.assets.get(key)
            {
                let decoded = platform::decode_raster_image(bytes).or_else(|| {
                    let format = image_format_from_key(key)?;
                    let img = gpui::Image::from_bytes(format, bytes.to_vec())
                        .to_image_data(svg_renderer.clone())
                        .ok()?;
                    let sz = img.size(0);
                    Some((img, (sz.width.0.max(1)) as u32, (sz.height.0.max(1)) as u32))
                });
                if let Some((render_img, w, h)) = decoded {
                    let prev_dims = self.image_dims.insert(key.clone(), (w, h));
                    let rotated_uses_key = self.store.board().nodes.iter().any(|n| {
                        n.rotation.abs() > 0.01
                            && matches!(
                                &n.content,
                                NodeContent::Image { asset: Some(k), .. }
                                | NodeContent::Video { poster: Some(k), .. }
                                if k == key
                            )
                    });
                    if prev_dims != Some((w, h)) || rotated_uses_key {
                        needs_resync = true;
                    }
                    self.decoded_images.insert(
                        key.clone(),
                        DecodedAssetImage {
                            image: render_img,
                            pixel_w: w,
                            pixel_h: h,
                        },
                    );
                }
            }
        }
        // Evict decoded GPU textures no longer referenced by the active board (e.g. superseded
        // trimmed video posters) so repeated trim adjustments never leak GPU/RAM textures.
        let stale_keys: Vec<String> = self
            .decoded_images
            .keys()
            .filter(|k| !active_keys.contains(*k))
            .cloned()
            .collect();
        for key in stale_keys {
            if let Some(evicted) = self.decoded_images.remove(&key) {
                self.pending_drop_images.push(evicted.image);
            }
        }
        needs_resync
    }

    pub(super) fn copy_selected_to_clipboard(&mut self, cx: &mut Context<Self>) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        let Some((payload, plain_text)) = extract_clipboard_payload(
            self.store.board(),
            &self.editor.selected,
            &self.node_rects_cache,
            &self.assets,
        ) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string_with_json_metadata(
            plain_text, payload,
        ));
        let lang = current_lang(cx);
        self.show_toast(lang.toast_copied(), cx);
    }

    pub(super) fn on_edit_copy(&mut self, _: &EditCopy, _window: &mut Window, cx: &mut Context<Self>) {
        self.copy_selected_to_clipboard(cx);
    }

    pub(super) fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        if self.play.is_some() || self.inline_edit.is_some() || self.editor.selected.is_empty() {
            return;
        }
        self.active_menu = None;
        let cloned = self
            .store
            .duplicate_selection(&self.editor.selected, 28.0, 28.0);
        if cloned.is_empty() {
            return;
        }
        self.editor.set_tool(EditTool::Select);
        self.editor.select_many(cloned);
        let lang = current_lang(cx);
        self.show_toast(lang.toast_duplicated(), cx);
        cx.notify();
    }

    pub(super) fn on_edit_duplicate(
        &mut self,
        _: &EditDuplicate,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.duplicate_selected(cx);
    }

    pub(super) fn on_edit_paste(&mut self, _: &EditPaste, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        let cam = self.current_camera();
        let screen_pt = if let Some(p) = self.last_pointer_screen {
            Point2::new(f32::from(p.x), f32::from(p.y))
        } else {
            let vp = Self::viewport_size2(window);
            Point2::new(vp.w * 0.5, vp.h * 0.5)
        };
        let world_pt = cam.screen_to_world(screen_pt);
        self.paste_at_world(world_pt, cx);
    }

    pub(super) fn paste_at_world(&mut self, anchor_world: Point2, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };

        // 0. Internal Telluma board elements copied via `⌘C` (same-window or cross-window).
        if let Some(meta) = item.metadata()
            && let Some(payload) = parse_clipboard_payload(meta)
        {
            for (key, b64) in &payload.assets_b64 {
                if !self.assets.contains(key)
                    && let Some(bytes) = decode_base64(b64)
                {
                    self.assets.insert_raw(key.clone(), bytes);
                }
            }
            if !payload.assets_b64.is_empty() {
                self.sync_decoded_images(cx);
            }
            let pasted = self.store.paste_clipboard_payload(
                &payload,
                Some(anchor_world),
                (28.0, 28.0),
                &self.editor.selected,
            );
            if !pasted.is_empty() {
                self.editor.set_tool(EditTool::Select);
                self.editor.select_many(pasted);
                let lang = current_lang(cx);
                self.show_toast(lang.toast_pasted(), cx);
                cx.notify();
                return;
            }
        }

        // 1. Pasted screenshot or copied image bitmap.
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry
                && !img.bytes.is_empty()
            {
                let ext = img.format.extension();
                let key = self.assets.insert_bytes(img.bytes.clone(), ext);
                self.attach_or_create_image_node(key, anchor_world, cx);
                let lang = current_lang(cx);
                self.show_toast(lang.toast_pasted_image(), cx);
                return;
            }
        }

        // 2. Copied local image or video file(s) from Finder.
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(paths) = entry {
                let empty_video_target = self.editor.single_selected_node().filter(|&nid| {
                    self.store.board().node(nid).is_some_and(|n| {
                        matches!(n.content, NodeContent::Video { asset: None, .. })
                    })
                });
                let imported_img = self.import_image_files(&paths.0, anchor_world, None, cx);
                let queued_vid = self.import_video_files(
                    &paths.0,
                    anchor_world,
                    empty_video_target,
                    true,
                    cx,
                );
                if imported_img > 0 || queued_vid > 0 {
                    return;
                }
            }
        }

        // 3. Smart text / local video path / code paste.
        if let Some(text) = item.text()
            && !text.trim().is_empty()
        {
            if let Some(local_video) = parse_local_video_path(&text) {
                let empty_video_target = self.editor.single_selected_node().filter(|&nid| {
                    self.store.board().node(nid).is_some_and(|n| {
                        matches!(n.content, NodeContent::Video { asset: None, .. })
                    })
                });
                let queued_vid = self.import_video_files(
                    &[local_video],
                    anchor_world,
                    empty_video_target,
                    true,
                    cx,
                );
                if queued_vid > 0 {
                    return;
                }
            }
            let node = match classify_pasted_text(&text) {
                PastedTextKind::Code { lang, code } => Node {
                    id: NodeId::new(),
                    x: anchor_world.x - 240.0,
                    y: anchor_world.y - 100.0,
                    w: 480.0,
                    min_h: 0.0,
                    rotation: 0.0,
                    style: StyleId::dark(),
                    group_id: None,
                    content: NodeContent::Code {
                        lang,
                        code,
                        title: String::new(),
                        file: default_filename_for_lang(lang).into(),
                        line_numbers: true,
                    },
                },
                PastedTextKind::Text { markdown } => Node {
                    id: NodeId::new(),
                    x: anchor_world.x - 180.0,
                    y: anchor_world.y - 80.0,
                    w: 360.0,
                    min_h: 0.0,
                    rotation: 0.0,
                    style: StyleId::default_slot(),
                    group_id: None,
                    content: NodeContent::Text {
                        size: TextSize::M,
                        surface: crate::model::CardSurface::Solid,
                        align: crate::model::TextAlign::Left,
                        markdown,
                    },
                },
            };
            let id = self.store.add_node(node);
            self.editor.set_tool(EditTool::Select);
            self.editor.select_only(Selectable::Node(id));
            let lang = current_lang(cx);
            self.show_toast(lang.toast_pasted(), cx);
            cx.notify();
        }
    }

    pub(super) fn attach_or_create_image_node(
        &mut self,
        asset_key: String,
        anchor_world: Point2,
        cx: &mut Context<Self>,
    ) {
        // If a single empty image placeholder card is selected, fill it directly.
        if let Some(nid) = self.editor.single_selected_node()
            && let Some(node) = self.store.board().node(nid)
            && matches!(node.content, NodeContent::Image { asset: None, .. })
        {
            self.store.set_image_asset(nid, Some(asset_key));
            self.sync_decoded_images(cx);
            cx.notify();
            return;
        }

        let node = Node {
            id: NodeId::new(),
            x: anchor_world.x - 210.0,
            y: anchor_world.y - 120.0,
            w: 420.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: Some(asset_key),
                markdown: String::new(),
                crop: None,
                frame: crate::model::ImageFrame::None,
            },
        };
        let id = self.store.add_node(node);
        self.sync_decoded_images(cx);
        self.editor.set_tool(EditTool::Select);
        self.editor.select_only(Selectable::Node(id));
        cx.notify();
    }

    pub(super) fn import_image_files(
        &mut self,
        paths: &[std::path::PathBuf],
        anchor_world: Point2,
        target_image_node: Option<NodeId>,
        cx: &mut Context<Self>,
    ) -> usize {
        let image_paths: Vec<&std::path::Path> = paths
            .iter()
            .map(std::path::PathBuf::as_path)
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(is_supported_image_extension)
            })
            .collect();
        if image_paths.is_empty() {
            return 0;
        }

        // Dropping a single image directly onto an existing Image card replaces its image.
        if image_paths.len() == 1
            && let Some(nid) = target_image_node
            && let Ok(bytes) = std::fs::read(image_paths[0])
        {
            let ext = image_paths[0]
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png");
            let key = self.assets.insert_bytes(bytes, ext);
            self.store.set_image_asset(nid, Some(key));
            self.sync_decoded_images(cx);
            self.editor.select_only(Selectable::Node(nid));
            let lang = current_lang(cx);
            self.show_toast(lang.toast_replaced_image(), cx);
            cx.notify();
            return 1;
        }

        let mut added_ids = Vec::new();
        for (idx, path) in image_paths.iter().enumerate() {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png");
            let key = self.assets.insert_bytes(bytes, ext);
            let offset = idx as f32 * 28.0;
            let node = Node {
                id: NodeId::new(),
                x: anchor_world.x - 210.0 + offset,
                y: anchor_world.y - 120.0 + offset,
                w: 420.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Image {
                    asset: Some(key),
                    markdown: String::new(),
                    crop: None,
                    frame: crate::model::ImageFrame::None,
                },
            };
            added_ids.push(self.store.add_node(node));
        }

        if !added_ids.is_empty() {
            self.sync_decoded_images(cx);
            self.editor.set_tool(EditTool::Select);
            self.editor.clear_selection();
            for &id in &added_ids {
                self.editor.selected.push(Selectable::Node(id));
            }
            let lang = current_lang(cx);
            self.show_toast(lang.toast_imported_images(added_ids.len()), cx);
            cx.notify();
        }
        added_ids.len()
    }

    /// Queue one or more local video files for off-thread reading + AVFoundation probing, then
    /// commit them onto the board on the main thread without blocking the UI.
    ///
    /// Returns the number of supported existing video files queued.
    pub(super) fn import_video_files(
        &mut self,
        paths: &[std::path::PathBuf],
        anchor_world: Point2,
        target_video_node: Option<NodeId>,
        from_paste: bool,
        cx: &mut Context<Self>,
    ) -> usize {
        let video_paths: Vec<std::path::PathBuf> = paths
            .iter()
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(is_supported_video_extension)
            })
            .cloned()
            .collect();
        let queued = video_paths.len();
        if queued == 0 {
            return 0;
        }

        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::with_capacity(video_paths.len());
                    for path in video_paths {
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("mp4")
                            .to_string();
                        let res = std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|bytes| {
                                platform::probe_video_file(&path)
                                    .map(|probed| (ext, bytes, probed))
                            });
                        out.push(res);
                    }
                    out
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                // Dropping or pasting a single video onto an existing (or empty selected) Video card replaces it.
                if results.len() == 1
                    && let Some(nid) = target_video_node
                    && view
                        .store
                        .board()
                        .node(nid)
                        .is_some_and(|n| matches!(n.content, NodeContent::Video { .. }))
                {
                    let lang = current_lang(cx);
                    match results.into_iter().next().unwrap() {
                        Ok((ext, bytes, probed)) => {
                            let video_key = view.assets.insert_bytes(bytes, &ext);
                            let poster_key = view.assets.insert_bytes(probed.poster_png, "png");
                            let was_empty = view.store.board().node(nid).is_some_and(|n| {
                                matches!(n.content, NodeContent::Video { asset: None, .. })
                            });
                            let width_override = was_empty.then(|| {
                                recommended_video_card_width(probed.width, probed.height)
                            });
                            if view.trimming_video_node == Some(nid) {
                                view.close_video_trim_bar();
                            }
                            view.invalidate_video_poster_generations();
                            if view
                                .edit_video_preview
                                .as_ref()
                                .is_some_and(|v| v.node_id == nid)
                            {
                                view.stop_edit_video_preview();
                            }
                            view.store.set_video_media(
                                nid,
                                Some(video_key),
                                Some(poster_key),
                                probed.duration_ms,
                                width_override,
                            );
                            view.sync_decoded_images(cx);
                            view.editor.select_only(Selectable::Node(nid));
                            view.show_toast(
                                if from_paste {
                                    lang.toast_pasted_video()
                                } else {
                                    lang.toast_replaced_video()
                                },
                                cx,
                            );
                            cx.notify();
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_read_video_failed(&err), cx);
                        }
                    }
                    return;
                }

                let mut added_ids = Vec::new();
                let mut last_error: Option<String> = None;
                let batch = results.len() > 1;
                if batch {
                    view.store.begin_edit();
                }
                for (idx, item) in results.into_iter().enumerate() {
                    let (ext, bytes, probed) = match item {
                        Ok(ok) => ok,
                        Err(err) => {
                            last_error = Some(err);
                            continue;
                        }
                    };
                    let video_key = view.assets.insert_bytes(bytes, &ext);
                    let poster_key = view.assets.insert_bytes(probed.poster_png, "png");
                    let card_w = recommended_video_card_width(probed.width, probed.height);
                    let card_h = if probed.width > 0 && probed.height > 0 {
                        (card_w * (probed.height as f32 / probed.width as f32)).clamp(120.0, 960.0)
                    } else {
                        315.0
                    };
                    let offset = idx as f32 * 28.0;
                    let node = Node {
                        id: NodeId::new(),
                        x: (anchor_world.x - card_w * 0.5 + offset).round(),
                        y: (anchor_world.y - card_h * 0.5 + offset).round(),
                        w: card_w,
                        min_h: 0.0,
                        rotation: 0.0,
                        style: StyleId::default_slot(),
                        group_id: None,
                        content: NodeContent::Video {
                            asset: Some(video_key),
                            poster: Some(poster_key),
                            duration_ms: probed.duration_ms,
                            frame: VideoFrame::Seamless,
                            playback: VideoPlayback::Hold,
                            speed: crate::model::VideoSpeed::X1,
                            trim_start_ms: 0,
                            trim_end_ms: 0,
                            muted: true,
                            markdown: String::new(),
                        },
                    };
                    added_ids.push(view.store.add_node(node));
                }
                if batch {
                    view.store.finish_edit();
                }

                if !added_ids.is_empty() {
                    view.sync_decoded_images(cx);
                    view.editor.set_tool(EditTool::Select);
                    view.editor.clear_selection();
                    for &id in &added_ids {
                        view.editor.selected.push(Selectable::Node(id));
                    }
                    let lang = current_lang(cx);
                    let msg = if from_paste && added_ids.len() == 1 {
                        lang.toast_pasted_video().to_string()
                    } else {
                        lang.toast_imported_videos(added_ids.len())
                    };
                    view.show_toast(msg, cx);
                    cx.notify();
                } else if let Some(err) = last_error {
                    let lang = current_lang(cx);
                    view.show_toast(lang.toast_read_video_failed(&err), cx);
                }
            });
        })
        .detach();

        queued
    }

    pub(super) fn on_drop_external_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        self.commit_inline_edit(window, cx);
        let pos = window.mouse_position();
        let screen_pt = Point2::new(f32::from(pos.x), f32::from(pos.y));
        let cam = self.current_camera();
        let world_pt = cam.screen_to_world(screen_pt);
        let hit_node = match hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        ) {
            HitTarget::Node(nid) => Some(nid),
            _ => None,
        };
        let target_img_node = hit_node.filter(|&nid| {
            self.store
                .board()
                .node(nid)
                .is_some_and(|n| matches!(n.content, NodeContent::Image { .. }))
        });
        let target_video_node = hit_node.filter(|&nid| {
            self.store
                .board()
                .node(nid)
                .is_some_and(|n| matches!(n.content, NodeContent::Video { .. }))
        });

        let img_count = self.import_image_files(&paths.0, world_pt, target_img_node, cx);
        let queued_vid =
            self.import_video_files(&paths.0, world_pt, target_video_node, false, cx);
        if img_count == 0 && queued_vid == 0 {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_drop_image_formats(), cx);
        }
    }

    pub(super) fn pick_video_for_node(
        &mut self,
        node_id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_pick_video().into()),
        });
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string();
            if !is_supported_video_extension(&ext) {
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |view, cx| {
                        let lang = current_lang(cx);
                        view.show_toast(lang.toast_unsupported_video(), cx);
                    });
                });
                return;
            }
            let probe_res = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                    let probed = platform::probe_video_file(&path)?;
                    Ok::<_, String>((bytes, probed))
                })
                .await;
            let _ = window_handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    match probe_res {
                        Ok((bytes, probed)) => {
                            let video_key = view.assets.insert_bytes(bytes, &ext);
                            let poster_key = view.assets.insert_bytes(probed.poster_png, "png");
                            let was_empty = view.store.board().node(node_id).is_some_and(|n| {
                                matches!(n.content, NodeContent::Video { asset: None, .. })
                            });
                            let width_override = was_empty.then(|| {
                                recommended_video_card_width(probed.width, probed.height)
                            });
                            if view.trimming_video_node == Some(node_id) {
                                view.close_video_trim_bar();
                            }
                            view.invalidate_video_poster_generations();
                            if view
                                .edit_video_preview
                                .as_ref()
                                .is_some_and(|v| v.node_id == node_id)
                            {
                                view.stop_edit_video_preview();
                            }
                            view.store.set_video_media(
                                node_id,
                                Some(video_key),
                                Some(poster_key),
                                probed.duration_ms,
                                width_override,
                            );
                            view.sync_decoded_images(cx);
                            view.show_toast(lang.toast_updated_video(), cx);
                            cx.notify();
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_read_video_failed(&err), cx);
                        }
                    }
                });
            });
        }));
    }

    pub(super) fn pick_image_for_node(
        &mut self,
        node_id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_pick_image().into()),
        });
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string();
            if !is_supported_image_extension(&ext) {
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |view, cx| {
                        let lang = current_lang(cx);
                        view.show_toast(lang.toast_unsupported_image(), cx);
                    });
                });
                return;
            }
            let read_res = std::fs::read(&path);
            let _ = window_handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    match read_res {
                        Ok(bytes) => {
                            let key = view.assets.insert_bytes(bytes, &ext);
                            view.store.set_image_asset(node_id, Some(key));
                            view.sync_decoded_images(cx);
                            view.show_toast(lang.toast_updated_image(), cx);
                            cx.notify();
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_read_image_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
    }
}

/// Detect whether pasted clipboard text is a single local `.mp4`/`.mov`/`.m4v` file path
/// (plain path, shell-quoted path, or `file://` URI).
fn parse_local_video_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(trimmed);
    let candidate = if let Some(rest) = unquoted.strip_prefix("file://") {
        let stripped = rest.strip_prefix("localhost").unwrap_or(rest);
        percent_decode_path(stripped)
    } else {
        unquoted.to_string()
    };
    let path = PathBuf::from(&candidate);
    if path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(is_supported_video_extension)
    {
        Some(path)
    } else {
        None
    }
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

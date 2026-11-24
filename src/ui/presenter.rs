//! Independent desktop Presenter Window (`Step C2`):
//! - **Compact Prompter Mode** (default on single display): slim top-center floating bar with
//!   macOS `NSWindowSharingNone` recording stealth, hover-revealed controls, scrollable speaker
//!   notes, next-step preview, and live timer;
//! - **Full Presenter Console** (default on secondary display when 2+ monitors are connected):
//!   live GPU-rendered Current & Up-Next 16:9 canvas previews, large scrollable speaker notes,
//!   chapter/step progress, stopwatch, stealth toggle, and one-click Compact ⇄ Full switching.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Pixels, RenderImage, Subscription, Task, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowHandle,
    WindowOptions, div, point, prelude::*, px, size,
};

use crate::engine::{
    COMPACT_PRESENTER_HEIGHT, COMPACT_PRESENTER_WIDTH, DisplayRect, EdgeGeometry, EdgePlayVisual,
    FULL_PRESENTER_HEIGHT, FULL_PRESENTER_WIDTH, NodePlayVisual, PlayerState, PresenterLayoutMode,
    PresenterTimer, Rect, Size2, build_presenter_step_info, choose_initial_presenter_placement,
    preview_camera_for_player, simulated_next_player,
};
use crate::i18n::Lang;
use crate::model::{
    Board, MAX_PRESENTER_FONT_SIZE, MIN_PRESENTER_FONT_SIZE, NodeContent, NodeId,
};
use crate::platform;
use crate::theme::{Template, UiTheme};

use super::app_state::{
    current_lang, current_ui_theme, global_settings, global_ui_theme, refresh_ui_theme,
};
use super::canvas::{CanvasView, TogglePresenterView};
use super::card_cache::{BakedCard, CardTextureCache, RasterTier};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::icons::{
    icon_chevron_left, icon_chevron_right, icon_eye, icon_eye_off, icon_layout_compact,
    icon_layout_full, icon_overview, icon_pause, icon_play, icon_reset,
};
use super::node::{
    PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer,
};

/// Playback commands dispatched from [`PresenterView`] back to its host [`CanvasView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenterCommand {
    Next,
    Prev,
    ToggleOverview,
    Home,
    End,
    Escape,
}

/// Immutable board + pre-baked GPU texture snapshot shared between `CanvasView` and `PresenterView`.
pub struct PresenterBoardSnapshot {
    pub board: Board,
    pub node_rects: HashMap<NodeId, Rect>,
    pub edge_geos: Vec<EdgeGeometry>,
    pub baked_cards: HashMap<NodeId, BakedCard>,
    pub decoded_images: HashMap<String, (Arc<RenderImage>, u32, u32)>,
    pub template: Template,
}

/// Independent desktop Presenter window view.
pub struct PresenterView {
    host_window: WindowHandle<CanvasView>,
    snapshot: Arc<PresenterBoardSnapshot>,
    player: PlayerState,
    board_title: String,
    mode: PresenterLayoutMode,
    stealth: bool,
    font_size: u16,
    ui_theme: UiTheme,
    lang: Lang,
    timer: PresenterTimer,
    timer_epoch: Instant,
    last_displayed_sec: u64,
    compact_hovered: bool,
    label_cache: CardTextureCache,
    label_cache_dirty: bool,
    focus_handle: FocusHandle,
    _timer_task: Task<()>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
}

impl PresenterView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host_window: WindowHandle<CanvasView>,
        snapshot: Arc<PresenterBoardSnapshot>,
        player: PlayerState,
        board_title: String,
        mode: PresenterLayoutMode,
        stealth: bool,
        font_size: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ui_theme = current_ui_theme(cx);
        let lang = current_lang(cx);
        let focus_handle = cx.focus_handle();

        platform::configure_presenter_window(window, stealth, mode.is_compact());

        let settings_sub = global_settings(cx).map(|store| {
            cx.observe(&store, |this, store, cx| {
                let st = store.read(cx);
                let new_lang = st.lang();
                let new_font = st.settings().playback.clamped_presenter_font_size();
                if this.lang != new_lang || this.font_size != new_font {
                    this.lang = new_lang;
                    this.font_size = new_font;
                    cx.notify();
                }
            })
        });

        let theme_sub = global_ui_theme(cx).map(|store| {
            cx.observe(&store, |this, store, cx| {
                this.ui_theme = store.read(cx).theme();
                this.label_cache_dirty = true;
                cx.notify();
            })
        });

        // Gentle ticker that ONLY repaints when the whole-second stopwatch readout actually advances.
        let timer_task = cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if this.timer.is_running() {
                            let sec = this.timer.elapsed_secs(this.now_secs()).floor() as u64;
                            if sec != this.last_displayed_sec {
                                this.last_displayed_sec = sec;
                                cx.notify();
                            }
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        });

        Self {
            host_window,
            snapshot,
            player,
            board_title,
            mode,
            stealth,
            font_size: font_size.clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE),
            ui_theme,
            lang,
            timer: PresenterTimer::new_running(0.0),
            timer_epoch: Instant::now(),
            last_displayed_sec: 0,
            compact_hovered: false,
            label_cache: CardTextureCache::new(),
            label_cache_dirty: false,
            focus_handle,
            _timer_task: timer_task,
            _settings_sub: settings_sub,
            _theme_sub: theme_sub,
        }
    }

    /// Receive an updated playback state (and optional refreshed board/theme snapshot) from the host.
    pub fn sync_from_host(
        &mut self,
        player: PlayerState,
        snapshot: Option<Arc<PresenterBoardSnapshot>>,
        board_title: String,
        cx: &mut Context<Self>,
    ) {
        self.player = player;
        if let Some(snap) = snapshot {
            self.snapshot = snap;
            self.label_cache_dirty = true;
        }
        self.board_title = board_title;
        cx.notify();
    }

    fn now_secs(&self) -> f64 {
        self.timer_epoch.elapsed().as_secs_f64()
    }

    /// Close this Presenter window cleanly and notify its host canvas so the HUD icon updates.
    pub fn close_self(&self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host_window;
        cx.defer(move |cx| {
            let _ = host.update(cx, |canvas, _, cx| {
                canvas.on_presenter_window_closed(cx);
            });
        });
        window.remove_window();
    }

    fn send_command(&self, cmd: PresenterCommand, cx: &mut Context<Self>) {
        let host = self.host_window;
        cx.defer(move |cx| {
            let _ = host.update(cx, |canvas, window, cx| {
                canvas.handle_presenter_command(cmd, window, cx);
            });
        });
    }

    fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = self.mode.toggled();
        let compact = self.mode.is_compact();
        platform::configure_presenter_window(window, self.stealth, compact);
        let (w, h) = if compact {
            (
                COMPACT_PRESENTER_WIDTH as f64,
                COMPACT_PRESENTER_HEIGHT as f64,
            )
        } else {
            (FULL_PRESENTER_WIDTH as f64, FULL_PRESENTER_HEIGHT as f64)
        };
        platform::reframe_presenter_window(window, w, h, compact);
        cx.notify();
    }

    fn toggle_stealth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stealth = !self.stealth;
        platform::configure_presenter_window(window, self.stealth, self.mode.is_compact());
        let stealth = self.stealth;
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_stealth = stealth;
                });
            });
        }
        cx.notify();
    }

    fn adjust_font_size(&mut self, delta: i16, cx: &mut Context<Self>) {
        let next = (self.font_size as i16 + delta)
            .clamp(MIN_PRESENTER_FONT_SIZE as i16, MAX_PRESENTER_FONT_SIZE as i16)
            as u16;
        if next == self.font_size {
            return;
        }
        self.font_size = next;
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_font_size = next;
                });
            });
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        if mods.platform {
            match key {
                "=" | "+" => {
                    self.adjust_font_size(2, cx);
                    return;
                }
                "-" => {
                    self.adjust_font_size(-2, cx);
                    return;
                }
                "p" if mods.shift => {
                    self.close_self(window, cx);
                    return;
                }
                _ => return,
            }
        }

        if mods.control || mods.alt {
            return;
        }

        match key {
            "right" | "down" | "space" | "enter" | "pagedown" => {
                self.send_command(PresenterCommand::Next, cx);
            }
            "left" | "up" | "pageup" | "backspace" => {
                self.send_command(PresenterCommand::Prev, cx);
            }
            "f" | "o" => {
                self.send_command(PresenterCommand::ToggleOverview, cx);
            }
            "home" => {
                self.send_command(PresenterCommand::Home, cx);
            }
            "end" => {
                self.send_command(PresenterCommand::End, cx);
            }
            "escape" => {
                self.send_command(PresenterCommand::Escape, cx);
            }
            "p" => {
                self.close_self(window, cx);
            }
            "t" => {
                self.toggle_mode(window, cx);
            }
            _ => {}
        }
    }

    fn render_notes_paragraphs(&self, note: &str, empty_hint: &'static str, compact: bool) -> AnyElement {
        let ui = self.ui_theme;
        let fs = self.font_size as f32;
        let trimmed = note.trim();
        if trimmed.is_empty() {
            return div()
                .text_size(px(if compact { 13.0 } else { 15.0 }))
                .text_color(ui.text_3)
                .child(empty_hint)
                .into_any_element();
        }

        let line_h = fs * if compact { 1.42 } else { 1.58 };
        let para_gap = if compact { 4.0 } else { 9.0 };
        let mut col = div().flex().flex_col().gap(px(para_gap)).w_full();
        for raw_line in trimmed.lines() {
            let line = raw_line.trim_end();
            if line.is_empty() {
                col = col.child(div().h(px(if compact { 4.0 } else { 8.0 })));
            } else {
                col = col.child(
                    div()
                        .w_full()
                        .text_size(px(fs))
                        .line_height(px(line_h))
                        .text_color(ui.text)
                        .child(line.to_string()),
                );
            }
        }
        col.into_any_element()
    }

    /// Render a pixel-accurate miniature live Telluma canvas preview for `preview_player`.
    fn render_live_preview(
        &mut self,
        preview_player: &PlayerState,
        preview_size: Size2,
        highlight_border: bool,
    ) -> AnyElement {
        let snap = &self.snapshot;
        let board = &snap.board;
        let template = &snap.template;
        let ui = self.ui_theme;
        let cam = preview_camera_for_player(board, &snap.node_rects, preview_player, preview_size);

        // 1. Free elements (frames + foreground labels/ellipses) visible at this playback step.
        let visible_frees: Vec<_> = board
            .frees
            .iter()
            .filter(|f| preview_player.is_free_revealed(board, &snap.node_rects, f.id))
            .map(|f| (f, 1.0_f32, false))
            .collect();
        let frames_layer = render_frames_layer(
            &visible_frees,
            None,
            cam,
            RasterTier::Standard,
            template,
            ui.accent,
            &mut self.label_cache,
        );
        let fg_frees_layer = render_fg_frees_layer(
            &visible_frees,
            cam,
            RasterTier::Standard,
            template,
            ui.accent,
            &mut self.label_cache,
        );

        // 2. Cards painted directly from the shared Retina texture cache.
        let mut paintable_cards = Vec::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let visual = preview_player.node_visual(board, node.id);
            if visual == NodePlayVisual::Hidden {
                continue;
            }
            let Some(baked) = snap.baked_cards.get(&node.id).cloned() else {
                continue;
            };
            let opacity = match visual {
                NodePlayVisual::Ghost => 0.16,
                _ => 1.0,
            };
            let highlight_strength = match visual {
                NodePlayVisual::Current => 1.0,
                NodePlayVisual::CurrentDimmed => 0.35,
                _ => 0.0,
            };
            let image_overlay = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                } => snap.decoded_images.get(key).cloned(),
                _ => None,
            };
            paintable_cards.push(PaintableCard {
                world_x: node.x,
                world_y: node.y,
                opacity,
                play_visual: Some(visual),
                highlight_strength,
                focus_ring: template.node_focus_ring(node),
                selected: false,
                dragging: false,
                step_badge: None,
                image_overlay,
                baked,
            });
        }
        let cards_layer = render_cards_layer(paintable_cards, cam, template, &ui);

        // 3. Directed Bezier edges visible at this playback step.
        let edge_specs: Vec<EdgeRenderSpec<'_>> = snap
            .edge_geos
            .iter()
            .filter_map(|geo| {
                let edge = board.edges.iter().find(|e| e.id == geo.edge_id)?;
                let ev = preview_player.edge_visual(board, edge);
                let (color, dashed, arrow_op, label_op) = match ev {
                    EdgePlayVisual::Hidden => return None,
                    EdgePlayVisual::PendingGhost => (template.edge_pending, true, 0.45, 0.25),
                    EdgePlayVisual::Revealed => (template.edge, false, 1.0, 1.0),
                    EdgePlayVisual::Highlighted => (template.highlight, false, 1.0, 1.0),
                };
                Some(EdgeRenderSpec {
                    geometry: geo,
                    label: edge.label.as_str(),
                    color,
                    stroke_width: EDGE_STROKE_WIDTH,
                    selected_glow: None,
                    dashed,
                    draw_progress: 1.0,
                    arrow_opacity: arrow_op,
                    label_opacity: label_op,
                })
            })
            .collect();
        let edges_layer = render_edges_layer(
            &edge_specs,
            cam,
            RasterTier::Standard,
            template,
            &mut self.label_cache,
        );

        let border_color = if highlight_border {
            ui.accent.opacity(0.45)
        } else {
            ui.border
        };

        div()
            .w(px(preview_size.w))
            .h(px(preview_size.h))
            .relative()
            .overflow_hidden()
            .rounded(px(9.0))
            .bg(template.canvas_bg)
            .border_1()
            .border_color(border_color)
            .child(frames_layer)
            .child(edges_layer)
            .child(cards_layer)
            .child(fg_frees_layer)
            .into_any_element()
    }

    fn render_compact(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let info = build_presenter_step_info(&self.snapshot.board, &self.player);
        let elapsed = self.timer.elapsed_secs(self.now_secs()).floor() as u64;
        let timer_text = PresenterTimer::format_duration(elapsed);
        let timer_running = self.timer.is_running();
        let can_prev = self.player.can_prev();
        let show_controls = self.compact_hovered;

        let step_label = format!(
            "{:02}/{:02}",
            info.step_index + 1,
            info.total_steps.max(1)
        );
        let next_hint = if info.is_ending_overview {
            lang.presenter_ending_overview_title().to_string()
        } else if info.next_step_is_ending {
            lang.presenter_next_is_ending().to_string()
        } else if let Some(next_title) = &info.next_step_title {
            if !next_title.is_empty() {
                lang.presenter_next_prefix(next_title)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        let notes_body = if info.is_ending_overview {
            self.render_notes_paragraphs("", lang.presenter_ending_overview_title(), true)
        } else {
            self.render_notes_paragraphs(&info.note, lang.presenter_empty_note_hint(), true)
        };

        let stealth = self.stealth;

        div()
            .id("presenter-compact-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(ui.panel)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.compact_hovered != *hovered {
                    this.compact_hovered = *hovered;
                    cx.notify();
                }
            }))
            // Ultra-slim draggable top strip (traffic lights sit in left 70px margin)
            .child(
                div()
                    .h(px(30.0))
                    .w_full()
                    .pl(px(72.0))
                    .pr(px(10.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .border_b_1()
                    .border_color(if show_controls {
                        ui.separator
                    } else {
                        ui.separator.opacity(0.45)
                    })
                    .window_control_area(WindowControlArea::Drag)
                    // Left: step counter + subtle next-step teaser
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .flex_1()
                            .opacity(if show_controls { 0.95 } else { 0.62 })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(self.snapshot.template.fonts.mono)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ui.accent)
                                    .child(step_label),
                            )
                            .when(!next_hint.is_empty(), |el| {
                                el.child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(11.0))
                                        .text_color(ui.text_3)
                                        .child(next_hint),
                                )
                            }),
                    )
                    // Right: hover-revealed micro controls + always-quiet timer
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .flex_shrink_0()
                            .when(show_controls, |el| {
                                el.child(
                                    div()
                                        .id("presenter-compact-prev")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(if can_prev {
                                            CursorStyle::PointingHand
                                        } else {
                                            CursorStyle::Arrow
                                        })
                                        .opacity(if can_prev { 1.0 } else { 0.3 })
                                        .when(can_prev, |b| b.hover(move |s| s.bg(hover_bg)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.send_command(PresenterCommand::Prev, cx);
                                            }),
                                        )
                                        .child(icon_chevron_left(13.0, ui.text_2)),
                                )
                                .child(
                                    div()
                                        .id("presenter-compact-next")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.send_command(PresenterCommand::Next, cx);
                                            }),
                                        )
                                        .child(icon_chevron_right(13.0, ui.text_2)),
                                )
                                .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                                .child(
                                    div()
                                        .id("presenter-compact-font-dec")
                                        .px(px(4.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.text_2)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.adjust_font_size(-2, cx);
                                            }),
                                        )
                                        .child("A-"),
                                )
                                .child(
                                    div()
                                        .id("presenter-compact-font-inc")
                                        .px(px(4.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.text_2)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.adjust_font_size(2, cx);
                                            }),
                                        )
                                        .child("A+"),
                                )
                                .child(
                                    div()
                                        .id("presenter-compact-stealth")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                                cx.stop_propagation();
                                                this.toggle_stealth(window, cx);
                                            }),
                                        )
                                        .child(if stealth {
                                            icon_eye_off(13.0, ui.accent)
                                        } else {
                                            icon_eye(13.0, ui.text_3)
                                        }),
                                )
                                .child(
                                    div()
                                        .id("presenter-compact-expand")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                                cx.stop_propagation();
                                                this.toggle_mode(window, cx);
                                            }),
                                        )
                                        .child(icon_layout_full(13.0, ui.text_2)),
                                )
                                .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                            })
                            .child(
                                div()
                                    .id("presenter-compact-timer")
                                    .px(px(5.0))
                                    .h(px(22.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .opacity(if show_controls { 0.95 } else { 0.55 })
                                    .hover(move |s| s.bg(hover_bg))
                                    .font_family(self.snapshot.template.fonts.mono)
                                    .text_size(px(11.0))
                                    .text_color(if timer_running { ui.text_2 } else { ui.text_3 })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            let now = this.now_secs();
                                            this.timer.toggle(now);
                                            cx.notify();
                                        }),
                                    )
                                    .child(timer_text),
                            ),
                    ),
            )
            // Scrollable speaker-notes reading strip
            .child(
                div()
                    .id("presenter-compact-notes")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(14.0))
                    .py(px(7.0))
                    .child(notes_body),
            )
            .into_any_element()
    }

    fn render_full(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let pressed_bg = ui.pressed;
        let vp = window.viewport_size();
        let vw = f32::from(vp.width).max(680.0);
        let vh = f32::from(vp.height).max(440.0);

        let info = build_presenter_step_info(&self.snapshot.board, &self.player);
        let elapsed = self.timer.elapsed_secs(self.now_secs()).floor() as u64;
        let timer_text = PresenterTimer::format_duration(elapsed);
        let timer_running = self.timer.is_running();
        let can_prev = self.player.can_prev();
        let stealth = self.stealth;
        let in_overview = self.player.overview;

        let step_badge = format!(
            "{:02} / {:02}",
            info.step_index + 1,
            info.total_steps.max(1)
        );
        let header_title = if info.is_ending_overview {
            lang.presenter_ending_overview_title().to_string()
        } else if !info.step_title.is_empty() {
            info.step_title.clone()
        } else {
            self.board_title.clone()
        };

        // Compute clean exact 16:9 preview box dimensions that always fit inside the left column
        // without crowding or overflowing across window sizes.
        let body_h = (vh - 46.0 - 48.0 - 32.0).max(260.0);
        let left_col_w = ((vw - 48.0) * 0.45).clamp(270.0, 520.0);
        // Reserve ~56px for the two section header rows + 16px gap between current & next boxes.
        let avail_previews_h = (body_h - 64.0).max(180.0);
        let cur_h_max = avail_previews_h * 0.60;
        let cur_w = left_col_w.min(cur_h_max * (16.0 / 9.0)).max(160.0);
        let cur_h = (cur_w * (9.0 / 16.0)).round();
        let next_h_max = (avail_previews_h - cur_h - 14.0).max(88.0);
        let next_w = (left_col_w * 0.86)
            .min(next_h_max * (16.0 / 9.0))
            .max(140.0);
        let next_h = (next_w * (9.0 / 16.0)).round();

        let current_player = self.player.clone();
        let current_preview = self.render_live_preview(
            &current_player,
            Size2::new(cur_w.round(), cur_h),
            true,
        );

        let next_player = simulated_next_player(&self.snapshot.board, &current_player);
        let next_preview: AnyElement = if let Some(np) = next_player {
            let preview = self.render_live_preview(&np, Size2::new(next_w.round(), next_h), false);
            div()
                .id("presenter-next-preview-btn")
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.send_command(PresenterCommand::Next, cx);
                    }),
                )
                .child(preview)
                .into_any_element()
        } else {
            div()
                .w(px(next_w.round()))
                .h(px(next_h))
                .rounded(px(9.0))
                .bg(ui.panel)
                .border_1()
                .border_color(ui.border)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(ui.text_3)
                .child(lang.presenter_end_of_deck())
                .into_any_element()
        };

        let next_subtitle = if info.is_ending_overview {
            String::new()
        } else if info.next_step_is_ending {
            lang.presenter_ending_overview_title().to_string()
        } else {
            info.next_step_title.clone().unwrap_or_default()
        };

        let notes_body = if info.is_ending_overview {
            self.render_notes_paragraphs("", lang.presenter_ending_overview_title(), false)
        } else {
            self.render_notes_paragraphs(&info.note, lang.presenter_empty_note_hint(), false)
        };

        let mono_font = self.snapshot.template.fonts.mono;

        div()
            .id("presenter-full-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(ui.window_bg)
            // 1. Top Console Header Bar (46px, draggable)
            .child(
                div()
                    .h(px(46.0))
                    .w_full()
                    .pl(px(78.0))
                    .pr(px(14.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .bg(ui.panel)
                    .border_b_1()
                    .border_color(ui.separator)
                    .window_control_area(WindowControlArea::Drag)
                    // Left: step counter + optional chapter pill + title
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .bg(ui.accent.opacity(0.12))
                                    .font_family(mono_font)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ui.accent)
                                    .child(step_badge),
                            )
                            .when_some(info.chapter_title.clone(), |el, ch| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(ui.window_bg)
                                        .border_1()
                                        .border_color(ui.border)
                                        .text_size(px(11.5))
                                        .text_color(ui.text_2)
                                        .child(ch),
                                )
                            })
                            .when(in_overview && !info.is_ending_overview, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(ui.pressed)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.accent)
                                        .child(lang.presenter_overview_active()),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(header_title),
                            ),
                    )
                    // Right: timer + font size + stealth pill + Compact switch
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            // Timer cluster
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(2.0))
                                    .px(px(6.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .bg(ui.window_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .child(
                                        div()
                                            .px(px(4.0))
                                            .font_family(mono_font)
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if timer_running {
                                                ui.text
                                            } else {
                                                ui.text_3
                                            })
                                            .child(timer_text),
                                    )
                                    .child(
                                        div()
                                            .id("presenter-timer-toggle")
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    let now = this.now_secs();
                                                    this.timer.toggle(now);
                                                    cx.notify();
                                                }),
                                            )
                                            .child(if timer_running {
                                                icon_pause(12.5, ui.text_2)
                                            } else {
                                                icon_play(12.5, ui.accent)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("presenter-timer-reset")
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    let now = this.now_secs();
                                                    this.timer.reset(now);
                                                    this.last_displayed_sec = 0;
                                                    cx.notify();
                                                }),
                                            )
                                            .child(icon_reset(12.5, ui.text_3)),
                                    ),
                            )
                            // Font size A- / A+
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .h(px(28.0))
                                    .px(px(2.0))
                                    .rounded(px(7.0))
                                    .bg(ui.window_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .child(
                                        div()
                                            .id("presenter-full-font-dec")
                                            .px(px(6.0))
                                            .h(px(22.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(move |s| s.bg(hover_bg))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text_2)
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.adjust_font_size(-2, cx);
                                                }),
                                            )
                                            .child("A-"),
                                    )
                                    .child(
                                        div()
                                            .id("presenter-full-font-inc")
                                            .px(px(6.0))
                                            .h(px(22.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(move |s| s.bg(hover_bg))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text_2)
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.adjust_font_size(2, cx);
                                                }),
                                            )
                                            .child("A+"),
                                    ),
                            )
                            // Stealth toggle pill
                            .child(
                                div()
                                    .id("presenter-full-stealth")
                                    .h(px(28.0))
                                    .px(px(9.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .bg(if stealth {
                                        ui.accent.opacity(0.12)
                                    } else {
                                        ui.window_bg
                                    })
                                    .border_1()
                                    .border_color(if stealth {
                                        ui.accent.opacity(0.32)
                                    } else {
                                        ui.border
                                    })
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.toggle_stealth(window, cx);
                                        }),
                                    )
                                    .child(if stealth {
                                        icon_eye_off(13.5, ui.accent)
                                    } else {
                                        icon_eye(13.5, ui.text_2)
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if stealth { ui.accent } else { ui.text_2 })
                                            .child(if stealth {
                                                lang.presenter_stealth_on()
                                            } else {
                                                lang.presenter_stealth_off()
                                            }),
                                    ),
                            )
                            // Compact mode switch
                            .child(
                                div()
                                    .id("presenter-switch-compact")
                                    .h(px(28.0))
                                    .px(px(9.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .bg(ui.window_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.toggle_mode(window, cx);
                                        }),
                                    )
                                    .child(icon_layout_compact(13.5, ui.text_2))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text_2)
                                            .child(lang.presenter_mode_compact()),
                                    ),
                            ),
                    ),
            )
            // 2. Main Split Content: Left (Current + Up Next Previews) | Right (Speaker Notes)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(16.0))
                    .p(px(16.0))
                    // Left column: Current + Next live canvas previews
                    .child(
                        div()
                            .w(px(left_col_w))
                            .flex_shrink_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            // Current preview block
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ui.text_2)
                                                    .child(lang.presenter_current_label()),
                                            ),
                                    )
                                    .child(current_preview),
                            )
                            // Up-next preview block
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ui.text_3)
                                                    .child(lang.presenter_next_label()),
                                            )
                                            .when(!next_subtitle.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .min_w_0()
                                                        .flex_1()
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .text_size(px(11.5))
                                                        .text_color(ui.text_3)
                                                        .child(next_subtitle),
                                                )
                                            }),
                                    )
                                    .child(next_preview),
                            ),
                    )
                    // Right column: Large scrollable Speaker Notes pane
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .rounded(px(11.0))
                            .bg(ui.panel)
                            .border_1()
                            .border_color(ui.border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(16.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .border_b_1()
                                    .border_color(ui.separator)
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text_2)
                                            .child(lang.presenter_notes_heading()),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font)
                                            .text_size(px(11.0))
                                            .text_color(ui.text_3)
                                            .child(format!("{}pt", self.font_size)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("presenter-full-notes-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scroll()
                                    .px(px(20.0))
                                    .py(px(16.0))
                                    .child(notes_body),
                            ),
                    ),
            )
            // 3. Bottom Navigation Controls Bar (48px)
            .child(
                div()
                    .h(px(48.0))
                    .w_full()
                    .px(px(16.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .bg(ui.panel)
                    .border_t_1()
                    .border_color(ui.separator)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child("← / →  ·  Space  ·  F  ·  P"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("presenter-full-prev")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(ui.window_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor(if can_prev {
                                        CursorStyle::PointingHand
                                    } else {
                                        CursorStyle::Arrow
                                    })
                                    .opacity(if can_prev { 1.0 } else { 0.35 })
                                    .when(can_prev, |el| el.hover(move |s| s.bg(hover_bg)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.send_command(PresenterCommand::Prev, cx);
                                        }),
                                    )
                                    .child(icon_chevron_left(14.0, ui.text)),
                            )
                            .child(
                                div()
                                    .id("presenter-full-overview")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(if in_overview { pressed_bg } else { ui.window_bg })
                                    .border_1()
                                    .border_color(if in_overview {
                                        ui.accent.opacity(0.45)
                                    } else {
                                        ui.border
                                    })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.send_command(PresenterCommand::ToggleOverview, cx);
                                        }),
                                    )
                                    .child(icon_overview(
                                        14.0,
                                        if in_overview { ui.accent } else { ui.text },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if in_overview {
                                                ui.accent
                                            } else {
                                                ui.text
                                            })
                                            .child(lang.presenter_overview_active()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("presenter-full-next")
                                    .h(px(32.0))
                                    .px(px(14.0))
                                    .rounded(px(8.0))
                                    .bg(ui.accent)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.send_command(PresenterCommand::Next, cx);
                                        }),
                                    )
                                    .child(icon_chevron_right(14.0, gpui::white())),
                            ),
                    )
                    // Right spacer balancing left legend so controls stay optically centered
                    .child(div().w(px(120.0))),
            )
            .into_any_element()
    }
}

impl Focusable for PresenterView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PresenterView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.label_cache_dirty {
            self.label_cache.clear(window);
            self.label_cache_dirty = false;
        }
        let body = match self.mode {
            PresenterLayoutMode::Compact => self.render_compact(cx),
            PresenterLayoutMode::Full => self.render_full(window, cx),
        };

        div()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &TogglePresenterView, window, cx| {
                this.close_self(window, cx);
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(body)
    }
}

/// Open an independent Presenter window linked bidirectionally to `host_window`:
/// - On 2+ displays: opens in [`PresenterLayoutMode::Full`] on a secondary display (never covering
///   the host playback display);
/// - On 1 display: opens in [`PresenterLayoutMode::Compact`] anchored top-center near the camera,
///   floating & hidden from screen capture (`NSWindowSharingNone`).
pub fn open_presenter_window(
    host_window: WindowHandle<CanvasView>,
    host_display_id: Option<gpui::DisplayId>,
    snapshot: Arc<PresenterBoardSnapshot>,
    player: PlayerState,
    board_title: String,
    cx: &mut gpui::App,
) -> Option<WindowHandle<PresenterView>> {
    let displays = cx.displays();
    let host_idx = host_display_id
        .and_then(|hid| displays.iter().position(|d| d.id() == hid))
        .unwrap_or(0);
    let display_rects: Vec<DisplayRect> = displays
        .iter()
        .map(|d| {
            let b = d.visible_bounds();
            DisplayRect {
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                w: f32::from(b.size.width),
                h: f32::from(b.size.height),
            }
        })
        .collect();
    let placement = choose_initial_presenter_placement(&display_rects, host_idx);
    let target_display_id = displays.get(placement.display_idx).map(|d| d.id());

    let (stealth, font_size) = global_settings(cx)
        .map(|s| {
            let pb = s.read(cx).settings().playback;
            (pb.presenter_stealth, pb.clamped_presenter_font_size())
        })
        .unwrap_or((true, crate::model::DEFAULT_PRESENTER_FONT_SIZE));

    let lang = current_lang(cx);
    let win_title = lang.presenter_window_title().to_string();
    let bounds: Bounds<Pixels> = Bounds::new(
        point(px(placement.bounds.x), px(placement.bounds.y)),
        size(px(placement.bounds.w), px(placement.bounds.h)),
    );
    let mode = placement.mode;

    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: target_display_id,
            titlebar: Some(TitlebarOptions {
                title: Some(win_title.clone().into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.0), px(10.0))),
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(380.0), px(104.0))),
            // Keep keyboard focus on the main playback window when opening so playback flow never
            // hitches; clicking into PresenterView still drives playback smoothly at full FPS.
            focus: false,
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&win_title);
            let view = cx.new(|cx| {
                PresenterView::new(
                    host_window,
                    snapshot,
                    player,
                    board_title,
                    mode,
                    stealth,
                    font_size,
                    window,
                    cx,
                )
            });
            window
                .observe_window_appearance(|_, cx| {
                    refresh_ui_theme(cx);
                })
                .detach();
            window.on_window_should_close(cx, move |_, cx| {
                cx.defer(move |cx| {
                    let _ = host_window.update(cx, |canvas, _, cx| {
                        canvas.on_presenter_window_closed(cx);
                    });
                });
                true
            });
            view
        },
    )
    .ok()
}

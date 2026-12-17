//! Collapsible left Playback Order panel (`⌘\`) for step naming, parent chapter grouping,
//! play-mode top progress bar toggle, and pointer-driven reordering/merging/splitting.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, CursorStyle, Entity, FontWeight, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Window, canvas, div, point, prelude::*, px,
};

use crate::engine::EditorState;
use crate::i18n::Lang;
use crate::model::{Board, ChapterId, Node, NodeContent, NodeId};
use crate::theme::UiTheme;

use super::icons::{icon_close, icon_grip, icon_list_order, icon_notes, icon_pencil, icon_undo};
use super::text_field::TextField;

/// Screen-space left margin of the playback order panel & collapsed toggle pill.
pub const ORDER_PANEL_LEFT: f32 = 16.0;
/// Width of the expanded playback order panel.
pub const ORDER_PANEL_WIDTH: f32 = 280.0;
/// Top offset of the playback order panel (clears macOS traffic lights).
pub const ORDER_PANEL_TOP: f32 = 52.0;
/// Top offset of the playback order panel on narrow edit viewports (`viewport.w < 600px`),
/// clearing the lowered top-right action cluster (`y = 44..78`).
pub const ORDER_PANEL_TOP_NARROW: f32 = 84.0;
/// Left offset of the vertical creation tool strip when the panel is collapsed.
pub const TOOL_STRIP_LEFT_CLOSED: f32 = 20.0;
/// Left offset of the vertical creation tool strip when the panel is expanded.
pub const TOOL_STRIP_LEFT_OPEN: f32 = ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 12.0;
/// Pointer drag movement threshold (px) before a press inside the panel becomes a drag.
pub const ORDER_DRAG_THRESHOLD_PX: f32 = 4.0;

/// Exact step insertion slot between visual rows (distinguishing above vs below a chapter header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepSlot {
    pub step_idx: usize,
    /// When `Some(ch_idx)`, inserting here stays strictly above `board.chapters[ch_idx]`.
    pub before_chapter_idx: Option<usize>,
}

/// Active inline text editor target inside the Playback Order panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderEditTarget {
    Step(usize),
    Chapter(ChapterId),
}

/// What item is currently being pressed or dragged inside the playback order panel.
#[derive(Debug, Clone)]
pub enum OrderDragKind {
    /// Dragging a single node chip out of `from_step`.
    Node { node_id: NodeId, from_step: usize },
    /// Dragging an entire step row (`from_step`).
    Step { from_step: usize },
    /// Dragging a parent chapter header (`from_chapter`) together with all of its owned steps.
    Chapter { from_chapter: usize },
}

/// Active pointer-driven drag state inside the playback order panel.
#[derive(Debug, Clone)]
pub struct OrderDragState {
    pub kind: OrderDragKind,
    /// Display caption shown inside the floating ghost chip.
    pub label: String,
    pub start_pos: Point<Pixels>,
    pub current_pos: Point<Pixels>,
    /// Flips to `true` once pointer moves beyond [`ORDER_DRAG_THRESHOLD_PX`].
    pub started: bool,
    /// Live resolved drop destination computed from the panel's captured bounds.
    pub target: Option<OrderDropTarget>,
    /// When `true` (`⌥ Option` held during drag), dropping inserts a revisit copy instead of moving.
    pub copy_revisit: bool,
}

/// Resolved drop target for an active playback-order drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderDropTarget {
    /// Insert dragged node as a standalone step at `slot`.
    NewStepAt(StepSlot),
    /// Move dragged node into `step` at chip index `insert_pos` (`0..=steps[step].len()`).
    IntoStep { step: usize, insert_pos: usize },
    /// Move dragged whole step row to `slot`.
    MoveStepTo(StepSlot),
    /// Move dragged whole chapter (header + owned steps) before `before_chapter_idx` (`0..=chapters.len()`).
    MoveChapterBefore(usize),
}

/// Live screen-space bounds of panel rows, chips, and drop slots captured during prepaint.
#[derive(Default)]
pub struct OrderPanelLayout {
    pub panel_bounds: Option<Bounds<Pixels>>,
    pub steps: Vec<(usize, Bounds<Pixels>)>,
    pub chapters: Vec<(usize, Bounds<Pixels>)>,
    pub slots: Vec<(StepSlot, f32)>,
    pub chips: Vec<(usize, usize, NodeId, Bounds<Pixels>)>,
}

impl OrderPanelLayout {
    pub fn clear(&mut self) {
        self.panel_bounds = None;
        self.steps.clear();
        self.chapters.clear();
        self.slots.clear();
        self.chips.clear();
    }

    /// Resolve the live [`OrderDropTarget`] for `drag_kind` at screen `cursor`.
    pub fn resolve_drop_target(
        &self,
        drag_kind: &OrderDragKind,
        cursor: Point<Pixels>,
        step_lens: &[usize],
        chapter_count: usize,
    ) -> Option<OrderDropTarget> {
        let panel = self.panel_bounds?;
        let cx = f32::from(cursor.x);
        let cy = f32::from(cursor.y);
        let p_left = f32::from(panel.origin.x);
        let p_right = p_left + f32::from(panel.size.width);

        // Generous horizontal slack so minor hand drift does not lose the drop target.
        if cx < p_left - 48.0 || cx > p_right + 48.0 {
            return None;
        }

        match *drag_kind {
            OrderDragKind::Chapter { .. } => {
                if chapter_count == 0 {
                    return None;
                }
                let mut ch_rows = self.chapters.clone();
                ch_rows.sort_by_key(|(idx, _)| *idx);
                for &(ch_idx, bounds) in &ch_rows {
                    let mid_y =
                        f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    if cy < mid_y {
                        return Some(OrderDropTarget::MoveChapterBefore(ch_idx));
                    }
                }
                Some(OrderDropTarget::MoveChapterBefore(chapter_count))
            }
            OrderDragKind::Step { .. } => {
                if step_lens.is_empty() {
                    return None;
                }
                self.nearest_step_slot(cy).map(OrderDropTarget::MoveStepTo)
            }
            OrderDragKind::Node { from_step, .. } => {
                if step_lens.is_empty() {
                    return None;
                }
                let mut rows = self.steps.clone();
                rows.sort_by_key(|(idx, _)| *idx);

                // Middle band of a step row merges/reorders inside that step.
                for &(step_idx, bounds) in &rows {
                    let top = f32::from(bounds.origin.y);
                    let h = f32::from(bounds.size.height).max(1.0);
                    let bottom = top + h;
                    if cy >= top && cy <= bottom {
                        let rel = (cy - top) / h;
                        if (0.26..=0.74).contains(&rel) {
                            let len = step_lens.get(step_idx).copied().unwrap_or(0);
                            if step_idx == from_step && len <= 1 {
                                return None;
                            }
                            let insert_pos = self.resolve_chip_insert_pos(step_idx, cx, cy, len);
                            return Some(OrderDropTarget::IntoStep {
                                step: step_idx,
                                insert_pos,
                            });
                        }
                    }
                }

                self.nearest_step_slot(cy).map(OrderDropTarget::NewStepAt)
            }
        }
    }

    fn nearest_step_slot(&self, cy: f32) -> Option<StepSlot> {
        self.slots
            .iter()
            .min_by(|(_, y_a), (_, y_b)| {
                (cy - *y_a)
                    .abs()
                    .partial_cmp(&(cy - *y_b).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(slot, _)| *slot)
    }

    fn resolve_chip_insert_pos(&self, step_idx: usize, cx: f32, cy: f32, step_len: usize) -> usize {
        let mut step_chips: Vec<(usize, Bounds<Pixels>)> = self
            .chips
            .iter()
            .filter(|(s, _, _, _)| *s == step_idx)
            .map(|(_, pos, _, b)| (*pos, *b))
            .collect();
        step_chips.sort_by_key(|(pos, _)| *pos);

        for (pos, b) in &step_chips {
            let top = f32::from(b.origin.y);
            let bottom = top + f32::from(b.size.height);
            let mid_x = f32::from(b.origin.x) + f32::from(b.size.width) * 0.5;
            if cy < top || (cy <= bottom && cx < mid_x) {
                return *pos;
            }
        }
        step_len
    }
}

/// Callbacks dispatched by the Playback Order panel back into `CanvasView`.
pub struct OrderPanelCallbacks {
    pub on_close: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_commit_edit: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_add_chapter: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_toggle_progress: Box<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_notes: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_open_step_notes: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_click_step: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_rename_step: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_revisit_step: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_pick_revisit_target: Box<dyn Fn(Vec<NodeId>, &mut Window, &mut App)>,
    pub on_cancel_revisit_pick: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_remove_step: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_remove_node_in_step: Box<dyn Fn(usize, NodeId, &mut Window, &mut App)>,
    pub on_rename_chapter: Box<dyn Fn(ChapterId, &mut Window, &mut App)>,
    pub on_delete_chapter: Box<dyn Fn(ChapterId, &mut Window, &mut App)>,
    pub on_press_step: Box<dyn Fn(usize, String, Point<Pixels>, bool, &mut Window, &mut App)>,
    pub on_press_node: Box<dyn Fn(NodeId, usize, String, Point<Pixels>, bool, &mut Window, &mut App)>,
    pub on_press_chapter: Box<dyn Fn(usize, String, Point<Pixels>, &mut Window, &mut App)>,
}

/// Render the compact top-left toggle pill when the Playback Order panel is collapsed.
pub fn render_order_toggle_pill(
    step_count: usize,
    top_offset: f32,
    ui: &UiTheme,
    lang: Lang,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let hover_bg = ui.hover;
    let shadow = vec![BoxShadow {
        color: gpui::black().opacity(0.06),
        offset: point(px(0.0), px(2.0)),
        blur_radius: px(8.0),
        spread_radius: px(0.0),
        inset: false,
    }];

    div()
        .id("order-panel-open-pill")
        .absolute()
        .left(px(ORDER_PANEL_LEFT))
        .top(px(top_offset))
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .bg(ui.panel.opacity(0.95))
        .border_1()
        .border_color(ui.border)
        .shadow(shadow)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_open(window, cx);
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .child(icon_list_order(14.0, ui.text_2))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.text)
                .child(lang.order_panel_title()),
        )
        .when(step_count > 0, |el| {
            el.child(
                div()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded_full()
                    .bg(ui.hover)
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ui.text_3)
                    .child(format!("{step_count}")),
            )
        })
        .into_any_element()
}

/// Render the expanded collapsible left Playback Order panel (`⌘\`).
#[allow(clippy::too_many_arguments)]
pub fn render_order_panel(
    board: &Board,
    editor: &EditorState,
    active_drag: Option<&OrderDragState>,
    active_edit: Option<(OrderEditTarget, Entity<TextField>)>,
    active_notes_step: Option<usize>,
    revisit_pick_after: Option<usize>,
    top_offset: f32,
    layout: Rc<RefCell<OrderPanelLayout>>,
    ui: &UiTheme,
    lang: Lang,
    cb: OrderPanelCallbacks,
) -> AnyElement {
    let accent = ui.accent;
    let accent_soft = ui.accent_soft_bg();
    let hover_bg = ui.hover;
    let border_col = ui.border;
    let panel_bg = ui.panel;
    let muted_icon = ui.drag_handle;

    let on_close = Rc::new(cb.on_close);
    let on_commit_edit = Rc::new(cb.on_commit_edit);
    let on_add_chapter = Rc::new(cb.on_add_chapter);
    let on_toggle_progress = Rc::new(cb.on_toggle_progress);
    let on_toggle_notes = Rc::new(cb.on_toggle_notes);
    let on_open_step_notes = Rc::new(cb.on_open_step_notes);
    let on_click_step = Rc::new(cb.on_click_step);
    let on_rename_step = Rc::new(cb.on_rename_step);
    let on_revisit_step = Rc::new(cb.on_revisit_step);
    let on_pick_revisit_target = Rc::new(cb.on_pick_revisit_target);
    let on_cancel_revisit_pick = Rc::new(cb.on_cancel_revisit_pick);
    let on_remove_step = Rc::new(cb.on_remove_step);
    let on_remove_node_in_step = Rc::new(cb.on_remove_node_in_step);
    let on_rename_chapter = Rc::new(cb.on_rename_chapter);
    let on_delete_chapter = Rc::new(cb.on_delete_chapter);
    let on_press_step = Rc::new(cb.on_press_step);
    let on_press_node = Rc::new(cb.on_press_node);
    let on_press_chapter = Rc::new(cb.on_press_chapter);

    let active_target = active_drag.filter(|d| d.started).and_then(|d| d.target);
    let dragging_step = active_drag.filter(|d| d.started && !d.copy_revisit).and_then(|d| {
        match d.kind {
            OrderDragKind::Step { from_step } => Some(from_step),
            _ => None,
        }
    });
    let dragging_node = active_drag.filter(|d| d.started && !d.copy_revisit).and_then(|d| {
        match d.kind {
            OrderDragKind::Node { node_id, from_step } => Some((from_step, node_id)),
            _ => None,
        }
    });
    let dragging_chapter = active_drag.filter(|d| d.started).and_then(|d| match d.kind {
        OrderDragKind::Chapter { from_chapter } => Some(from_chapter),
        _ => None,
    });

    let active_step_slot = match active_target {
        Some(OrderDropTarget::NewStepAt(slot)) | Some(OrderDropTarget::MoveStepTo(slot)) => {
            Some(slot)
        }
        _ => None,
    };
    let active_chapter_slot = match active_target {
        Some(OrderDropTarget::MoveChapterBefore(idx)) => Some(idx),
        _ => None,
    };

    let render_slot = |slot: StepSlot, active: bool, slot_layout: Rc<RefCell<OrderPanelLayout>>| {
        let mut bar = div()
            .relative()
            .h(px(if active { 4.0 } else { 2.0 }))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .px(px(4.0))
            .child(
                canvas(
                    move |bounds, _, _| {
                        let mid_y =
                            f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                        slot_layout.borrow_mut().slots.push((slot, mid_y));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        if active {
            bar = bar
                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(accent))
                .child(div().flex_1().h(px(2.0)).rounded_full().bg(accent));
        }
        bar
    };

    let render_chapter_drop_bar = |active: bool| {
        let mut bar = div()
            .h(px(if active { 4.0 } else { 2.0 }))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .px(px(4.0));
        if active {
            bar = bar
                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(accent))
                .child(div().flex_1().h(px(2.0)).rounded_full().bg(accent));
        }
        bar
    };

    // Helper closure to build a single step row (reused for both ungrouped and chapter-nested steps).
    let build_step_row = |step_idx: usize| -> AnyElement {
        let group = &board.steps[step_idx];
        let step_has_selected = group.iter().any(|&nid| editor.is_node_selected(nid));
        let is_merge_target = matches!(
            active_target,
            Some(OrderDropTarget::IntoStep { step, .. }) if step == step_idx
        );
        let merge_insert_pos = match active_target {
            Some(OrderDropTarget::IntoStep { step, insert_pos }) if step == step_idx => {
                Some(insert_pos)
            }
            _ => None,
        };
        let is_row_dragged = dragging_step == Some(step_idx);
        let is_step_editing = matches!(
            active_edit.as_ref(),
            Some((OrderEditTarget::Step(idx), _)) if *idx == step_idx
        );

        let row_bg = if is_merge_target || step_has_selected {
            accent_soft
        } else {
            gpui::transparent_black()
        };
        let row_border = if is_merge_target {
            accent.opacity(0.55)
        } else {
            gpui::transparent_black()
        };

        let custom_step_name = board.step_custom_name(step_idx).to_string();
        let step_label = build_step_drag_label(board, step_idx, group, lang);
        let is_revisit_row = board.is_revisit_step(step_idx);
        let can_remove_row = board.can_remove_step(step_idx);
        let has_note = board.has_step_note(step_idx);
        let is_notes_active = active_notes_step == Some(step_idx);
        let is_pick_source = revisit_pick_after == Some(step_idx);
        let is_pick_candidate = revisit_pick_after.is_some_and(|after| step_idx < after);
        let is_pick_disabled = revisit_pick_after.is_some_and(|after| step_idx > after);
        let cb_click_step = on_click_step.clone();
        let cb_open_notes = on_open_step_notes.clone();
        let cb_rename_step = on_rename_step.clone();
        let cb_revisit_step = on_revisit_step.clone();
        let cb_pick_target = on_pick_revisit_target.clone();
        let cb_remove_step = on_remove_step.clone();
        let cb_press_step = on_press_step.clone();
        let step_layout = layout.clone();
        let step_group: SharedString = format!("order-step-grp-{step_idx}").into();

        // Build node chips container (flex-wrap)
        let mut chips_wrap = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0));

        for (chip_idx, &nid) in group.iter().enumerate() {
            if merge_insert_pos == Some(chip_idx) {
                chips_wrap = chips_wrap.child(
                    div()
                        .w(px(2.0))
                        .h(px(20.0))
                        .rounded_full()
                        .bg(accent)
                        .flex_shrink_0(),
                );
            }

            let Some(node) = board.node(nid) else {
                continue;
            };
            let is_sel = editor.is_node_selected(nid);
            let is_revisit_chip = board.is_revisit_occurrence(step_idx, nid);
            let can_remove_chip = group.len() > 1 && board.node_step_count(nid) > 1;
            let is_chip_dragged = dragging_node == Some((step_idx, nid));
            let label = if group.len() == 1 && !custom_step_name.is_empty() {
                custom_step_name.clone()
            } else {
                node_chip_label(node, lang)
            };

            let cb_press_n = on_press_node.clone();
            let cb_rename_n = on_rename_step.clone();
            let cb_pick_n = on_pick_revisit_target.clone();
            let cb_remove_n = on_remove_node_in_step.clone();
            let chip_layout = layout.clone();
            let drag_label = label.clone();

            let chip = div()
                .id(("order-chip", step_idx * 100_003 + chip_idx))
                .relative()
                .max_w_full()
                .min_h(px(24.0))
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(6.5))
                .bg(if is_sel { panel_bg } else { ui.hover })
                .border_1()
                .border_color(if is_sel { accent } else { border_col })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .cursor(if is_pick_candidate {
                    CursorStyle::Crosshair
                } else {
                    CursorStyle::PointingHand
                })
                .when(is_pick_candidate, |el| {
                    el.hover(move |s| s.border_color(accent).bg(panel_bg))
                })
                .when(is_chip_dragged, |el| el.opacity(0.35))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    if is_pick_candidate {
                        cb_pick_n(vec![nid], window, cx);
                    } else if revisit_pick_after.is_some() {
                        // Ignore clicks on non-earlier chips during revisit pick mode.
                    } else if ev.click_count >= 2 {
                        cb_rename_n(step_idx, window, cx);
                    } else {
                        cb_press_n(
                            nid,
                            step_idx,
                            drag_label.clone(),
                            ev.position,
                            ev.modifiers.alt,
                            window,
                            cx,
                        );
                    }
                })
                .child(
                    canvas(
                        move |bounds, _, _| {
                            chip_layout
                                .borrow_mut()
                                .chips
                                .push((step_idx, chip_idx, nid, bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(is_revisit_chip, |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .child(icon_undo(10.5, if is_sel { accent } else { ui.text_3 })),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .font_weight(if is_sel || (group.len() == 1 && !custom_step_name.is_empty()) {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_revisit_chip && !is_sel {
                            ui.text_2
                        } else {
                            ui.text
                        })
                        .child(label),
                )
                .when(can_remove_chip, |el| {
                    let cb_rm = cb_remove_n.clone();
                    el.child(
                        div()
                            .id(("order-chip-rm", step_idx * 100_003 + chip_idx))
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(4.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(panel_bg))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                cb_rm(step_idx, nid, window, cx);
                            })
                            .child(icon_close(9.0, ui.text_3)),
                    )
                });

            chips_wrap = chips_wrap.child(chip);
        }

        if merge_insert_pos == Some(group.len()) {
            chips_wrap = chips_wrap.child(
                div()
                    .w(px(2.0))
                    .h(px(20.0))
                    .rounded_full()
                    .bg(accent)
                    .flex_shrink_0(),
            );
        }

        let is_multi_with_title = group.len() > 1 && !custom_step_name.is_empty() && !is_step_editing;
        let center_el: AnyElement = if let Some((OrderEditTarget::Step(idx), tf)) =
            active_edit.as_ref()
            && *idx == step_idx
        {
            div()
                .flex_1()
                .min_w_0()
                .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                })
                .child(tf.clone())
                .into_any_element()
        } else if is_multi_with_title {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ui.text_2)
                        .child(custom_step_name.clone()),
                )
                .child(chips_wrap)
                .into_any_element()
        } else {
            chips_wrap.into_any_element()
        };

        let multi_layout = group.len() > 1 && !is_step_editing;
        let group_for_pick = group.clone();
        let group_for_badge_pick = group.clone();
        let cb_pick_row = cb_pick_target.clone();
        let cb_pick_badge = cb_pick_target;
        let step_row = div()
            .id(("order-step-row", step_idx))
            .group(step_group.clone())
            .relative()
            .w_full()
            .px(px(5.0))
            .py(px(3.5))
            .rounded(px(8.0))
            .bg(if is_pick_source { accent_soft } else { row_bg })
            .border_1()
            .border_color(if is_pick_source {
                accent.opacity(0.55)
            } else {
                row_border
            })
            .flex()
            .flex_row()
            .when(multi_layout, |el| el.items_start())
            .when(!multi_layout, |el| el.items_center())
            .gap(px(6.0))
            .when(is_row_dragged, |el| el.opacity(0.4))
            .when(is_pick_disabled, |el| el.opacity(0.42))
            .when(is_pick_candidate, |el| {
                el.cursor(CursorStyle::Crosshair)
                    .hover(move |s| s.bg(accent_soft).border_color(accent.opacity(0.55)))
            })
            .when(
                revisit_pick_after.is_none()
                    && !step_has_selected
                    && !is_merge_target
                    && !is_step_editing,
                |el| el.hover(move |s| s.bg(hover_bg)),
            )
            .when(!is_step_editing, |el| {
                let cb_press = cb_press_step.clone();
                let cb_rename = cb_rename_step.clone();
                let lbl = step_label.clone();
                el.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    if is_pick_candidate {
                        cb_pick_row(group_for_pick.clone(), window, cx);
                    } else if revisit_pick_after.is_some() {
                        // Clicking non-earlier rows during pick mode does nothing.
                    } else if ev.click_count >= 2 {
                        cb_rename(step_idx, window, cx);
                    } else {
                        cb_press(
                            step_idx,
                            lbl.clone(),
                            ev.position,
                            ev.modifiers.alt,
                            window,
                            cx,
                        );
                    }
                })
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        step_layout.borrow_mut().steps.push((step_idx, bounds));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            // Step number badge (solid pill for first reveal; light ring for pure revisit step)
            .child(
                div()
                    .id(("order-step-badge", step_idx))
                    .when(multi_layout, |el| el.mt(px(2.0)))
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(if step_has_selected || is_pick_source {
                        accent
                    } else if is_revisit_row {
                        ui.hover
                    } else {
                        ui.badge
                    })
                    .when(is_revisit_row && !step_has_selected && !is_pick_source, |el| {
                        el.border_1().border_color(ui.text_3.opacity(0.45))
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if is_revisit_row && !step_has_selected && !is_pick_source {
                        ui.text_2
                    } else {
                        gpui::white()
                    })
                    .cursor(if is_pick_candidate {
                        CursorStyle::Crosshair
                    } else {
                        CursorStyle::PointingHand
                    })
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        if is_pick_candidate {
                            cb_pick_badge(group_for_badge_pick.clone(), window, cx);
                        } else if revisit_pick_after.is_none() {
                            cb_click_step(step_idx, window, cx);
                        }
                    })
                    .child(format!("{}", step_idx + 1)),
            )
            .child(center_el)
            // Unified muted action cluster: revisit ↩ (steps 2+), rename ✎, remove × (when redundant), and grip
            .child(
                div()
                    .when(multi_layout, |el| el.mt(px(2.0)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(1.0))
                    .flex_shrink_0()
                    .when(!is_step_editing, |el| {
                        let cb_revisit = cb_revisit_step.clone();
                        let cb_notes = cb_open_notes.clone();
                        let cb_rename = cb_rename_step.clone();
                        let cb_remove = cb_remove_step.clone();
                        let grp_revisit = step_group.clone();
                        let grp_notes = step_group.clone();
                        let grp_rename = step_group.clone();
                        let grp_remove = step_group.clone();
                        let show_notes_always = has_note || is_notes_active;
                        el.when(step_idx > 0, |el| {
                            let always_show_revisit = is_pick_source || step_has_selected;
                            el.child(
                                div()
                                    .id(("order-step-revisit", step_idx))
                                    .w(px(19.0))
                                    .h(px(19.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(is_pick_source, |el| el.bg(accent))
                                    .when(!always_show_revisit, |el| {
                                        el.opacity(0.0)
                                            .group_hover(grp_revisit, |s| s.opacity(1.0))
                                    })
                                    .cursor(CursorStyle::PointingHand)
                                    .when(!is_pick_source, |el| el.hover(move |s| s.bg(panel_bg)))
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        cb_revisit(step_idx, window, cx);
                                    })
                                    .child(icon_undo(
                                        11.0,
                                        if is_pick_source {
                                            gpui::white()
                                        } else if step_has_selected {
                                            accent
                                        } else {
                                            muted_icon
                                        },
                                    )),
                            )
                        })
                        .when(revisit_pick_after.is_none(), |el| {
                            el.child(
                                div()
                                    .id(("order-step-notes", step_idx))
                                    .w(px(19.0))
                                    .h(px(19.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(is_notes_active, |el| el.bg(accent))
                                    .when(!show_notes_always, |el| {
                                        el.opacity(0.0)
                                            .group_hover(grp_notes, |s| s.opacity(1.0))
                                    })
                                    .cursor(CursorStyle::PointingHand)
                                    .when(!is_notes_active, |el| el.hover(move |s| s.bg(panel_bg)))
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        cb_notes(step_idx, window, cx);
                                    })
                                    .child(icon_notes(
                                        11.5,
                                        if is_notes_active {
                                            gpui::white()
                                        } else if has_note {
                                            accent.opacity(0.85)
                                        } else {
                                            muted_icon
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id(("order-step-rename", step_idx))
                                    .w(px(19.0))
                                    .h(px(19.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(grp_rename, |s| s.opacity(1.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(panel_bg))
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        cb_rename(step_idx, window, cx);
                                    })
                                    .child(icon_pencil(11.0, muted_icon)),
                            )
                            .when(can_remove_row, |el| {
                                el.child(
                                    div()
                                        .id(("order-step-remove", step_idx))
                                        .w(px(19.0))
                                        .h(px(19.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.0)
                                        .group_hover(grp_remove, |s| s.opacity(1.0))
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(panel_bg))
                                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            cx.stop_propagation();
                                            cb_remove(step_idx, window, cx);
                                        })
                                        .child(icon_close(10.5, muted_icon)),
                                )
                            })
                        })
                    })
                    .when(revisit_pick_after.is_none(), |el| {
                        el.child(
                            div()
                                .cursor(CursorStyle::OpenHand)
                                .child(icon_grip(12.5, muted_icon)),
                        )
                    }),
            );

        step_row.into_any_element()
    };

    let panel_shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(3.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    // Header bar
    let cb_add_ch = on_add_chapter.clone();
    let header = div()
        .h(px(42.0))
        .px(px(12.0))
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
                .gap(px(6.0))
                .child(icon_list_order(14.0, ui.text_2))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ui.text)
                        .child(lang.order_panel_title()),
                )
                .when(!board.steps.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(lang.order_steps_badge(board.steps.len())),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .when(!board.steps.is_empty(), |el| {
                    el.child(
                        div()
                            .id("order-add-chapter")
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .bg(ui.hover)
                            .border_1()
                            .border_color(border_col)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.border_color(accent).text_color(accent))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                cb_add_ch(window, cx);
                            })
                            .child(lang.order_add_chapter()),
                    )
                })
                .child(
                    div()
                        .id("order-panel-close")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_close(window, cx);
                        })
                        .child(icon_close(13.0, ui.text_2)),
                ),
        );

    // Body: empty onboarding state OR scrollable parent-chapter + tightly-grouped step list
    let body = if board.steps.is_empty() {
        div()
            .flex_1()
            .px(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(19.0))
                    .text_color(ui.text_3)
                    .child(lang.order_panel_empty()),
            )
            .into_any_element()
    } else {
        let mut list = div()
            .id("order-panel-scroll")
            .flex_1()
            .overflow_y_scroll()
            .px(px(8.0))
            .py(px(8.0))
            .flex()
            .flex_col();

        // 1. Any leading ungrouped steps before the first chapter
        let first_ch_start = board
            .chapters
            .first()
            .map(|c| c.start_step.min(board.steps.len()))
            .unwrap_or(board.steps.len());

        for step_idx in 0..first_ch_start {
            let slot_before = StepSlot {
                step_idx,
                before_chapter_idx: if board.chapters.is_empty() {
                    None
                } else {
                    Some(0)
                },
            };
            if dragging_chapter.is_none() {
                list = list.child(render_slot(
                    slot_before,
                    active_step_slot == Some(slot_before),
                    layout.clone(),
                ));
            }
            list = list.child(build_step_row(step_idx));
        }

        // If no chapters exist, emit final trailing drop slot
        if board.chapters.is_empty() && dragging_chapter.is_none() {
            let end_slot = StepSlot {
                step_idx: board.steps.len(),
                before_chapter_idx: None,
            };
            list = list.child(render_slot(
                end_slot,
                active_step_slot == Some(end_slot),
                layout.clone(),
            ));
        }

        // 2. Render each parent chapter block (Header + one unbroken left-railed child container)
        for (ch_idx, ch) in board.chapters.iter().enumerate() {
            let (start, end) = board
                .chapter_step_range(ch_idx)
                .unwrap_or((ch.start_step, ch.start_step));
            let ch_id = ch.id;
            let ch_title = ch.title.trim().to_string();
            let ch_step_count = end.saturating_sub(start);

            // Drop slot strictly ABOVE this chapter header (stays in previous chapter / ungrouped)
            let slot_above = StepSlot {
                step_idx: start,
                before_chapter_idx: Some(ch_idx),
            };
            if dragging_chapter.is_some() {
                list = list.child(render_chapter_drop_bar(
                    active_chapter_slot == Some(ch_idx),
                ));
            } else {
                list = list.child(render_slot(
                    slot_above,
                    active_step_slot == Some(slot_above),
                    layout.clone(),
                ));
            }

            let is_ch_editing = matches!(
                active_edit.as_ref(),
                Some((OrderEditTarget::Chapter(id), _)) if *id == ch_id
            );
            let is_ch_dragged = dragging_chapter == Some(ch_idx);
            let ch_drag_label = lang.order_drag_chapter_label(&ch_title, ch_step_count);
            let ch_group: SharedString = format!("order-ch-grp-{ch_idx}").into();

            let cb_rename_ch = on_rename_chapter.clone();
            let cb_delete_ch = on_delete_chapter.clone();
            let cb_press_ch = on_press_chapter.clone();
            let ch_layout = layout.clone();

            let title_el: AnyElement = if let Some((OrderEditTarget::Chapter(id), tf)) =
                active_edit.as_ref()
                && *id == ch_id
            {
                div()
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(tf.clone())
                    .into_any_element()
            } else {
                let display = if ch_title.is_empty() {
                    lang.order_default_chapter_title().to_string()
                } else {
                    ch_title.clone()
                };
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if ch_title.is_empty() {
                        ui.text_3
                    } else {
                        ui.text
                    })
                    .child(display)
                    .into_any_element()
            };

            let ch_row = div()
                .id(("order-chapter-row", ch_id.0.as_u128() as usize))
                .group(ch_group.clone())
                .relative()
                .w_full()
                .mt(px(if ch_idx == 0 && first_ch_start == 0 {
                    0.0
                } else {
                    8.0
                }))
                .px(px(8.0))
                .py(px(4.5))
                .rounded(px(7.5))
                .bg(ui.hover)
                .border_1()
                .border_color(ui.separator)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(is_ch_dragged, |el| el.opacity(0.4))
                .when(!is_ch_editing, |el| {
                    let cb_press = cb_press_ch.clone();
                    let cb_rename = cb_rename_ch.clone();
                    let drag_lbl = ch_drag_label.clone();
                    el.cursor(CursorStyle::PointingHand).on_mouse_down(
                        MouseButton::Left,
                        move |ev, window, cx| {
                            cx.stop_propagation();
                            if ev.click_count >= 2 {
                                cb_rename(ch_id, window, cx);
                            } else {
                                cb_press(ch_idx, drag_lbl.clone(), ev.position, window, cx);
                            }
                        },
                    )
                })
                .child(
                    canvas(
                        move |bounds, _, _| {
                            ch_layout.borrow_mut().chapters.push((ch_idx, bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(
                    div()
                        .w(px(2.5))
                        .h(px(12.0))
                        .rounded_full()
                        .bg(accent)
                        .flex_shrink_0(),
                )
                .child(title_el)
                // Unified muted action cluster: pencil + delete gently appear on chapter hover
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(1.0))
                        .flex_shrink_0()
                        .when(!is_ch_editing, |el| {
                            let cb_rename = cb_rename_ch.clone();
                            let grp = ch_group.clone();
                            el.child(
                                div()
                                    .id(("order-ch-rename", ch_id.0.as_u128() as usize))
                                    .w(px(19.0))
                                    .h(px(19.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(grp, |s| s.opacity(1.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(panel_bg))
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        cb_rename(ch_id, window, cx);
                                    })
                                    .child(icon_pencil(11.0, muted_icon)),
                            )
                        })
                        .child(
                            div()
                                .id(("order-ch-del", ch_id.0.as_u128() as usize))
                                .w(px(19.0))
                                .h(px(19.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(ch_group, |s| s.opacity(1.0))
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(panel_bg))
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    cx.stop_propagation();
                                    cb_delete_ch(ch_id, window, cx);
                                })
                                .child(icon_close(11.0, muted_icon)),
                        )
                        .child(
                            div()
                                .cursor(CursorStyle::OpenHand)
                                .child(icon_grip(12.5, muted_icon)),
                        ),
                );

            list = list.child(ch_row);

            // Continuous left-railed child group for steps owned by this chapter
            let mut ch_body = div()
                .ml(px(11.0))
                .pl(px(8.0))
                .pt(px(2.0))
                .pb(px(1.0))
                .border_l_1()
                .border_color(ui.border)
                .flex()
                .flex_col();

            let next_ch_opt = (ch_idx + 1 < board.chapters.len()).then_some(ch_idx + 1);
            if start == end {
                // Empty chapter still provides an explicit drop slot inside it
                let inside_slot = StepSlot {
                    step_idx: start,
                    before_chapter_idx: next_ch_opt,
                };
                if dragging_chapter.is_none() {
                    ch_body = ch_body.child(render_slot(
                        inside_slot,
                        active_step_slot == Some(inside_slot),
                        layout.clone(),
                    ));
                }
            } else {
                for step_idx in start..end {
                    let slot_before = StepSlot {
                        step_idx,
                        before_chapter_idx: next_ch_opt,
                    };
                    if dragging_chapter.is_none() {
                        ch_body = ch_body.child(render_slot(
                            slot_before,
                            active_step_slot == Some(slot_before),
                            layout.clone(),
                        ));
                    }
                    ch_body = ch_body.child(build_step_row(step_idx));
                }
                // Trailing drop slot at the bottom of the very last chapter
                if next_ch_opt.is_none() && dragging_chapter.is_none() {
                    let tail_slot = StepSlot {
                        step_idx: end,
                        before_chapter_idx: None,
                    };
                    ch_body = ch_body.child(render_slot(
                        tail_slot,
                        active_step_slot == Some(tail_slot),
                        layout.clone(),
                    ));
                }
            }

            list = list.child(ch_body);
        }

        if !board.chapters.is_empty() && dragging_chapter.is_some() {
            list = list.child(render_chapter_drop_bar(
                active_chapter_slot == Some(board.chapters.len()),
            ));
        }

        list.into_any_element()
    };

    // Calm bottom footer: Speaker Notes drawer toggle + per-board top chapter progress switch
    let show_progress = board.show_progress;
    let needs_chapter_hint = show_progress && !board.has_effective_chapters();
    let notes_open = active_notes_step.is_some();
    let noted_count = board.noted_step_count();
    let total_steps = board.steps.len();
    let cb_toggle_prog = on_toggle_progress.clone();
    let cb_toggle_notes = on_toggle_notes.clone();
    let notes_footer = (!board.steps.is_empty()).then(|| {
        div()
            .id("order-notes-toggle-row")
            .px(px(12.0))
            .py(px(8.5))
            .border_t_1()
            .border_color(ui.separator)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .flex_shrink_0()
            .when(notes_open, |el| el.bg(accent_soft))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(if notes_open { accent_soft } else { hover_bg }))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                cb_toggle_notes(window, cx);
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon_notes(13.0, if notes_open { accent } else { ui.text_2 }))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if notes_open { accent } else { ui.text_2 })
                            .child(lang.notes_bar_title()),
                    ),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded_full()
                    .bg(if notes_open {
                        accent.opacity(0.16)
                    } else {
                        ui.hover
                    })
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if notes_open {
                        accent
                    } else if noted_count > 0 {
                        ui.text_2
                    } else {
                        ui.text_3
                    })
                    .child(format!("{noted_count}/{total_steps}")),
            )
    });
    let progress_footer = (!board.steps.is_empty()).then(|| {
        let knob_left = if show_progress { 14.0 } else { 2.0 };
        let switch_bg = if show_progress { accent } else { ui.border };
        div()
            .id("order-progress-toggle-row")
            .px(px(12.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(ui.separator)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .flex_shrink_0()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                cb_toggle_prog(!show_progress, window, cx);
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .child(lang.order_show_progress_label()),
                    )
                    .child(
                        div()
                            .relative()
                            .w(px(28.0))
                            .h(px(16.0))
                            .rounded_full()
                            .bg(switch_bg)
                            .flex_shrink_0()
                            .child(
                                div()
                                    .absolute()
                                    .top(px(2.0))
                                    .left(px(knob_left))
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .rounded_full()
                                    .bg(gpui::white()),
                            ),
                    ),
            )
            .when(needs_chapter_hint, |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(ui.text_3)
                        .child(lang.order_show_progress_hint()),
                )
            })
    });

    let panel_layout = layout.clone();
    div()
        .id("playback-order-panel")
        .absolute()
        .left(px(ORDER_PANEL_LEFT))
        .top(px(top_offset))
        .bottom(px(16.0))
        .w(px(ORDER_PANEL_WIDTH))
        .rounded(px(ui.panel_radius))
        .bg(ui.panel.opacity(0.96))
        .border_1()
        .border_color(ui.border)
        .shadow(panel_shadows)
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, {
            let cb_commit = on_commit_edit.clone();
            move |_: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                cb_commit(window, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let cb_commit = on_commit_edit;
            move |_: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                cb_commit(window, cx);
            }
        })
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            canvas(
                move |bounds, _, _| {
                    panel_layout.borrow_mut().panel_bounds = Some(bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(header)
        .when_some(revisit_pick_after, |el, after| {
            let cb_cancel = on_cancel_revisit_pick.clone();
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(6.5))
                    .bg(accent_soft)
                    .border_b_1()
                    .border_color(accent.opacity(0.22))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(icon_undo(11.5, accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.order_pick_revisit_banner(after + 1)),
                            ),
                    )
                    .child(
                        div()
                            .id("order-pick-revisit-cancel")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(panel_bg)
                            .border_1()
                            .border_color(border_col)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                cb_cancel(window, cx);
                            })
                            .child(lang.order_pick_revisit_cancel()),
                    ),
            )
        })
        .child(body)
        .when_some(notes_footer, |el, footer| el.child(footer))
        .when_some(progress_footer, |el, footer| el.child(footer))
        .into_any_element()
}

/// Render the compact floating pill that follows the crosshair cursor while picking a revisit target.
pub fn render_revisit_pick_cursor(
    pos: Point<Pixels>,
    target_name: Option<&str>,
    ui: &UiTheme,
    lang: Lang,
) -> AnyElement {
    let x = f32::from(pos.x) + 14.0;
    let y = f32::from(pos.y) - 14.0;
    let shadow = vec![BoxShadow {
        color: gpui::black().opacity(0.14),
        offset: point(px(0.0), px(6.0)),
        blur_radius: px(18.0),
        spread_radius: px(0.0),
        inset: false,
    }];
    let label = match target_name {
        Some(name) if !name.is_empty() => lang.order_pick_revisit_cursor_target(name),
        _ => lang.order_pick_revisit_cursor().to_string(),
    };

    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .max_w(px(240.0))
        .px(px(9.0))
        .py(px(4.5))
        .rounded(px(8.0))
        .bg(ui.panel.opacity(0.98))
        .border_1()
        .border_color(ui.accent)
        .shadow(shadow)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(icon_undo(11.5, ui.accent))
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.text)
                .child(label),
        )
        .into_any_element()
}

/// Render the floating ghost chip that follows the pointer during an active playback-order drag.
pub fn render_order_drag_ghost(drag: &OrderDragState, ui: &UiTheme) -> AnyElement {
    let x = f32::from(drag.current_pos.x) + 12.0;
    let y = f32::from(drag.current_pos.y) - 14.0;
    let shadow = vec![BoxShadow {
        color: gpui::black().opacity(0.14),
        offset: point(px(0.0), px(6.0)),
        blur_radius: px(18.0),
        spread_radius: px(0.0),
        inset: false,
    }];

    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .max_w(px(220.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .bg(ui.panel.opacity(0.98))
        .border_1()
        .border_color(ui.accent)
        .shadow(shadow)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .when(drag.copy_revisit, |el| {
            el.child(icon_undo(11.5, ui.accent))
        })
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.text)
                .child(drag.label.clone()),
        )
        .into_any_element()
}

fn node_chip_label(node: &Node, lang: Lang) -> String {
    let name = node.display_name();
    if !name.is_empty() {
        return name;
    }
    match node.content {
        NodeContent::Text { .. } => lang.order_node_fallback_text().to_string(),
        NodeContent::Image { .. } => lang.order_node_fallback_image().to_string(),
        NodeContent::Code { .. } => lang.order_node_fallback_code().to_string(),
        NodeContent::Sticky { .. } => lang.order_node_fallback_sticky().to_string(),
        NodeContent::Stat { .. } => lang.order_node_fallback_stat().to_string(),
        NodeContent::Bar { .. } => lang.order_node_fallback_bar().to_string(),
        NodeContent::Stamp { .. } => lang.order_node_fallback_stamp().to_string(),
        NodeContent::Video { .. } => lang.order_node_fallback_video().to_string(),
    }
}

fn build_step_drag_label(board: &Board, step_idx: usize, group: &[NodeId], lang: Lang) -> String {
    let custom = board.step_custom_name(step_idx);
    if !custom.is_empty() {
        return format!("{} · {custom}", step_idx + 1);
    }
    if group.len() == 1
        && let Some(node) = board.node(group[0])
    {
        return format!("{} · {}", step_idx + 1, node_chip_label(node, lang));
    }
    lang.order_drag_step_label(step_idx + 1, group.len())
}

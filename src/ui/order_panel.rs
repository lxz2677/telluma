//! Collapsible left Playback Order panel (`⌘\`) for reordering, merging, and splitting
//! card-level playback steps (`docs/edit-mode.md`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, CursorStyle, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Point, Window, canvas, div, point, prelude::*, px,
};

use crate::engine::EditorState;
use crate::i18n::Lang;
use crate::model::{Board, Node, NodeContent, NodeId};
use crate::theme::UiTheme;

use super::icons::{icon_close, icon_grip, icon_list_order};

/// Screen-space left margin of the playback order panel & collapsed toggle pill.
pub const ORDER_PANEL_LEFT: f32 = 16.0;
/// Width of the expanded playback order panel (`docs/edit-mode.md`).
pub const ORDER_PANEL_WIDTH: f32 = 268.0;
/// Top offset of the playback order panel (clears macOS traffic lights).
pub const ORDER_PANEL_TOP: f32 = 52.0;
/// Left offset of the vertical creation tool strip when the panel is collapsed.
pub const TOOL_STRIP_LEFT_CLOSED: f32 = 20.0;
/// Left offset of the vertical creation tool strip when the panel is expanded.
pub const TOOL_STRIP_LEFT_OPEN: f32 = ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 12.0;
/// Pointer drag movement threshold (px) before a press inside the panel becomes a drag.
pub const ORDER_DRAG_THRESHOLD_PX: f32 = 4.0;

/// What item is currently being pressed or dragged inside the playback order panel.
#[derive(Debug, Clone)]
pub enum OrderDragKind {
    /// Dragging a single node chip out of `from_step`.
    Node { node_id: NodeId, from_step: usize },
    /// Dragging an entire step row (`from_step`).
    Step { from_step: usize },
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
}

/// Resolved drop target for an active playback-order drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderDropTarget {
    /// Insert dragged node as a standalone step at `insert_step_index` (`0..=steps.len()`).
    NewStepAt(usize),
    /// Move dragged node into `step` at chip index `insert_pos` (`0..=steps[step].len()`).
    IntoStep { step: usize, insert_pos: usize },
    /// Reorder dragged whole step before `insert_before_step` (`0..=steps.len()`).
    MoveStepBefore(usize),
}

/// Live screen-space bounds of the playback order panel rows and chips, captured during prepaint.
#[derive(Default)]
pub struct OrderPanelLayout {
    pub panel_bounds: Option<Bounds<Pixels>>,
    pub steps: Vec<(usize, Bounds<Pixels>)>,
    pub chips: Vec<(usize, usize, NodeId, Bounds<Pixels>)>,
}

impl OrderPanelLayout {
    pub fn clear(&mut self) {
        self.panel_bounds = None;
        self.steps.clear();
        self.chips.clear();
    }

    /// Resolve the live [`OrderDropTarget`] for `drag_kind` at screen `cursor`.
    pub fn resolve_drop_target(
        &self,
        drag_kind: &OrderDragKind,
        cursor: Point<Pixels>,
        step_lens: &[usize],
    ) -> Option<OrderDropTarget> {
        let panel = self.panel_bounds?;
        let cx = f32::from(cursor.x);
        let cy = f32::from(cursor.y);
        let p_left = f32::from(panel.origin.x);
        let p_right = p_left + f32::from(panel.size.width);

        // Allow generous horizontal slack so minor hand drift does not drop the indicator.
        if cx < p_left - 48.0 || cx > p_right + 48.0 {
            return None;
        }

        let step_count = step_lens.len();
        if step_count == 0 {
            return None;
        }

        let mut rows = self.steps.clone();
        rows.sort_by_key(|(idx, _)| *idx);

        match *drag_kind {
            OrderDragKind::Step { .. } => {
                for &(step_idx, bounds) in &rows {
                    let mid_y =
                        f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    if cy < mid_y {
                        return Some(OrderDropTarget::MoveStepBefore(step_idx));
                    }
                }
                Some(OrderDropTarget::MoveStepBefore(step_count))
            }
            OrderDragKind::Node { from_step, .. } => {
                // 1. Check whether the pointer lies vertically inside a step row.
                for &(step_idx, bounds) in &rows {
                    let top = f32::from(bounds.origin.y);
                    let h = f32::from(bounds.size.height).max(1.0);
                    let bottom = top + h;
                    if cy >= top && cy <= bottom {
                        let rel = (cy - top) / h;
                        if rel < 0.28 {
                            return Some(OrderDropTarget::NewStepAt(step_idx));
                        }
                        if rel > 0.72 {
                            return Some(OrderDropTarget::NewStepAt(step_idx + 1));
                        }
                        // Middle zone: merge into this step (or reorder within it if multi-node).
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

                // 2. Pointer is in a gap between rows, above step 0, or below the last step.
                for &(step_idx, bounds) in &rows {
                    let mid_y =
                        f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    if cy < mid_y {
                        return Some(OrderDropTarget::NewStepAt(step_idx));
                    }
                }
                Some(OrderDropTarget::NewStepAt(step_count))
            }
        }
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
    pub on_click_step: Box<dyn Fn(usize, &mut Window, &mut App)>,
    pub on_press_step: Box<dyn Fn(usize, String, Point<Pixels>, &mut Window, &mut App)>,
    pub on_press_node: Box<dyn Fn(NodeId, usize, String, Point<Pixels>, &mut Window, &mut App)>,
}

/// Render the compact top-left toggle pill when the Playback Order panel is collapsed.
pub fn render_order_toggle_pill(
    step_count: usize,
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
        .top(px(ORDER_PANEL_TOP))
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
pub fn render_order_panel(
    board: &Board,
    editor: &EditorState,
    active_drag: Option<&OrderDragState>,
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

    let on_close = Rc::new(cb.on_close);
    let on_click_step = Rc::new(cb.on_click_step);
    let on_press_step = Rc::new(cb.on_press_step);
    let on_press_node = Rc::new(cb.on_press_node);

    let active_target = active_drag.filter(|d| d.started).and_then(|d| d.target);
    let dragging_step = active_drag.filter(|d| d.started).and_then(|d| match d.kind {
        OrderDragKind::Step { from_step } => Some(from_step),
        OrderDragKind::Node { .. } => None,
    });
    let dragging_node = active_drag.filter(|d| d.started).and_then(|d| match d.kind {
        OrderDragKind::Node { node_id, .. } => Some(node_id),
        OrderDragKind::Step { .. } => None,
    });

    let horizontal_slot_index = match active_target {
        Some(OrderDropTarget::NewStepAt(idx)) | Some(OrderDropTarget::MoveStepBefore(idx)) => {
            Some(idx)
        }
        _ => None,
    };

    let render_h_indicator = |active: bool| {
        let mut bar = div()
            .h(px(4.0))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .px(px(4.0));
        if active {
            bar = bar
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(accent))
                .child(div().flex_1().h(px(2.0)).rounded_full().bg(accent));
        }
        bar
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
        );

    // Body: empty onboarding state OR scrollable step list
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

        for (step_idx, group) in board.steps.iter().enumerate() {
            list = list.child(render_h_indicator(horizontal_slot_index == Some(step_idx)));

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

            let step_label = build_step_drag_label(board, step_idx, group, lang);
            let cb_click_step = on_click_step.clone();
            let cb_press_step = on_press_step.clone();
            let step_layout = layout.clone();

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
                let is_chip_dragged = dragging_node == Some(nid);
                let label = node_chip_label(node, lang);

                let cb_press_n = on_press_node.clone();
                let chip_layout = layout.clone();
                let drag_label = label.clone();

                let chip = div()
                    .id(("order-chip", nid.0.as_u128() as usize))
                    .relative()
                    .max_w_full()
                    .min_h(px(26.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(7.0))
                    .bg(if is_sel { panel_bg } else { ui.hover })
                    .border_1()
                    .border_color(if is_sel { accent } else { border_col })
                    .flex()
                    .flex_row()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(is_chip_dragged, |el| el.opacity(0.35))
                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                        cx.stop_propagation();
                        cb_press_n(nid, step_idx, drag_label.clone(), ev.position, window, cx);
                    })
                    // Zero-cost bounds observer for pointer drag-and-drop hit testing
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
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .font_weight(if is_sel {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(ui.text)
                            .child(label),
                    );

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

            let step_row = div()
                .id(("order-step-row", step_idx))
                .relative()
                .w_full()
                .px(px(6.0))
                .py(px(5.0))
                .rounded(px(9.0))
                .bg(row_bg)
                .border_1()
                .border_color(row_border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .when(is_row_dragged, |el| el.opacity(0.4))
                .when(!step_has_selected && !is_merge_target, |el| {
                    el.hover(move |s| s.bg(hover_bg))
                })
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    cb_press_step(step_idx, step_label.clone(), ev.position, window, cx);
                })
                // Zero-cost bounds observer for step row drop zones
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
                // Step number badge (click selects step & flies camera)
                .child(
                    div()
                        .id(("order-step-badge", step_idx))
                        .w(px(21.0))
                        .h(px(21.0))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(if step_has_selected { accent } else { ui.badge })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .cursor(CursorStyle::PointingHand)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            cb_click_step(step_idx, window, cx);
                        })
                        .child(format!("{}", step_idx + 1)),
                )
                .child(chips_wrap)
                // Right-side drag grip handle
                .child(
                    div()
                        .flex_shrink_0()
                        .cursor(CursorStyle::OpenHand)
                        .child(icon_grip(14.0, ui.drag_handle)),
                );

            list = list.child(step_row);
        }

        // Bottom drop slot (after the last step)
        list = list.child(render_h_indicator(
            horizontal_slot_index == Some(board.steps.len()),
        ));

        list.into_any_element()
    };

    let panel_layout = layout.clone();
    div()
        .id("playback-order-panel")
        .absolute()
        .left(px(ORDER_PANEL_LEFT))
        .top(px(ORDER_PANEL_TOP))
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
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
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
        .child(body)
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
        .max_w(px(210.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .bg(ui.panel.opacity(0.98))
        .border_1()
        .border_color(ui.accent)
        .shadow(shadow)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ui.text)
        .child(drag.label.clone())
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
    }
}

fn build_step_drag_label(board: &Board, step_idx: usize, group: &[NodeId], lang: Lang) -> String {
    if group.len() == 1
        && let Some(node) = board.node(group[0])
    {
        return format!("{} · {}", step_idx + 1, node_chip_label(node, lang));
    }
    lang.order_drag_step_label(step_idx + 1, group.len())
}

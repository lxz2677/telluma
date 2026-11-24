//! Camera math, coordinate transforms, viewport framing, and cubic-Bezier transitions
//! (pure logic; no GPUI dependency).

/// Minimum allowed interactive zoom scale in edit mode.
pub const MIN_ZOOM: f32 = 0.1;
/// Maximum allowed interactive zoom scale in edit mode.
pub const MAX_ZOOM: f32 = 3.0;

/// Base world-space spacing between background grid dots.
pub const BASE_DOT_SPACING: f32 = 28.0;
/// Camera scale at which the dot grid finishes fading out completely (`20%`).
pub const DOT_FADE_MIN_SCALE: f32 = 0.20;
/// Camera scale at which the dot grid begins fading out when zooming out (`40%`).
pub const DOT_FADE_MAX_SCALE: f32 = 0.40;

/// Extra top safe margin (px) reserved when the play-mode chapter progress bar is visible.
pub const PLAY_PROGRESS_TOP_INSET: f32 = 42.0;

/// Uniform world-locked dot-grid parameters (never jumps across zoom levels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DotGridParams {
    /// Screen-space distance between adjacent dots (`BASE_DOT_SPACING * s`).
    pub spacing: f32,
    /// Uniform opacity multiplier (`0.0..=1.0`), fading smoothly between 40% and 20% zoom.
    pub opacity: f32,
}

/// 2D point in either world or screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

impl Point2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance_to(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// 2D extent (width and height).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size2 {
    pub w: f32,
    pub h: f32,
}

impl Size2 {
    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}

/// Axis-aligned rectangle defined by top-left origin and size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Build a normalized non-negative rectangle spanning any two opposite corner points.
    pub fn from_points(a: Point2, b: Point2) -> Self {
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let x1 = a.x.max(b.x);
        let y1 = a.y.max(b.y);
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center(self) -> Point2 {
        Point2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn contains(self, point: Point2) -> bool {
        point.x >= self.x && point.x <= self.right() && point.y >= self.y && point.y <= self.bottom()
    }

    /// Whether two axis-aligned rectangles overlap or touch along an edge.
    pub fn intersects(self, other: Self) -> bool {
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    /// Whether `inner` lies strictly inside `self` without touching or crossing any edge.
    pub fn strictly_contains_rect(self, inner: Self) -> bool {
        inner.x > self.x
            && inner.right() < self.right()
            && inner.y > self.y
            && inner.bottom() < self.bottom()
    }

    /// Return the tight bounding box enclosing both rectangles.
    pub fn union(self, other: Self) -> Self {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Compute the union of a non-empty iterator of rectangles.
    pub fn union_all(iter: impl IntoIterator<Item = Self>) -> Option<Self> {
        iter.into_iter().reduce(Self::union)
    }
}

/// 2D orthographic camera mapping world coordinates to screen coordinates via
/// `screen = world * s + (tx, ty)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Uniform zoom scale.
    pub s: f32,
    /// Screen-space X translation.
    pub tx: f32,
    /// Screen-space Y translation.
    pub ty: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            s: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }
}

impl Camera {
    pub const fn new(s: f32, tx: f32, ty: f32) -> Self {
        Self { s, tx, ty }
    }

    /// Default camera for an empty board: scale 1.0 with world origin at viewport center.
    pub fn centered_origin(viewport: Size2) -> Self {
        Self {
            s: 1.0,
            tx: viewport.w * 0.5,
            ty: viewport.h * 0.5,
        }
    }

    /// Convert a world-space point into screen-space coordinates.
    pub fn world_to_screen(self, world: Point2) -> Point2 {
        Point2::new(world.x * self.s + self.tx, world.y * self.s + self.ty)
    }

    /// Convert a screen-space point into world-space coordinates.
    pub fn screen_to_world(self, screen: Point2) -> Point2 {
        let inv = if self.s.abs() > f32::EPSILON {
            1.0 / self.s
        } else {
            1.0
        };
        Point2::new((screen.x - self.tx) * inv, (screen.y - self.ty) * inv)
    }

    /// Convert a world-space rectangle into screen-space coordinates.
    pub fn world_rect_to_screen(self, rect: Rect) -> Rect {
        Rect::new(
            rect.x * self.s + self.tx,
            rect.y * self.s + self.ty,
            rect.w * self.s,
            rect.h * self.s,
        )
    }

    /// Proportionally rescale and re-center the current framing when the window viewport changes
    /// size (e.g. `⌥⌘R` max 16:9 resize, fullscreen, or window resize), keeping the same world
    /// point centered and maintaining the relative visual size of cards on screen.
    pub fn scale_for_viewport_resize(self, old_vp: Size2, new_vp: Size2) -> Self {
        if old_vp.w <= 1.0 || old_vp.h <= 1.0 || new_vp.w <= 1.0 || new_vp.h <= 1.0 {
            return self;
        }
        let world_center = self.screen_to_world(Point2::new(old_vp.w * 0.5, old_vp.h * 0.5));
        let ratio = (new_vp.w / old_vp.w).min(new_vp.h / old_vp.h);
        let new_s = (self.s * ratio).clamp(MIN_ZOOM, MAX_ZOOM);
        Self {
            s: new_s,
            tx: new_vp.w * 0.5 - world_center.x * new_s,
            ty: new_vp.h * 0.5 - world_center.y * new_s,
        }
    }

    /// Pan the camera by screen-space delta `(dx, dy)`.
    pub fn pan(self, dx: f32, dy: f32) -> Self {
        Self {
            s: self.s,
            tx: self.tx + dx,
            ty: self.ty + dy,
        }
    }

    /// Zoom around a screen-space anchor point so the world point under `anchor` stays fixed.
    pub fn zoom_around(self, anchor: Point2, factor: f32) -> Self {
        let world = self.screen_to_world(anchor);
        let new_s = (self.s * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        Self {
            s: new_s,
            tx: anchor.x - world.x * new_s,
            ty: anchor.y - world.y * new_s,
        }
    }

    /// Linearly interpolate `s`, `tx`, and `ty` between `self` and `target`.
    pub fn lerp(self, target: Self, t: f32) -> Self {
        Self {
            s: self.s + (target.s - self.s) * t,
            tx: self.tx + (target.tx - self.tx) * t,
            ty: self.ty + (target.ty - self.ty) * t,
        }
    }

    /// Perceptually uniform camera interpolation using logarithmic scale (`s0 * (s1 / s0)^t`)
    /// and linear world-space viewport center motion (eliminates late zoom-out acceleration).
    pub fn interpolate_for_viewport(self, target: Self, viewport: Size2, t: f32) -> Self {
        let s0 = self.s.max(MIN_ZOOM);
        let s1 = target.s.max(MIN_ZOOM);
        if (s1 - s0).abs() < 1e-4 {
            return self.lerp(target, t);
        }
        let half_w = viewport.w * 0.5;
        let half_h = viewport.h * 0.5;
        let cx0 = (half_w - self.tx) / s0;
        let cy0 = (half_h - self.ty) / s0;
        let cx1 = (half_w - target.tx) / s1;
        let cy1 = (half_h - target.ty) / s1;

        let s = s0 * (s1 / s0).powf(t);
        let cx = cx0 + (cx1 - cx0) * t;
        let cy = cy0 + (cy1 - cy0) * t;
        Self {
            s,
            tx: half_w - cx * s,
            ty: half_h - cy * s,
        }
    }

    /// Compute a calm distance- and zoom-adaptive flight duration (in seconds) around `base_secs`.
    ///
    /// Short neighbor hops stay nimble (`~0.92x base`), while wide pans or large overview zooms
    /// stretch smoothly (`up to ~1.22x base`) so viewers can follow spatial continuity comfortably.
    pub fn recommended_play_duration(self, target: Self, viewport: Size2, base_secs: f64) -> f64 {
        let s0 = self.s.max(MIN_ZOOM);
        let s1 = target.s.max(MIN_ZOOM);
        let zoom_delta = (s1 / s0).ln().abs();
        let half_w = viewport.w.max(1.0) * 0.5;
        let half_h = viewport.h.max(1.0) * 0.5;
        let dx = (half_w - target.tx) / s1 - (half_w - self.tx) / s0;
        let dy = (half_h - target.ty) / s1 - (half_h - self.ty) / s0;
        let avg_s = (s0 * s1).sqrt();
        let pan_screens = (dx.hypot(dy) * avg_s) / viewport.w.max(1.0);
        let effort = (zoom_delta * 0.75 + pan_screens * 0.55).clamp(0.0, 1.25) as f64;
        base_secs * (0.92 + 0.24 * effort)
    }

    /// World-locked dot-grid spacing and zoom-out fade opacity (zero octave jumps).
    pub fn dot_grid(self) -> DotGridParams {
        let spacing = (BASE_DOT_SPACING * self.s).max(0.0);
        let opacity = ((self.s - DOT_FADE_MIN_SCALE) / (DOT_FADE_MAX_SCALE - DOT_FADE_MIN_SCALE))
            .clamp(0.0, 1.0);
        DotGridParams { spacing, opacity }
    }

    /// Compute the play-mode focus camera framing `bounds` (`docs/play-mode.md`).
    ///
    /// Fits cleanly inside the full visible safe viewport (`safe_top = top + 20` when the chapter
    /// progress bar is shown, otherwise `32px`; `safe_bottom = 32px` since the playback HUD
    /// auto-hides during presentation), using `60%` width for single-card steps and `86%` width
    /// for multi-card steps (capped at `1.6x`).
    pub fn focus_bounds(viewport: Size2, bounds: Rect, multi_node: bool) -> Self {
        Self::focus_bounds_with_top_inset(viewport, bounds, multi_node, 0.0)
    }

    /// Variant of [`Self::focus_bounds`] reserving `top_inset` screen px at the top edge
    /// (used when the play-mode chapter progress bar is visible).
    pub fn focus_bounds_with_top_inset(
        viewport: Size2,
        bounds: Rect,
        multi_node: bool,
        top_inset: f32,
    ) -> Self {
        let vw = viewport.w.max(1.0);
        let vh = viewport.h.max(1.0);
        let top = top_inset.max(0.0);
        let bw = bounds.w.max(1.0);
        let bh = bounds.h.max(1.0);

        let safe_top = if top > 0.0 { top + 20.0 } else { 32.0 };
        let safe_bottom = 32.0;
        let avail_h = (vh - safe_top - safe_bottom).max(1.0);
        let avail_w = if multi_node { vw * 0.86 } else { vw * 0.60 };

        let s = (avail_w / bw).min(avail_h / bh).min(1.6).max(MIN_ZOOM);

        let center = bounds.center();
        let target_cy = safe_top + avail_h * 0.5;
        Self {
            s,
            tx: vw * 0.5 - center.x * s,
            ty: target_cy - center.y * s,
        }
    }

    /// Compute the play-mode overview camera framing all visible elements (`docs/play-mode.md`).
    pub fn overview_bounds(viewport: Size2, bounds: Rect) -> Self {
        Self::overview_bounds_with_top_inset(viewport, bounds, 0.0)
    }

    /// Variant of [`Self::overview_bounds`] reserving `top_inset` screen px at the top edge.
    pub fn overview_bounds_with_top_inset(viewport: Size2, bounds: Rect, top_inset: f32) -> Self {
        let vw = viewport.w.max(1.0);
        let vh = viewport.h.max(1.0);
        let top = top_inset.max(0.0);
        let bw = bounds.w.max(1.0);
        let bh = bounds.h.max(1.0);

        let s = (vw * 0.86 / bw)
            .min((vh - 140.0 - top).max(1.0) * 0.9 / bh)
            .min(1.2)
            .max(MIN_ZOOM);

        let center = bounds.center();
        Self {
            s,
            tx: vw * 0.5 - center.x * s,
            ty: (vh * 0.5 + top * 0.5 - 10.0) - center.y * s,
        }
    }

    /// Compute the edit-mode fit-to-window camera (`⇧1`, `docs/edit-mode.md`).
    ///
    /// Leaves `left_inset` on the left (`330` with the step panel open, `80` when collapsed),
    /// `70` on top for the title bar, and `40` margin on the right/bottom; scale is capped at `1.0`.
    pub fn fit_edit_bounds(viewport: Size2, bounds: Rect, left_inset: f32) -> Self {
        let bw = bounds.w.max(1.0);
        let bh = bounds.h.max(1.0);
        let avail_w = (viewport.w - left_inset - 40.0).max(1.0);
        let avail_h = (viewport.h - 70.0 - 40.0).max(1.0);
        let s = (avail_w / bw).min(avail_h / bh).min(1.0).max(MIN_ZOOM);

        Self {
            s,
            tx: left_inset + (avail_w - bw * s) * 0.5 - bounds.x * s,
            ty: 70.0 + (avail_h - bh * s) * 0.5 - bounds.y * s,
        }
    }

    /// Compute the edit-mode step-panel jump camera (node occupies ~60% of the viewport).
    pub fn focus_edit_step(viewport: Size2, bounds: Rect) -> Self {
        let vw = viewport.w.max(1.0);
        let vh = viewport.h.max(1.0);
        let bw = bounds.w.max(1.0);
        let bh = bounds.h.max(1.0);
        let s = (vw * 0.6 / bw).min(vh * 0.6 / bh).min(1.2).max(MIN_ZOOM);
        let center = bounds.center();

        Self {
            s,
            tx: vw * 0.5 - center.x * s,
            ty: vh * 0.5 - center.y * s,
        }
    }
}

/// CSS-compatible cubic-Bezier easing curve `cubic-bezier(x1, y1, x2, y2)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Calm cinematic camera flight easing (`cubic-bezier(0.45, 0, 0.15, 1)`): gentle launch,
    /// no abrupt mid-whip, and a long silky deceleration tail into focus.
    pub const CAMERA: Self = Self::new(0.45, 0.0, 0.15, 1.0);
    /// Standard CSS `ease` (`cubic-bezier(0.25, 0.1, 0.25, 1)`).
    pub const EASE: Self = Self::new(0.25, 0.1, 0.25, 1.0);
    /// Node scale & item slide-up easing (`cubic-bezier(0.2, 0.8, 0.2, 1)`).
    pub const SPRING_OUT: Self = Self::new(0.2, 0.8, 0.2, 1.0);
    /// Edge draw-in easing (`cubic-bezier(0.4, 0, 0.2, 1)`).
    pub const EDGE_DRAW: Self = Self::new(0.4, 0.0, 0.2, 1.0);

    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    /// Evaluate the easing curve at normalized time `t` in `0.0..=1.0`.
    pub fn sample(self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }

        // Solve B_x(u) = t using Newton-Raphson with bisection fallback.
        let mut u = t;
        for _ in 0..6 {
            let x_err = bezier_component(u, self.x1, self.x2) - t;
            if x_err.abs() < 1e-6 {
                return bezier_component(u, self.y1, self.y2);
            }
            let dx = bezier_derivative(u, self.x1, self.x2);
            if dx.abs() < 1e-6 {
                break;
            }
            u = (u - x_err / dx).clamp(0.0, 1.0);
        }

        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        for _ in 0..16 {
            let mid = (lo + hi) * 0.5;
            let x = bezier_component(mid, self.x1, self.x2);
            if (x - t).abs() < 1e-6 {
                u = mid;
                break;
            }
            if x < t {
                lo = mid;
            } else {
                hi = mid;
            }
            u = mid;
        }

        bezier_component(u, self.y1, self.y2)
    }
}

fn bezier_component(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

fn bezier_derivative(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Interruptible camera transition interpolating smoothly in world-center + log-scale space.
///
/// Timestamps are explicit `f64` seconds so transitions are deterministic and unit-testable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraTransition {
    from: Camera,
    to: Camera,
    viewport: Option<Size2>,
    start_secs: f64,
    duration_secs: f64,
    easing: CubicBezier,
    active: bool,
}

impl CameraTransition {
    /// Start stationary at `initial`.
    pub fn new(initial: Camera) -> Self {
        Self {
            from: initial,
            to: initial,
            viewport: None,
            start_secs: 0.0,
            duration_secs: 0.0,
            easing: CubicBezier::CAMERA,
            active: false,
        }
    }

    /// Immediately jump to `camera`, cancelling any active animation.
    pub fn snap_to(&mut self, camera: Camera) {
        self.from = camera;
        self.to = camera;
        self.viewport = None;
        self.active = false;
    }

    /// Animate smoothly from the camera's current interpolated position at `now_secs` to `target`.
    pub fn animate_to(
        &mut self,
        target: Camera,
        now_secs: f64,
        duration_secs: f64,
        easing: CubicBezier,
    ) {
        self.animate_with_viewport(target, None, now_secs, duration_secs, easing);
    }

    /// Animate smoothly in world-center + logarithmic scale space for `viewport`.
    pub fn animate_to_viewport(
        &mut self,
        target: Camera,
        viewport: Size2,
        now_secs: f64,
        duration_secs: f64,
        easing: CubicBezier,
    ) {
        self.animate_with_viewport(target, Some(viewport), now_secs, duration_secs, easing);
    }

    fn animate_with_viewport(
        &mut self,
        target: Camera,
        viewport: Option<Size2>,
        now_secs: f64,
        duration_secs: f64,
        easing: CubicBezier,
    ) {
        let current = self.sample(now_secs);
        if duration_secs <= 0.0 || current == target {
            self.snap_to(target);
            return;
        }
        self.from = current;
        self.to = target;
        self.viewport = viewport;
        self.start_secs = now_secs;
        self.duration_secs = duration_secs;
        self.easing = easing;
        self.active = true;
    }

    /// Target camera once the current transition completes.
    pub fn target(&self) -> Camera {
        self.to
    }

    /// Whether the transition is still in progress at `now_secs`.
    pub fn is_animating(&self, now_secs: f64) -> bool {
        self.active && (now_secs - self.start_secs) < self.duration_secs
    }

    /// Whether the camera's zoom scale `s` is actively changing at `now_secs`.
    pub fn is_scale_animating(&self, now_secs: f64) -> bool {
        self.is_animating(now_secs) && (self.from.s - self.to.s).abs() > 0.002
    }

    /// Evaluate the camera at `now_secs`.
    pub fn sample(&self, now_secs: f64) -> Camera {
        if !self.active || self.duration_secs <= 0.0 {
            return self.to;
        }
        let raw_t = ((now_secs - self.start_secs) / self.duration_secs).clamp(0.0, 1.0) as f32;
        if raw_t >= 1.0 {
            return self.to;
        }
        let eased = self.easing.sample(raw_t);
        match self.viewport {
            Some(vp) => self.from.interpolate_for_viewport(self.to, vp, eased),
            None => self.from.lerp(self.to, eased),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn world_screen_roundtrip_and_anchor_zoom() {
        let cam = Camera::new(1.5, 120.0, -40.0);
        let world = Point2::new(250.0, -80.0);
        let screen = cam.world_to_screen(world);
        let back = cam.screen_to_world(screen);
        assert!(approx_eq(back.x, world.x));
        assert!(approx_eq(back.y, world.y));

        // Zooming around an anchor must keep the world point under the anchor stationary.
        let anchor = Point2::new(400.0, 300.0);
        let world_before = cam.screen_to_world(anchor);
        let zoomed = cam.zoom_around(anchor, 1.25);
        let world_after = zoomed.screen_to_world(anchor);
        assert!(approx_eq(world_before.x, world_after.x));
        assert!(approx_eq(world_before.y, world_after.y));

        // Scale clamps to [MIN_ZOOM, MAX_ZOOM].
        assert_eq!(cam.zoom_around(anchor, 100.0).s, MAX_ZOOM);
        assert_eq!(cam.zoom_around(anchor, 0.001).s, MIN_ZOOM);

        // Proportional viewport resize keeps the viewport center locked and scales proportionally.
        let old_vp = Size2::new(1280.0, 800.0);
        let new_vp = Size2::new(1920.0, 1080.0);
        let old_center_world = zoomed.screen_to_world(Point2::new(old_vp.w * 0.5, old_vp.h * 0.5));
        let resized = zoomed.scale_for_viewport_resize(old_vp, new_vp);
        let new_center_world = resized.screen_to_world(Point2::new(new_vp.w * 0.5, new_vp.h * 0.5));
        assert!(approx_eq(old_center_world.x, new_center_world.x));
        assert!(approx_eq(old_center_world.y, new_center_world.y));
        let expected_ratio = (1920.0_f32 / 1280.0).min(1080.0 / 800.0);
        assert!(approx_eq(resized.s, zoomed.s * expected_ratio));
    }

    #[test]
    fn focus_overview_and_fit_formulas_match_spec() {
        let viewport = Size2::new(1440.0, 900.0);
        let single = Rect::new(0.0, 0.0, 400.0, 250.0);

        // Single-node focus: min(1440*0.60/400, (900-64)/250, 1.6) = 1.6, vertically centered.
        let cam_single = Camera::focus_bounds(viewport, single, false);
        assert!(approx_eq(cam_single.s, 1.6));
        let center_screen = cam_single.world_to_screen(single.center());
        assert!(approx_eq(center_screen.x, 720.0));
        assert!(approx_eq(center_screen.y, 450.0));

        // Tall portrait single-node focus fills the full safe vertical band (`vh - (top+20) - 32`).
        let tall = Rect::new(0.0, 0.0, 420.0, 680.0);
        let cam_tall = Camera::focus_bounds_with_top_inset(viewport, tall, false, PLAY_PROGRESS_TOP_INSET);
        let expected_tall_s = (1440.0 * 0.60 / 420.0_f32)
            .min((900.0 - (PLAY_PROGRESS_TOP_INSET + 20.0) - 32.0) / 680.0)
            .min(1.6);
        assert!(approx_eq(cam_tall.s, expected_tall_s));
        let tall_screen = cam_tall.world_rect_to_screen(tall);
        assert!(tall_screen.y >= PLAY_PROGRESS_TOP_INSET + 19.5);
        assert!(tall_screen.bottom() <= viewport.h - 31.5);

        // Multi-node focus frames 86% width and full safe vertical band (`vh - 64` when no top bar).
        let group = Rect::new(500.0, 60.0, 440.0, 830.0);
        let cam_multi = Camera::focus_bounds(viewport, group, true);
        let expected_s = (1440.0 * 0.86 / 440.0_f32)
            .min((900.0 - 64.0) / 830.0)
            .min(1.6);
        assert!(approx_eq(cam_multi.s, expected_s));
        let group_screen = cam_multi.world_rect_to_screen(group);
        assert!(group_screen.y >= 31.5, "top edge must have clear margin");
        assert!(
            group_screen.bottom() <= viewport.h - 31.5,
            "bottom edge must have clear margin"
        );

        // Overview caps scale at 1.2 and reserves 140px vertical space.
        let big = Rect::new(-200.0, -380.0, 3740.0, 1310.0);
        let cam_over = Camera::overview_bounds(viewport, big);
        let expected_over = (1440.0 * 0.86 / 3740.0_f32)
            .min((900.0 - 140.0) * 0.9 / 1310.0)
            .min(1.2);
        assert!(approx_eq(cam_over.s, expected_over));

        // Edit fit leaves left inset (330 with panel open) and caps scale at 1.0.
        let cam_fit = Camera::fit_edit_bounds(viewport, single, 330.0);
        assert!(approx_eq(cam_fit.s, 1.0));
        let screen_rect = cam_fit.world_rect_to_screen(single);
        assert!(screen_rect.x >= 330.0);
        assert!(screen_rect.y >= 70.0);
    }

    #[test]
    fn dot_grid_tracks_zoom_monotonically_and_fades_at_far_zoom() {
        let at_100 = Camera::new(1.0, 0.0, 0.0).dot_grid();
        assert!(approx_eq(at_100.spacing, 28.0));
        assert!(approx_eq(at_100.opacity, 1.0));

        // Monotonic shrinking across 62% -> 56% -> 40% with zero jumps.
        let at_62 = Camera::new(0.62, 0.0, 0.0).dot_grid();
        let at_56 = Camera::new(0.56, 0.0, 0.0).dot_grid();
        assert!(at_56.spacing < at_62.spacing);
        assert!(approx_eq(at_56.opacity, 1.0));

        // Smooth fade between 40% and 20%.
        let at_30 = Camera::new(0.30, 0.0, 0.0).dot_grid();
        assert!(approx_eq(at_30.opacity, 0.5));

        let at_15 = Camera::new(0.15, 0.0, 0.0).dot_grid();
        assert_eq!(at_15.opacity, 0.0);

        let at_300 = Camera::new(3.0, 0.0, 0.0).dot_grid();
        assert!(approx_eq(at_300.spacing, 84.0));
        assert!(approx_eq(at_300.opacity, 1.0));
    }

    #[test]
    fn cubic_bezier_endpoints_symmetry_and_interrupted_transition() {
        let curve = CubicBezier::CAMERA;
        assert_eq!(curve.sample(0.0), 0.0);
        assert_eq!(curve.sample(1.0), 1.0);
        // Long-tail deceleration curve moves past 0.5 by midpoint while starting gently.
        assert!(curve.sample(0.15) < 0.15);
        assert!(curve.sample(0.5) > 0.5 && curve.sample(0.5) < 0.85);
        assert!(curve.sample(0.75) > 0.85);

        // Retargeting mid-flight starts from the current interpolated camera without jumping.
        let mut trans = CameraTransition::new(Camera::new(1.0, 0.0, 0.0));
        trans.animate_to(Camera::new(2.0, 100.0, 0.0), 0.0, 1.0, CubicBezier::CAMERA);
        let mid = trans.sample(0.5);
        assert!(mid.s > 1.5 && mid.s < 2.0);
        assert!(mid.tx > 50.0 && mid.tx < 100.0);

        trans.animate_to(Camera::new(0.5, -50.0, 20.0), 0.5, 1.0, CubicBezier::CAMERA);
        let right_after_retarget = trans.sample(0.5);
        assert!(approx_eq(right_after_retarget.s, mid.s));
        assert!(approx_eq(right_after_retarget.tx, mid.tx));
        assert!(trans.is_animating(1.0));
        assert!(!trans.is_animating(1.5));
        assert_eq!(trans.sample(2.0), Camera::new(0.5, -50.0, 20.0));
    }

    #[test]
    fn logarithmic_viewport_interpolation_and_adaptive_duration() {
        let vp = Size2::new(1440.0, 900.0);
        let a = Camera::new(1.0, 720.0, 450.0); // world center (0, 0), s = 1.0
        let b = Camera::new(0.25, 720.0 - 200.0 * 0.25, 450.0); // world center (200, 0), s = 0.25

        // At t = 0.5, geometric mean scale is sqrt(1.0 * 0.25) = 0.5 and world center is (100, 0).
        let mid = a.interpolate_for_viewport(b, vp, 0.5);
        assert!(approx_eq(mid.s, 0.5));
        let mid_world_center = mid.screen_to_world(Point2::new(720.0, 450.0));
        assert!(approx_eq(mid_world_center.x, 100.0));
        assert!(approx_eq(mid_world_center.y, 0.0));

        // Wider zoom/pan recommends longer flight duration than a nearby hop.
        let near = Camera::new(1.0, 720.0 - 150.0, 450.0);
        let d_near = a.recommended_play_duration(near, vp, 1.25);
        let d_far = a.recommended_play_duration(b, vp, 1.25);
        assert!(d_far > d_near);
        assert!(d_near >= 1.1 && d_far <= 1.6);
    }

    #[test]
    fn is_scale_animating_distinguishes_zoom_from_pure_pan() {
        let mut trans = CameraTransition::new(Camera::new(1.0, 0.0, 0.0));
        trans.animate_to(Camera::new(1.0, 200.0, -50.0), 0.0, 1.0, CubicBezier::CAMERA);
        assert!(trans.is_animating(0.5));
        assert!(!trans.is_scale_animating(0.5));

        trans.animate_to(Camera::new(0.4, 200.0, -50.0), 1.0, 1.0, CubicBezier::CAMERA);
        assert!(trans.is_scale_animating(1.5));
        assert!(!trans.is_scale_animating(2.1));
    }
}

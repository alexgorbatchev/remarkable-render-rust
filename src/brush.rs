use resvg::tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap,
    PremultipliedColorU8, Stroke, Transform,
};
use rmscene::{DEFAULT_HIGHLIGHTER_COLOR, Line, LineItem, Pen, PenKind, Point};

/// World-to-pixel viewport transform for standalone `.rm` rendering.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewport {
    pub origin_x: f64,
    pub origin_y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub stroke_scale: f64,
    pub width_px: u32,
    pub height_px: u32,
}

impl Viewport {
    pub(crate) fn to_pixel(self, world_x: f64, world_y: f64) -> (f32, f32) {
        (
            ((world_x - self.origin_x) * self.scale_x) as f32,
            ((world_y - self.origin_y) * self.scale_y) as f32,
        )
    }

    pub(crate) fn to_world(self, pixel_x: f64, pixel_y: f64) -> (f64, f64) {
        (
            self.origin_x + pixel_x / self.scale_x,
            self.origin_y + pixel_y / self.scale_y,
        )
    }
}

/// Extract Paper Pro RGBA color extension `[0x84, 0x01, B, G, R, A]` as `[R, G, B, A]`.
pub(crate) fn extract_rgba_extension(data: &[u8]) -> Option<[u8; 4]> {
    let index = data.windows(2).position(|w| w == [0x84, 0x01])?;
    let bgra = data.get(index + 2..index + 6)?;
    Some([bgra[2], bgra[1], bgra[0], bgra[3]])
}

#[derive(Clone, Copy, Debug)]
struct ResolvedColor {
    r: u8,
    g: u8,
    b: u8,
    alpha: f32,
}

fn resolve_stroke_color(kind: PenKind, item: &LineItem, line: &Line) -> ResolvedColor {
    let ext = extract_rgba_extension(&item.extra_value_data);
    match kind {
        PenKind::Highlighter => {
            if let Some([r, g, b, a]) = ext {
                let alpha = if (1..=254).contains(&a) {
                    f32::from(a) / 255.0
                } else {
                    0.35
                };
                ResolvedColor { r, g, b, alpha }
            } else {
                let c = if line.color.0 == 0 {
                    DEFAULT_HIGHLIGHTER_COLOR
                } else {
                    line.color.rgb()
                };
                ResolvedColor {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    alpha: 0.35,
                }
            }
        }
        PenKind::Shader => {
            if let Some([r, g, b, a]) = ext {
                let alpha = if (1..=254).contains(&a) {
                    f32::from(a) / 255.0
                } else {
                    0.16
                };
                ResolvedColor { r, g, b, alpha }
            } else {
                let c = line.color.rgb();
                ResolvedColor {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    alpha: 0.16,
                }
            }
        }
        _ => {
            // Empirical Paper Pro hardware behavior: non-translucent brushes read the
            // `[0x84, 0x01, B, G, R, A]` color override only when `line.color` is
            // `PenColor::Highlight` (9); other pen colors (e.g. Black = 0) ignore it.
            if line.color.0 == 9
                && let Some([r, g, b, a]) = ext
            {
                let alpha = if a > 0 { f32::from(a) / 255.0 } else { 1.0 };
                ResolvedColor { r, g, b, alpha }
            } else {
                let c = line.color.rgb();
                ResolvedColor {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    alpha: 1.0,
                }
            }
        }
    }
}

pub(crate) fn is_translucent_underlay(kind: PenKind) -> bool {
    matches!(kind, PenKind::Highlighter | PenKind::Shader)
}

pub(crate) fn is_eraser(kind: PenKind) -> bool {
    matches!(kind, PenKind::Eraser | PenKind::EraserArea)
}

pub(crate) fn pen_kind(line: &Line) -> PenKind {
    Pen::new(line.tool, line.color, line.thickness_scale).kind
}

/// Render a single line item onto the ink layer pixmap.
pub(crate) fn render_line_item(ink: &mut Pixmap, viewport: Viewport, item: &LineItem, line: &Line) {
    if line.points.is_empty() {
        return;
    }
    let kind = pen_kind(line);
    if kind == PenKind::EraserArea {
        render_eraser(ink, viewport, line, true);
        return;
    }
    if kind == PenKind::Eraser {
        render_eraser(ink, viewport, line, false);
        return;
    }

    let color = resolve_stroke_color(kind, item, line);
    match kind {
        PenKind::Highlighter => render_highlighter(ink, viewport, line, color),
        PenKind::Shader => render_shader(ink, viewport, line, color),
        PenKind::Fineliner => render_fineliner(ink, viewport, line, color),
        PenKind::Pencil
        | PenKind::MechanicalPencil
        | PenKind::Paintbrush
        | PenKind::Calligraphy
        | PenKind::Ballpoint
        | PenKind::Marker => render_modulated_brush(ink, viewport, line, kind, color),
        PenKind::Eraser | PenKind::EraserArea => unreachable!(),
    }
}

fn base_point_width(p: &Point, fallback: f64) -> f64 {
    if p.width > 0 {
        f64::from(p.width) / 4.0
    } else {
        fallback
    }
}

fn render_eraser(ink: &mut Pixmap, viewport: Viewport, line: &Line, fill_area: bool) {
    let mut pb = PathBuilder::new();
    let mut started = false;
    for p in &line.points {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        let (x, y) = viewport.to_pixel(f64::from(p.x), f64::from(p.y));
        if !started {
            pb.move_to(x, y);
            started = true;
        } else {
            pb.line_to(x, y);
        }
    }
    if !started {
        return;
    }
    let mut paint = Paint {
        anti_alias: true,
        blend_mode: BlendMode::Clear,
        ..Paint::default()
    };
    paint.set_color_rgba8(0, 0, 0, 255);

    if fill_area && line.points.len() >= 3 {
        pb.close();
        if let Some(path) = pb.finish() {
            ink.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        return;
    }

    let width_rm = line
        .points
        .iter()
        .find(|p| p.width > 0)
        .map(|p| f64::from(p.width) / 4.0)
        .unwrap_or_else(|| (line.thickness_scale.max(0.5) * 8.0).max(4.0));
    let width_px = (width_rm * viewport.stroke_scale).max(1.0) as f32;
    if line.points.len() == 1 {
        let (x, y) = viewport.to_pixel(f64::from(line.points[0].x), f64::from(line.points[0].y));
        let mut dot = PathBuilder::new();
        dot.push_circle(x, y, width_px * 0.5);
        if let Some(path) = dot.finish() {
            ink.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        return;
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: width_px,
            line_cap: LineCap::Square,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        ink.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn render_highlighter(ink: &mut Pixmap, viewport: Viewport, line: &Line, color: ResolvedColor) {
    let default_w = 30.0 * line.thickness_scale.clamp(0.5, 4.0);
    let width_rm = average_point_width(&line.points, default_w);
    let width_px = (width_rm * viewport.stroke_scale).max(1.5) as f32;
    render_uniform_path(
        ink,
        viewport,
        &line.points,
        width_px,
        LineCap::Square,
        color,
        BlendMode::Multiply,
    );
}

fn render_shader(ink: &mut Pixmap, viewport: Viewport, line: &Line, color: ResolvedColor) {
    // Check whether shader points vary significantly in width or pressure.
    let default_w = 48.0 * line.thickness_scale.clamp(0.5, 4.0);
    let has_point_widths = line.points.iter().any(|p| p.width > 0);
    // When a stroke carries explicit per-point widths, a `width == 0` endpoint is a
    // zero-width tapered tip rather than a missing width that should snap to `default_w`.
    let zero_width_fallback = if has_point_widths { 0.5 } else { default_w };
    let (min_w, max_w) = line
        .points
        .iter()
        .map(|p| base_point_width(p, zero_width_fallback))
        .fold((f64::INFINITY, 0.0_f64), |(lo, hi), w| {
            (lo.min(w), hi.max(w))
        });

    if line.points.len() >= 2 && (max_w - min_w) > 2.0 {
        // Use single-stroke buffered max-coverage rasterization with subtractive Multiply
        // blending matching reMarkable Paper Pro's shader ink compositing.
        render_buffered_variable_stroke(
            ink,
            viewport,
            line,
            color,
            GrainMode::None,
            true,
            |p, _prev, _angle, _last_w| {
                let w = base_point_width(p, zero_width_fallback);
                let pressure = f64::from(p.pressure) / 255.0;
                let width = (w * (0.85 + 0.30 * pressure)).max(0.8);
                let alpha = (0.75 + 0.25 * pressure).clamp(0.5, 1.0) as f32;
                (width, alpha)
            },
        );
    } else {
        let width_rm = average_point_width(&line.points, default_w);
        let width_px = (width_rm * viewport.stroke_scale).max(2.0) as f32;
        render_uniform_path(
            ink,
            viewport,
            &line.points,
            width_px,
            LineCap::Round,
            color,
            BlendMode::Multiply,
        );
    }
}

fn render_fineliner(ink: &mut Pixmap, viewport: Viewport, line: &Line, color: ResolvedColor) {
    let default_w = (line.thickness_scale.max(0.25) * 2.4).max(1.0);
    let width_rm = average_point_width(&line.points, default_w);
    let width_px = (width_rm * viewport.stroke_scale).max(0.8) as f32;
    render_uniform_path(
        ink,
        viewport,
        &line.points,
        width_px,
        LineCap::Round,
        color,
        BlendMode::SourceOver,
    );
}

fn average_point_width(points: &[Point], fallback: f64) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for p in points {
        if p.width > 0 {
            sum += f64::from(p.width) / 4.0;
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f64
    } else {
        fallback
    }
}

fn render_uniform_path(
    ink: &mut Pixmap,
    viewport: Viewport,
    points: &[Point],
    width_px: f32,
    line_cap: LineCap,
    color: ResolvedColor,
    blend_mode: BlendMode,
) {
    let mut paint = Paint {
        anti_alias: true,
        blend_mode,
        ..Paint::default()
    };
    let alpha_u8 = (color.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if alpha_u8 == 0 {
        return;
    }
    paint.set_color_rgba8(color.r, color.g, color.b, alpha_u8);

    let finite: Vec<(f32, f32)> = points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| viewport.to_pixel(f64::from(p.x), f64::from(p.y)))
        .collect();
    if finite.is_empty() {
        return;
    }
    if finite.len() == 1 {
        let (x, y) = finite[0];
        let mut pb = PathBuilder::new();
        pb.push_circle(x, y, (width_px * 0.5).max(0.5));
        if let Some(path) = pb.finish() {
            ink.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        return;
    }

    let mut pb = PathBuilder::new();
    pb.move_to(finite[0].0, finite[0].1);
    for &(x, y) in &finite[1..] {
        pb.line_to(x, y);
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: width_px,
            line_cap,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        ink.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GrainMode {
    None,
    Pencil,
    MechanicalPencil,
    PaintbrushDry,
}

fn render_modulated_brush(
    ink: &mut Pixmap,
    viewport: Viewport,
    line: &Line,
    kind: PenKind,
    color: ResolvedColor,
) {
    let scale = line.thickness_scale.max(0.25);
    let has_point_widths = line.points.iter().any(|p| p.width > 0);
    let point_width = |p: &Point, fallback: f64| -> f64 {
        if has_point_widths {
            base_point_width(p, 0.5)
        } else {
            base_point_width(p, fallback)
        }
    };
    let grain_mode = match kind {
        PenKind::Pencil => GrainMode::Pencil,
        PenKind::MechanicalPencil => GrainMode::MechanicalPencil,
        PenKind::Paintbrush => GrainMode::PaintbrushDry,
        _ => GrainMode::None,
    };

    // Classic oblique calligraphy nib angle (~35 degrees).
    const CALLIGRAPHY_NIB_ANGLE: f64 = 0.610_865_238;

    render_buffered_variable_stroke(
        ink,
        viewport,
        line,
        color,
        grain_mode,
        false,
        |p, _prev, seg_angle, last_w| {
            let pressure = f64::from(p.pressure) / 255.0;
            let speed = f64::from(p.speed) / 4.0;
            let speed_norm = (speed / 60.0).clamp(0.0, 1.0);
            let tilt_rad = f64::from(p.direction) * std::f64::consts::TAU / 255.0;

            match kind {
                PenKind::Pencil => {
                    let base = point_width(p, scale * 2.5);
                    let width = (base * (0.55 + 0.70 * pressure) - 0.15 * speed_norm)
                        .clamp(0.6, scale * 14.0);
                    let opacity = (0.14 + 0.84 * pressure.powf(1.15) - 0.12 * speed_norm)
                        .clamp(0.08, 0.96) as f32;
                    (width, opacity)
                }
                PenKind::MechanicalPencil => {
                    let base = point_width(p, scale * 1.4);
                    let width = (base * (0.75 + 0.35 * pressure)).clamp(0.5, scale * 6.0);
                    let opacity =
                        (0.32 + 0.58 * pressure - 0.08 * speed_norm).clamp(0.22, 0.90) as f32;
                    (width, opacity)
                }
                PenKind::Paintbrush => {
                    let base = point_width(p, scale * 5.0);
                    let target = (base * (0.25 + 0.95 * pressure.powf(1.1))
                        - 0.25 * tilt_rad.sin().abs()
                        - 0.35 * speed_norm)
                        .max(0.6);
                    let width = if last_w > 0.0 {
                        0.75 * target + 0.25 * last_w
                    } else {
                        target
                    };
                    let intensity = (0.14 + 0.86 * pressure.powf(0.65) - 0.14 * speed_norm)
                        .clamp(0.12, 1.0) as f32;
                    (width, intensity)
                }
                PenKind::Calligraphy => {
                    let base = point_width(p, scale * 4.5);
                    // Broad chiseled nib: widest perpendicular to nib angle, thinnest parallel.
                    let nib_factor = if let Some(angle) = seg_angle {
                        0.28 + 0.72 * (angle - CALLIGRAPHY_NIB_ANGLE).sin().abs()
                    } else {
                        0.65
                    };
                    let target = (base * (0.45 + 0.85 * pressure) * nib_factor).max(0.6);
                    let width = if last_w > 0.0 {
                        0.80 * target + 0.20 * last_w
                    } else {
                        target
                    };
                    let opacity = (0.82 + 0.18 * pressure).clamp(0.75, 1.0) as f32;
                    (width, opacity)
                }
                PenKind::Ballpoint => {
                    let base = point_width(p, scale * 1.8);
                    let width = (base * (0.65 + 0.55 * pressure) - 0.20 * speed_norm).max(0.5);
                    let opacity =
                        (0.55 + 0.45 * pressure - 0.08 * speed_norm).clamp(0.35, 1.0) as f32;
                    (width, opacity)
                }
                PenKind::Marker => {
                    let base = point_width(p, scale * 4.0);
                    let target =
                        (base * (0.75 + 0.35 * pressure) - 0.20 * tilt_rad.cos().abs()).max(1.0);
                    let width = if last_w > 0.0 {
                        0.85 * target + 0.15 * last_w
                    } else {
                        target
                    };
                    (width, 0.95)
                }
                _ => (point_width(p, scale * 2.0).max(0.8), 1.0),
            }
        },
    );
}

#[derive(Clone, Copy)]
struct SamplePoint {
    px: f32,
    py: f32,
    radius_px: f32,
    alpha: f32,
}

fn render_buffered_variable_stroke<F>(
    ink: &mut Pixmap,
    viewport: Viewport,
    line: &Line,
    color: ResolvedColor,
    grain_mode: GrainMode,
    multiply: bool,
    mut eval_point: F,
) where
    F: FnMut(&Point, Option<&Point>, Option<f64>, f64) -> (f64, f32),
{
    let finite_pts: Vec<&Point> = line
        .points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    if finite_pts.is_empty() {
        return;
    }

    let mut samples = Vec::with_capacity(finite_pts.len());
    let mut last_width_rm = 0.0;
    for (idx, p) in finite_pts.iter().enumerate() {
        let prev = idx.checked_sub(1).map(|i| finite_pts[i]);
        let seg_angle = if let Some(prev_pt) = prev {
            let dx = f64::from(p.x - prev_pt.x);
            let dy = f64::from(p.y - prev_pt.y);
            if dx.hypot(dy) > 1e-3 {
                Some(dy.atan2(dx))
            } else {
                None
            }
        } else if let Some(next_pt) = finite_pts.get(idx + 1) {
            let dx = f64::from(next_pt.x - p.x);
            let dy = f64::from(next_pt.y - p.y);
            if dx.hypot(dy) > 1e-3 {
                Some(dy.atan2(dx))
            } else {
                None
            }
        } else {
            None
        };

        let (width_rm, alpha) = eval_point(p, prev, seg_angle, last_width_rm);
        last_width_rm = width_rm;
        let (px, py) = viewport.to_pixel(f64::from(p.x), f64::from(p.y));
        let radius_px = ((width_rm * viewport.stroke_scale) * 0.5).clamp(0.4, 512.0) as f32;
        samples.push(SamplePoint {
            px,
            py,
            radius_px,
            alpha: alpha.clamp(0.0, 1.0),
        });
    }

    // Compute tight pixel bounding box clamped to the canvas.
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for s in &samples {
        min_x = min_x.min(s.px - s.radius_px - 2.0);
        min_y = min_y.min(s.py - s.radius_px - 2.0);
        max_x = max_x.max(s.px + s.radius_px + 2.0);
        max_y = max_y.max(s.py + s.radius_px + 2.0);
    }

    let x0 = (min_x.floor() as i64).clamp(0, i64::from(viewport.width_px)) as u32;
    let y0 = (min_y.floor() as i64).clamp(0, i64::from(viewport.height_px)) as u32;
    let x1 = (max_x.ceil() as i64).clamp(0, i64::from(viewport.width_px)) as u32;
    let y1 = (max_y.ceil() as i64).clamp(0, i64::from(viewport.height_px)) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let bbox_w = x1 - x0;
    let bbox_h = y1 - y0;
    let mut coverage = vec![0u8; (bbox_w as usize) * (bbox_h as usize)];

    if samples.len() == 1 {
        let s = samples[0];
        rasterize_capsule_into_coverage(
            &mut coverage,
            x0,
            y0,
            bbox_w,
            bbox_h,
            s,
            s,
            (s.alpha * 255.0).round() as u8,
        );
    } else {
        for pair in samples.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let seg_alpha = (((a.alpha + b.alpha) * 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            if seg_alpha == 0 {
                continue;
            }
            rasterize_capsule_into_coverage(&mut coverage, x0, y0, bbox_w, bbox_h, a, b, seg_alpha);
        }
    }

    // Apply deterministic world-space texture grain where appropriate.
    if grain_mode != GrainMode::None {
        apply_grain(&mut coverage, x0, y0, bbox_w, bbox_h, viewport, grain_mode);
    }

    // Composite the completed single-stroke coverage onto the ink pixmap once.
    composite_coverage_onto_pixmap(ink, &coverage, x0, y0, bbox_w, bbox_h, color, multiply);
}

#[allow(clippy::too_many_arguments)]
fn rasterize_capsule_into_coverage(
    coverage: &mut [u8],
    bbox_x0: u32,
    bbox_y0: u32,
    bbox_w: u32,
    bbox_h: u32,
    a: SamplePoint,
    b: SamplePoint,
    seg_alpha: u8,
) {
    let seg_min_x = (a.px - a.radius_px).min(b.px - b.radius_px) - 2.0;
    let seg_min_y = (a.py - a.radius_px).min(b.py - b.radius_px) - 2.0;
    let seg_max_x = (a.px + a.radius_px).max(b.px + b.radius_px) + 2.0;
    let seg_max_y = (a.py + a.radius_px).max(b.py + b.radius_px) + 2.0;

    let sx0 =
        (seg_min_x.floor() as i64).clamp(i64::from(bbox_x0), i64::from(bbox_x0 + bbox_w)) as u32;
    let sy0 =
        (seg_min_y.floor() as i64).clamp(i64::from(bbox_y0), i64::from(bbox_y0 + bbox_h)) as u32;
    let sx1 =
        (seg_max_x.ceil() as i64).clamp(i64::from(bbox_x0), i64::from(bbox_x0 + bbox_w)) as u32;
    let sy1 =
        (seg_max_y.ceil() as i64).clamp(i64::from(bbox_y0), i64::from(bbox_y0 + bbox_h)) as u32;
    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }

    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    let Some(mut scratch) = Pixmap::new(sw, sh) else {
        return;
    };

    let mut paint = Paint {
        anti_alias: true,
        blend_mode: BlendMode::SourceOver,
        ..Paint::default()
    };
    paint.set_color(Color::WHITE);

    let ax = a.px - sx0 as f32;
    let ay = a.py - sy0 as f32;
    let bx = b.px - sx0 as f32;
    let by = b.py - sy0 as f32;
    let ra = a.radius_px;
    let rb = b.radius_px;

    let dx = bx - ax;
    let dy = by - ay;
    let dist = dx.hypot(dy);

    // Draw end caps + exact external tangent quad at full opacity into scratch.
    if dist <= (ra - rb).abs() + 1e-4 {
        let (cx, cy, r) = if ra >= rb { (ax, ay, ra) } else { (bx, by, rb) };
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r);
        if let Some(path) = pb.finish() {
            scratch.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    } else {
        let ux = dx / dist;
        let uy = dy / dist;
        let nx = -uy;
        let ny = ux;
        let sin_t = ((ra - rb) / dist).clamp(-1.0, 1.0);
        let cos_t = (1.0 - sin_t * sin_t).max(0.0).sqrt();

        let lx = ux * sin_t + nx * cos_t;
        let ly = uy * sin_t + ny * cos_t;
        let rx = ux * sin_t - nx * cos_t;
        let ry = uy * sin_t - ny * cos_t;

        let mut quad = PathBuilder::new();
        quad.move_to(ax + lx * ra, ay + ly * ra);
        quad.line_to(bx + lx * rb, by + ly * rb);
        quad.line_to(bx + rx * rb, by + ry * rb);
        quad.line_to(ax + rx * ra, ay + ry * ra);
        quad.close();
        if let Some(path) = quad.finish() {
            scratch.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }

        for (cx, cy, r) in [(ax, ay, ra), (bx, by, rb)] {
            let mut cap = PathBuilder::new();
            cap.push_circle(cx, cy, r);
            if let Some(path) = cap.finish() {
                scratch.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    // Merge geometric coverage * seg_alpha into per-stroke max-coverage buffer.
    let pixels = scratch.pixels();
    let ox = (sx0 - bbox_x0) as usize;
    let oy = (sy0 - bbox_y0) as usize;
    let bw = bbox_w as usize;
    let sw_usize = sw as usize;
    for y in 0..(sh as usize) {
        let dst_row = (oy + y) * bw + ox;
        let src_row = y * sw_usize;
        for x in 0..sw_usize {
            let geo = pixels[src_row + x].alpha();
            if geo == 0 {
                continue;
            }
            let modulated = ((u16::from(geo) * u16::from(seg_alpha) + 127) / 255) as u8;
            let dst = &mut coverage[dst_row + x];
            if modulated > *dst {
                *dst = modulated;
            }
        }
    }
}

/// Deterministic 2-octave paper-tooth value noise in `[0.0, 1.0]`.
fn paper_grain(wx: f64, wy: f64) -> f32 {
    let fine = value_noise(wx * 0.65, wy * 0.65);
    let coarse = value_noise(wx * 0.22 + 17.3, wy * 0.22 - 11.7);
    (0.68 * fine + 0.32 * coarse).clamp(0.0, 1.0)
}

fn value_noise(x: f64, y: f64) -> f32 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = (x - ix as f64) as f32;
    let fy = (y - iy as f64) as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);

    let a = hash_cell(ix, iy);
    let b = hash_cell(ix + 1, iy);
    let c = hash_cell(ix, iy + 1);
    let d = hash_cell(ix + 1, iy + 1);

    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

fn hash_cell(x: i64, y: i64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    ((h >> 40) as f32) / ((1u32 << 24) as f32)
}

fn apply_grain(
    coverage: &mut [u8],
    bbox_x0: u32,
    bbox_y0: u32,
    bbox_w: u32,
    bbox_h: u32,
    viewport: Viewport,
    mode: GrainMode,
) {
    let bw = bbox_w as usize;
    for y in 0..(bbox_h as usize) {
        let py = f64::from(bbox_y0) + y as f64 + 0.5;
        let row = y * bw;
        for x in 0..bw {
            let cov = coverage[row + x];
            if cov == 0 {
                continue;
            }
            let px = f64::from(bbox_x0) + x as f64 + 0.5;
            let (wx, wy) = viewport.to_world(px, py);
            let tooth = paper_grain(wx, wy);
            let a = f32::from(cov) / 255.0;

            let factor = match mode {
                GrainMode::Pencil => {
                    // Lighter pressure catches paper peaks strongly; heavy pressure fills in valleys.
                    let contrast = 1.0 - 0.45 * a;
                    let low = 0.25 + 0.35 * a;
                    let high = 1.05 + 0.30 * contrast;
                    low + (high - low) * tooth
                }
                GrainMode::MechanicalPencil => 0.65 + 0.50 * tooth,
                GrainMode::PaintbrushDry => {
                    // Dry-brush bristle texture appears mainly on lighter/faster strokes.
                    if a < 0.72 {
                        let dry = (0.72 - a) / 0.72;
                        (1.0 - 0.45 * dry) + (0.65 * dry) * tooth
                    } else {
                        1.0
                    }
                }
                GrainMode::None => 1.0,
            };

            let out = (a * factor).clamp(0.0, 1.0);
            coverage[row + x] = (out * 255.0).round() as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn composite_coverage_onto_pixmap(
    ink: &mut Pixmap,
    coverage: &[u8],
    bbox_x0: u32,
    bbox_y0: u32,
    bbox_w: u32,
    bbox_h: u32,
    color: ResolvedColor,
    multiply: bool,
) {
    let stride = ink.width() as usize;
    let pixels = ink.pixels_mut();
    let bw = bbox_w as usize;
    let color_alpha = color.alpha.clamp(0.0, 1.0);

    for y in 0..(bbox_h as usize) {
        let dst_row = (bbox_y0 as usize + y) * stride + bbox_x0 as usize;
        let src_row = y * bw;
        for x in 0..bw {
            let cov = coverage[src_row + x];
            if cov == 0 {
                continue;
            }
            let sa = (f32::from(cov) * color_alpha).round().clamp(0.0, 255.0) as u16;
            if sa == 0 {
                continue;
            }
            let sr = (u16::from(color.r) * sa + 127) / 255;
            let sg = (u16::from(color.g) * sa + 127) / 255;
            let sb = (u16::from(color.b) * sa + 127) / 255;

            let dst = pixels[dst_row + x];
            let da = u16::from(dst.alpha());
            let inv_sa = 255 - sa;
            let out_a = (sa + (da * inv_sa + 127) / 255).min(255) as u8;
            let blend_chan = |sc: u16, dc: u16| -> u8 {
                let raw = if multiply {
                    let inv_da = 255 - da;
                    (u32::from(sc) * u32::from(dc)
                        + u32::from(sc) * u32::from(inv_da)
                        + u32::from(dc) * u32::from(inv_sa)
                        + 127)
                        / 255
                } else {
                    u32::from(sc) + (u32::from(dc) * u32::from(inv_sa) + 127) / 255
                };
                (raw.min(255) as u8).min(out_a)
            };
            let out_r = blend_chan(sr, u16::from(dst.red()));
            let out_g = blend_chan(sg, u16::from(dst.green()));
            let out_b = blend_chan(sb, u16::from(dst.blue()));

            if let Some(premul) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a) {
                pixels[dst_row + x] = premul;
            }
        }
    }
}

/// Composite a premultiplied `src` pixmap over `dst` using `SourceOver`.
pub(crate) fn composite_pixmap_over(dst: &mut Pixmap, src: &Pixmap) {
    debug_assert_eq!(dst.width(), src.width());
    debug_assert_eq!(dst.height(), src.height());
    for (d, s) in dst.pixels_mut().iter_mut().zip(src.pixels().iter()) {
        let sa = u16::from(s.alpha());
        if sa == 0 {
            continue;
        }
        if sa == 255 {
            *d = *s;
            continue;
        }
        let inv = 255 - sa;
        let out_a = (sa + (u16::from(d.alpha()) * inv + 127) / 255).min(255) as u8;
        let out_r = ((u16::from(s.red()) + (u16::from(d.red()) * inv + 127) / 255).min(255) as u8)
            .min(out_a);
        let out_g = ((u16::from(s.green()) + (u16::from(d.green()) * inv + 127) / 255).min(255)
            as u8)
            .min(out_a);
        let out_b = ((u16::from(s.blue()) + (u16::from(d.blue()) * inv + 127) / 255).min(255)
            as u8)
            .min(out_a);
        if let Some(premul) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a) {
            *d = premul;
        }
    }
}

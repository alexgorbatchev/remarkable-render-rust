use crate::{
    brush::Viewport,
    standalone::{CanvasSize, GridOverlay, MarginOverlay},
};
use resvg::tiny_skia::{
    BlendMode, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, StrokeDash,
    Transform,
};

/// Render the optional coordinate grid (center-origin X, top-origin Y) onto `pixmap`.
pub(crate) fn draw_grid(pixmap: &mut Pixmap, viewport: Viewport, grid: GridOverlay) {
    let spacing = grid.spacing;
    if !spacing.is_finite() || spacing <= 0.0 {
        return;
    }

    let (min_wx, min_wy) = viewport.to_world(0.0, 0.0);
    let (max_wx, max_wy) =
        viewport.to_world(f64::from(viewport.width_px), f64::from(viewport.height_px));

    let mut minor_paint = Paint {
        anti_alias: false,
        blend_mode: BlendMode::SourceOver,
        ..Paint::default()
    };
    minor_paint.set_color_rgba8(68, 128, 184, 52);

    let mut major_paint = Paint {
        anti_alias: false,
        blend_mode: BlendMode::SourceOver,
        ..Paint::default()
    };
    major_paint.set_color_rgba8(44, 102, 164, 112);

    let mut axis_paint = Paint {
        anti_alias: false,
        blend_mode: BlendMode::SourceOver,
        ..Paint::default()
    };
    axis_paint.set_color_rgba8(204, 52, 52, 155);

    let minor_stroke = Stroke {
        width: 1.0,
        ..Stroke::default()
    };
    let major_stroke = Stroke {
        width: 1.25,
        ..Stroke::default()
    };
    let axis_stroke = Stroke {
        width: 1.5,
        ..Stroke::default()
    };

    let major_every = i64::from(grid.major_every);

    // Vertical lines anchored at x = 0 (center-origin X).
    let start_ix = (min_wx / spacing).floor() as i64;
    let end_ix = (max_wx / spacing).ceil() as i64;
    let mut x_ticks: Vec<(f32, f64)> = Vec::new();
    for ix in start_ix..=end_ix {
        let wx = ix as f64 * spacing;
        let (px, _) = viewport.to_pixel(wx, min_wy);
        if px < -1.0 || px > viewport.width_px as f32 + 1.0 {
            continue;
        }
        let is_origin = ix == 0 && grid.show_origin_axis;
        let is_major = major_every > 0 && ix.rem_euclid(major_every) == 0;
        let mut pb = PathBuilder::new();
        pb.move_to(px, 0.0);
        pb.line_to(px, viewport.height_px as f32);
        if let Some(path) = pb.finish() {
            let (paint, stroke) = if is_origin {
                (&axis_paint, &axis_stroke)
            } else if is_major {
                (&major_paint, &major_stroke)
            } else {
                (&minor_paint, &minor_stroke)
            };
            pixmap.stroke_path(&path, paint, stroke, Transform::identity(), None);
        }
        if is_major || is_origin {
            x_ticks.push((px, wx));
        }
    }

    // Horizontal lines anchored at y = 0 (top-origin Y).
    let start_iy = (min_wy / spacing).floor() as i64;
    let end_iy = (max_wy / spacing).ceil() as i64;
    let mut y_ticks: Vec<(f32, f64)> = Vec::new();
    for iy in start_iy..=end_iy {
        let wy = iy as f64 * spacing;
        let (_, py) = viewport.to_pixel(min_wx, wy);
        if py < -1.0 || py > viewport.height_px as f32 + 1.0 {
            continue;
        }
        let is_major = major_every > 0 && iy.rem_euclid(major_every) == 0;
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, py);
        pb.line_to(viewport.width_px as f32, py);
        if let Some(path) = pb.finish() {
            let (paint, stroke) = if is_major {
                (&major_paint, &major_stroke)
            } else {
                (&minor_paint, &minor_stroke)
            };
            pixmap.stroke_path(&path, paint, stroke, Transform::identity(), None);
        }
        if is_major {
            y_ticks.push((py, wy));
        }
    }

    if grid.show_labels {
        draw_tick_labels(pixmap, &x_ticks, &y_ticks);
    }
}

/// Render page boundary and inset safe-margin guides onto `pixmap`.
pub(crate) fn draw_margins(
    pixmap: &mut Pixmap,
    viewport: Viewport,
    canvas: CanvasSize,
    margins: MarginOverlay,
) {
    // Draw subtle page border at [-width/2, width/2] x [0, height].
    let (bx0, by0) = viewport.to_pixel(canvas.min_x(), canvas.min_y());
    let (bx1, by1) = viewport.to_pixel(canvas.max_x(), canvas.max_y());
    if let Some(rect) = Rect::from_ltrb(bx0 + 0.5, by0 + 0.5, bx1 - 0.5, by1 - 0.5) {
        let path = PathBuilder::from_rect(rect);
        let mut border_paint = Paint {
            anti_alias: false,
            blend_mode: BlendMode::SourceOver,
            ..Paint::default()
        };
        border_paint.set_color_rgba8(96, 106, 122, 130);
        let stroke = Stroke {
            width: 1.0,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &border_paint, &stroke, Transform::identity(), None);
    }

    // Draw dashed inset margin rectangle.
    let (mx0, my0) = viewport.to_pixel(canvas.min_x() + margins.left, canvas.min_y() + margins.top);
    let (mx1, my1) = viewport.to_pixel(
        canvas.max_x() - margins.right,
        canvas.max_y() - margins.bottom,
    );
    if let Some(rect) = Rect::from_ltrb(mx0, my0, mx1, my1) {
        let path = PathBuilder::from_rect(rect);
        let mut margin_paint = Paint {
            anti_alias: false,
            blend_mode: BlendMode::SourceOver,
            ..Paint::default()
        };
        margin_paint.set_color_rgba8(214, 48, 108, 185);
        let stroke = Stroke {
            width: 1.5,
            dash: StrokeDash::new(vec![8.0, 5.0], 0.0),
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &margin_paint, &stroke, Transform::identity(), None);
    }
}

fn draw_tick_labels(pixmap: &mut Pixmap, x_ticks: &[(f32, f64)], y_ticks: &[(f32, f64)]) {
    let min_dim = pixmap.width().min(pixmap.height());
    let scale: u32 = if min_dim >= 1200 { 2 } else { 1 };
    let pad = 2 * scale;
    let char_w = 6 * scale;
    let char_h = 7 * scale;

    // X ticks along the top edge.
    let mut last_right: i32 = -1000;
    for &(px, wx) in x_ticks {
        let label = format_coord(wx);
        let text_w = (label.len() as u32 * char_w).saturating_sub(scale);
        let box_w = text_w + pad * 2;
        let box_h = char_h + pad * 2;
        let bx = (px.round() as i32 - (box_w as i32) / 2)
            .clamp(0, (pixmap.width() as i32 - box_w as i32).max(0));
        let by = 2 * scale as i32;
        if bx < last_right + (4 * scale as i32) {
            continue;
        }
        draw_label_pill(pixmap, bx, by, &label, scale);
        last_right = bx + box_w as i32;
        let _ = box_h;
    }

    // Y ticks along the left edge (starting below the top X-tick strip).
    let mut last_bottom: i32 = (char_h + pad * 2 + 4 * scale) as i32;
    for &(py, wy) in y_ticks {
        let label = format_coord(wy);
        let box_h = char_h + pad * 2;
        let by = (py.round() as i32 - (box_h as i32) / 2)
            .clamp(0, (pixmap.height() as i32 - box_h as i32).max(0));
        if by < last_bottom + (2 * scale as i32) {
            continue;
        }
        let bx = 2 * scale as i32;
        draw_label_pill(pixmap, bx, by, &label, scale);
        last_bottom = by + box_h as i32;
    }
}

fn format_coord(value: f64) -> String {
    let rounded = value.round();
    if (value - rounded).abs() < 1e-3 {
        let n = rounded as i64;
        if n == 0 {
            "0".to_owned()
        } else {
            n.to_string()
        }
    } else {
        format!("{value:.1}")
    }
}

fn draw_label_pill(pixmap: &mut Pixmap, x: i32, y: i32, text: &str, scale: u32) {
    let pad = 2 * scale;
    let char_w = 6 * scale;
    let char_h = 7 * scale;
    let text_w = (text.len() as u32 * char_w).saturating_sub(scale);
    let box_w = text_w + pad * 2;
    let box_h = char_h + pad * 2;

    fill_rect_blended(pixmap, x, y, box_w, box_h, [252, 252, 254, 212]);

    let mut cursor_x = x + pad as i32;
    let cursor_y = y + pad as i32;
    for ch in text.chars() {
        let glyph = bitmap_glyph(ch);
        for (row_idx, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits & (1 << (4 - col))) != 0 {
                    fill_rect_blended(
                        pixmap,
                        cursor_x + (col * scale) as i32,
                        cursor_y + (row_idx as u32 * scale) as i32,
                        scale,
                        scale,
                        [32, 54, 82, 240],
                    );
                }
            }
        }
        cursor_x += char_w as i32;
    }
}

fn fill_rect_blended(pixmap: &mut Pixmap, x: i32, y: i32, w: u32, h: u32, rgba: [u8; 4]) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let x0 = x.clamp(0, pw) as u32;
    let y0 = y.clamp(0, ph) as u32;
    let x1 = (x + w as i32).clamp(0, pw) as u32;
    let y1 = (y + h as i32).clamp(0, ph) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let sa = u16::from(rgba[3]);
    let sr = (u16::from(rgba[0]) * sa + 127) / 255;
    let sg = (u16::from(rgba[1]) * sa + 127) / 255;
    let sb = (u16::from(rgba[2]) * sa + 127) / 255;
    let inv = 255 - sa;
    let stride = pixmap.width() as usize;
    let pixels = pixmap.pixels_mut();

    for py in y0..y1 {
        let row = py as usize * stride;
        for px in x0..x1 {
            let dst = pixels[row + px as usize];
            let out_a = (sa + (u16::from(dst.alpha()) * inv + 127) / 255).min(255) as u8;
            let out_r = ((sr + (u16::from(dst.red()) * inv + 127) / 255).min(255) as u8).min(out_a);
            let out_g =
                ((sg + (u16::from(dst.green()) * inv + 127) / 255).min(255) as u8).min(out_a);
            let out_b =
                ((sb + (u16::from(dst.blue()) * inv + 127) / 255).min(255) as u8).min(out_a);
            if let Some(premul) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a) {
                pixels[row + px as usize] = premul;
            }
        }
    }
}

/// 5x7 crisp bitmap glyphs for numeric coordinate tick labels.
fn bitmap_glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        _ => [0b00000; 7],
    }
}

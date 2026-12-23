//! All the drawing: background, panels, avatars.

use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, Painter, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions,
};

pub fn png(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

pub fn icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("bundled icon")
        .to_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData { rgba: img.into_raw(), width, height }
}

/// The silver ribbons, painted once.
pub struct Backdrop {
    texture: TextureHandle,
}

impl Backdrop {
    pub fn new(ctx: &egui::Context) -> Self {
        Self { texture: ctx.load_texture("bg", paint(800, 500), TextureOptions::LINEAR) }
    }

    pub fn draw(&self, painter: &Painter, area: Rect, time: f32) {
        // a very slow drift, like the website
        let drift = vec2((time * 0.2).sin() * 10.0, (time * 0.15).cos() * 7.0);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(self.texture.id(), area.expand(20.0).translate(drift), uv, Color32::WHITE);
    }
}

/// A flat, see-through card with a thin border. `lift` brightens it (hover, selected).
pub fn panel(painter: &Painter, rect: Rect, radius: f32, lift: f32) {
    painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(26, 26, 30, 215));
    painter.rect_filled(rect, radius, Color32::from_white_alpha((lift * 14.0) as u8));
    let line = Stroke::new(1.0_f32, Color32::from_white_alpha(18 + (lift * 14.0) as u8));
    painter.rect_stroke(rect, radius, line, StrokeKind::Inside);
}

/// Round profile picture, or the first letter while there is none.
pub fn avatar(painter: &Painter, rect: Rect, picture: Option<&TextureHandle>, name: &str) {
    let radius = rect.width() / 2.0;
    match picture {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.add(
                egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), uv),
            );
        }
        None => {
            painter.circle_filled(rect.center(), radius, Color32::from_gray(58));
            let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(radius),
                Color32::WHITE,
            );
        }
    }
    painter.circle_stroke(rect.center(), radius, Stroke::new(1.0_f32, Color32::from_white_alpha(50)));
}

fn paint(w: usize, h: usize) -> ColorImage {
    type Curve = [(f32, f32); 3];
    // x position of a top-to-bottom curve at height y
    fn x_at(c: Curve, y: f32) -> Option<f32> {
        if y < c[0].1 || y > c[2].1 {
            return None;
        }
        let at = |t: f32, a: f32, b: f32, d: f32| a * (1.0 - t) * (1.0 - t) + b * 2.0 * t * (1.0 - t) + d * t * t;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..16 {
            let mid = (lo + hi) / 2.0;
            if at(mid, c[0].1, c[1].1, c[2].1) < y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(at(lo, c[0].0, c[1].0, c[2].0))
    }
    let bands: [(Curve, Curve, f32); 3] = [
        ([(0.50, 0.0), (0.74, 0.35), (0.80, 1.0)], [(0.62, 0.0), (0.70, 0.35), (0.87, 1.0)], 135.0),
        ([(0.68, 0.0), (0.72, 0.4), (0.91, 1.0)], [(0.73, 0.0), (0.92, 0.35), (1.05, 1.0)], 150.0),
        ([(0.84, 0.0), (0.99, 0.3), (1.05, 0.8)], [(1.10, 0.0), (1.12, 0.3), (1.14, 0.8)], 125.0),
    ];
    let mut pixels = Vec::with_capacity(w * h);
    for py in 0..h {
        let y = py as f32 / (h - 1) as f32;
        let edges = bands.map(|(l, r, light)| (x_at(l, y), x_at(r, y), light));
        for px in 0..w {
            let x = px as f32 / (w - 1) as f32;
            // dim light from the top right and bottom left
            let halo = (1.0 - ((x - 0.8).powi(2) + y * y).sqrt() * 1.3).max(0.0) * 20.0
                + (1.0 - (x * x + (y - 1.0).powi(2)).sqrt() * 1.6).max(0.0) * 14.0;
            let mut v = 18.0 + halo;
            for (l, r, light) in edges {
                let (Some(l), Some(r)) = (l, r) else { continue };
                let cover = ((x - l) * w as f32 + 0.5).clamp(0.0, 1.0) * ((r - x) * w as f32 + 0.5).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let across = ((x - l) / (r - l).max(0.001)).clamp(0.0, 1.0);
                let down = (1.0 - (y - 0.3).abs() * 1.35).clamp(0.08, 1.0);
                let shade = 22.0 + (light * (1.0 - across * 0.55) - 22.0) * down;
                let rim = (1.0 - (x - l) * w as f32 / 2.0).clamp(0.0, 1.0) * 45.0 * down;
                v += (shade + rim - v) * cover;
            }
            let v = v.clamp(0.0, 255.0) as u8;
            pixels.push(Color32::from_rgb(v, v, v.saturating_add(3)));
        }
    }
    ColorImage { size: [w, h], pixels }
}

//! What can be put on a photo: blur, drawings and text. Places are in pixels of the photo before it
//! is turned. The screen and the saved file both use the pixels made here, so they look the same.

use std::sync::Arc;

use eframe::{
    egui::{Color32, FontDefinitions, FontId, Pos2, Rect, Vec2, pos2, vec2},
    epaint::text::{Fonts, LayoutJob, TextOptions},
};
use image::{
    DynamicImage, GrayImage, Pixel, Rgba, RgbaImage,
    imageops::{self, FilterType},
};

use crate::{look, photo};

pub const COLORS: [(&str, Color32); 6] = [
    ("Red", Color32::from_rgb(0xFF, 0x3B, 0x30)),
    ("Yellow", Color32::from_rgb(0xFF, 0xCC, 0x00)),
    ("Green", Color32::from_rgb(0x34, 0xC7, 0x59)),
    ("Blue", Color32::from_rgb(0x0A, 0x84, 0xFF)),
    ("White", Color32::WHITE),
    ("Black", Color32::BLACK),
];
const BLACK: usize = 5;
/// shortcut: egui leaves out glyphs over 1024 pixels, so larger text is enlarged and a little soft.
const LARGEST_FONT: f32 = 600.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Blur {
        area: Rect,
        pixelate: bool,
    },
    Line(Arc<Vec<Pos2>>),
    Text {
        /// The upper left corner, as the text is read.
        at: Pos2,
        text: String,
        /// Quarter turns clockwise, for text that was put on a turned photo.
        turns: u8,
    },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub id: u64,
    /// From 0 to 100: how strong the blur is, or how large the pen or the text.
    pub amount: f32,
    /// One of `COLORS`.
    pub color: usize,
    pub kind: Kind,
}

/// The sizes follow the photo, so the same amount looks the same on a small and a large one.
fn side(photo: Vec2) -> f32 {
    photo.max_elem()
}

fn strength(photo: Vec2, amount: f32) -> f32 {
    (side(photo) * 0.0005 * amount).max(1.0)
}

pub fn line_width(photo: Vec2, amount: f32) -> f32 {
    (side(photo) * (0.001 + 0.03 * (amount / 100.0).powi(2))).max(1.0)
}

pub fn text_size(photo: Vec2, amount: f32) -> f32 {
    (side(photo) * (0.015 + 0.135 * (amount / 100.0).powi(2))).max(8.0)
}

/// The color around text, so it can be read on any photo.
pub fn edge_color(color: usize) -> Color32 {
    if color == BLACK {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

/// How wide that edge is, for text of this size.
pub fn edge_width(size: f32) -> f32 {
    (size * 0.05).max(1.0)
}

/// Quarter turns clockwise.
pub fn turn(mut by: Vec2, turns: u8) -> Vec2 {
    for _ in 0..turns % 4 {
        by = vec2(-by.y, by.x);
    }
    by
}

fn distance(point: Pos2, from: Pos2, to: Pos2) -> f32 {
    let along = to - from;
    let part = (point - from).dot(along) / along.length_sq().max(f32::EPSILON);
    point.distance(from + along * part.clamp(0.0, 1.0))
}

/// The parts of a line. A dot is a part without a length.
fn parts(points: &[Pos2]) -> impl Iterator<Item = (Pos2, Pos2)> {
    let next = points.iter().skip(1).chain(points.last());
    points.iter().copied().zip(next.copied())
}

impl Mark {
    /// `stamp` is only needed for text.
    pub fn bounds(&self, photo: Vec2, stamp: Option<&Stamp>) -> Rect {
        match &self.kind {
            Kind::Blur { area, .. } => *area,
            Kind::Line(points) => {
                Rect::from_points(points).expand(line_width(photo, self.amount) / 2.0)
            }
            Kind::Text { at, turns, .. } => {
                let size = stamp.map_or(Vec2::ZERO, |stamp| stamp.text);
                Rect::from_two_pos(*at, *at + turn(size, *turns))
            }
        }
    }

    pub fn is_at(&self, point: Pos2, slack: f32, photo: Vec2, stamp: Option<&Stamp>) -> bool {
        match &self.kind {
            Kind::Line(points) => {
                let reach = line_width(photo, self.amount) / 2.0 + slack;
                parts(points).any(|(from, to)| distance(point, from, to) <= reach)
            }
            _ => self.bounds(photo, stamp).expand(slack).contains(point),
        }
    }

    /// Some of it always stays on the photo, or it could never be grabbed again.
    pub fn moved(&self, by: Vec2, photo: Vec2) -> Self {
        let whole = Rect::from_min_size(Pos2::ZERO, photo);
        let kind = match &self.kind {
            Kind::Blur { area, pixelate } => {
                let corner = (area.min + by).clamp(whole.min, whole.max - area.size());
                Kind::Blur {
                    area: Rect::from_min_size(corner.round(), area.size()),
                    pixelate: *pixelate,
                }
            }
            Kind::Line(points) => {
                let middle = Rect::from_points(points).center();
                let by = whole.clamp(middle + by) - middle;
                Kind::Line(Arc::new(points.iter().map(|point| *point + by).collect()))
            }
            Kind::Text { at, text, turns } => Kind::Text {
                at: whole.clamp(*at + by).round(),
                text: text.clone(),
                turns: *turns,
            },
        };
        Self {
            kind,
            ..self.clone()
        }
    }
}

/// The colors that are left of a blurred area, a few large pixels that say nothing about what was
/// there. Enlarged to the area again, softly for a blur and with hard edges when pixelated.
pub fn hide(pixels: &RgbaImage, area: Rect, pixelate: bool, amount: f32) -> RgbaImage {
    let photo = vec2(pixels.width() as f32, pixels.height() as f32);
    let [x, y, width, height] = whole_pixels(area);
    let strength = strength(photo, amount);
    let cell = if pixelate {
        strength
    } else {
        // At least a thousandth of the photo, or a faint blur of a large one takes seconds.
        (strength / 2.0).max(side(photo) / 1000.0).max(1.0)
    };
    let count = |length: usize| ((length as f32 / cell).round() as usize).clamp(1, length.max(1));
    let (columns, rows) = (count(width), count(height));
    let mut sums = vec![[0u64; 5]; columns * rows];
    let line = pixels.width() as usize * 4;
    for down in 0..height {
        let row = &mut sums[down * rows / height * columns..][..columns];
        let from = (y + down) * line + x * 4;
        let source = pixels.as_raw()[from..from + width * 4].as_chunks::<4>().0;
        for (right, &[r, g, b, a]) in source.iter().enumerate() {
            let sum = &mut row[right * columns / width];
            // What is see-through doesn't count, because its color was never seen.
            for (part, value) in sum.iter_mut().zip([r, g, b]) {
                *part += u64::from(value) * u64::from(a);
            }
            sum[3] += u64::from(a);
            sum[4] += 1;
        }
    }
    let small = RgbaImage::from_fn(columns as u32, rows as u32, |x, y| {
        let [r, g, b, a, count] = sums[y as usize * columns + x as usize];
        let color = |sum: u64| (sum / a.max(1)) as u8;
        Rgba([color(r), color(g), color(b), (a / count.max(1)) as u8])
    });
    if pixelate {
        small
    } else {
        imageops::fast_blur(&small, strength / cell)
    }
}

fn whole_pixels(area: Rect) -> [usize; 4] {
    [area.left(), area.top(), area.width(), area.height()].map(|side| side.round() as usize)
}

/// A text as pixels: how much of each is covered by the letters, and by the edge around them.
pub struct Stamp {
    letters: GrayImage,
    edge: GrayImage,
    /// How far the pixels start to the left and above the text.
    margin: f32,
    /// The size of the text itself.
    pub text: Vec2,
}

impl Stamp {
    /// Lines wrap at `width`.
    pub fn new(fonts: FontDefinitions, text: &str, size: f32, width: f32) -> Self {
        let options = TextOptions {
            max_texture_side: 8192,
            font_hinting: false,
            ..TextOptions::default()
        };
        let mut fonts = Fonts::new(options, fonts);
        let drawn = size.min(LARGEST_FONT);
        let times = size / drawn;
        let font = FontId::new(drawn, look::title().family);
        let job = LayoutJob::simple(text.into(), font, Color32::WHITE, width / times);
        let galley = fonts.with_pixels_per_point(1.0).layout_job(job);
        let atlas = fonts.image();

        let edge = edge_width(drawn);
        let margin = edge.ceil() + 2.0;
        let room = (galley.size() + Vec2::splat(2.0 * margin)).ceil();
        let mut letters = GrayImage::new(room.x as u32, room.y as u32);
        for row in &galley.rows {
            for glyph in &row.glyphs {
                let from = glyph.uv_rect;
                let corner = row.pos + (glyph.pos + from.offset).to_vec2();
                let corner = (corner + Vec2::splat(margin)).round();
                for y in from.min[1]..from.max[1] {
                    for x in from.min[0]..from.max[0] {
                        let covered = atlas[(x.into(), y.into())].a();
                        let to = corner + vec2((x - from.min[0]).into(), (y - from.min[1]).into());
                        if to.x >= 0.0
                            && to.y >= 0.0
                            && let Some(pixel) =
                                letters.get_pixel_mut_checked(to.x as u32, to.y as u32)
                        {
                            pixel[0] = pixel[0].max(covered);
                        }
                    }
                }
            }
        }
        let mut stamp = Self {
            edge: around(&letters, edge),
            letters,
            margin,
            text: galley.size(),
        };
        if times > 1.0 {
            let large = |image: &GrayImage| {
                let (width, height) = image.dimensions();
                let side = |side: u32| (side as f32 * times).round() as u32;
                imageops::resize(image, side(width), side(height), FilterType::CatmullRom)
            };
            stamp = Self {
                letters: large(&stamp.letters),
                edge: large(&stamp.edge),
                margin: (margin * times).round(),
                text: stamp.text * times,
            };
        }
        stamp
    }

    /// Where the middle of the pixels is, seen from the corner of the text.
    pub fn middle(&self) -> Vec2 {
        let (width, height) = self.letters.dimensions();
        vec2(width as f32, height as f32) / 2.0 - Vec2::splat(self.margin)
    }

    pub fn picture(&self, color: usize) -> RgbaImage {
        let [letters, edge] = [COLORS[color].1, edge_color(color)].map(plain);
        RgbaImage::from_fn(self.letters.width(), self.letters.height(), |x, y| {
            let mut pixel = with(edge, self.edge[(x, y)][0]);
            pixel.blend(&with(letters, self.letters[(x, y)][0]));
            pixel
        })
    }
}

/// The same shape, wider on every side.
fn around(letters: &GrayImage, by: f32) -> GrayImage {
    let (width, height) = letters.dimensions();
    let mut edge = letters.clone();
    let mut done = Vec::new();
    for step in 0..24 {
        let way = Vec2::angled(step as f32 * std::f32::consts::TAU / 24.0) * by;
        let way = (way.x.round() as i32, way.y.round() as i32);
        if done.contains(&way) {
            continue;
        }
        done.push(way);
        for (x, y, covered) in letters
            .enumerate_pixels()
            .filter(|(.., pixel)| pixel[0] > 0)
        {
            let (x, y) = (x as i32 + way.0, y as i32 + way.1);
            if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                let pixel = &mut edge[(x as u32, y as u32)];
                pixel[0] = pixel[0].max(covered[0]);
            }
        }
    }
    edge
}

fn plain(color: Color32) -> [u8; 3] {
    [color.r(), color.g(), color.b()]
}

fn with([r, g, b]: [u8; 3], covered: u8) -> Rgba<u8> {
    Rgba([r, g, b, covered])
}

/// Puts the marks into the pixels. Blur comes first, so it never covers a drawing.
/// shortcut: 16 bits per color become 8, until someone edits photos that need them.
pub fn apply(
    image: DynamicImage,
    marks: &[(Mark, Option<Arc<Stamp>>)],
    profile: Option<&[u8]>,
) -> DynamicImage {
    if marks.is_empty() {
        return image;
    }
    let see_through = image.color().has_alpha();
    // The pixels of a gray photo lose their profile, because they are not gray any more.
    let profile = profile.filter(|_| image.color().has_color());
    let color = |color| photo::from_screen_color(plain(color), profile);
    let mut pixels = image.into_rgba8();
    let photo = vec2(pixels.width() as f32, pixels.height() as f32);

    // All of them from the photo itself, also where two overlap.
    let hidden: Vec<_> = marks
        .iter()
        .filter_map(|(mark, _)| match mark.kind {
            Kind::Blur { area, pixelate } => {
                let small = hide(&pixels, area, pixelate, mark.amount);
                Some((area, pixelate, small))
            }
            _ => None,
        })
        .collect();
    for (area, pixelate, small) in hidden {
        let [x, y, width, height] = whole_pixels(area);
        let filter = if pixelate {
            FilterType::Nearest
        } else {
            FilterType::Triangle
        };
        let large = imageops::resize(&small, width as u32, height as u32, filter);
        imageops::replace(&mut pixels, &large, x as i64, y as i64);
    }

    for (mark, stamp) in marks {
        match (&mark.kind, stamp) {
            (Kind::Line(points), _) => {
                let width = line_width(photo, mark.amount);
                draw_line(&mut pixels, points, width, color(COLORS[mark.color].1));
            }
            (Kind::Text { at, turns, .. }, Some(stamp)) => {
                let [letters, edge] = [COLORS[mark.color].1, edge_color(mark.color)].map(color);
                for (x, y, covered) in stamp.edge.enumerate_pixels() {
                    let from = vec2(x as f32 + 0.5, y as f32 + 0.5) - Vec2::splat(stamp.margin);
                    let to = (*at + turn(from, *turns)).floor();
                    if covered[0] > 0
                        && to.x >= 0.0
                        && to.y >= 0.0
                        && let Some(pixel) = pixels.get_pixel_mut_checked(to.x as u32, to.y as u32)
                    {
                        pixel.blend(&with(edge, covered[0]));
                        pixel.blend(&with(letters, stamp.letters[(x, y)][0]));
                    }
                }
            }
            _ => {}
        }
    }
    let image = DynamicImage::from(pixels);
    if see_through {
        image
    } else {
        image.into_rgb8().into()
    }
}

fn draw_line(pixels: &mut RgbaImage, points: &[Pos2], width: f32, color: [u8; 3]) {
    let whole = Rect::from_min_size(
        Pos2::ZERO,
        vec2(pixels.width() as f32, pixels.height() as f32),
    );
    let around = |rect: Rect| {
        let rect = rect.expand(width / 2.0 + 1.0);
        Rect::from_min_max(rect.min.floor(), rect.max.ceil()).intersect(whole)
    };
    let area = around(Rect::from_points(points));
    if !area.is_positive() {
        return;
    }
    // Collected first, or a see-through edge would darken where two parts meet.
    let mut covered = GrayImage::new(area.width() as u32, area.height() as u32);
    for (from, to) in parts(points) {
        let near = around(Rect::from_two_pos(from, to));
        for y in near.top() as u32..near.bottom().max(0.0) as u32 {
            for x in near.left() as u32..near.right().max(0.0) as u32 {
                let far = distance(pos2(x as f32 + 0.5, y as f32 + 0.5), from, to);
                let here = ((width / 2.0 - far + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                let pixel = &mut covered[(x - area.left() as u32, y - area.top() as u32)];
                pixel[0] = pixel[0].max(here);
            }
        }
    }
    for (x, y, here) in covered.enumerate_pixels().filter(|(.., here)| here[0] > 0) {
        let place = (x + area.left() as u32, y + area.top() as u32);
        pixels[place].blend(&with(color, here[0]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbImage;

    fn mark(kind: Kind) -> Mark {
        Mark {
            id: 1,
            amount: 100.0,
            color: 0,
            kind,
        }
    }

    /// Stripes of one pixel, black and white, so 128 on average.
    fn stripes() -> RgbImage {
        RgbImage::from_fn(400, 100, |x, _| image::Rgb([(x % 2 * 255) as u8; 3]))
    }

    #[test]
    fn blur_leaves_nothing_of_the_stripes() {
        let before = stripes();
        for pixelate in [false, true] {
            let area = Rect::from_min_size(pos2(20.0, 10.0), vec2(80.0, 40.0));
            let marks = [(mark(Kind::Blur { area, pixelate }), None)];
            let after = apply(before.clone().into(), &marks, None);
            assert!(matches!(after, DynamicImage::ImageRgb8(_)));
            let after = after.into_rgb8();
            for (x, y, pixel) in after.enumerate_pixels() {
                if area.contains(pos2(x as f32 + 0.5, y as f32 + 0.5)) {
                    assert!(pixel[0].abs_diff(127) <= 1, "{x} {y} {pixel:?}");
                } else {
                    assert_eq!(*pixel, before[(x, y)]);
                }
            }
        }
        // Very small areas and amounts must not crash.
        let pixels = DynamicImage::from(stripes()).into_rgba8();
        for (width, height) in [(1.0, 1.0), (3.0, 100.0), (200.0, 1.0)] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
            for amount in [0.0, 1.0, 100.0] {
                hide(&pixels, area, false, amount);
                hide(&pixels, area, true, amount);
            }
        }
    }

    #[test]
    fn hidden_colors_under_see_through_parts_stay_hidden() {
        let pixels = RgbaImage::from_fn(200, 100, |x, _| {
            image::Rgba(if x % 2 == 0 {
                [0, 200, 0, 255]
            } else {
                [255, 0, 0, 0]
            })
        });
        let area = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
        assert_eq!(hide(&pixels, area, true, 100.0)[(0, 0)].0, [0, 200, 0, 127]);
    }

    #[test]
    fn a_line_is_where_it_was_drawn() {
        let points = Arc::new(vec![pos2(50.0, 50.0), pos2(150.0, 50.0)]);
        let line = mark(Kind::Line(points));
        let photo = vec2(200.0, 100.0);
        assert!(line.is_at(pos2(100.0, 52.0), 0.0, photo, None));
        assert!(!line.is_at(pos2(100.0, 60.0), 0.0, photo, None));
        let gray = RgbImage::from_pixel(200, 100, image::Rgb([128; 3]));
        let after = apply(gray.into(), &[(line.clone(), None)], None).into_rgb8();
        assert_eq!(after[(100, 50)].0, [0xFF, 0x3B, 0x30]);
        assert_eq!(after[(100, 60)].0, [128; 3]);
        assert_eq!(after[(20, 50)].0, [128; 3]);
        // It can be pushed over the side, but never all of it.
        let far = line.moved(vec2(900.0, -900.0), photo);
        assert_eq!(far.bounds(photo, None).center(), pos2(200.0, 0.0));
        apply(stripes().into(), &[(far, None)], None);
    }

    #[test]
    fn text_is_upright_on_a_turned_photo() {
        let fonts = FontDefinitions {
            families: [(
                look::title().family,
                FontDefinitions::default().families[&eframe::egui::FontFamily::Proportional]
                    .clone(),
            )]
            .into_iter()
            .chain(FontDefinitions::default().families)
            .collect(),
            ..FontDefinitions::default()
        };
        let stamp = Arc::new(Stamp::new(fonts, "L", 40.0, 500.0));
        let gray = RgbImage::from_pixel(200, 200, image::Rgb([128; 3]));
        let put = |at, turns| {
            let kind = Kind::Text {
                at,
                text: "L".into(),
                turns,
            };
            let marks = [(mark(kind), Some(stamp.clone()))];
            apply(gray.clone().into(), &marks, None)
        };
        let straight = put(pos2(50.0, 60.0), 0);
        let count = |color: [u8; 3]| {
            let pixels = straight.as_rgb8().unwrap().pixels();
            pixels.filter(|pixel| pixel.0 == color).count()
        };
        assert!(count([0xFF, 0x3B, 0x30]) > 20 && count([0; 3]) > 20);
        // Put on a photo that is turned once, it is turned back three times.
        let turned = put(pos2(60.0, 150.0), 3).rotate90();
        assert_eq!(turned.as_rgb8(), straight.as_rgb8());
    }
}

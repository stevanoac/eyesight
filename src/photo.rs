//! Photos, decoded to pixels and drawn by us.

use std::{fs::File, io::BufReader, path::Path};

use eframe::egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Shape, TextureFilter, TextureHandle,
    TextureOptions, Vec2, epaint::Vertex, pos2, vec2,
};
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, RgbImage, RgbaImage,
    codecs::{png::PngDecoder, webp::WebPDecoder},
    error::{LimitError, LimitErrorKind},
};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};

/// Every graphics card from the last ten years takes textures of 8192 pixels. Larger photos are split.
const TILE: usize = 8190;
const MOST_BYTES: u64 = 4 << 30;

struct Tile<T> {
    /// In photo pixels.
    area: Rect,
    /// The part of the texture to show. Split photos have a spare pixel around it to hide the seams.
    uv: Rect,
    pixels: T,
}

/// Decoded, but not on the graphics card yet.
pub struct Decoded {
    size: [usize; 2],
    see_through: bool,
    tiles: Vec<Tile<ColorImage>>,
}

pub struct Photo {
    pub size: Vec2,
    see_through: bool,
    tiles: Vec<Tile<TextureHandle>>,
}

/// A photo as it is in the file, but the right way up.
pub struct Read {
    pub image: DynamicImage,
    pub format: Option<ImageFormat>,
    pub profile: Option<Vec<u8>>,
    /// Date, camera, place and so on (EXIF).
    pub details: Option<Vec<u8>>,
}

pub fn read(path: &Path) -> Result<Read, ImageError> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    // The size is checked below instead, because the usual limit is too low for large photos.
    reader.no_limits();
    let format = reader.format();
    let mut decoder = reader.into_decoder()?;
    if decoder.total_bytes() > MOST_BYTES {
        let kind = LimitErrorKind::InsufficientMemory;
        return Err(ImageError::Limits(LimitError::from_kind(kind)));
    }
    let orientation = decoder.orientation()?;
    let profile = decoder.icc_profile().ok().flatten();
    let details = decoder.exif_metadata().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(Read {
        image,
        format,
        profile,
        details,
    })
}

/// The pixels in the colors of the screen.
pub fn pixels(path: &Path) -> Result<DynamicImage, ImageError> {
    let Read { image, profile, .. } = read(path)?;
    Ok(match profile {
        Some(profile) => to_screen_colors(image, &profile),
        None => image,
    })
}

pub fn decode(path: &Path) -> Result<Decoded, ImageError> {
    Ok(split(pixels(path)?, TILE))
}

/// Something to paint over a photo, without the gray that see-through photos get behind them.
pub fn overlay(image: RgbaImage) -> Decoded {
    Decoded {
        see_through: false,
        ..split(image.into(), TILE)
    }
}

/// How the photo writes down a color that looks like this on the screen.
pub fn from_screen_color(color: [u8; 3], profile: Option<&[u8]>) -> [u8; 3] {
    let convert = || {
        let to = ColorProfile::new_from_slice(profile?).ok()?;
        if to.color_space != DataColorSpace::Rgb {
            return None;
        }
        let mut converted = [0; 3];
        let options = TransformOptions::default();
        ColorProfile::new_srgb()
            .create_transform_8bit(Layout::Rgb, &to, Layout::Rgb, options)
            .and_then(|transform| transform.transform(&color, &mut converted))
            .ok()?;
        Some(converted)
    };
    convert().unwrap_or(color)
}

/// Whether there is more than the one picture we show.
pub fn moves(path: &Path) -> bool {
    let reader = ImageReader::open(path).and_then(ImageReader::with_guessed_format);
    let format = reader.ok().and_then(|reader| reader.format());
    let Ok(file) = File::open(path).map(BufReader::new) else {
        return false;
    };
    match format {
        Some(ImageFormat::Png) => {
            PngDecoder::new(file).is_ok_and(|photo| photo.is_apng().unwrap_or(false))
        }
        Some(ImageFormat::WebP) => WebPDecoder::new(file).is_ok_and(|photo| photo.has_animation()),
        _ => false,
    }
}

/// Many phones save more colors than a normal screen has. Shown as they are, those photos look dull.
/// shortcut: assumes an sRGB screen, use the profile of the monitor when someone has a wide one.
fn to_screen_colors(image: DynamicImage, profile: &[u8]) -> DynamicImage {
    let Ok(from) = ColorProfile::new_from_slice(profile) else {
        return image;
    };
    if from.color_space != DataColorSpace::Rgb || !image.color().has_color() {
        return image;
    }
    let screen = ColorProfile::new_srgb();
    let convert = |layout, source: &[u8]| {
        let mut converted = vec![0; source.len()];
        from.create_transform_8bit(layout, &screen, layout, TransformOptions::default())
            .and_then(|transform| transform.transform(source, &mut converted))
            .ok()?;
        Some(converted)
    };
    let (width, height) = (image.width(), image.height());
    if image.color().has_alpha() {
        let image = image.into_rgba8();
        convert(Layout::Rgba, &image)
            .and_then(|pixels| RgbaImage::from_raw(width, height, pixels))
            .unwrap_or(image)
            .into()
    } else {
        let image = image.into_rgb8();
        convert(Layout::Rgb, &image)
            .and_then(|pixels| RgbImage::from_raw(width, height, pixels))
            .unwrap_or(image)
            .into()
    }
}

/// Start, end, and the same with a spare pixel on each inner side.
fn spans(length: usize, tile: usize) -> impl Iterator<Item = [usize; 4]> {
    (0..length).step_by(tile).map(move |from| {
        let to = (from + tile).min(length);
        [from, to, from.saturating_sub(1), (to + 1).min(length)]
    })
}

fn split(image: DynamicImage, tile: usize) -> Decoded {
    let size = [image.width() as usize, image.height() as usize];
    let (channels, bytes) = if image.color().has_alpha() {
        (4, image.into_rgba8().into_raw())
    } else {
        (3, image.into_rgb8().into_raw())
    };
    let color = |pixel: &[u8]| match *pixel {
        [r, g, b, a] => Color32::from_rgba_unmultiplied(r, g, b, a),
        _ => Color32::from_rgb(pixel[0], pixel[1], pixel[2]),
    };
    let mut tiles = Vec::new();
    for [top, bottom, y0, y1] in spans(size[1], tile) {
        for [left, right, x0, x1] in spans(size[0], tile) {
            let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0));
            for y in y0..y1 {
                let row = &bytes[(y * size[0] + x0) * channels..(y * size[0] + x1) * channels];
                pixels.extend(row.chunks_exact(channels).map(color));
            }
            let uv = |x: usize, y: usize| {
                pos2(
                    (x - x0) as f32 / (x1 - x0) as f32,
                    (y - y0) as f32 / (y1 - y0) as f32,
                )
            };
            tiles.push(Tile {
                area: Rect::from_min_max(
                    pos2(left as f32, top as f32),
                    pos2(right as f32, bottom as f32),
                ),
                uv: Rect::from_min_max(uv(left, top), uv(right, bottom)),
                pixels: ColorImage::new([x1 - x0, y1 - y0], pixels),
            });
        }
    }
    Decoded {
        size,
        see_through: channels == 4 && bytes.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 255),
        tiles,
    }
}

impl Decoded {
    pub fn size(&self) -> Vec2 {
        vec2(self.size[0] as f32, self.size[1] as f32)
    }

    pub fn upload(self, ctx: &Context) -> Photo {
        let options = TextureOptions {
            mipmap_mode: Some(TextureFilter::Linear),
            ..TextureOptions::LINEAR
        };
        Photo {
            size: self.size(),
            see_through: self.see_through,
            tiles: self
                .tiles
                .into_iter()
                .map(|tile| Tile {
                    area: tile.area,
                    uv: tile.uv,
                    pixels: ctx.load_texture("photo", tile.pixels, options),
                })
                .collect(),
        }
    }
}

impl Photo {
    /// `scale` is in points per photo pixel.
    pub fn paint(&self, painter: &Painter, middle: Pos2, scale: f32, turns: u8) {
        let place = |point: Pos2| {
            let mut from_middle = (point.to_vec2() - self.size / 2.0) * scale;
            for _ in 0..turns {
                from_middle = vec2(-from_middle.y, from_middle.x);
            }
            middle + from_middle
        };
        if self.see_through {
            // Dark drawings on a see-through background would vanish on black.
            let whole = Rect::from_two_pos(place(Pos2::ZERO), place(self.size.to_pos2()));
            painter.rect_filled(whole, 0.0, Color32::from_gray(200));
        }
        for tile in &self.tiles {
            let corners = |rect: Rect| {
                [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ]
            };
            let mut mesh = Mesh::with_texture(tile.pixels.id());
            mesh.vertices = corners(tile.area)
                .into_iter()
                .zip(corners(tile.uv))
                .map(|(point, uv)| Vertex {
                    pos: place(point),
                    uv,
                    color: Color32::WHITE,
                })
                .collect();
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_colors_are_converted() {
        let profile = ColorProfile::new_display_p3().encode().unwrap();
        let image = RgbImage::from_raw(2, 1, vec![200, 100, 50, 128, 128, 128]).unwrap();
        let shown = to_screen_colors(image.clone().into(), &profile).into_rgb8();
        // A colored pixel gets stronger, gray stays gray.
        assert!(shown[(0, 0)][0] > 205 && shown[(0, 0)][2] < 45, "{shown:?}");
        assert!(shown[(1, 0)].0.iter().all(|part| part.abs_diff(128) <= 1));
        // And back.
        let red = from_screen_color([255, 59, 48], Some(&profile));
        let shown = to_screen_colors(RgbImage::from_pixel(1, 1, image::Rgb(red)).into(), &profile);
        let shown = shown.into_rgb8()[(0, 0)].0;
        assert!(red != [255, 59, 48] && shown[0] >= 253 && shown[1].abs_diff(59) <= 3);
        assert_eq!(
            to_screen_colors(image.clone().into(), b"junk").into_rgb8(),
            image
        );
    }

    #[test]
    fn split_tiles_cover_the_photo_once() {
        let image = image::RgbImage::from_fn(10, 7, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let photo = split(image.into(), 4);
        assert_eq!(photo.tiles.len(), 6);
        let covered: f32 = photo.tiles.iter().map(|tile| tile.area.area()).sum();
        assert_eq!(covered, 70.0);
        for tile in &photo.tiles {
            // The first shown pixel of each tile is the one that belongs there.
            let width = tile.pixels.width();
            let x = (tile.uv.left() * width as f32).round() as usize;
            let y = (tile.uv.top() * tile.pixels.height() as f32).round() as usize;
            let color = tile.pixels.pixels()[y * width + x];
            assert_eq!(
                [color.r(), color.g()],
                [tile.area.left() as u8, tile.area.top() as u8]
            );
        }
    }
}

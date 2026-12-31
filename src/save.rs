//! Writes an edited photo, as a copy or over the original.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Cursor, Read as _, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use eframe::egui::{Rect, Vec2, vec2};
use image::{
    DynamicImage, ImageEncoder, ImageFormat, ImageResult, RgbImage,
    codecs::{
        bmp::BmpEncoder, jpeg::JpegEncoder, png::PngEncoder, tiff::TiffEncoder, webp::WebPEncoder,
    },
    metadata::Orientation,
};
use moxcms::{ColorProfile, DataColorSpace};

use crate::{
    files,
    marks::{self, Mark, Stamp},
    photo, turned,
};

/// High enough that saving again doesn't show.
const QUALITY: u8 = 95;
/// One part of a JPG can't be larger than 64 KB.
const MOST_DETAILS: usize = 65_000;

pub struct Job {
    pub original: PathBuf,
    /// The pixels, when only mpv could read the original.
    pub stand_in: Option<PathBuf>,
    pub turns: u8,
    /// In pixels of the turned photo.
    pub crop: Rect,
    /// The size the turned photo has on screen.
    pub size: Vec2,
    pub overwrite: bool,
    /// With the pixels of each text.
    pub marks: Vec<(Mark, Option<Arc<Stamp>>)>,
}

/// Other types would lose something, such as the other pages of a TIFF.
pub fn can_overwrite(path: &Path) -> bool {
    files::has_type(path, &["jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp"])
}

/// Returns the file that was written.
pub fn save(job: &Job) -> Result<PathBuf, String> {
    let source = job.stand_in.as_deref().unwrap_or(&job.original);
    let read = photo::read(source).map_err(|error| error.to_string())?;
    let size = vec2(read.image.width() as f32, read.image.height() as f32);
    if turned(size, job.turns) != job.size {
        return Err("the photo has changed since you opened it".into());
    }
    let image = marks::apply(read.image, &job.marks, read.profile.as_deref());
    let image = turn(image, job.turns);
    let crop = job.crop;
    let [x, y, width, height] =
        [crop.left(), crop.top(), crop.width(), crop.height()].map(|side| side.round() as u32);
    let image = image.crop_imm(x, y, width, height);

    use ImageFormat::{Bmp, Jpeg, Png, Tiff, WebP};
    let format = match read.format {
        Some(format @ (Jpeg | Png | WebP | Bmp | Tiff)) if job.stand_in.is_none() => format,
        _ if image.color().has_alpha() => Png,
        _ => Jpeg,
    };
    let details = match &job.stand_in {
        Some(_) => heic_details(&job.original),
        None => read.details,
    };
    let bytes = encode(&image, format, read.profile, details).map_err(|error| error.to_string())?;
    let written = if job.overwrite {
        overwrite(&job.original, &bytes).map(|()| job.original.clone())
    } else {
        write_copy(&job.original, format, &bytes)
    };
    written.map_err(|error| error.to_string())
}

pub fn turn(image: DynamicImage, turns: u8) -> DynamicImage {
    match turns {
        1 => image.rotate90(),
        2 => image.rotate180(),
        3 => image.rotate270(),
        _ => image,
    }
}

/// For what can't hold see-through parts.
pub fn on_white(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return image;
    }
    let image = image.into_rgba8();
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image[(x, y)].0.map(u32::from);
        image::Rgb([r, g, b].map(|part| ((part * a + 255 * (255 - a)) / 255) as u8))
    })
    .into()
}

/// The same file under another name, or a photo as JPG or PNG when `to` ends like that.
/// It is only written anew when it has to be, because that costs a JPG some quality.
pub fn save_as(
    original: &Path,
    stand_in: Option<&Path>,
    turns: u8,
    to: &Path,
) -> Result<(), String> {
    let type_of = |path: &Path| ImageFormat::from_path(path).ok();
    let own = original.extension().unwrap_or_default().to_string_lossy();
    let same_type = files::has_type(to, &[&own])
        || type_of(original).is_some_and(|format| type_of(to) == Some(format));
    let turned =
        turns != 0 && stand_in.is_none() && can_overwrite(original) && !photo::moves(original);
    if same_type && !turned {
        // Copying a file over itself could empty it.
        let real = |path| fs::canonicalize(path).ok();
        if real(to).is_some_and(|to| real(original) == Some(to)) {
            return Ok(());
        }
        let copied = fs::copy(original, to);
        return copied.map(drop).map_err(|error| error.to_string());
    }
    let wanted = match type_of(to) {
        _ if same_type => None,
        Some(format @ (ImageFormat::Jpeg | ImageFormat::Png)) => Some(format),
        _ => return Err("only the same type, JPG and PNG are possible".into()),
    };
    let read = photo::read(stand_in.unwrap_or(original)).map_err(|error| error.to_string())?;
    let format = wanted.or(read.format).unwrap_or(ImageFormat::Jpeg);
    let mut image = turn(read.image, turns);
    if format == ImageFormat::Jpeg {
        image = on_white(image);
    }
    let details = match stand_in {
        Some(_) => heic_details(original),
        None => read.details,
    };
    encode(&image, format, read.profile, details)
        .map_err(|error| error.to_string())
        .and_then(|bytes| overwrite(to, &bytes).map_err(|error| error.to_string()))
}

fn heic_details(path: &Path) -> Option<Vec<u8>> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let details = exif::Reader::new().read_from_container(&mut file).ok()?;
    Some(details.buf().to_vec())
}

/// mpv writes pixels without the color profile of the photo, which would make wide colors dull, and
/// not always the right way up.
pub fn complete(stand_in: &Path, original: &Path, wide: bool, turns: u8) -> ImageResult<()> {
    // It is near the start of a photo, and this can also be a frame of a very large video.
    let mut start = Vec::new();
    File::open(original)?
        .take(16 << 20)
        .read_to_end(&mut start)?;
    let embedded = heic_profile(&start);
    let phone = || ColorProfile::new_display_p3().encode().ok();
    let profile = embedded.or_else(|| wide.then(phone)?);
    if profile.is_none() && turns == 0 {
        return Ok(());
    }
    let image = turn(photo::read(stand_in)?.image, turns);
    let bytes = encode(&image, ImageFormat::Png, profile, None)?;
    Ok(fs::write(stand_in, bytes)?)
}

/// The first color profile in a HEIC or AVIF. A gray one belongs to something else, such as a depth map.
fn heic_profile(file: &[u8]) -> Option<Vec<u8>> {
    let starts = file.windows(8).enumerate();
    starts
        .filter(|(_, name)| matches!(*name, b"colrprof" | b"colrrICC"))
        .find_map(|(at, _)| {
            let start = at.checked_sub(4)?;
            let length = number(file, start, 4)?;
            let profile = file.get(at + 8..start.checked_add(length)?)?;
            let read = ColorProfile::new_from_slice(profile).ok()?;
            (read.color_space == DataColorSpace::Rgb).then(|| profile.to_vec())
        })
}

fn encode(
    image: &DynamicImage,
    format: ImageFormat,
    profile: Option<Vec<u8>>,
    details: Option<Vec<u8>>,
) -> ImageResult<Vec<u8>> {
    // The profile of a CMYK photo doesn't fit the RGB pixels it was turned into.
    let wanted = if image.color().has_color() {
        DataColorSpace::Rgb
    } else {
        DataColorSpace::Gray
    };
    let profile = profile.filter(|profile| {
        ColorProfile::new_from_slice(profile).is_ok_and(|profile| profile.color_space == wanted)
    });
    let details = details
        .filter(|details| format != ImageFormat::Jpeg || details.len() < MOST_DETAILS)
        .map(|mut details| {
            // The pixels are already the right way up.
            let _ = Orientation::remove_from_exif_chunk(&mut details);
            hide_previews(&mut details);
            details
        });

    let output = Output {
        image,
        profile,
        details,
    };
    let mut bytes = Vec::new();
    match format {
        ImageFormat::Png => output.with(PngEncoder::new(&mut bytes))?,
        // shortcut: WebP is saved without loss, so larger, until there is a lossy encoder in Rust.
        ImageFormat::WebP => output.with(WebPEncoder::new_lossless(&mut bytes))?,
        ImageFormat::Bmp => output.with(BmpEncoder::new(&mut bytes))?,
        ImageFormat::Tiff => output.with(TiffEncoder::new(Cursor::new(&mut bytes)))?,
        _ => output.with(JpegEncoder::new_with_quality(&mut bytes, QUALITY))?,
    }
    Ok(bytes)
}

struct Output<'a> {
    image: &'a DynamicImage,
    profile: Option<Vec<u8>>,
    details: Option<Vec<u8>>,
}

impl Output<'_> {
    /// Types that can't hold a profile or details are saved without them.
    fn with(self, mut encoder: impl ImageEncoder) -> ImageResult<()> {
        if let Some(profile) = self.profile {
            let _ = encoder.set_icc_profile(profile);
        }
        if let Some(details) = self.details {
            let _ = encoder.set_exif_metadata(details);
        }
        self.image.write_with_encoder(encoder)
    }
}

/// A number in the details, which are stored either way round.
fn number(details: &[u8], at: usize, length: usize) -> Option<usize> {
    let bytes = details.get(at..at.checked_add(length)?)?;
    let add = |sum: usize, byte: &u8| sum << 8 | usize::from(*byte);
    Some(if details.starts_with(b"II") {
        bytes.iter().rev().fold(0, add)
    } else {
        bytes.iter().fold(0, add)
    })
}

/// Where the entry with this tag is. A list is a count, entries of 12 bytes (tag, type, count,
/// value), and then where the next list is.
fn entry(details: &[u8], list: usize, tag: usize) -> Option<usize> {
    let count = number(details, list, 2)?;
    (0..count)
        .map(|index| list + 2 + index * 12)
        .find(|entry| number(details, *entry, 2) == Some(tag))
}

fn clear(details: &mut [u8], from: usize, length: usize) {
    let to = from.saturating_add(length).min(details.len());
    if let Some(part) = details.get_mut(from..to) {
        part.fill(0);
    }
}

/// Cameras keep small previews of the whole photo in its details. They would show what was cut off.
fn hide_previews(details: &mut [u8]) {
    let Some(main) = number(details, 4, 4) else {
        return;
    };
    // The notes of the maker have a form of their own, and some hold a preview.
    let notes = entry(details, main, 0x8769)
        .and_then(|more| number(details, more + 8, 4))
        .and_then(|more| entry(details, more, 0x927C));
    if let Some(notes) = notes
        && let Some(length) = number(details, notes + 4, 4).filter(|length| *length > 4)
        && let Some(from) = number(details, notes + 8, 4)
    {
        clear(details, from, length);
    }
    // The second list is about the preview.
    let Some(next) = number(details, main, 2).map(|count| main + 2 + count * 12) else {
        return;
    };
    let Some(preview) = number(details, next, 4).filter(|list| *list > 0) else {
        return;
    };
    let value = |tag| number(details, entry(details, preview, tag)? + 8, 4);
    if let (Some(from), Some(length)) = (value(0x0201), value(0x0202)) {
        clear(details, from, length);
    }
    clear(details, next, 4);
}

/// Writes next to the original, under a name that is still free.
fn write_copy(original: &Path, format: ImageFormat, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = original.file_stem().unwrap_or_default().to_string_lossy();
    let same = ImageFormat::from_path(original).ok() == Some(format);
    let extension = match original.extension() {
        Some(own) if same => own.to_string_lossy(),
        _ => format.extensions_str()[0].into(),
    };
    let mut number = 1;
    loop {
        let copy = original.with_file_name(match number {
            1 => format!("{name} (edited).{extension}"),
            _ => format!("{name} (edited {number}).{extension}"),
        });
        match OpenOptions::new().write(true).create_new(true).open(&copy) {
            Ok(file) => return fill(file, &copy, bytes).map(|()| copy),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

/// The original stays whole until the new file is completely written.
fn overwrite(original: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = original.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let new = original.with_file_name(name);
    fill(File::create_new(&new)?, &new, bytes)?;
    fs::rename(&new, original).inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

/// Leaves nothing behind when the disk is full.
fn fill(mut file: File, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    written.inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, pos2};
    use image::{ImageReader, Rgba, RgbaImage};

    /// Details with an orientation, a maker's note and a preview.
    fn details() -> Vec<u8> {
        let mut bytes = b"II*\0\x08\0\0\0".to_vec();
        let mut list = |entries: &[[u32; 4]], next: u32| {
            bytes.extend((entries.len() as u16).to_le_bytes());
            for [tag, kind, count, value] in entries {
                bytes.extend((*tag as u16).to_le_bytes());
                bytes.extend((*kind as u16).to_le_bytes());
                bytes.extend(count.to_le_bytes());
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(next.to_le_bytes());
        };
        list(&[[0x0112, 3, 1, 6], [0x8769, 4, 1, 38]], 56);
        list(&[[0x927C, 7, 5, 86]], 0);
        list(&[[0x0201, 4, 1, 91], [0x0202, 4, 1, 4]], 0);
        bytes.extend(b"NOTESTINY");
        bytes
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("eyesight-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn previews_are_gone() {
        let mut bytes = details();
        assert_eq!(bytes[86..], *b"NOTESTINY");
        hide_previews(&mut bytes);
        assert_eq!(bytes[86..], [0; 9]);
        assert_eq!(bytes[34..38], [0; 4]);
        // Broken details must not crash.
        for length in 0..bytes.len() {
            hide_previews(&mut details()[..length]);
        }
        hide_previews(&mut [0xFF; 64]);
    }

    #[test]
    fn saves_a_copy_and_then_over_the_original() {
        let folder = folder("save");
        let original = folder.join("a.jpg");
        // Stored on its side, 40 x 20, so 20 x 40 on screen. The left half as stored is red.
        let stored = RgbImage::from_fn(40, 20, |x, _| {
            image::Rgb(if x < 20 { [250, 0, 0] } else { [0, 0, 250] })
        });
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 95);
        encoder.set_exif_metadata(details()).unwrap();
        DynamicImage::from(stored)
            .write_with_encoder(encoder)
            .unwrap();
        fs::write(&original, &bytes).unwrap();

        // Red is on top on screen, and on the right after one more turn.
        let mut job = Job {
            original: original.clone(),
            stand_in: None,
            turns: 1,
            crop: Rect::from_min_size(pos2(24.0, 4.0), vec2(16.0, 10.0)),
            size: vec2(40.0, 20.0),
            overwrite: false,
            marks: Vec::new(),
        };
        let copy = save(&job).unwrap();
        assert_eq!(copy, folder.join("a (edited).jpg"));
        assert_eq!(save(&job).unwrap(), folder.join("a (edited 2).jpg"));
        assert_eq!(fs::read(&original).unwrap(), bytes);

        let read = photo::read(&copy).unwrap();
        assert_eq!((read.image.width(), read.image.height()), (16, 10));
        let pixel = read.image.to_rgb8()[(8, 5)];
        assert!(pixel[0] > 200 && pixel[2] < 50, "{pixel:?}");
        let kept = read.details.unwrap();
        assert_eq!(
            Orientation::from_exif_chunk(&kept),
            Some(Orientation::NoTransforms)
        );
        assert!(!kept.windows(4).any(|part| part == b"TINY"));

        job.overwrite = true;
        assert_eq!(save(&job).unwrap(), original);
        let size = ImageReader::open(&original).unwrap().into_dimensions();
        assert_eq!(size.unwrap(), (16, 10));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);

        // The file is not what is on screen any more.
        assert!(save(&job).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn saves_as_another_type() {
        let folder = folder("as");
        let original = folder.join("a.png");
        // Half see-through black on the left, white on the right.
        let photo = RgbaImage::from_fn(20, 10, |x, _| {
            Rgba(if x < 10 { [0, 0, 0, 128] } else { [255; 4] })
        });
        photo.save(&original).unwrap();
        let bytes = fs::read(&original).unwrap();

        // As it is: not a byte changes, also not over itself.
        let copy = folder.join("b.PNG");
        save_as(&original, None, 0, &copy).unwrap();
        save_as(&original, None, 0, &original).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), bytes);
        assert_eq!(fs::read(&original).unwrap(), bytes);

        let jpg = folder.join("c.jpg");
        save_as(&original, None, 1, &jpg).unwrap();
        let read = photo::read(&jpg).unwrap();
        assert_eq!(read.format, Some(ImageFormat::Jpeg));
        assert_eq!((read.image.width(), read.image.height()), (10, 20));
        assert!(read.image.to_rgb8()[(5, 3)][0].abs_diff(127) < 4);

        save_as(&original, None, 1, &copy).unwrap();
        let size = ImageReader::open(&copy).unwrap().into_dimensions();
        assert_eq!(size.unwrap(), (10, 20));

        // 16 bits per color don't fit in a JPG.
        let deep = folder.join("d.png");
        let sixteen = DynamicImage::from(photo).to_rgb16();
        sixteen.save(&deep).unwrap();
        save_as(&deep, None, 0, &jpg).unwrap();

        assert!(save_as(&original, None, 0, &folder.join("a.mp4")).is_err());
        assert_eq!(fs::read(&original).unwrap(), bytes);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_profile_of_a_heic_is_found() {
        let part = |profile: &[u8]| {
            let length = (profile.len() as u32 + 12).to_be_bytes();
            [&length, b"colrprof".as_slice(), profile].concat()
        };
        let gray = ColorProfile::new_gray_with_gamma(2.2).encode().unwrap();
        let wide = ColorProfile::new_display_p3().encode().unwrap();
        let file = [b"\0\0\0\x08ftyp".to_vec(), part(&gray), part(&wide)].concat();
        assert_eq!(heic_profile(&file), Some(wide));
        assert_eq!(heic_profile(&file[..file.len() - 1]), None);
        assert_eq!(heic_profile(b"colrprof"), None);
    }

    #[test]
    fn every_type_keeps_its_type() {
        let folder = folder("types");
        for (name, format) in [
            ("a.png", ImageFormat::Png),
            ("b.webp", ImageFormat::WebP),
            ("c.bmp", ImageFormat::Bmp),
            ("d.tif", ImageFormat::Tiff),
            // A wrong extension.
            ("e.jpg", ImageFormat::Png),
        ] {
            let original = folder.join(name);
            let image = RgbImage::from_pixel(8, 6, image::Rgb([9, 99, 199]));
            image.save_with_format(&original, format).unwrap();
            let copy = save(&Job {
                original,
                stand_in: None,
                turns: 0,
                crop: Rect::from_min_size(Pos2::ZERO, vec2(4.0, 6.0)),
                size: vec2(8.0, 6.0),
                overwrite: false,
                marks: Vec::new(),
            })
            .unwrap();
            let read = photo::read(&copy).unwrap();
            assert_eq!(read.format, Some(format), "{name}");
            assert_eq!(ImageFormat::from_path(&copy).unwrap(), format, "{name}");
            assert_eq!(read.image.to_rgb8()[(3, 5)].0, [9, 99, 199], "{name}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}

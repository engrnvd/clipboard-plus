//! Copied images, kept on disk so that they cost no memory while idle. Each one
//! is a PNG plus a small ready-to-draw thumbnail.

use crate::history::Image;
use std::{fs, io, io::Cursor, path::PathBuf};

/// Larger images are not kept (8K is about 33 million pixels).
pub const MAX_PIXELS: usize = 40_000_000;
const THUMB_WIDTH: u32 = 400;
const THUMB_HEIGHT: u32 = 96;

/// Pixels as Windows wants them: blue, green, red, alpha, top row first.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Bitmap {
    /// Blends transparent pixels onto white, for places that ignore alpha.
    pub fn flatten(&mut self) {
        for pixel in self.bgra.as_chunks_mut::<4>().0.iter_mut() {
            let alpha = pixel[3] as u32;
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u32 * alpha + 255 * (255 - alpha)) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }

    /// Averages down to fit the thumbnail box. Never enlarges.
    fn thumbnail(&self) -> Bitmap {
        let scale = (THUMB_WIDTH as f64 / self.width as f64)
            .min(THUMB_HEIGHT as f64 / self.height as f64)
            .min(1.0);
        let width = ((self.width as f64 * scale) as u32).max(1);
        let height = ((self.height as f64 * scale) as u32).max(1);
        // The source pixels covered by one destination pixel.
        let span = |i: u32, from: u32, to: u32| {
            let start = (i as u64 * from as u64 / to as u64) as usize;
            let end = ((i as u64 + 1) * from as u64 / to as u64) as usize;
            start..end.max(start + 1)
        };
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u64; 4];
                let mut count = 0;
                for sy in span(y, self.height, height) {
                    for sx in span(x, self.width, width) {
                        let at = (sy * self.width as usize + sx) * 4;
                        for (total, &value) in sum.iter_mut().zip(&self.bgra[at..at + 4]) {
                            *total += value as u64;
                        }
                        count += 1;
                    }
                }
                bgra.extend(sum.map(|total| (total / count) as u8));
            }
        }
        let mut thumb = Bitmap {
            width,
            height,
            bgra,
        };
        thumb.flatten();
        thumb
    }
}

fn fits(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width as u64 * height as u64 <= MAX_PIXELS as u64
}

/// Encodes a screen bitmap. Its alpha channel is meaningless, so it is dropped.
pub fn encode(bitmap: &Bitmap) -> Option<Vec<u8>> {
    let mut rgb = Vec::with_capacity(bitmap.bgra.len() / 4 * 3);
    for pixel in bitmap.bgra.as_chunks::<4>().0.iter() {
        rgb.extend([pixel[2], pixel[1], pixel[0]]);
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, bitmap.width, bitmap.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rgb).ok()?;
    writer.finish().ok()?;
    Some(out)
}

pub fn decode(data: &[u8]) -> Option<Bitmap> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if !fits(width, height) {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(frame.buffer_size());
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    match frame.color_type {
        png::ColorType::Rgba => {
            for p in pixels.as_chunks::<4>().0.iter() {
                bgra.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        png::ColorType::Rgb => {
            for p in pixels.as_chunks::<3>().0.iter() {
                bgra.extend([p[2], p[1], p[0], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in pixels.as_chunks::<2>().0.iter() {
                bgra.extend([p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &p in &pixels {
                bgra.extend([p, p, p, 255]);
            }
        }
        png::ColorType::Indexed => return None, // expanded by the transformations
    }
    Some(Bitmap {
        width,
        height,
        bgra,
    })
}

/// FNV-1a. It names the files, so it must not change between builds.
pub fn id(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Identifies a PNG without storing it. None if it cannot be used.
pub fn describe(data: &[u8]) -> Option<Image> {
    let reader = png::Decoder::new(Cursor::new(data)).read_info().ok()?;
    let (width, height) = reader.info().size();
    fits(width, height).then(|| Image {
        id: id(data),
        width,
        height,
    })
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store { dir }
    }

    fn png_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id:016x}.png"))
    }

    fn thumb_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id:016x}.thumb"))
    }

    pub fn save(&self, image: Image, data: &[u8]) -> io::Result<()> {
        let bitmap = decode(data).ok_or(io::ErrorKind::InvalidData)?;
        let thumb = bitmap.thumbnail();
        let mut bytes = Vec::with_capacity(8 + thumb.bgra.len());
        bytes.extend(thumb.width.to_le_bytes());
        bytes.extend(thumb.height.to_le_bytes());
        bytes.extend(&thumb.bgra);
        fs::create_dir_all(&self.dir)?;
        fs::write(self.png_path(image.id), data)?;
        fs::write(self.thumb_path(image.id), bytes)
    }

    pub fn png(&self, id: u64) -> Option<Vec<u8>> {
        fs::read(self.png_path(id)).ok()
    }

    pub fn thumbnail(&self, id: u64) -> Option<Bitmap> {
        parse_thumbnail(&fs::read(self.thumb_path(id)).ok()?)
    }

    pub fn delete(&self, id: u64) {
        let _ = fs::remove_file(self.png_path(id));
        let _ = fs::remove_file(self.thumb_path(id));
    }
}

fn parse_thumbnail(bytes: &[u8]) -> Option<Bitmap> {
    let width = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?);
    let height = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let bgra = bytes.get(8..)?.to_vec();
    let sized = width <= THUMB_WIDTH
        && height <= THUMB_HEIGHT
        && bgra.len() == (width * height * 4) as usize;
    sized.then_some(Bitmap {
        width,
        height,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, pixel: [u8; 4]) -> Bitmap {
        let bgra = pixel.repeat((width * height) as usize);
        Bitmap {
            width,
            height,
            bgra,
        }
    }

    #[test]
    fn survives_encoding() {
        let back = decode(&encode(&solid(3, 2, [10, 20, 30, 0])).unwrap()).unwrap();
        assert_eq!((back.width, back.height), (3, 2));
        assert_eq!(back.bgra, [10, 20, 30, 255].repeat(6));
    }

    #[test]
    fn thumbnails_fit_and_never_enlarge() {
        let large = solid(1920, 1080, [1, 2, 3, 255]).thumbnail();
        assert_eq!((large.width, large.height), (170, 96));
        assert_eq!(large.bgra[..4], [1, 2, 3, 255]);
        let wide = solid(4000, 2, [0; 4]).thumbnail();
        assert_eq!((wide.width, wide.height), (400, 1));
        assert_eq!(wide.bgra[..4], [255; 4]); // transparent shows as white
        let small = solid(5, 4, [9, 9, 9, 255]).thumbnail();
        assert_eq!((small.width, small.height), (5, 4));
    }

    #[test]
    fn stores_and_deletes_files() {
        let dir = std::env::temp_dir().join(format!("cbp-images-{}", std::process::id()));
        let store = Store::new(dir.clone());
        let data = encode(&solid(8, 8, [5, 6, 7, 255])).unwrap();
        let image = describe(&data).unwrap();
        assert_eq!((image.width, image.height), (8, 8));
        store.save(image, &data).unwrap();
        assert_eq!(store.png(image.id).unwrap(), data);
        assert_eq!(store.thumbnail(image.id).unwrap().width, 8);
        store.delete(image.id);
        assert!(store.png(image.id).is_none());
        assert!(store.thumbnail(image.id).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_junk() {
        assert!(decode(b"not a png").is_none());
        assert!(describe(b"").is_none());
    }
}

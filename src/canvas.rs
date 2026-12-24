//! An off-screen buffer: GDI draws text and images into it, and rounded shapes
//! are blended into its pixels directly, because GDI cannot smooth their edges.

use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Canvas {
    pub fn new(screen: HDC, width: i32, height: i32) -> Option<Canvas> {
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height; // top row first
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(screen);
            let previous = SelectObject(dc, bitmap);
            Some(Canvas {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    /// Draws with the selected font. Control characters show as spaces.
    pub fn text(&mut self, value: &str, mut rect: RECT, color: COLORREF, format: DRAW_TEXT_FORMAT) {
        // One line is shown, so only the start of a long item is worth converting.
        let mut units: Vec<u16> = value
            .chars()
            .take(300)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .encode_utf16()
            .collect();
        unsafe {
            SetTextColor(self.dc, color);
            DrawTextW(
                self.dc,
                units.as_mut_ptr(),
                units.len() as i32,
                &mut rect,
                format | DT_NOPREFIX,
            );
        }
    }

    /// Fills a rectangle whose corners have the given radius (0 for square).
    pub fn fill(&mut self, rect: RECT, radius: i32, color: COLORREF) {
        self.blend(rect, color, |coverage| coverage, radius);
    }

    /// Paints over everything outside the rounded corners of `rect`, to round
    /// off something already drawn there.
    pub fn round_off(&mut self, rect: RECT, radius: i32, outside: COLORREF) {
        self.blend(rect, outside, |coverage| 1.0 - coverage, radius);
    }

    fn blend(&mut self, rect: RECT, color: COLORREF, amount: impl Fn(f32) -> f32, radius: i32) {
        let radius = radius
            .min((rect.right - rect.left) / 2)
            .min((rect.bottom - rect.top) / 2)
            .max(0) as f32;
        // COLORREF is blue-green-red; the buffer is the other way round.
        let new = color.swap_bytes() >> 8;
        // GDI batches its calls; finish them before touching the pixels.
        unsafe { GdiFlush() };
        for y in rect.top.max(0)..rect.bottom.min(self.height) {
            for x in rect.left.max(0)..rect.right.min(self.width) {
                // Distance into a corner, measured from the pixel's center.
                let dx = (rect.left as f32 + radius - x as f32 - 0.5)
                    .max(x as f32 + 0.5 - rect.right as f32 + radius)
                    .max(0.0);
                let dy = (rect.top as f32 + radius - y as f32 - 0.5)
                    .max(y as f32 + 0.5 - rect.bottom as f32 + radius)
                    .max(0.0);
                let coverage = if dx > 0.0 && dy > 0.0 {
                    (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let alpha = (amount(coverage) * 256.0) as u32;
                if alpha == 0 {
                    continue;
                }
                // SAFETY: x and y are inside the bitmap.
                unsafe {
                    let pixel = self.bits.add((y * self.width + x) as usize);
                    let mix = |shift: u32| {
                        let old = (*pixel >> shift) & 0xff;
                        let new = (new >> shift) & 0xff;
                        ((old * (256 - alpha) + new * alpha) >> 8) << shift
                    };
                    *pixel = mix(0) | mix(8) | mix(16);
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

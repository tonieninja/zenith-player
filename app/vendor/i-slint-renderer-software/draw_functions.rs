// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

// cSpell: ignore premultiply
#![allow(clippy::identity_op)] // We use x + 0 a lot here for symmetry

//! This is the module for the functions that are drawing the pixels
//! on the line buffer

use alloc::vec::Vec;

use super::{Fixed, PhysicalLength, PhysicalRect};
use crate::scene::{
    GradientFactor, GradientPosition, LinearGradientPosition, PremultipliedGradientStop,
};
use derive_more::{Add, Mul, Sub};
use i_slint_core::graphics::{Rgb8Pixel, TexturePixelFormat};
use i_slint_core::lengths::{PointLengths, SizeLengths};
use i_slint_core::{Color, InternalToken};
#[allow(unused_imports)]
use num_traits::Float;

/// Draw one line of the texture in the line buffer
///
/// Zenith: jasny tekst na ciemnym tle w WebView2 ma grubsze krawędzie liter niż liniowe pokrycie z swash,
/// bo Chromium miesza je prawie jak w świetle liniowym. Pokrycie^(1/2,4) daje tyle samo „atramentu”
/// co wzorzec (pomiar 18.12: ×1,28 wobec ×1,29). Ciemny tekst zostaje liniowy do kalibracji jasnego motywu.
fn text_coverage(color: Color) -> &'static [u8; 256] {
    static LIGHT: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
    static LINEAR: [u8; 256] = {
        let mut t = [0u8; 256];
        let mut i = 0;
        while i < 256 {
            t[i] = i as u8;
            i += 1;
        }
        t
    };
    let luma = 2126 * color.red() as u32 + 7152 * color.green() as u32 + 722 * color.blue() as u32;
    if luma < 128 * 10000 {
        return &LINEAR;
    }
    LIGHT.get_or_init(|| {
        core::array::from_fn(|i| ((i as f32 / 255.0).powf(1.0 / 2.4) * 255.0).round() as u8)
    })
}

pub(super) fn draw_texture_line(
    span: &PhysicalRect,
    line: PhysicalLength,
    texture: &super::SceneTexture,
    line_buffer: &mut [impl TargetPixel],
    extra_clip_begin: i16,
    extra_clip_end: i16,
) {
    let super::SceneTexture {
        data,
        format,
        pixel_stride,
        extra: super::SceneTextureExtra { colorize, alpha, rotation, dx, dy, off_x, off_y },
    } = *texture;

    let source_size = texture.source_size().cast::<i32>();
    let len = line_buffer.len();
    let y = line - span.origin.y_length();
    let y = if rotation.mirror_width() { span.size.height - y.get() - 1 } else { y.get() } as i32;

    let off_y = Fixed::<i32, 8>::from_fixed(off_y);
    let dx = Fixed::<i32, 8>::from_fixed(dx);
    let dy = Fixed::<i32, 8>::from_fixed(dy);
    let off_x = Fixed::<i32, 8>::from_fixed(off_x);
    let bpp = format.bpp();

    if !rotation.is_transpose() {
        let mut delta = dx;
        let row = off_y + dy * y;
        // The position where to start in the image array for a this row
        let row_offset = (row.truncate() % source_size.height) as usize * pixel_stride as usize;
        let mut tile_start = 0;

        // the size of the tile in physical pixels in the target
        let tile_len = (Fixed::from_integer(source_size.width) / delta) as usize;
        // the amount of missing image pixel on one tile
        let mut remainder = Fixed::from_integer(source_size.width) % delta;
        // The position in image pixel where to get the image
        let mut pos;
        // the end index in the target buffer
        let mut end;
        // the accumulated error in image pixels
        let mut acc_err;
        if rotation.mirror_height() {
            let o = (off_x + (delta * (extra_clip_end as i32 + len as i32 - 1)))
                % Fixed::from_integer(source_size.width);
            pos = o;
            tile_start = source_size.width;
            end = (o / delta) as usize + 1;
            acc_err = -delta + o % delta;
            delta = -delta;
            remainder = -remainder;
        } else {
            let o =
                (off_x + delta * extra_clip_begin as i32) % Fixed::from_integer(source_size.width);
            pos = o;
            end = ((Fixed::from_integer(source_size.width) - o) / delta) as usize;
            acc_err = (Fixed::from_integer(source_size.width) - o) % delta;
            if acc_err != Fixed::default() {
                acc_err = delta - acc_err;
                end += 1;
            }
        }
        end = end.min(len);
        let mut begin = 0;
        let row_fract = row.fract();
        let contiguous = delta == Fixed::from_integer(1)
            && alpha == 0xff
            && has_contiguous_path(format, colorize);
        // Zenith: skalowany obraz próbkowany dwuliniowo jak w przeglądarce, najbliższy sąsiad szarpał animacje skali
        let picture = colorize.alpha() == 0
            && matches!(
                format,
                TexturePixelFormat::Rgb
                    | TexturePixelFormat::Rgba
                    | TexturePixelFormat::RgbaPremultiplied
            );
        let smooth = picture && (delta.0.abs() != 256 || dy.0 != 256);
        let (y0, y1, fy) = {
            let (h, d) = (source_size.height, dy.0);
            let y = ((row.0 % (h << 8)) + d / 2 - 128).clamp(0, (h - 1) << 8);
            ((y >> 8) as usize, ((y >> 8) + 1).min(h - 1) as usize, (y & 255) as u32)
        };
        while begin < len {
            if smooth {
                let source_row = |y: usize| {
                    &data[y * pixel_stride as usize * bpp..][..source_size.width as usize * bpp]
                };
                let rows = (source_row(y0), source_row(y1), fy);
                let steps = (pos.0 + delta.0 / 2 - 128, delta.0);
                let out = &mut line_buffer[begin..end];
                match format {
                    TexturePixelFormat::Rgb => smooth_line(
                        out,
                        rows,
                        steps,
                        alpha,
                        rgb_pair,
                        |p| 0xff00_0000 | argb(p),
                    ),
                    TexturePixelFormat::Rgba => {
                        smooth_line(out, rows, steps, alpha, rgba_pair, premultiplied_argb)
                    }
                    _ => smooth_line(out, rows, steps, alpha, rgba_pair, argb),
                }
            } else if contiguous {
                draw_contiguous_pixels(
                    &mut line_buffer[begin..end],
                    format,
                    &data[(row_offset + pos.truncate() as usize) * bpp..][..(end - begin) * bpp],
                );
            } else if picture && delta == Fixed::from_integer(1) {
                let out = &mut line_buffer[begin..end];
                let src = &data[(row_offset + pos.truncate() as usize) * bpp..][..out.len() * bpp];
                match format {
                    TexturePixelFormat::Rgb => {
                        fade_line(out, src, alpha, |[r, g, b]| argb(u32::from_le_bytes([r, g, b, 255])))
                    }
                    TexturePixelFormat::Rgba => {
                        fade_line(out, src, alpha, |p| premultiplied_argb(u32::from_le_bytes(p)))
                    }
                    _ => fade_line(out, src, alpha, |p| argb(u32::from_le_bytes(p))),
                }
            } else {
                fetch_blend_pixel(
                    &mut line_buffer[begin..end],
                    format,
                    data,
                    alpha,
                    colorize,
                    (pixel_stride as usize, dy),
                    #[inline(always)]
                    |bpp| {
                        let p =
                            ((row_offset + pos.truncate() as usize) * bpp, pos.fract(), row_fract);
                        pos += delta;
                        p
                    },
                );
            }
            begin = end;
            end += tile_len;
            pos = acc_err + Fixed::from_integer(tile_start);
            if remainder != Fixed::from_integer(0) {
                acc_err -= remainder;
                let wrap = if rotation.mirror_height() {
                    acc_err >= Fixed::from_integer(0)
                } else {
                    acc_err < Fixed::from_integer(0)
                };
                if wrap {
                    acc_err += delta;
                    end += 1;
                }
            };
            end = end.min(len);
        }
    } else {
        let col = off_x + dx * y;
        let col_fract = col.fract();
        let col = (col.truncate() % source_size.width) as usize * bpp;
        let stride = pixel_stride as usize * bpp;
        let mut row_delta = dy;
        let tile_len = (Fixed::from_integer(source_size.height) / row_delta) as usize;
        let mut remainder = Fixed::from_integer(source_size.height) % row_delta;
        let mut end;
        let mut row_init = Fixed::default();
        let mut row;
        let mut acc_err;
        if rotation.mirror_height() {
            row_init = Fixed::from_integer(source_size.height);
            row = (off_y + (row_delta * (extra_clip_end as i32 + len as i32 - 1)))
                % Fixed::from_integer(source_size.height);
            end = (row / row_delta) as usize + 1;
            acc_err = -row_delta + row % row_delta;
            row_delta = -row_delta;
            remainder = -remainder;
        } else {
            row = (off_y + row_delta * extra_clip_begin as i32)
                % Fixed::from_integer(source_size.height);
            end = ((Fixed::from_integer(source_size.height) - row) / row_delta) as usize;
            acc_err = (Fixed::from_integer(source_size.height) - row) % row_delta;
            if acc_err != Fixed::default() {
                acc_err = row_delta - acc_err;
                end += 1;
            }
        };
        end = end.min(len);
        let mut begin = 0;
        while begin < len {
            fetch_blend_pixel(
                &mut line_buffer[begin..end],
                format,
                data,
                alpha,
                colorize,
                (stride, dy),
                #[inline(always)]
                |_| {
                    let pos = (row.truncate() as usize * stride + col, col_fract, row.fract());
                    row += row_delta;
                    pos
                },
            );
            begin = end;
            end += tile_len;
            row = row_init;
            row += acc_err;
            if remainder != Fixed::from_integer(0) {
                acc_err -= remainder;
                let wrap = if rotation.mirror_height() {
                    acc_err >= Fixed::from_integer(0)
                } else {
                    acc_err < Fixed::from_integer(0)
                };
                if wrap {
                    acc_err += row_delta;
                    end += 1;
                }
            };
            end = end.min(len);
        }
    };

    fn has_contiguous_path(format: TexturePixelFormat, colorize: Color) -> bool {
        match format {
            TexturePixelFormat::Rgb => true,
            #[cfg(feature = "image-pixel-format-rgb565")]
            TexturePixelFormat::Rgb565 => true,
            #[cfg(feature = "image-pixel-format-gray8")]
            TexturePixelFormat::Gray8 => true,
            TexturePixelFormat::Rgba | TexturePixelFormat::RgbaPremultiplied => {
                colorize.alpha() == 0
            }
            TexturePixelFormat::AlphaMap | TexturePixelFormat::SignedDistanceField => false,
        }
    }

    fn draw_contiguous_pixels(
        line_buffer: &mut [impl TargetPixel],
        format: TexturePixelFormat,
        src: &[u8],
    ) {
        match format {
            TexturePixelFormat::Rgb => {
                for (pix, p) in line_buffer.iter_mut().zip(src.as_chunks::<3>().0) {
                    *pix = TargetPixel::from_rgb(p[0], p[1], p[2]);
                }
            }
            #[cfg(feature = "image-pixel-format-rgb565")]
            TexturePixelFormat::Rgb565 => {
                for (pix, p) in line_buffer.iter_mut().zip(src.as_chunks::<2>().0) {
                    let p = Rgb565Pixel(u16::from_ne_bytes(*p));
                    *pix = TargetPixel::from_rgb(p.red(), p.green(), p.blue());
                }
            }
            #[cfg(feature = "image-pixel-format-gray8")]
            TexturePixelFormat::Gray8 => {
                for (pix, &v) in line_buffer.iter_mut().zip(src) {
                    *pix = TargetPixel::from_rgb(v, v, v);
                }
            }
            TexturePixelFormat::Rgba => {
                for (pix, p) in line_buffer.iter_mut().zip(src.as_chunks::<4>().0) {
                    blend_rgba(pix, p[3], p);
                }
            }
            TexturePixelFormat::RgbaPremultiplied => {
                for (pix, p) in line_buffer.iter_mut().zip(src.as_chunks::<4>().0) {
                    blend_premultiplied(pix, p);
                }
            }
            TexturePixelFormat::AlphaMap | TexturePixelFormat::SignedDistanceField => {
                unreachable!("rejected by has_contiguous_path")
            }
        }
    }

    #[inline(always)]
    fn blend_rgba(pix: &mut impl TargetPixel, alpha: u8, p: &[u8]) {
        match alpha {
            0 => {}
            0xff => *pix = TargetPixel::from_rgb(p[0], p[1], p[2]),
            a => pix.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
                a, p[0], p[1], p[2],
            ))),
        }
    }

    #[inline(always)]
    fn blend_premultiplied(pix: &mut impl TargetPixel, p: &[u8]) {
        match p[3] {
            0 => {}
            0xff => *pix = TargetPixel::from_rgb(p[0], p[1], p[2]),
            alpha => {
                pix.blend(PremultipliedRgbaColor { alpha, red: p[0], green: p[1], blue: p[2] })
            }
        }
    }

    fn fetch_blend_pixel(
        line_buffer: &mut [impl TargetPixel],
        format: TexturePixelFormat,
        data: &[u8],
        alpha: u8,
        color: Color,
        (stride, delta): (usize, Fixed<i32, 8>),
        mut pos: impl FnMut(usize) -> (usize, u8, u8),
    ) {
        match format {
            TexturePixelFormat::Rgb => {
                for pix in line_buffer {
                    let pos = pos(3).0;
                    let p: &[u8] = &data[pos..pos + 3];
                    if alpha == 0xff {
                        *pix = TargetPixel::from_rgb(p[0], p[1], p[2]);
                    } else {
                        pix.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
                            alpha, p[0], p[1], p[2],
                        )))
                    }
                }
            }
            #[cfg(feature = "image-pixel-format-rgb565")]
            TexturePixelFormat::Rgb565 => {
                if alpha == 0xff {
                    for pix in line_buffer {
                        let b: &[u8] = &data[pos(2).0..][..2];
                        let p = Rgb565Pixel(u16::from_ne_bytes([b[0], b[1]]));
                        *pix = TargetPixel::from_rgb(p.red(), p.green(), p.blue());
                    }
                } else {
                    for pix in line_buffer {
                        let b: &[u8] = &data[pos(2).0..][..2];
                        let p = Rgb565Pixel(u16::from_ne_bytes([b[0], b[1]]));
                        pix.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
                            alpha,
                            p.red(),
                            p.green(),
                            p.blue(),
                        )))
                    }
                }
            }
            TexturePixelFormat::Rgba => {
                if color.alpha() == 0 {
                    for pix in line_buffer {
                        let pos = pos(4).0;
                        let p: &[u8] = &data[pos..pos + 4];
                        blend_rgba(pix, ((p[3] as u16 * alpha as u16) / 255) as u8, p);
                    }
                } else {
                    let opaque = TargetPixel::from_rgb(color.red(), color.green(), color.blue());
                    for pix in line_buffer {
                        let pos = pos(4).0;
                        let coverage = ((data[pos + 3] as u16 * alpha as u16) / 255) as u8;
                        blend_coverage(pix, opaque, color, coverage);
                    }
                }
            }
            TexturePixelFormat::RgbaPremultiplied => {
                if color.alpha() > 0 {
                    let opaque = TargetPixel::from_rgb(color.red(), color.green(), color.blue());
                    for pix in line_buffer {
                        let pos = pos(4).0;
                        let coverage = ((data[pos + 3] as u16 * alpha as u16) / 255) as u8;
                        blend_coverage(pix, opaque, color, coverage);
                    }
                } else if alpha == 0xff {
                    for pix in line_buffer {
                        let pos = pos(4).0;
                        blend_premultiplied(pix, &data[pos..pos + 4]);
                    }
                } else {
                    for pix in line_buffer {
                        let pos = pos(4).0;
                        if data[pos + 3] == 0 {
                            continue;
                        }
                        let c = PremultipliedRgbaColor {
                            alpha: (data[pos + 3] as u16 * alpha as u16 / 255) as u8,
                            red: (data[pos + 0] as u16 * alpha as u16 / 255) as u8,
                            green: (data[pos + 1] as u16 * alpha as u16 / 255) as u8,
                            blue: (data[pos + 2] as u16 * alpha as u16 / 255) as u8,
                        };
                        pix.blend(c);
                    }
                }
            }
            TexturePixelFormat::AlphaMap => {
                let opaque = TargetPixel::from_rgb(color.red(), color.green(), color.blue());
                // Zenith: mapy alfa to tylko glify; krzywa pokrycia jak w Chromium (text_coverage)
                let lut = text_coverage(color);
                for pix in line_buffer {
                    let pos = pos(1).0;
                    let coverage = ((lut[data[pos] as usize] as u16 * alpha as u16) / 255) as u8;
                    blend_coverage(pix, opaque, color, coverage);
                }
            }
            #[cfg(feature = "image-pixel-format-gray8")]
            TexturePixelFormat::Gray8 => {
                if alpha == 0xff {
                    for pix in line_buffer {
                        let pos = pos(1).0;
                        let v = data[pos];
                        *pix = TargetPixel::from_rgb(v, v, v);
                    }
                } else {
                    for pix in line_buffer {
                        let pos = pos(1).0;
                        let v = data[pos];
                        pix.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
                            alpha, v, v, v,
                        )));
                    }
                }
            }
            TexturePixelFormat::SignedDistanceField => {
                const RANGE: i32 = 6;
                let factor = (362 * 256 / delta.0) * RANGE; // 362 ≃ 255 * sqrt(2)
                let opaque = TargetPixel::from_rgb(color.red(), color.green(), color.blue());
                for pix in line_buffer {
                    let (pos, col_f, row_f) = pos(1);
                    let (col_f, row_f) = (col_f as i32, row_f as i32);
                    let mut dist = ((data[pos] as i8 as i32) * (256 - col_f)
                        + (data[pos + 1] as i8 as i32) * col_f)
                        * (256 - row_f);
                    if pos + stride + 1 < data.len() {
                        dist += ((data[pos + stride] as i8 as i32) * (256 - col_f)
                            + (data[pos + stride + 1] as i8 as i32) * col_f)
                            * row_f
                    } else {
                        debug_assert_eq!(row_f, 0);
                    }
                    let a = ((((dist >> 8) * factor) >> 16) + 128).clamp(0, 255) * alpha as i32;
                    blend_coverage(pix, opaque, color, (a / 255) as u8);
                }
            }
        };
    }
}

#[inline(always)]
fn blend_coverage<T: TargetPixel>(pix: &mut T, opaque: T, color: Color, coverage: u8) {
    match coverage {
        0 => {}
        0xff => *pix = opaque,
        _ => pix.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
            coverage,
            color.red(),
            color.green(),
            color.blue(),
        ))),
    }
}

/// This is an integer shifted by 4 bits.
/// Note: this is not a "fixed point" because multiplication and sqrt operation operate to
/// the shifted integer
#[derive(Clone, Copy, Default, PartialEq, Ord, PartialOrd, Eq, Add, Sub, Mul)]
struct Shifted(u32);
impl Shifted {
    const ONE: Self = Shifted(1 << 4);
    const ZERO: Self = Shifted(0);
    #[track_caller]
    #[inline]
    fn new(value: impl TryInto<u32> + core::fmt::Debug + Copy) -> Self {
        Self(value.try_into().unwrap_or_else(|_| panic!("Overflow {value:?}")) << 4)
    }
    #[inline(always)]
    fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
    #[inline(always)]
    fn sqrt(self) -> Self {
        let root = self.0.isqrt();
        Self(if self.0 - root * root > root { root + 1 } else { root })
    }
}
impl core::ops::Mul for Shifted {
    type Output = Shifted;
    #[inline(always)]
    fn mul(self, rhs: Self) -> Self::Output {
        Self(self.0 * rhs.0)
    }
}

/// The radius of the left and right corner that `line` crosses (0 if none),
/// each with the distance of `line` from that corner's horizontal edge of `shape`,
/// and the distance of `line` from the nearest horizontal edge.
fn corner_radii_on_line(
    span: &PhysicalRect,
    line: PhysicalLength,
    shape: &super::RoundedShape,
) -> ((i16, i16), (i16, i16), i16) {
    let y1 = (line - span.origin.y_length()).get().saturating_add(shape.top_clip.get());
    let y2 = (span.origin.y_length() + span.size.height_length() - line)
        .get()
        .saturating_add(shape.bottom_clip.get())
        - 1;
    let y = y1.min(y2);
    debug_assert!(y >= 0);
    let r = &shape.radius;
    let left = if y1 < r.top_left {
        (r.top_left, y1)
    } else if y2 < r.bottom_left {
        (r.bottom_left, y2)
    } else {
        (0, 0)
    };
    let right = if y1 < r.top_right {
        (r.top_right, y1)
    } else if y2 < r.bottom_right {
        (r.bottom_right, y2)
    } else {
        (0, 0)
    };
    (left, right, y)
}

/// Where a pixel line crosses a corner arc, approximated by the arc's tangent
/// at the line's vertical center, and measured from the corner's vertical edge.
/// A pixel's coverage is 0.5 plus the distance of its center inside the tangent, clamped.
#[derive(Clone, Copy, Default)]
struct ArcEdge {
    /// Where the tangent crosses the line's vertical center, in 1/16 pixel.
    center: i32,
    /// The x component of the tangent's unit normal, in 1/8192.
    normal_x: i32,
    /// The pixels the tangent covers partially.
    first: u32,
    end: u32,
}

/// The side of the shape a corner is on.
#[derive(Clone, Copy)]
enum Side {
    Left,
    /// The shape's right edge is at this pixel.
    Right(u32),
}

impl ArcEdge {
    const NORMAL_ONE: i32 = 1 << 13;

    fn vertical(x: Shifted) -> Self {
        Self::from_tangent(x.0 as i32, Self::NORMAL_ONE, Shifted::ONE.0 as i32 / 2)
    }

    /// The edge of a circle of radius `circle`, centered `r` in from both edges of a corner.
    /// `y` is `r` minus the line's distance from the horizontal edge.
    fn new(r: Shifted, circle: Shifted, y: Shifted) -> Self {
        let center_y = y - Shifted(Shifted::ONE.0 / 2);
        if center_y >= circle {
            return Self::vertical(r);
        }
        // From the circle equation; nonzero, since `center_y` is at least half a pixel below `circle`.
        let x = (circle * circle - center_y * center_y).sqrt().0;
        Self::from_tangent(
            (r.0 - x) as i32,
            ((x * Self::NORMAL_ONE as u32) / circle.0) as i32,
            ((Shifted::ONE.0 / 2 * circle.0) / x) as i32,
        )
    }

    /// `half_width` is `0.5 / normal_x`, in 1/16 pixel:
    /// how far from `center` the coverage reaches 0 and 255 along the line.
    fn from_tangent(center: i32, normal_x: i32, half_width: i32) -> Self {
        let half_pixel = Shifted::ONE.0 as i32 / 2;
        let first = ((center - half_pixel - half_width) >> 4) + 1;
        let end = (center - half_pixel + half_width + Shifted::ONE.0 as i32 - 1) >> 4;
        Self { center, normal_x, first: first.max(0) as u32, end: end.max(0) as u32 }
    }

    /// Coverage, between 0 and 255, of pixel `x` from the corner's vertical edge.
    #[inline(always)]
    fn coverage(&self, x: u32) -> u32 {
        let distance = x as i32 * Shifted::ONE.0 as i32 + Shifted::ONE.0 as i32 / 2 - self.center;
        (128 + ((distance * self.normal_x) >> 9)).clamp(0, 255) as u32
    }

    /// The pixels of the shape the edge covers partially.
    #[inline(always)]
    fn pixels(&self, side: Side) -> core::ops::Range<u32> {
        match side {
            Side::Left => self.first..self.end,
            Side::Right(right) => right.saturating_sub(self.end)..right.saturating_sub(self.first),
        }
    }

    /// Coverage, between 0 and 255, of pixel `x` of the shape.
    #[inline(always)]
    fn shape_coverage(&self, side: Side, x: u32) -> u32 {
        match side {
            Side::Left => self.coverage(x),
            Side::Right(right) => self.coverage(right - 1 - x),
        }
    }

    /// Calls `process_pixel` with the buffer index and coverage of each pixel the edge covers partially,
    /// for a buffer of `len` pixels starting at pixel `left_clip` of the shape.
    #[inline(always)]
    fn for_each_pixel(
        &self,
        side: Side,
        left_clip: u32,
        len: usize,
        mut process_pixel: impl FnMut(usize, u32),
    ) {
        let pixels = self.pixels(side);
        for x in pixels.start.max(left_clip)..pixels.end.min(left_clip + len as u32) {
            process_pixel((x - left_clip) as usize, self.shape_coverage(side, x));
        }
    }
}

/// draw one line of the rounded rectangle in the line buffer
#[allow(clippy::unnecessary_cast)] // Coord
pub(super) fn draw_rounded_rectangle_line(
    span: &PhysicalRect,
    line: PhysicalLength,
    rr: &super::RoundedRectangle,
    line_buffer: &mut [impl TargetPixel],
    extra_left_clip: i16,
    extra_right_clip: i16,
) {
    let width = line_buffer.len();
    let shape = &rr.shape;
    let ((left_radius, left_y), (right_radius, right_y), y) =
        corner_radii_on_line(span, line, shape);
    let border = Shifted::new(rr.width.get());
    let border_color = rr.border_at(span, line);
    // Everything below works in unclipped coordinates, so a clip through an anti-aliasing ramp
    // doesn't change the ramp; only `to_buffer` and `for_each_pixel` map to buffer indices.
    let left_clip = shape.left_clip.get().saturating_add(extra_left_clip) as u32;
    let to_buffer = |x: u32| x.saturating_sub(left_clip).min(width as u32) as usize;
    let right = Side::Right(
        left_clip + width as u32 + shape.right_clip.get().saturating_add(extra_right_clip) as u32,
    );
    let corner = |r: i16, y: i16| {
        if r == 0 {
            return (ArcEdge::vertical(Shifted::ZERO), ArcEdge::vertical(border));
        }
        let r = Shifted::new(r);
        let y = r - Shifted::new(y);
        let outer = ArcEdge::new(r, r, y);
        if border == Shifted::ZERO {
            return (outer, outer);
        }
        (outer, ArcEdge::new(r, r.saturating_sub(border), y))
    };

    let (outer_left, inner_left) = corner(left_radius, left_y);
    let (outer_right, inner_right) = if (right_radius, right_y) == (left_radius, left_y) {
        (outer_left, inner_left)
    } else {
        corner(right_radius, right_y)
    };
    let c = if border == Shifted::ZERO { rr.inner_color } else { border_color };
    let blend_outer = |line_buffer: &mut [_], x: usize, cov: u32| {
        let col = PremultipliedRgbaColor {
            alpha: (((c.alpha as u32) * cov as u32) / 255) as u8,
            red: (((c.red as u32) * cov as u32) / 255) as u8,
            green: (((c.green as u32) * cov as u32) / 255) as u8,
            blue: (((c.blue as u32) * cov as u32) / 255) as u8,
        };
        TargetPixel::blend(&mut line_buffer[x], col);
    };
    let blend_range = |line_buffer: &mut [_], begin: u32, end: u32, color| {
        let (begin, end) = (to_buffer(begin), to_buffer(end));
        if begin < end {
            TargetPixel::blend_slice(&mut line_buffer[begin..end], color)
        }
    };
    let blend_inner = |line_buffer: &mut [_], x: usize, cov: u32| {
        TargetPixel::blend(
            &mut line_buffer[x],
            interpolate_color(cov, border_color, rr.inner_color),
        )
    };

    outer_left
        .for_each_pixel(Side::Left, left_clip, width, |x, cov| blend_outer(line_buffer, x, cov));
    let outer_end = outer_left.pixels(Side::Left).end;
    let outer_start = outer_right.pixels(right).start;
    if y < rr.width.get() {
        // up or down border
        blend_range(line_buffer, outer_end, outer_start, border_color);
    } else {
        let (left_pixels, right_pixels) =
            (inner_left.pixels(Side::Left), inner_right.pixels(right));
        if left_pixels.end <= right_pixels.start {
            if border > Shifted::ZERO {
                blend_range(line_buffer, outer_end, left_pixels.start, border_color);
                inner_left.for_each_pixel(Side::Left, left_clip, width, |x, cov| {
                    blend_inner(line_buffer, x, cov)
                });
            }
            if rr.inner_color.alpha > 0 {
                blend_range(line_buffer, left_pixels.end, right_pixels.start, rr.inner_color);
            }
            if border > Shifted::ZERO {
                inner_right.for_each_pixel(right, left_clip, width, |x, cov| {
                    blend_inner(line_buffer, x, cov)
                });
                blend_range(line_buffer, right_pixels.end, outer_start, border_color);
            }
        } else {
            // A corner wider than half the rectangle reaches past the opposite side's border,
            // so both inner edges cross the same pixels.
            let begin = left_pixels.start.min(right_pixels.start);
            let end = left_pixels.end.max(right_pixels.end);
            blend_range(line_buffer, outer_end, begin, border_color);
            for x in begin.max(left_clip)..end.min(left_clip + width as u32) {
                let coverage = |edge: &ArcEdge, side, pixels: &core::ops::Range<u32>| {
                    if x < pixels.start {
                        if matches!(side, Side::Left) { 0 } else { 255 }
                    } else if x >= pixels.end {
                        if matches!(side, Side::Left) { 255 } else { 0 }
                    } else {
                        edge.shape_coverage(side, x)
                    }
                };
                let cov = coverage(&inner_left, Side::Left, &left_pixels).min(coverage(
                    &inner_right,
                    right,
                    &right_pixels,
                ));
                blend_inner(line_buffer, (x - left_clip) as usize, cov);
            }
            blend_range(line_buffer, end, outer_start, border_color);
        }
    }
    outer_right.for_each_pixel(right, left_clip, width, |x, cov| blend_outer(line_buffer, x, cov));
}

// a is between 0 and 255. When 0, we get color1, when 255 we get color2
/// Zenith: bajty r, g, b, a odczytane jako jedna liczba na 0xAARRGGBB.
#[inline(always)]
fn argb(rgba: u32) -> u32 {
    rgba & 0xff00_ff00 | (rgba & 255) << 16 | rgba >> 16 & 255
}

/// Zenith: jak `argb`, ale z przemnożoną alfą, żeby przezroczyste brzegi nie ciemniały przy mieszaniu.
#[inline(always)]
fn premultiplied_argb(rgba: u32) -> u32 {
    let a = rgba >> 24;
    let c = |v: u32| (v & 255) * a / 255;
    a << 24 | c(rgba) << 16 | c(rgba >> 8) << 8 | c(rgba >> 16)
}

/// Cztery bajty czyta się naraz, więc przy pikselu zostaje bajt sąsiada.
#[inline(always)]
fn rgb_pair(p: &[[u8; 3]; 2]) -> [u32; 2] {
    let [[r, g, b], [r2, g2, b2]] = *p;
    [u32::from_le_bytes([r, g, b, r2]), u32::from_le_bytes([b, r2, g2, b2]) >> 8]
}

#[inline(always)]
fn rgba_pair(p: &[[u8; 4]; 2]) -> [u32; 2] {
    p.map(u32::from_le_bytes)
}

/// Zenith: odcinek wiersza próbkowany dwuliniowo z dwóch wierszy obrazu; `steps` to początek i krok w 1/256 piksela.
#[allow(unsafe_code)]
fn smooth_line<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    rows: (&[u8], &[u8], u32),
    steps: (i32, i32),
    alpha: u8,
    pair: impl Fn(&[[u8; BPP]; 2]) -> [u32; 2],
    read: impl Fn(u32) -> u32,
) {
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor ma AVX2
        return unsafe { smooth_line_avx2(out, rows, steps, alpha, pair, read) };
    }
    smooth_pixels(out, rows, steps, alpha, pair, read)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn smooth_line_avx2<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    rows: (&[u8], &[u8], u32),
    steps: (i32, i32),
    alpha: u8,
    pair: impl Fn(&[[u8; BPP]; 2]) -> [u32; 2],
    read: impl Fn(u32) -> u32,
) {
    smooth_pixels(out, rows, steps, alpha, pair, read)
}

const N: usize = 32;

/// Zenith: obraz 1:1 w trakcie rozjaśniania, np. okładka; po jednym pikselu trwał cztery razy dłużej.
#[allow(unsafe_code)]
fn fade_line<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    src: &[u8],
    alpha: u8,
    read: impl Fn([u8; BPP]) -> u32,
) {
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor ma AVX2
        return unsafe { fade_line_avx2(out, src, alpha, read) };
    }
    fade_pixels(out, src, alpha, read)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn fade_line_avx2<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    src: &[u8],
    alpha: u8,
    read: impl Fn([u8; BPP]) -> u32,
) {
    fade_pixels(out, src, alpha, read)
}

#[inline(always)]
fn fade_pixels<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    src: &[u8],
    alpha: u8,
    read: impl Fn([u8; BPP]) -> u32,
) {
    let mut over = [0; N];
    for (out, src) in out.chunks_mut(N).zip(src.as_chunks::<BPP>().0.chunks(N)) {
        over.iter_mut().zip(src).for_each(|(c, p)| *c = read(*p));
        over.iter_mut().for_each(|c| *c = fade_argb(*c, alpha as u32));
        T::blend_over(out, &over[..out.len()]);
    }
}

/// Zenith: cztery piksele RGB i ich prawi sąsiedzi z obu wierszy, wybrani z jednego odczytu na wiersz.
///
/// # Safety
/// Od `top` i `bottom` można czytać po 16 bajtów, a `from[i..i + 4]` rośnie najwyżej o 3.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.1")]
#[allow(unsafe_code)]
unsafe fn four_rgb(rows: [*const u8; 2], from: &[i32; N], i: usize, near: &mut [[[u32; N]; 2]; 2]) {
    use core::arch::x86_64::*;
    let from: &[i32; 4] = from[i..][..4].try_into().unwrap();
    let step = _mm_setr_epi32(0, from[1] - from[0], from[2] - from[0], from[3] - from[0]);
    // bajty 3k, 3k + 1 i 3k + 2 piksela, a na miejscu alfy zero
    let three = _mm_set1_epi32(0x03_0303);
    let pick = _mm_add_epi32(_mm_mullo_epi32(step, three), _mm_set1_epi32(0x8002_0100_u32 as i32));
    let next = _mm_add_epi32(pick, three);
    for (row, near) in rows.into_iter().zip(near) {
        for (near, pick) in near.iter_mut().zip([pick, next]) {
            // SAFETY: odczyt obiecuje wołający, a zapis to dokładnie cztery liczby
            unsafe {
                let four = _mm_shuffle_epi8(_mm_loadu_si128(row.cast()), pick);
                _mm_storeu_si128(near[i..][..4].as_mut_ptr().cast(), four);
            }
        }
    }
}

/// Odczyt z obrazu osobno od rachunków, bo tylko rachunki kompilator zamienia na instrukcje wektorowe.
#[inline(always)]
#[allow(unsafe_code)]
fn smooth_pixels<const BPP: usize, T: TargetPixel>(
    out: &mut [T],
    (top, bottom, fy): (&[u8], &[u8], u32),
    (mut x, step): (i32, i32),
    alpha: u8,
    pair: impl Fn(&[[u8; BPP]; 2]) -> [u32; 2],
    read: impl Fn(u32) -> u32,
) {
    let (mut top, mut bottom) = (top.as_chunks::<BPP>().0, bottom.as_chunks::<BPP>().0);
    // obraz szeroki na piksel też ma mieć sąsiada
    let double = [[top[0]; 2], [bottom[0]; 2]];
    if top.len() == 1 {
        (top, bottom) = (&double[0], &double[1]);
    }
    assert!(top.len() == bottom.len() && top.len() > 1);
    let last = top.len() as i32 - 1;
    let (mut from, mut fx, mut near, mut over) = ([0; N], [0; N], [[[0; N]; 2]; 2], [0; N]);
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    let fours = BPP == 3 && std::arch::is_x86_feature_detected!("sse4.1");
    for out in out.chunks_mut(N) {
        for i in 0..N {
            let at = (x + step * i as i32).clamp(0, last << 8);
            from[i] = (at >> 8).min(last - 1);
            fx[i] = (at - (from[i] << 8)) as u32;
        }
        x += step * N as i32;
        let mut i = 0;
        while i < out.len() {
            let x = from[i] as usize;
            #[cfg(all(target_arch = "x86_64", feature = "std"))]
            if fours && i + 4 <= N && (0..4).contains(&(from[i + 3] - from[i])) && x + 6 <= top.len() {
                let rows = [top, bottom].map(|row| row[x..].as_ptr().cast());
                // SAFETY: SSE4.1 jest, a sześć pikseli od x to 18 bajtów
                unsafe { four_rgb(rows, &from, i, &mut near) };
                i += 4;
                continue;
            }
            // SAFETY: `from` leży w 0..last, a oba wiersze mają last + 1 pikseli
            let two = |row: &[[u8; BPP]]| pair(unsafe { &*row.as_ptr().add(x).cast() });
            for (near, row) in near.iter_mut().zip([top, bottom]) {
                [near[0][i], near[1][i]] = two(row);
            }
            i += 1;
        }
        for i in 0..N {
            let [a, b, c, d] = [near[0][0][i], near[0][1][i], near[1][0][i], near[1][1][i]];
            over[i] = bilinear([read(a), read(b), read(c), read(d)], fx[i], fy);
        }
        if alpha != 255 {
            over.iter_mut().for_each(|c| *c = fade_argb(*c, alpha as u32));
        }
        T::blend_over(out, &over[..out.len()]);
    }
}

/// Zenith: średnia czterech sąsiadów z wagami 0..256 w poziomie i pionie, dwa kanały w jednym mnożeniu.
#[inline(always)]
fn bilinear(p: [u32; 4], fx: u32, fy: u32) -> u32 {
    let both = (fx * fy) >> 8;
    let weights = [256 + both - fx - fy, fx - both, fy - both, both];
    let (mut red_blue, mut alpha_green) = (0x80_0080, 0x80_0080);
    for (p, w) in p.into_iter().zip(weights) {
        red_blue += (p & 0xff_00ff) * w;
        alpha_green += ((p >> 8) & 0xff_00ff) * w;
    }
    ((red_blue >> 8) & 0xff_00ff) | (alpha_green & 0xff00_ff00)
}

/// Zenith: kolor z przemnożoną alfą razy krycie 0..255.
#[inline(always)]
fn fade_argb(c: u32, alpha: u32) -> u32 {
    let scale = |pair: u32| {
        let t = pair * alpha + 0x80_0080;
        (t + ((t >> 8) & 0xff_00ff)) >> 8 & 0xff_00ff
    };
    scale(c & 0xff_00ff) | scale((c >> 8) & 0xff_00ff) << 8
}

pub(super) fn interpolate_color(
    a: u32,
    color1: PremultipliedRgbaColor,
    color2: PremultipliedRgbaColor,
) -> PremultipliedRgbaColor {
    let b = 255 - a;

    let al1 = color1.alpha as u32;
    let al2 = color2.alpha as u32;

    let a_ = a * al2;
    let b_ = b * al1;
    let m = a_ + b_;

    if m == 0 {
        return PremultipliedRgbaColor::default();
    }

    PremultipliedRgbaColor {
        alpha: (m / 255) as u8,
        red: ((b * color1.red as u32 + a * color2.red as u32) / 255) as u8,
        green: ((b * color1.green as u32 + a * color2.green as u32) / 255) as u8,
        blue: ((b * color1.blue as u32 + a * color2.blue as u32) / 255) as u8,
    }
}

/// Taken as `dyn` by [`draw_line_with_clips`] so it's only instantiated once per pixel type.
pub(super) trait LineCommand<T: TargetPixel> {
    fn draw_line(
        &self,
        rect: &PhysicalRect,
        line: PhysicalLength,
        buffer: &mut [T],
        extra_left_clip: i16,
        extra_right_clip: i16,
    );
    fn draw_scratch_line(
        &self,
        rect: &PhysicalRect,
        line: PhysicalLength,
        buffer: &mut [PremultipliedRgbaColor],
        extra_left_clip: i16,
        extra_right_clip: i16,
    );
}

macro_rules! impl_line_command {
    ($ty:ty, |$cmd:ident, $rect:ident, $line:ident, $buffer:ident, $left:ident, $right:ident| $body:expr) => {
        impl<T: TargetPixel> LineCommand<T> for $ty {
            fn draw_line(
                &self,
                $rect: &PhysicalRect,
                $line: PhysicalLength,
                $buffer: &mut [T],
                $left: i16,
                $right: i16,
            ) {
                let $cmd = self;
                $body
            }
            fn draw_scratch_line(
                &self,
                $rect: &PhysicalRect,
                $line: PhysicalLength,
                $buffer: &mut [PremultipliedRgbaColor],
                $left: i16,
                $right: i16,
            ) {
                let $cmd = self;
                $body
            }
        }
    };
}

pub(super) struct SolidColor(pub PremultipliedRgbaColor);

impl_line_command!(SolidColor, |c, _rect, _line, buffer, _left, _right| {
    TargetPixel::blend_slice(buffer, c.0)
});
impl_line_command!(super::scroll::Layer, |layer, _rect, line, buffer, left, _right| {
    TargetPixel::blend_over(buffer, &layer.line(line.get())[left as usize..][..buffer.len()])
});
impl_line_command!(super::RoundedRectangle, |rr, rect, line, buffer, left, right| {
    draw_rounded_rectangle_line(rect, line, rr, buffer, left, right)
});
impl_line_command!(super::SceneTexture<'_>, |texture, rect, line, buffer, left, right| {
    draw_texture_line(rect, line, texture, buffer, left, right)
});
impl_line_command!(super::LinearGradientCommand, |g, rect, line, buffer, left, _right| {
    draw_linear_gradient(rect, line, g, buffer, left)
});
impl_line_command!(super::RadialGradientCommand, |g, rect, line, buffer, left, right| {
    draw_radial_gradient(rect, line, g, buffer, left, right)
});
impl_line_command!(super::ConicGradientCommand, |g, rect, line, buffer, left, right| {
    draw_conic_gradient(rect, line, g, buffer, left, right)
});
impl_line_command!(super::BoxShadowCommand, |shadow, rect, line, buffer, left, _right| {
    super::box_shadow::draw_box_shadow_line(rect, line, shadow, buffer, left)
});

/// Where the arcs of one [`super::ShapeClip`] cross a line.
/// The arcs are relative to the shape's left edge rather than the buffer,
/// so the coverage doesn't depend on where the dirty region splits the line.
#[derive(Clone, Copy, Default)]
struct ClipSpan {
    /// The shape's left edge, in pixels left of the buffer.
    left_offset: u32,
    len: usize,
    shape_width: u32,
    left_edge: ArcEdge,
    right_edge: ArcEdge,
    binary: bool,
}

impl ClipSpan {
    fn new(
        rect: &PhysicalRect,
        line: PhysicalLength,
        clip: &super::ShapeClip,
        len: usize,
        extra_left_clip: i16,
        extra_right_clip: i16,
    ) -> Option<Self> {
        let shape = &clip.shape;
        let ((left_radius, left_y), (right_radius, right_y), _) =
            corner_radii_on_line(rect, line, shape);
        if left_radius == 0 && right_radius == 0 {
            return None;
        }
        let left_offset = shape.left_clip.get().saturating_add(extra_left_clip) as u32;
        let right_offset = shape.right_clip.get().saturating_add(extra_right_clip) as u32;
        let shape_width = len as u32 + left_offset + right_offset;
        let border = Shifted::new(clip.opaque_border.get());
        let arc = |r: i16, y: i16| {
            if r == 0 {
                return ArcEdge::vertical(Shifted::ZERO);
            }
            let r = Shifted::new(r);
            ArcEdge::new(r, r.saturating_sub(border), r - Shifted::new(y))
        };
        let left_edge = arc(left_radius, left_y);
        let right_edge = if (right_radius, right_y) == (left_radius, left_y) {
            left_edge
        } else {
            arc(right_radius, right_y)
        };
        Some(Self {
            left_offset,
            len,
            shape_width,
            left_edge,
            right_edge,
            binary: border > Shifted::ZERO,
        })
    }

    fn right(&self) -> Side {
        Side::Right(self.shape_width)
    }

    fn buffer_index(&self, x: u32) -> usize {
        (x.saturating_sub(self.left_offset) as usize).min(self.len)
    }

    fn outer(&self) -> core::ops::Range<usize> {
        let left = self.left_edge.pixels(Side::Left);
        let right = self.right_edge.pixels(self.right());
        self.buffer_index(left.start)..self.buffer_index(right.end)
    }

    fn inner(&self) -> core::ops::Range<usize> {
        if self.binary {
            // `draw_rounded_rectangle_line` anti-aliases the border's inner edge over this same
            // span, so the command must have full coverage in it.
            self.outer()
        } else {
            let left = self.left_edge.pixels(Side::Left);
            let right = self.right_edge.pixels(self.right());
            self.buffer_index(left.end)..self.buffer_index(right.start)
        }
    }

    /// The coverage of buffer pixel `x`, which must be in `outer()`.
    fn coverage(&self, x: usize) -> u32 {
        if self.binary {
            return 255;
        }
        let x = x as u32 + self.left_offset;
        let right = self.right();
        let left = if x >= self.left_edge.pixels(Side::Left).end {
            255
        } else {
            self.left_edge.coverage(x)
        };
        let right = if x < self.right_edge.pixels(right).start {
            255
        } else {
            self.right_edge.shape_coverage(right, x)
        };
        // On a narrow shape both arcs can cross the same pixel.
        left.min(right)
    }
}

/// Bounds the stack buffers of the edge pixels.
/// Most edges fit in one chunk, but the flat top of a large corner takes several.
const EDGE_CHUNK: usize = 16;

/// Most runs have a few entries; a longer one recomputes its spans for each edge chunk.
const CACHED_SPANS: usize = 4;

/// A command's clip run on one line of its buffer.
pub(super) struct LineClip<'a> {
    rect: &'a PhysicalRect,
    line: PhysicalLength,
    clips: &'a [super::ShapeClip],
    len: usize,
    extra_left_clip: i16,
    extra_right_clip: i16,
    spans: [ClipSpan; CACHED_SPANS],
    span_count: usize,
    /// The pixels the run covers at all.
    pub outer: core::ops::Range<usize>,
    /// The pixels it covers fully.
    pub inner: core::ops::Range<usize>,
}

impl<'a> LineClip<'a> {
    /// `None` if the run doesn't clip this line of `len` pixels.
    #[inline]
    pub fn new(
        rect: &'a PhysicalRect,
        line: PhysicalLength,
        clips: &'a [super::ShapeClip],
        len: usize,
        extra_left_clip: i16,
        extra_right_clip: i16,
    ) -> Option<Self> {
        // The setup costs more than an MCU's fill of an unclipped line.
        if clips.is_empty() {
            return None;
        }
        let mut this = Self {
            rect,
            line,
            clips,
            len,
            extra_left_clip,
            extra_right_clip,
            spans: Default::default(),
            span_count: 0,
            outer: 0..len,
            inner: 0..len,
        };
        for span in this.compute_spans() {
            if let Some(cached) = this.spans.get_mut(this.span_count) {
                *cached = span;
            }
            this.span_count += 1;
            let (outer, inner) = (span.outer(), span.inner());
            this.outer = this.outer.start.max(outer.start)..this.outer.end.min(outer.end);
            this.inner = this.inner.start.max(inner.start)..this.inner.end.min(inner.end);
        }
        if this.span_count == 0 {
            return None;
        }
        this.outer.end = this.outer.end.max(this.outer.start);
        let inner_start = this.inner.start.clamp(this.outer.start, this.outer.end);
        this.inner = inner_start..this.inner.end.clamp(inner_start, this.outer.end);
        Some(this)
    }

    /// The spans of the clips that have a corner on this line; the others don't clip it.
    fn compute_spans(&self) -> impl Iterator<Item = ClipSpan> + 'a {
        let (rect, line, len) = (self.rect, self.line, self.len);
        let (extra_left_clip, extra_right_clip) = (self.extra_left_clip, self.extra_right_clip);
        self.clips.iter().filter_map(move |clip| {
            ClipSpan::new(rect, line, clip, len, extra_left_clip, extra_right_clip)
        })
    }

    /// Calls `f` with each chunk of the pixels between `outer` and `inner`, and their coverage.
    /// Clips combine by their minimum, which is exact for coincident and concentric edges.
    pub fn for_each_edge_chunk(&self, mut f: impl FnMut(core::ops::Range<usize>, &[u8])) {
        let mut coverage = [0u8; EDGE_CHUNK];
        for edge in [self.outer.start..self.inner.start, self.inner.end..self.outer.end] {
            for start in edge.clone().step_by(EDGE_CHUNK) {
                let chunk = start..(start + EDGE_CHUNK).min(edge.end);
                let coverage = &mut coverage[..chunk.len()];
                coverage.fill(255);
                let mut apply = |span: &ClipSpan| {
                    for (x, c) in chunk.clone().zip(coverage.iter_mut()) {
                        *c = (*c as u32).min(span.coverage(x)) as u8;
                    }
                };
                if self.span_count <= CACHED_SPANS {
                    self.spans[..self.span_count].iter().for_each(&mut apply);
                } else {
                    self.compute_spans().for_each(|span| apply(&span));
                }
                f(chunk, coverage);
            }
        }
    }
}

/// Draw one line of a command, clipped to its clip run with anti-aliased corners.
#[inline]
pub(super) fn draw_clipped_line<T: TargetPixel>(
    rect: &PhysicalRect,
    line: PhysicalLength,
    clips: &[super::ShapeClip],
    cmd: &impl LineCommand<T>,
    buffer: &mut [T],
    extra_left_clip: i16,
    extra_right_clip: i16,
) {
    if clips.is_empty() {
        cmd.draw_line(rect, line, buffer, extra_left_clip, extra_right_clip);
    } else {
        draw_line_with_clips(rect, line, clips, cmd, buffer, extra_left_clip, extra_right_clip);
    }
}

fn draw_line_with_clips<T: TargetPixel>(
    rect: &PhysicalRect,
    line: PhysicalLength,
    clips: &[super::ShapeClip],
    cmd: &dyn LineCommand<T>,
    buffer: &mut [T],
    extra_left_clip: i16,
    extra_right_clip: i16,
) {
    let len = buffer.len();
    let Some(line_clip) = LineClip::new(rect, line, clips, len, extra_left_clip, extra_right_clip)
    else {
        cmd.draw_line(rect, line, buffer, extra_left_clip, extra_right_clip);
        return;
    };
    let extra_clips = |range: &core::ops::Range<usize>| {
        (extra_left_clip + range.start as i16, extra_right_clip + (len - range.end) as i16)
    };

    let inner = line_clip.inner.clone();
    // `draw_texture_line` doesn't support an empty buffer.
    if !inner.is_empty() {
        let (left_clip, right_clip) = extra_clips(&inner);
        cmd.draw_line(rect, line, &mut buffer[inner], left_clip, right_clip);
    }

    let mut scratch = [PremultipliedRgbaColor::default(); EDGE_CHUNK];
    line_clip.for_each_edge_chunk(|chunk, coverage| {
        let scratch = &mut scratch[..chunk.len()];
        scratch.fill(PremultipliedRgbaColor::default());
        let (left_clip, right_clip) = extra_clips(&chunk);
        cmd.draw_scratch_line(rect, line, scratch, left_clip, right_clip);
        for ((x, color), cov) in chunk.zip(scratch.iter()).zip(coverage.iter()) {
            let color = interpolate_color(*cov as u32, PremultipliedRgbaColor::default(), *color);
            buffer[x].blend(color);
        }
    });
}

#[cfg(feature = "path")]
impl super::AnyGradientCommand {
    pub(super) fn as_command<T: TargetPixel>(&self) -> &dyn LineCommand<T> {
        match self {
            Self::Linear(g) => g,
            Self::Radial(g) => g,
            Self::Conic(g) => g,
        }
    }
}

impl super::LinearGradientCommand {
    /// Whether [`draw_linear_gradient`] overwrites every pixel of every line.
    pub(super) fn covers_line(&self) -> bool {
        self.stops.iter().all(|s| s.color.alpha == 255)
    }
}

/// The Q15 channels at `position`, which is between `stop` and the next stop.
#[inline]
fn linear_gradient_channels(
    stop: &super::LinearGradientStop,
    position: LinearGradientPosition,
) -> [u32; 4] {
    let offset = GradientPosition::from_fixed(position - stop.position);
    // Q12; the product stays below 2^31 since the offset is less than the distance.
    let factor = ((offset.0 as u32 * stop.factor_step) >> 19) as i32;
    let color = stop.channels();
    core::array::from_fn(|i| (((color[i] as i32) << 15) + ((stop.delta[i] * factor) << 3)) as u32)
}

#[inline(always)]
fn color_from_q15([r, g, b, a]: [u32; 4]) -> PremultipliedRgbaColor {
    PremultipliedRgbaColor {
        red: (r >> 15) as u8,
        green: (g >> 15) as u8,
        blue: (b >> 15) as u8,
        alpha: (a >> 15) as u8,
    }
}

// The per-pixel loops of `draw_linear_gradient` aren't inlined into it: with its setup around
// them, Cortex-M0 runs out of registers and spills their state on every pixel.
#[inline(never)]
fn draw_linear_fill(
    pixels: &mut [impl TargetPixel],
    color: PremultipliedRgbaColor,
    noise: GradientNoise,
) {
    blend_gradient_slice(pixels, color, noise)
}

/// Draws the pixels of a ramp from `stop` towards the next stop, `skipped` pixels into a
/// segment of `len` pixels whose first pixel is at `start_position`.
///
/// Not inlined, see `draw_linear_fill`.
#[inline(never)]
fn draw_linear_ramp(
    pixels: &mut [impl TargetPixel],
    stop: &super::LinearGradientStop,
    start_position: LinearGradientPosition,
    len: usize,
    skipped: usize,
    mut noise: GradientNoise,
) {
    let last = len as i32 - 1;
    // Keeps both ends of the ramp between the two stops' colors, so no channel wraps,
    // then moves to the first pixel to draw.
    let colors = stop.channels();
    let fit = |value: u32, i: usize| {
        let (color, delta, step) = (colors[i] as i32, stop.delta[i], stop.step[i]);
        let (low, high) =
            (color.min(color + delta) << 15, (color.max(color + delta) << 15) | 0x7fff);
        let value = (value as i32).clamp(low, high);
        let end = value + last * step;
        ((value + end.clamp(low, high) - end) as u32)
            .wrapping_add((skipped as u32).wrapping_mul(step as u32))
    };
    let [r, g, b, a] = linear_gradient_channels(stop, start_position);
    let (mut r, mut g, mut b, mut a) = (fit(r, 0), fit(g, 1), fit(b, 2), fit(a, 3));
    let [dr, dg, db, da] = stop.step.map(|step| step as u32);
    if TargetPixel::blend_ramp(pixels, [r, g, b, a], [dr, dg, db, da]) {
        return;
    }
    for pix in pixels {
        pix.blend_dithered(color_from_q15([r, g, b, a]), noise.next(), InternalToken);
        r = r.wrapping_add(dr);
        g = g.wrapping_add(dg);
        b = b.wrapping_add(db);
        a = a.wrapping_add(da);
    }
}

/// Whether a pixel at `position` is past a stop at `stop_position`,
/// going right on a line whose position changes by `dx` per pixel.
fn crossed(
    position: LinearGradientPosition,
    stop_position: LinearGradientPosition,
    dx: LinearGradientPosition,
) -> bool {
    if dx.0 > 0 { position >= stop_position } else { position < stop_position }
}

fn draw_linear_gradient(
    rect: &PhysicalRect,
    line: PhysicalLength,
    g: &super::LinearGradientCommand,
    buffer: &mut [impl TargetPixel],
    extra_left_clip: i16,
) {
    let stops = g.stops.as_slice();
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return };
    let noise = GradientNoise::new(rect.min_x() as i32 + extra_left_clip as i32, line.get() as i32);
    // Everything below is relative to the rect's left edge rather than the buffer, so drawing a
    // line in pieces gives the same pixels as drawing it whole.
    let position = g.position + g.dy * (line.get() as i32 - rect.min_y() as i32);
    let width = rect.width() as usize;
    let offset = extra_left_clip.max(0) as usize;
    let visible = offset..offset + buffer.len();

    if g.dx.0 == 0 {
        let segment = stops
            .windows(2)
            .find(|w| position >= w[0].position && position < w[1].position)
            .map(|w| &w[0]);
        let color = match segment {
            Some(stop) => color_from_q15(linear_gradient_channels(stop, position)),
            None if position < first.position => first.color,
            None => last.color,
        };
        draw_linear_fill(buffer, color, noise);
        return;
    }

    // The index of the first pixel past `stop_position`, going right; see `crossed`.
    // Every segment's ends come from here, so neighboring segments meet exactly.
    let crossing = |stop_position: LinearGradientPosition| -> usize {
        // Fits an i32 since stop positions are within ±63 and pixel positions near [0, 1];
        // an i64 division is a library call on Cortex-M0.
        let distance = stop_position - position;
        let n = if g.dx.0 > 0 {
            if distance.0 <= 0 { 0 } else { (distance - Fixed(1)) / g.dx + 1 }
        } else if distance.0 > 0 {
            0
        } else {
            -distance / -g.dx + 1
        };
        (n as usize).min(width)
    };

    enum Region<'a> {
        Fill(PremultipliedRgbaColor),
        Ramp(&'a super::LinearGradientStop),
    }
    let mut draw = |segment: core::ops::Range<usize>, region| {
        let range = segment.start.max(visible.start)..segment.end.min(visible.end);
        if range.is_empty() {
            return;
        }
        let noise = noise.skip(range.start - offset);
        let pixels = &mut buffer[range.start - offset..range.end - offset];
        match region {
            Region::Fill(color) => draw_linear_fill(pixels, color, noise),
            Region::Ramp(stop) => {
                let start_position = position + g.dx * segment.start as i32;
                let skipped = range.start - segment.start;
                draw_linear_ramp(pixels, stop, start_position, segment.len(), skipped, noise);
            }
        }
    };

    // The stops in the order they're crossed going right. Region 0 is before the first of them,
    // region `n` after the last, and the regions in between interpolate between two stops.
    let n = stops.len();
    let boundary = |j: usize| if g.dx.0 > 0 { &stops[j] } else { &stops[n - 1 - j] };
    let region = |j: usize| match j {
        0 => Region::Fill(boundary(0).color),
        _ if j == n => Region::Fill(boundary(n - 1).color),
        _ => Region::Ramp(if g.dx.0 > 0 { boundary(j - 1) } else { boundary(j) }),
    };
    let visible_position = position + g.dx * visible.start as i32;
    let mut j = 0;
    while j < n && crossed(visible_position, boundary(j).position, g.dx) {
        j += 1;
    }
    let mut start = if j == 0 { 0 } else { crossing(boundary(j - 1).position) };
    loop {
        let end = if j == n { width } else { crossing(boundary(j).position) };
        draw(start..end, region(j));
        if j == n || end >= visible.end {
            break;
        }
        start = end;
        j += 1;
    }
}

/// Blends the color at `position`, which is clamped to [0, 1].
fn blend_stops(
    stops: &i_slint_core::SharedVector<PremultipliedGradientStop>,
    pixel: &mut impl TargetPixel,
    position: f32,
    noise: &mut GradientNoise,
) {
    let (_, color) = color_at_stops(stops, fixed_position(position));
    pixel.blend_dithered(color, noise.next(), InternalToken);
}

/// The color at `position` and the number of stops before it.
#[inline]
fn color_at_stops(
    stops: &i_slint_core::SharedVector<PremultipliedGradientStop>,
    position: GradientPosition,
) -> (usize, PremultipliedRgbaColor) {
    let mut fallback = (0, stops.first().map(|s| s.color).unwrap_or_default());

    for (i, [stop1, stop2]) in stops.array_windows().enumerate() {
        if position >= stop1.position && position <= stop2.position {
            let t = stop1.factor(position).0 as i32;
            let (c1, c2) = (stop1.color, stop2.color);
            let lerp = |a: u8, b: u8| {
                (a as i32 + (((b as i32 - a as i32) * t) >> GradientFactor::SHIFT)) as u8
            };

            let color = PremultipliedRgbaColor {
                alpha: lerp(c1.alpha, c2.alpha),
                red: lerp(c1.red, c2.red),
                green: lerp(c1.green, c2.green),
                blue: lerp(c1.blue, c2.blue),
            };
            return (i + 1, color);
        } else if position > stop2.position {
            fallback = (stops.len(), stop2.color);
        }
    }
    fallback
}

/// `position` clamped to [0, 1].
///
/// Converts through the bits, since a float conversion and each float compare are library calls
/// without an FPU.
fn fixed_position(position: f32) -> GradientPosition {
    let bits = position.to_bits();
    // position.min(0)
    if bits >> 31 != 0 {
        return Fixed(0);
    }
    // position.max(1)
    if bits >= 1f32.to_bits() {
        return Fixed::from_integer(1);
    }
    let exponent = (bits >> 23) as i32 - 127;
    let mantissa = (bits & 0x7f_ffff) | 0x80_0000;
    // The value is `mantissa * 2^(exponent - 23)`, and the exponent is negative here.
    let shift = (23 - GradientPosition::SHIFT as i32 - exponent) as u32;
    Fixed(mantissa.checked_shr(shift).unwrap_or(0) as i32)
}

/// Draw a radial gradient on a line
fn draw_radial_gradient(
    rect: &PhysicalRect,
    line: PhysicalLength,
    g: &super::RadialGradientCommand,
    buffer: &mut [impl TargetPixel],
    extra_left_clip: i16,
    _extra_right_clip: i16,
) {
    if g.stops.is_empty() {
        return;
    }

    // Pixels are sampled at their centers, half a pixel past their integer coordinates.
    let center_x = rect.min_x() as f32 + g.center_x - 0.5;
    let center_y = rect.min_y() as f32 + g.center_y - 0.5;

    debug_assert!(
        g.radius_x > 0.0 && g.radius_y > 0.0,
        "radii must be resolved before constructing RadialGradientCommand"
    );
    let inv_radius_x = 1. / g.radius_x;
    let inv_radius_y = 1. / g.radius_y;

    let start_x = rect.min_x() + extra_left_clip;
    let dy_norm = (line.get() as f32 - center_y) * inv_radius_y;
    let dy_norm_squared = dy_norm * dy_norm;
    if !g.runs.is_empty() && !dithers(buffer) {
        let center = center_x - rect.min_x() as f32;
        return draw_radial_runs(g, buffer, center, dy_norm_squared, extra_left_clip as i32);
    }
    let mut noise = GradientNoise::new(start_x as i32, line.get() as i32);
    for (x, pixel) in buffer.iter_mut().enumerate() {
        let dx_norm = ((start_x as i32 + x as i32) as f32 - center_x) * inv_radius_x;
        let distance = (dx_norm * dx_norm + dy_norm_squared).sqrt();
        blend_stops(&g.stops, pixel, distance, &mut noise);
    }
}

fn dithers<T: TargetPixel>(_: &[T]) -> bool {
    T::dithers(InternalToken)
}

/// Zenith: pierścienie jednego koloru od środka, każdy z kwadratem odległości, przy której się kończy.
/// Poświata tła ma kilkanaście stopni na setki pikseli; gdy pierścieni jest więcej niż `limit`, taniej liczyć piksele.
pub(super) fn radial_runs(
    stops: &i_slint_core::SharedVector<PremultipliedGradientStop>,
    limit: usize,
) -> Vec<(f32, PremultipliedRgbaColor)> {
    let one = GradientPosition::from_integer(1).0;
    let color = |position| color_at_stops(stops, Fixed(position));
    let mut runs = Vec::new();
    let (mut position, mut step) = (0, 64);
    while position <= one {
        if runs.len() == limit {
            return Vec::new();
        }
        let run = color(position);
        // `same` ma na pewno kolor pierścienia, `end` jest już za nim
        let (mut same, mut end) = (position, one + 1);
        while same + step < end {
            if color(same + step) == run {
                same += step;
                step *= 2;
            } else {
                end = same + step;
            }
        }
        while end - same > 1 {
            let middle = same + (end - same) / 2;
            if color(middle) == run {
                same = middle;
            } else {
                end = middle;
            }
        }
        // odległości ponad 1 mają kolor ostatniego pierścienia
        let edge = if end > one { f32::INFINITY } else { end as f32 / one as f32 };
        runs.push((edge * edge, run.1));
        step = ((end - position) / 2).max(1);
        position = end;
    }
    runs
}

/// Zenith: `center` i `start` (pierwszy piksel bufora) liczą się od lewej krawędzi gradientu, żeby wiersz rysowany
/// w kawałkach był taki sam jak w całości; `dy2` to kwadrat odległości linii od środka w promieniach.
fn draw_radial_runs<T: TargetPixel>(
    g: &super::RadialGradientCommand,
    buffer: &mut [T],
    center: f32,
    dy2: f32,
    start: i32,
) {
    let len = buffer.len();
    // rzutowanie nasyca, więc krawędzie poza buforem i nieskończoność lądują na jego końcach
    let at = |x: f32| (x as i32).saturating_sub(start).clamp(0, len as i32) as usize;
    // pierścienie bliżej środka niż najbliższy piksel bufora niczego w nim nie rysują
    let near = center.clamp(start as f32, (start + len as i32) as f32 - 1.) - center;
    let near = near * near / (g.radius_x * g.radius_x) + dy2;
    // zmienione bloki listy leżą zwykle poza poświatą; zapas na zaokrąglenia, bo krawędź liczy pierwiastek
    if let [.., (edge, _), (_, outside)] = g.runs[..]
        && near > edge * 1.001
    {
        return T::blend_slice(buffer, outside);
    }
    let first = g.runs.partition_point(|(edge, _)| *edge <= near).saturating_sub(1);
    let (mut left, mut right) = (usize::MAX, 0);
    for &(edge, color) in g.runs[first..].iter().filter(|(edge, _)| *edge > dy2) {
        let half = (edge - dy2).sqrt() * g.radius_x;
        let begin = at((center - half).floor() + 1.);
        let end = at((center + half).ceil());
        let first = left == usize::MAX;
        let (old_left, old_right) = if first { (end, end) } else { (left, right) };
        let begin = begin.min(old_left);
        if color.alpha > 0 {
            T::blend_slice(&mut buffer[begin..old_left], color);
            T::blend_slice(&mut buffer[old_right..end.max(old_right)], color);
        }
        (left, right) = (begin, end.max(old_right));
        if left == 0 && right == len {
            break;
        }
    }
}

/// Draw a conic gradient on a line
fn draw_conic_gradient(
    rect: &PhysicalRect,
    line: PhysicalLength,
    g: &super::ConicGradientCommand,
    buffer: &mut [impl TargetPixel],
    extra_left_clip: i16,
    _extra_right_clip: i16,
) {
    if g.stops.is_empty() {
        return;
    }

    // Sampled at pixel centers, see `draw_radial_gradient`.
    let center_x = rect.min_x() as f32 + g.center_x - 0.5;
    let center_y = rect.min_y() as f32 + g.center_y - 0.5;

    let start_x = rect.min_x() + extra_left_clip;
    let dy = line.get() as f32 - center_y;
    let mut noise = GradientNoise::new(start_x as i32, line.get() as i32);

    // In turns, so that 0 is north, then normalized to [0, 1].
    let mut offset = 0.25 - g.rotation / core::f32::consts::TAU;
    offset -= offset as i32 as f32;
    if offset < 0. {
        offset += 1.;
    }

    let mut dx = start_x as f32 - center_x;
    for pixel in buffer {
        // position is in the range [-0.5, 1.5]
        let position = atan2_turns(dy, dx) + offset;
        // bits for integer compares
        let bits = position.to_bits();
        let position = if bits >> 31 != 0 {
            // move the range in [-0.5, 0.0] to [0.5, 1.0]
            position + 1.
        } else if bits >= 1f32.to_bits() {
            // move the range in [1.0, 1.5] to [0.0, 0.5]
            position - 1.
        } else {
            position
        };
        // position is in [0, 1]
        blend_stops(&g.stops, pixel, position, &mut noise);
        dx += 1.;
    }
}

/// `atan2(y, x)` in turns, between -0.5 and 0.5, accurate to 6.1e-4 rad.
///
/// Comparisons are done with bits as floating point ops are slow without an FPU.
fn atan2_turns(y: f32, x: f32) -> f32 {
    // A minimax fit of atan(t) for t in [0, 1], divided by 2π.
    const C1: f32 = 0.9953579 / core::f32::consts::TAU;
    const C3: f32 = -0.28868982 / core::f32::consts::TAU;
    const C5: f32 = 0.07933861 / core::f32::consts::TAU;

    let (x_bits, y_bits) = (x.to_bits(), y.to_bits());
    // mask out sign bit as positive floats compare like integers
    let (abs_x, abs_y) = (x_bits & 0x7fff_ffff, y_bits & 0x7fff_ffff);
    let (min, max) = if abs_x < abs_y { (abs_x, abs_y) } else { (abs_y, abs_x) };
    if max == 0 {
        return 0.;
    }
    let t = f32::from_bits(min) / f32::from_bits(max);
    let t2 = t * t;
    let mut turns = t * (C1 + t2 * (C3 + t2 * C5));
    // if it is atan(x/y)
    if abs_x < abs_y {
        turns = 0.25 - turns;
    }
    if x_bits >> 31 != 0 {
        // mirror across the y axis
        turns = 0.5 - turns;
    }
    // check if y is negative and negate turns if so
    if y_bits >> 31 != 0 { -turns } else { turns }
}

/// Interleaved gradient noise (Jimenez 2014) in fixed point, with the same formula as femtovg's `ditherNoise`.
#[derive(Clone, Copy)]
struct GradientNoise(u32);

impl GradientNoise {
    const X: u32 = (0.06711056 * 4294967296.0) as u32;
    const Y: u32 = (0.00583715 * 4294967296.0) as u32;
    // Q6.10, so its product with the top 16 bits of the phase fits in a u32
    const SCALE: u32 = (52.9829189 * 1024.0) as u32;

    /// Noise for the pixels going right from `(x, y)` in screen coordinates.
    fn new(x: i32, y: i32) -> Self {
        Self((x as u32).wrapping_mul(Self::X).wrapping_add((y as u32).wrapping_mul(Self::Y)))
    }

    fn skip(self, n: usize) -> Self {
        Self(self.0.wrapping_add(Self::X.wrapping_mul(n as u32)))
    }

    fn next(&mut self) -> u8 {
        let noise = (((self.0 >> 16) * Self::SCALE) >> 18) as u8;
        self.0 = self.0.wrapping_add(Self::X);
        noise
    }
}

/// See [`TargetPixel::blend_dithered`].
fn dither_rgb565(color: PremultipliedRgbaColor, noise: u8) -> PremultipliedRgbaColor {
    let dither = |v: u8, bits: u8| v.saturating_add(noise >> bits).min(color.alpha);
    PremultipliedRgbaColor {
        red: dither(color.red, 5),
        green: dither(color.green, 6),
        blue: dither(color.blue, 5),
        alpha: color.alpha,
    }
}

fn blend_gradient_slice(
    slice: &mut [impl TargetPixel],
    color: PremultipliedRgbaColor,
    mut noise: GradientNoise,
) {
    if !dithers(slice) {
        return TargetPixel::blend_slice(slice, color);
    }
    for pix in slice {
        pix.blend_dithered(color, noise.next(), InternalToken);
    }
}

/// Zenith: kompilator zamienia te pętle na AVX2, dwa razy szybsze od SSE2 niżej, ale starsze procesory go nie mają.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn blend_slice_avx2(slice: &mut [u32], argb: u32, inverse: u32) {
    if inverse == 0 {
        return slice.fill(argb);
    }
    slice.iter_mut().for_each(|p| *p = blend_argb(*p, argb, inverse));
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[target_feature(enable = "avx2")]
fn blend_over_avx2(slice: &mut [u32], over: &[u32]) {
    use core::arch::x86_64::*;
    let blend = |p: &mut u32, o: &u32| *p = blend_argb(*p, *o, 255 - (*o >> 24));
    let (chunks, rest) = slice.as_chunks_mut::<16>();
    let (from, last) = over.as_chunks::<16>();
    for (chunk, from) in chunks.iter_mut().zip(from) {
        // SAFETY: kawałek ma dokładnie 64 bajty, czytane bez wyrównania
        let [a, b] = unsafe { from.as_ptr().cast::<[__m256i; 2]>().read_unaligned() };
        // większość treści to puste tło między kartami albo środek okładki; ze zwykłej pętli wychodziły tu 32 osobne
        // odczyty na kawałek
        if _mm256_testz_si256(_mm256_or_si256(a, b), _mm256_set1_epi8(-1)) == 1 {
            continue;
        }
        if _mm256_testc_si256(_mm256_and_si256(a, b), _mm256_set1_epi32(255 << 24)) == 1 {
            *chunk = *from;
            continue;
        }
        chunk.iter_mut().zip(from).for_each(|(p, o)| blend(p, o));
    }
    rest.iter_mut().zip(last).for_each(|(p, o)| blend(p, o));
}

/// Zenith: `TargetPixel::blend_ramp` dla pikseli 0xAARRGGBB; wynik co do bitu jak z pętli po pikselach.
#[allow(unsafe_code)]
pub fn blend_argb_ramp(slice: &mut [u32], from: [u32; 4], step: [u32; 4]) {
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor ma AVX2
        return unsafe { blend_ramp_avx2(slice, from, step) };
    }
    blend_ramp(slice, from, step)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn blend_ramp_avx2(slice: &mut [u32], from: [u32; 4], step: [u32; 4]) {
    blend_ramp(slice, from, step)
}

#[inline(always)]
fn blend_ramp(slice: &mut [u32], from: [u32; 4], step: [u32; 4]) {
    // krycie bez zmian na całym odcinku ma większość gradientów, a wtedy tło niczego nie wnosi
    let solid = step[3] == 0 && (from[3] >> 15) & 255 == 255;
    for (i, p) in slice.iter_mut().enumerate() {
        let c = |n: usize| (from[n].wrapping_add(step[n].wrapping_mul(i as u32)) >> 15) & 255;
        let argb = c(3) << 24 | c(0) << 16 | c(1) << 8 | c(2);
        *p = if solid { argb } else { blend_argb(*p, argb, 255 - (argb >> 24)) };
    }
}

#[test]
fn a_ramp_drawn_at_once_matches_the_pixels() {
    let mut n = 7u32;
    let mut next = || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n >> 8
    };
    for round in 0..2000 {
        let alpha = if round % 2 == 0 { 255 } else { next() & 255 };
        let from = [next(), next(), next(), alpha].map(|c| ((c & 255).min(alpha) << 15) | 0x3fff);
        // krok w górę albo w dół, najwyżej do końca zakresu kanału
        let step: [u32; 4] = core::array::from_fn(|i| {
            let (down, up) = (from[i] / 40, ((alpha << 15) - (from[i] & !0x7fff)) / 40);
            if i == 3 { 0 } else if next() & 1 == 0 { up } else { down.wrapping_neg() }
        });
        let under: [u32; 37] = core::array::from_fn(|_| 0xff00_0000 | next() & 0xff_ffff);
        let (mut fast, mut slow) = (under, under);
        blend_argb_ramp(&mut fast, from, step);
        for (i, p) in slow.iter_mut().enumerate() {
            let c = color_from_q15(core::array::from_fn(|n| from[n].wrapping_add(step[n].wrapping_mul(i as u32))));
            let argb = u32::from_be_bytes([c.alpha, c.red, c.green, c.blue]);
            *p = blend_argb(*p, argb, (u8::MAX - c.alpha) as u32);
        }
        assert_eq!(fast, slow, "{from:?} {step:?}");
    }
}

/// Zenith: `blend` całego odcinka pikseli 0xAARRGGBB; wynik co do bitu jak z pętli po pikselach.
#[allow(unsafe_code)]
pub fn blend_argb_slice(slice: &mut [u32], color: PremultipliedRgbaColor) {
    let argb = u32::from_be_bytes([color.alpha, color.red, color.green, color.blue]);
    let inverse = (u8::MAX - color.alpha) as u32;
    if argb == 0 {
        return;
    }
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor ma AVX2
        return unsafe { blend_slice_avx2(slice, argb, inverse) };
    }
    if inverse == 0 {
        return slice.fill(argb);
    }
    #[cfg(target_arch = "x86_64")]
    let slice = {
        use core::arch::x86_64::*;
        let (chunks, rest) = slice.as_chunks_mut::<4>();
        // SAFETY: SSE2 należy do każdego x86_64, a kawałek ma dokładnie 16 bajtów czytanych i pisanych bez wyrównania.
        unsafe {
            let add = _mm_set1_epi32(argb as i32);
            let factor = _mm_set1_epi16(inverse as i16);
            // alfa zaokrągla się w górę, bo mieszanie liczy a + b - a·b/255
            let up = _mm_set1_epi64x(254 << 48);
            let scale = |v| {
                let t = _mm_add_epi16(_mm_mullo_epi16(v, factor), up);
                let t = _mm_add_epi16(_mm_add_epi16(t, _mm_set1_epi16(1)), _mm_srli_epi16::<8>(t));
                _mm_srli_epi16::<8>(t)
            };
            for chunk in chunks {
                let p = chunk.as_mut_ptr().cast::<__m128i>();
                let v = _mm_loadu_si128(p);
                let low = scale(_mm_unpacklo_epi8(v, _mm_setzero_si128()));
                let high = scale(_mm_unpackhi_epi8(v, _mm_setzero_si128()));
                _mm_storeu_si128(p, _mm_add_epi8(_mm_packus_epi16(low, high), add));
            }
        }
        rest
    };
    for pixel in slice {
        *pixel = blend_argb(*pixel, argb, inverse);
    }
}

/// Zenith: nakłada `over` na `slice`, oba 0xAARRGGBB premultiplied; wynik co do bitu jak `blend_argb` po pikselach.
#[allow(unsafe_code)]
pub fn blend_argb_over(slice: &mut [u32], over: &[u32]) {
    let blend = |pixel: &mut u32, argb: u32| *pixel = blend_argb(*pixel, argb, 255 - (argb >> 24));
    assert_eq!(slice.len(), over.len());
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor ma AVX2
        return unsafe { blend_over_avx2(slice, over) };
    }
    #[cfg(target_arch = "x86_64")]
    let (slice, over) = {
        use core::arch::x86_64::*;
        let (chunks, rest) = slice.as_chunks_mut::<4>();
        let (from, over) = over.as_chunks::<4>();
        // SAFETY: SSE2 należy do każdego x86_64, a kawałki mają dokładnie 16 bajtów czytanych i pisanych bez wyrównania.
        unsafe {
            let zero = _mm_setzero_si128();
            let all = |same: __m128i| _mm_movemask_epi8(same) == 0xffff;
            // alfa zaokrągla się w górę, bo mieszanie liczy a + b - a·b/255
            let up = _mm_set1_epi64x(254 << 48);
            let scale = |v: __m128i, alpha: __m128i| {
                let t = _mm_mullo_epi16(v, _mm_sub_epi16(_mm_set1_epi16(255), alpha));
                let t = _mm_add_epi16(t, up);
                let t = _mm_add_epi16(_mm_add_epi16(t, _mm_set1_epi16(1)), _mm_srli_epi16::<8>(t));
                _mm_srli_epi16::<8>(t)
            };
            for (chunk, from) in chunks.iter_mut().zip(from) {
                let o = _mm_loadu_si128(from.as_ptr().cast());
                // większość treści to puste tło między kartami albo środek okładki
                if all(_mm_cmpeq_epi32(o, zero)) {
                    continue;
                }
                let p = chunk.as_mut_ptr().cast::<__m128i>();
                let alpha = _mm_srli_epi32::<24>(o);
                if all(_mm_cmpeq_epi32(alpha, _mm_set1_epi32(255))) {
                    _mm_storeu_si128(p, o);
                    continue;
                }
                let v = _mm_loadu_si128(p);
                let alpha = _mm_or_si128(alpha, _mm_slli_epi32::<16>(alpha));
                let low = scale(_mm_unpacklo_epi8(v, zero), _mm_unpacklo_epi32(alpha, alpha));
                let high = scale(_mm_unpackhi_epi8(v, zero), _mm_unpackhi_epi32(alpha, alpha));
                _mm_storeu_si128(p, _mm_add_epi8(_mm_packus_epi16(low, high), o));
            }
        }
        (rest, over)
    };
    slice.iter_mut().zip(over).for_each(|(pixel, argb)| blend(pixel, *argb));
}

#[test]
fn blending_a_layer_matches_the_pixels() {
    let mut n = 7u32;
    let mut next = || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n >> 8
    };
    for round in 0..4000 {
        // alfa 0 i 255 idą osobną drogą, więc muszą trafiać się całe czwórki
        let mut pixel = || {
            let a = match round % 4 { 0 => 0, 1 => 255, _ => next() & 255 };
            let c = |v: u32| (v & 255) * a / 255;
            a << 24 | c(next()) << 16 | c(next()) << 8 | c(next())
        };
        let over: [u32; 7] = core::array::from_fn(|_| pixel());
        let under: [u32; 7] = core::array::from_fn(|_| pixel());
        let (mut fast, mut slow) = (under, under);
        blend_argb_over(&mut fast, &over);
        slow.iter_mut().zip(over).for_each(|(p, o)| *p = blend_argb(*p, o, 255 - (o >> 24)));
        assert_eq!(fast, slow);
    }
}

/// Zenith: dwa kanały w jednym mnożeniu; `t / 255` to `(t + 1 + (t >> 8)) >> 8` dla każdego iloczynu bajtów.
#[inline(always)]
pub fn blend_argb(pixel: u32, argb: u32, inverse: u32) -> u32 {
    let scale = |pair: u32, up: u32| {
        let t = pair * inverse + up;
        ((t + 0x1_0001 + ((t >> 8) & 0xff_00ff)) >> 8) & 0xff_00ff
    };
    let red_blue = scale(pixel & 0xff_00ff, 0);
    let alpha_green = scale((pixel >> 8) & 0xff_00ff, 254 << 16);
    (red_blue | alpha_green << 8) + argb
}

/// A color whose component have been pre-multiplied by alpha
///
/// The renderer operates faster on pre-multiplied color since it
/// caches the multiplication of its component
///
/// PremultipliedRgbaColor can be constructed from a [`Color`] with
/// the [`From`] trait. This conversion will pre-multiply the color
/// components
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct PremultipliedRgbaColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

/// Convert a non-premultiplied color to a premultiplied one
impl From<Color> for PremultipliedRgbaColor {
    fn from(col: Color) -> Self {
        Self::premultiply(col)
    }
}

impl PremultipliedRgbaColor {
    /// Convert a non premultiplied color to a premultiplied one
    fn premultiply(col: Color) -> Self {
        let a = col.alpha() as u16;
        Self {
            alpha: col.alpha(),
            red: (col.red() as u16 * a / 255) as u8,
            green: (col.green() as u16 * a / 255) as u8,
            blue: (col.blue() as u16 * a / 255) as u8,
        }
    }
}

/// Trait for the pixels in the buffer
pub trait TargetPixel: Sized + Copy {
    /// Blend a single pixel with a color
    fn blend(&mut self, color: PremultipliedRgbaColor);
    /// Blend a color to all the pixel in the slice.
    fn blend_slice(slice: &mut [Self], color: PremultipliedRgbaColor) {
        if color.alpha == u8::MAX {
            slice.fill(Self::from_rgb(color.red, color.green, color.blue))
        } else {
            for x in slice {
                Self::blend(x, color);
            }
        }
    }
    /// Zenith: nakłada piksele 0xAARRGGBB premultiplied, po jednym na każdy piksel odcinka.
    fn blend_over(slice: &mut [Self], over: &[u32]) {
        for (x, argb) in slice.iter_mut().zip(over) {
            let [alpha, red, green, blue] = argb.to_be_bytes();
            x.blend(PremultipliedRgbaColor { red, green, blue, alpha });
        }
    }
    /// Zenith: odcinek gradientu, kanały R, G, B, A w Q15 i ich krok na piksel; false oddaje pętlę wołającemu.
    #[doc(hidden)]
    fn blend_ramp(_slice: &mut [Self], _from: [u32; 4], _step: [u32; 4]) -> bool {
        false
    }
    /// Create a pixel from the red, gree, blue component in the range 0..=255
    fn from_rgb(red: u8, green: u8, blue: u8) -> Self;

    /// Pixel which will be filled as the background in case the slint view has transparency
    fn background() -> Self {
        Self::from_rgb(0, 0, 0)
    }

    /// Like `blend`, with `noise` in 0..=255 (a fraction of one quantization step).
    /// Formats with less than 8 bits per channel can use it to dither.
    #[doc(hidden)]
    #[inline]
    fn blend_dithered(&mut self, color: PremultipliedRgbaColor, _noise: u8, _: InternalToken) {
        self.blend(color)
    }

    /// Whether `blend_dithered` uses the noise.
    #[doc(hidden)]
    fn dithers(_: InternalToken) -> bool {
        false
    }
}

impl TargetPixel for Rgb8Pixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let a = (u8::MAX - color.alpha) as u16;
        self.r = (self.r as u16 * a / 255) as u8 + color.red;
        self.g = (self.g as u16 * a / 255) as u8 + color.green;
        self.b = (self.b as u16 * a / 255) as u8 + color.blue;
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self::new(r, g, b)
    }
}

impl TargetPixel for PremultipliedRgbaColor {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let a = (u8::MAX - color.alpha) as u16;
        self.red = (self.red as u16 * a / 255) as u8 + color.red;
        self.green = (self.green as u16 * a / 255) as u8 + color.green;
        self.blue = (self.blue as u16 * a / 255) as u8 + color.blue;
        self.alpha = (self.alpha as u16 + color.alpha as u16
            - (self.alpha as u16 * color.alpha as u16) / 255) as u8;
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { red: r, green: g, blue: b, alpha: 255 }
    }

    fn background() -> Self {
        Self { red: 0, green: 0, blue: 0, alpha: 0 }
    }
}

pub use i_slint_core::graphics::Rgb565Pixel;

const R_MASK: u16 = 0b1111_1000_0000_0000;
const G_MASK: u16 = 0b0000_0111_1110_0000;
const B_MASK: u16 = 0b0000_0000_0001_1111;

impl TargetPixel for Rgb565Pixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let a = (u8::MAX - color.alpha) as u32;
        // convert to 5 bits
        let a = (a + 4) >> 3;

        // 00000ggg_ggg00000_rrrrr000_000bbbbb
        let expanded = (self.0 & (R_MASK | B_MASK)) as u32 | (((self.0 & G_MASK) as u32) << 16);

        // gggggggg_000rrrrr_rrr000bb_bbbbbb00
        let c =
            ((color.red as u32) << 13) | ((color.green as u32) << 24) | ((color.blue as u32) << 2);
        // gggggg00_000rrrrr_000000bb_bbb00000
        let c = c & 0b11111100_00011111_00000011_11100000;

        let res = expanded * a + c;

        self.0 = ((res >> 21) as u16 & G_MASK) | ((res >> 5) as u16 & (R_MASK | B_MASK));
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        // This calls the inherent from_rgb, not this trait method.
        Rgb565Pixel::from_rgb(r, g, b)
    }

    fn blend_dithered(&mut self, color: PremultipliedRgbaColor, noise: u8, _: InternalToken) {
        self.blend(dither_rgb565(color, noise))
    }

    fn dithers(_: InternalToken) -> bool {
        true
    }
}

// cSpell: ignore RRRRRGGG GGGBBBBB bswap

/// A 16bit RGB565 pixel stored in big-endian byte order.
///
/// The in-memory byte layout is `[RRRRRGGG, GGGBBBBB]` regardless of
/// host endianness — the format expected by most SPI display
/// controllers (ILI9341, ILI9342C, ST7789, etc.) without any
/// post-render byte swapping.
#[repr(transparent)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Rgb565BigEndianPixel(pub u16);

impl Rgb565BigEndianPixel {
    /// Return the red component as a u8.
    ///
    /// The bits are shifted so that the result is between 0 and 255
    pub fn red(self) -> u8 {
        Rgb565Pixel(u16::from_be(self.0)).red()
    }
    /// Return the green component as a u8.
    ///
    /// The bits are shifted so that the result is between 0 and 255
    pub fn green(self) -> u8 {
        Rgb565Pixel(u16::from_be(self.0)).green()
    }
    /// Return the blue component as a u8.
    ///
    /// The bits are shifted so that the result is between 0 and 255
    pub fn blue(self) -> u8 {
        Rgb565Pixel(u16::from_be(self.0)).blue()
    }
}

impl TargetPixel for Rgb565BigEndianPixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        // Reuse the canonical native-endian Rgb565Pixel::blend by decoding
        // from BE byte order, blending, and re-encoding. On targets with a
        // byte-swap instruction (ARM REV16, RISC-V Zbb rev8, x86 bswap) each
        // `to_be`/`from_be` is one cycle on a little-endian host and a no-op
        // on a big-endian host. Benchmarking this against a direct-BE
        // bit-reassembly variant on Cortex-M33 showed the swap-around-native
        // form generates tighter code.
        let mut native = Rgb565Pixel(u16::from_be(self.0));
        native.blend(color);
        self.0 = native.0.to_be();
    }

    fn blend_dithered(&mut self, color: PremultipliedRgbaColor, noise: u8, _: InternalToken) {
        self.blend(dither_rgb565(color, noise))
    }

    fn dithers(_: InternalToken) -> bool {
        true
    }

    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self(Rgb565Pixel::from_rgb(r, g, b).0.to_be())
    }
}

impl From<Rgb8Pixel> for Rgb565BigEndianPixel {
    fn from(p: Rgb8Pixel) -> Self {
        Self(Rgb565Pixel::from(p).0.to_be())
    }
}

impl From<Rgb565BigEndianPixel> for Rgb8Pixel {
    fn from(p: Rgb565BigEndianPixel) -> Self {
        Rgb565Pixel(u16::from_be(p.0)).into()
    }
}

#[test]
fn rgb565() {
    let pix565 = Rgb565Pixel::from_rgb(0xff, 0x25, 0);
    let pix888: Rgb8Pixel = pix565.into();
    assert_eq!(pix565, pix888.into());

    let pix565 = Rgb565Pixel::from_rgb(0x56, 0x42, 0xe3);
    let pix888: Rgb8Pixel = pix565.into();
    assert_eq!(pix565, pix888.into());
}

#[test]
fn rgb565_full_component_expands_to_255() {
    // The C++ Rgb565Pixel accessors replicate the high bits the same way, so an RGB565 image
    // has to reach pure white on every renderer, not #f8fcf8.
    let white = Rgb565Pixel::from_rgb(0xff, 0xff, 0xff);
    assert_eq!(white.red(), 0xff);
    assert_eq!(white.green(), 0xff);
    assert_eq!(white.blue(), 0xff);

    let black = Rgb565Pixel::from_rgb(0, 0, 0);
    assert_eq!(black.red(), 0);
    assert_eq!(black.green(), 0);
    assert_eq!(black.blue(), 0);

    let white_be = Rgb565BigEndianPixel::from_rgb(0xff, 0xff, 0xff);
    assert_eq!(white_be.red(), 0xff);
    assert_eq!(white_be.green(), 0xff);
    assert_eq!(white_be.blue(), 0xff);
}

#[test]
fn rgb565_be() {
    // BE should be byte-swapped LE for any color
    for &(r, g, b) in &[(0xff, 0x25, 0u8), (0x56, 0x42, 0xe3), (0, 0xff, 0), (0, 0, 0xff)] {
        let le = Rgb565Pixel::from_rgb(r, g, b);
        let be = Rgb565BigEndianPixel::from_rgb(r, g, b);
        assert_eq!(le.0.swap_bytes(), be.0, "mismatch for ({r}, {g}, {b})");
    }

    // Round-trip through Rgb8Pixel
    let pix_be = Rgb565BigEndianPixel::from_rgb(0xff, 0x25, 0);
    let pix888: Rgb8Pixel = pix_be.into();
    assert_eq!(pix_be, pix888.into());

    let pix_be = Rgb565BigEndianPixel::from_rgb(0x56, 0x42, 0xe3);
    let pix888: Rgb8Pixel = pix_be.into();
    assert_eq!(pix_be, pix888.into());
}

#[test]
fn rgb565_round_trips_through_from_rgb() {
    // Drawing an RGB565 image relies on this to copy pixels unchanged to an RGB565 target.
    for value in 0..=u16::MAX {
        let p = Rgb565Pixel(value);
        assert_eq!(<Rgb565Pixel as TargetPixel>::from_rgb(p.red(), p.green(), p.blue()), p);
        let be = Rgb565BigEndianPixel::from_rgb(p.red(), p.green(), p.blue());
        assert_eq!(be.0, value.to_be());
    }
}

#[test]
fn rgb565_be_blend() {
    // Blending a BE pixel should produce the same visual result as LE
    let color = PremultipliedRgbaColor { red: 127, green: 0, blue: 0, alpha: 127 };

    let mut le = Rgb565Pixel::from_rgb(0, 0, 255);
    le.blend(color);
    let mut be = Rgb565BigEndianPixel::from_rgb(0, 0, 255);
    be.blend(color);
    assert_eq!(le.0.swap_bytes(), be.0);

    // Blend with green over a white background
    let color = PremultipliedRgbaColor { red: 0, green: 200, blue: 0, alpha: 200 };

    let mut le = Rgb565Pixel::from_rgb(255, 255, 255);
    le.blend(color);
    let mut be = Rgb565BigEndianPixel::from_rgb(255, 255, 255);
    be.blend(color);
    assert_eq!(le.0.swap_bytes(), be.0);
}

#[test]
fn atan2_turns_accuracy() {
    let check = |dy: f32, dx: f32| {
        let exact = (dy as f64).atan2(dx as f64) / core::f64::consts::TAU;
        let mut error = atan2_turns(dy, dx) as f64 - exact;
        error -= error.round(); // -0.5 and 0.5 turns are the same direction
        assert!(error.abs() * core::f64::consts::TAU < 6.2e-4, "dy {dy}, dx {dx}: error {error}");
    };
    for i in 0..100_000 {
        let a = i as f64 / 100_000. * core::f64::consts::TAU;
        check((a.sin() * 1000.) as f32, (a.cos() * 1000.) as f32);
    }
    for dy in -100..=100 {
        for dx in -100..=100 {
            check(dy as f32 - 0.25, dx as f32 + 0.5);
        }
    }
    assert_eq!(atan2_turns(0., 0.), 0.);
    assert_eq!(atan2_turns(-0., -0.), 0.);
}

#[test]
fn arc_edge_coverage_matches_area() {
    // (radius, circle) in pixels; a smaller circle is a border's inner arc.
    for (r, circle) in [(1, 1), (2, 2), (3, 3), (4, 4), (16, 16), (64, 64), (16, 13), (20, 4)] {
        let center = r as f64;
        for dist in r - circle..r {
            let line = dist as f64;
            let edge = ArcEdge::new(Shifted::new(r), Shifted::new(circle), Shifted::new(r - dist));
            let pixels = edge.pixels(Side::Left);
            for x in pixels.start.saturating_sub(1)..pixels.end + 1 {
                const SAMPLES: u32 = 64;
                let inside = (0..SAMPLES * SAMPLES)
                    .filter(|i| {
                        let px = x as f64 + ((i % SAMPLES) as f64 + 0.5) / SAMPLES as f64;
                        let py = line + ((i / SAMPLES) as f64 + 0.5) / SAMPLES as f64;
                        px >= center
                            || (px - center).powi(2) + (py - center).powi(2)
                                <= (circle as f64).powi(2)
                    })
                    .count();
                let exact = inside as f64 * 255. / (SAMPLES * SAMPLES) as f64;
                let coverage = if x < pixels.start {
                    0
                } else if x >= pixels.end {
                    255
                } else {
                    edge.coverage(x)
                };
                assert!(
                    (coverage as f64 - exact).abs() <= 26.,
                    "r {r}, circle {circle}, line {dist}, x {x}: {coverage} instead of {exact}"
                );
            }
        }
    }
}

#[test]
fn gradient_noise_matches_formula() {
    let fract = |v: f64| v - v.floor();
    for y in -40..40 {
        let mut noise = GradientNoise::new(-40, y);
        for x in -40..40 {
            let expected =
                fract(52.9829189 * fract(0.06711056 * x as f64 + 0.00583715 * y as f64)) * 256.;
            let diff = (noise.next() as f64 - expected).abs();
            assert!(diff.min(256. - diff) <= 2., "({x}, {y}): diff {diff}");
        }
    }
}

#[test]
fn rgb565_dither_keeps_representable_colors() {
    for noise in 0..=255 {
        for (r, g, b) in [(0, 0, 0), (0xf8, 0xfc, 0xf8), (0xff, 0xff, 0xff), (0x40, 0x84, 0x10)] {
            let c = PremultipliedRgbaColor { red: r, green: g, blue: b, alpha: 255 };
            let d = dither_rgb565(c, noise);
            assert_eq!(
                Rgb565Pixel::from_rgb(d.red, d.green, d.blue),
                Rgb565Pixel::from_rgb(r, g, b)
            );
        }
    }
}

#[test]
fn rgb565_dither_stays_premultiplied() {
    let c = PremultipliedRgbaColor { red: 20, green: 18, blue: 19, alpha: 20 };
    let d = dither_rgb565(c, 255);
    assert!(d.red <= d.alpha && d.green <= d.alpha && d.blue <= d.alpha);
}

#[cfg(test)]
fn linear_gradient<const N: usize>(
    stops: [(PremultipliedRgbaColor, f32); N],
    position: LinearGradientPosition,
    dx: LinearGradientPosition,
    dy: LinearGradientPosition,
) -> super::LinearGradientCommand {
    let stops = super::LinearGradientStop::collect(stops.into_iter(), dx);
    super::LinearGradientCommand { stops, position, dx, dy }
}

#[test]
fn rgb565_gradient_is_dithered() {
    let rect = PhysicalRect::from_size(super::PhysicalSize::new(256, 64));
    let black = PremultipliedRgbaColor { red: 0, green: 0, blue: 0, alpha: 255 };
    let gray = PremultipliedRgbaColor { red: 8, green: 8, blue: 8, alpha: 255 };
    let one = LinearGradientPosition::from_integer(1);
    // Line 32's center is at 32/64.
    let g = linear_gradient([(black, 0.), (gray, 1.)], -one / 128, Fixed(0), one / 64);
    // Halfway down, the color is about 3/8 of the way to the first non-black 565 red level.
    let line = PhysicalLength::new(32);

    let mut rgb565 = [Rgb565Pixel(0); 256];
    draw_linear_gradient(&rect, line, &g, &mut rgb565, 0);
    let lit = rgb565.iter().filter(|p| p.red() != 0).count();
    assert!((64..=128).contains(&lit), "{lit} of 256 pixels above black");

    let mut big_endian = [Rgb565BigEndianPixel(0); 256];
    draw_linear_gradient(&rect, line, &g, &mut big_endian, 0);
    assert!(big_endian.iter().zip(&rgb565).all(|(be, p)| u16::from_be(be.0) == p.0));

    let mut rgb8 = [Rgb8Pixel::new(0, 0, 0); 256];
    draw_linear_gradient(&rect, line, &g, &mut rgb8, 0);
    assert!(rgb8.iter().all(|p| *p == rgb8[0]));
}

#[test]
fn rgb565_linear_gradient_noise_follows_screen_position() {
    // Negative side clips make the ramp narrower than the rect,
    // so every line has a flat fill on both ends around the ramp.
    let rect = PhysicalRect::new(super::PhysicalPoint::new(5, 0), super::PhysicalSize::new(64, 64));
    let background = Rgb565Pixel(0x5aeb);
    let opaque = (
        PremultipliedRgbaColor { red: 0x13, green: 0x27, blue: 0x4a, alpha: 0xff },
        PremultipliedRgbaColor { red: 0xc5, green: 0x31, blue: 0x8e, alpha: 0xff },
    );
    let translucent = (
        PremultipliedRgbaColor { red: 0x13, green: 0x27, blue: 0x3a, alpha: 0x80 },
        PremultipliedRgbaColor { red: 0x45, green: 0x31, blue: 0x0e, alpha: 0x60 },
    );
    let expected_fill = |color: PremultipliedRgbaColor, x: i32, y: i32| {
        let c = dither_rgb565(color, GradientNoise::new(x, y).next());
        let mut pix = background;
        pix.blend(c);
        pix
    };

    for (color1, color2) in [opaque, translucent] {
        for reversed in [false, true] {
            // The ramp covers the middle half of the first line, and moves right on later lines.
            let one = LinearGradientPosition::from_integer(1);
            let stops = [(color1, 0.25), (color2, 0.75)];
            let g = if reversed {
                linear_gradient(stops, one - one / 128, -one / 64, -one / 512)
            } else {
                linear_gradient(stops, one / 128, one / 64, one / 512)
            };
            let (left_fill, right_fill) =
                if reversed { (color2, color1) } else { (color1, color2) };
            for y in 0..64 {
                let line = PhysicalLength::new(y as i16);
                let mut whole = [background; 64];
                draw_linear_gradient(&rect, line, &g, &mut whole, 0);
                assert_eq!(whole[0], expected_fill(left_fill, 5, y));
                assert_eq!(whole[63], expected_fill(right_fill, 5 + 63, y));

                for split in 1..64 {
                    let mut parts = [background; 64];
                    let (left, right) = parts.split_at_mut(split);
                    draw_linear_gradient(&rect, line, &g, left, 0);
                    draw_linear_gradient(&rect, line, &g, right, split as i16);
                    assert_eq!(parts, whole, "line {y}, split at {split}, reversed {reversed}");
                }
            }
        }
    }
}

#[test]
fn linear_gradient_segments_meet() {
    // #6247: neighboring segments used to leave a pixel between them not drawn.
    let rect = PhysicalRect::from_size(super::PhysicalSize::new(97, 1));
    let line = PhysicalLength::new(0);
    let color = |c| PremultipliedRgbaColor { red: c, green: c, blue: c, alpha: 255 };
    let unset = PremultipliedRgbaColor { red: 255, green: 0, blue: 255, alpha: 255 };
    let stops = [(color(255), 0.), (color(0x66), 0.5), (color(0), 1.)];
    let one = LinearGradientPosition::from_integer(1);

    for pixels_per_unit in [3, 7, 40, 97, 300, 2000] {
        for direction in [1, -1] {
            let dx = one * direction / pixels_per_unit;
            for start in -6..=26 {
                let g = linear_gradient(stops, one * start / 20, dx, Fixed(0));
                let mut whole = [unset; 97];
                draw_linear_gradient(&rect, line, &g, &mut whole, 0);
                let context =
                    alloc::format!("{pixels_per_unit} px per unit, dx {}, start {start}", dx.0);
                assert!(whole.iter().all(|p| p.green == p.red), "unset pixel, {context}");
                // The gradient darkens along its line, and never wraps around at 0 or 255.
                assert!(
                    whole.windows(2).all(|w| if dx.0 > 0 {
                        w[1].red <= w[0].red
                    } else {
                        w[1].red >= w[0].red
                    }),
                    "not monotonic, {context}: {:?}",
                    whole.map(|p| p.red)
                );

                for split in [1, 30, 48, 96] {
                    let mut parts = [unset; 97];
                    let (left, right) = parts.split_at_mut(split);
                    draw_linear_gradient(&rect, line, &g, left, 0);
                    draw_linear_gradient(&rect, line, &g, right, split as i16);
                    assert!(
                        parts.iter().zip(&whole).all(|(a, b)| a.red == b.red && a.green == b.green),
                        "split at {split}, {context}"
                    );
                }
            }
        }
    }
}

#[test]
fn linear_gradient_stop_before_previous_moves_to_it() {
    let color = |c| PremultipliedRgbaColor { red: c, green: c, blue: c, alpha: 255 };
    let one = LinearGradientPosition::from_integer(1);
    let g = linear_gradient(
        [(color(0), 0.5), (color(100), 0.25), (color(200), 1.)],
        Fixed(0),
        one / 64,
        Fixed(0),
    );
    let positions: alloc::vec::Vec<_> = g.stops.iter().map(|s| s.position).collect();
    assert_eq!(positions, [one / 2, one / 2, one]);
    // The first segment is empty, so it has nothing to step.
    assert_eq!((g.stops[0].factor_step, g.stops[0].step), (0, [0; 4]));
}

#[test]
fn blend_coverage_matches_blend() {
    fn check<T: TargetPixel, K: PartialEq + core::fmt::Debug>(dest: T, key: impl Fn(T) -> K) {
        for c in (0..=255u8).step_by(3) {
            let color = Color::from_rgb_u8(c, c.wrapping_mul(7), 255 - c);
            let opaque = T::from_rgb(color.red(), color.green(), color.blue());
            for coverage in [0, 0xff] {
                let mut expected = dest;
                expected.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(
                    coverage,
                    color.red(),
                    color.green(),
                    color.blue(),
                )));
                let mut actual = dest;
                blend_coverage(&mut actual, opaque, color, coverage);
                assert_eq!(key(actual), key(expected), "color {color:?}, coverage {coverage}");
            }
        }
    }
    for d in (0..=255u8).step_by(5) {
        check(Rgb8Pixel::new(d, 255 - d, d.wrapping_mul(3)), |p| p);
        check(PremultipliedRgbaColor { red: d / 2, green: d / 3, blue: d / 4, alpha: d }, |p| {
            (p.red, p.green, p.blue, p.alpha)
        });
        check(Rgb565Pixel::from_rgb(d, 255 - d, d.wrapping_mul(3)), |p| p);
        check(Rgb565BigEndianPixel::from_rgb(d, 255 - d, d.wrapping_mul(3)), |p| p);
    }
}

#[test]
fn fixed_position_matches_float() {
    let one = GradientPosition::from_integer(1);
    for i in 0..=100_000 {
        let position = i as f32 / 100_000.;
        let expected = Fixed((position as f64 * one.0 as f64).floor() as i32);
        assert_eq!(fixed_position(position), expected, "position {position}");
    }
    assert_eq!(fixed_position(-0.), Fixed(0));
    assert_eq!(fixed_position(-0.5), Fixed(0));
    assert_eq!(fixed_position(1.5), one);
    assert_eq!(fixed_position(f32::INFINITY), one);
    assert_eq!(fixed_position(f32::MIN_POSITIVE / 2.), Fixed(0));
}

#[test]
fn blend_stops_interpolates_like_float() {
    let color = |red, green, blue, alpha| PremultipliedRgbaColor { red, green, blue, alpha };
    let stops = [
        (color(0, 0, 0, 0), -0.25),
        (color(200, 10, 80, 255), 0.3),
        (color(20, 250, 0, 255), 0.3),
        (color(120, 60, 255, 255), 0.9),
        (color(30, 30, 30, 128), 2.),
    ];
    let fixed = PremultipliedGradientStop::collect(stops.iter().copied());
    for i in 0..=1000 {
        let position = i as f32 / 1000.;
        let mut actual = PremultipliedRgbaColor::default();
        blend_stops(&fixed, &mut actual, position, &mut GradientNoise::new(0, 0));

        let [(c1, p1), (c2, p2)] = *stops
            .array_windows()
            .find(|[(_, p1), (_, p2)]| position >= *p1 && position <= *p2)
            .unwrap();
        let t = if p1 == p2 { 0. } else { (position - p1) as f64 / (p2 - p1) as f64 };
        let lerp = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).floor();
        let near = |actual: u8, a: u8, b: u8| (actual as f64 - lerp(a, b)).abs() <= 1.;
        assert!(
            near(actual.red, c1.red, c2.red)
                && near(actual.green, c1.green, c2.green)
                && near(actual.blue, c1.blue, c2.blue)
                && near(actual.alpha, c1.alpha, c2.alpha),
            "position {position}: {actual:?}"
        );
    }
}

#[test]
fn unscaled_texture_line_wraps_into_next_tile() {
    use super::{SceneTexture, SceneTextureExtra};

    // A 4×1 source drawn at 1:1 from x = 1.5 into 7 pixels samples these source pixels.
    const SAMPLED: [usize; 7] = [1, 2, 3, 0, 1, 2, 3];

    fn draw(format: TexturePixelFormat, data: &[u8]) -> [Rgb8Pixel; 7] {
        let texture = SceneTexture {
            data,
            format,
            pixel_stride: 4,
            extra: SceneTextureExtra {
                dx: Fixed::from_integer(1),
                dy: Fixed::from_integer(1),
                off_x: Fixed(24),
                off_y: Fixed(0),
                colorize: Color::default(),
                alpha: 0xff,
                rotation: Default::default(),
            },
        };
        let mut line = [Rgb8Pixel::default(); 7];
        draw_texture_line(
            &PhysicalRect::from_size(euclid::size2(7, 1)),
            PhysicalLength::new(0),
            &texture,
            &mut line,
            0,
            0,
        );
        line
    }

    let rgb = [0, 0, 0, 10, 20, 30, 40, 50, 60, 70, 80, 90];
    assert_eq!(
        draw(TexturePixelFormat::Rgb, &rgb),
        SAMPLED.map(|i| Rgb8Pixel::new(rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]))
    );

    #[cfg(feature = "image-pixel-format-rgb565")]
    {
        let rgb565: [u16; 4] = [0x0000, 0xf800, 0x07e0, 0x001f];
        let data: alloc::vec::Vec<u8> = rgb565.iter().flat_map(|p| p.to_ne_bytes()).collect();
        assert_eq!(
            draw(TexturePixelFormat::Rgb565, &data),
            SAMPLED.map(|i| Rgb565Pixel(rgb565[i]).into())
        );
    }

    #[cfg(feature = "image-pixel-format-gray8")]
    {
        let gray = [0, 85, 170, 255];
        assert_eq!(
            draw(TexturePixelFormat::Gray8, &gray),
            SAMPLED.map(|i| Rgb8Pixel::new(gray[i], gray[i], gray[i]))
        );
    }

    // Blended onto the black line buffer, so a pixel ends up as its premultiplied color.
    let rgba = [0, 0, 0, 0, 200, 100, 50, 255, 200, 100, 50, 128, 10, 20, 30, 255];
    assert_eq!(
        draw(TexturePixelFormat::Rgba, &rgba),
        SAMPLED.map(|i| {
            let p = &rgba[i * 4..][..4];
            let c =
                PremultipliedRgbaColor::premultiply(Color::from_argb_u8(p[3], p[0], p[1], p[2]));
            Rgb8Pixel::new(c.red, c.green, c.blue)
        })
    );

    let premultiplied = [0, 0, 0, 0, 200, 100, 50, 255, 100, 50, 25, 128, 10, 20, 30, 255];
    assert_eq!(
        draw(TexturePixelFormat::RgbaPremultiplied, &premultiplied),
        SAMPLED.map(|i| {
            let p = &premultiplied[i * 4..][..4];
            Rgb8Pixel::new(p[0], p[1], p[2])
        })
    );
}

#[test]
fn identical_clips_combine_to_one() {
    let clip = super::ShapeClip {
        shape: super::RoundedShape {
            radius: super::PhysicalBorderRadius::new_uniform(16),
            ..Default::default()
        },
        opaque_border: PhysicalLength::new(0),
    };
    const SIZE: i16 = 40;
    let rect = PhysicalRect::new(Default::default(), euclid::size2(SIZE, SIZE));
    let color = SolidColor(PremultipliedRgbaColor { red: 0, green: 0, blue: 255, alpha: 255 });
    // More clips than are cached, so the spans are recomputed for each edge chunk.
    let clips = [clip; CACHED_SPANS + 1];
    for line in 0..SIZE {
        let line = PhysicalLength::new(line);
        let mut one = [PremultipliedRgbaColor::default(); SIZE as usize];
        draw_clipped_line(&rect, line, &clips[..1], &color, &mut one, 0, 0);
        for count in 2..=clips.len() {
            let mut many = [PremultipliedRgbaColor::default(); SIZE as usize];
            draw_clipped_line(&rect, line, &clips[..count], &color, &mut many, 0, 0);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&one),
                bytemuck::cast_slice::<_, u8>(&many),
                "line {line:?} with {count} clips"
            );
        }
    }
}

#[test]
fn clipped_line_does_not_depend_on_split() {
    let clip = |radius, left, top, opaque_border| super::ShapeClip {
        shape: super::RoundedShape {
            radius,
            left_clip: PhysicalLength::new(left),
            right_clip: PhysicalLength::new(3),
            top_clip: PhysicalLength::new(top),
            bottom_clip: PhysicalLength::new(0),
        },
        opaque_border: PhysicalLength::new(opaque_border),
    };
    let asymmetric = super::PhysicalBorderRadius::new(13, 6, 17, 9);
    let uniform = super::PhysicalBorderRadius::new_uniform(11);
    let many: [_; CACHED_SPANS + 1] =
        core::array::from_fn(|i| clip(uniform, i as i16, i as i16, 0));
    let runs: [&[_]; 3] =
        [&[clip(asymmetric, 2, 1, 0)], &[clip(uniform, 0, 0, 0), clip(asymmetric, 2, 1, 3)], &many];
    const SIZE: i16 = 48;
    let rect = PhysicalRect::new(Default::default(), euclid::size2(SIZE, SIZE));
    let color = SolidColor(PremultipliedRgbaColor { red: 0, green: 0, blue: 255, alpha: 255 });
    for (run, clips) in runs.iter().enumerate() {
        for line in 0..SIZE {
            let line = PhysicalLength::new(line);
            let mut whole = [PremultipliedRgbaColor::default(); SIZE as usize];
            draw_clipped_line(&rect, line, clips, &color, &mut whole, 0, 0);
            for split in 1..SIZE {
                let mut parts = [PremultipliedRgbaColor::default(); SIZE as usize];
                let (left, right) = parts.split_at_mut(split as usize);
                draw_clipped_line(&rect, line, clips, &color, left, 0, SIZE - split);
                draw_clipped_line(&rect, line, clips, &color, right, split, 0);
                assert_eq!(
                    bytemuck::cast_slice::<_, u8>(&whole),
                    bytemuck::cast_slice::<_, u8>(&parts),
                    "run {run}, line {line:?} split at {split}"
                );
            }
        }
    }
}

#[test]
fn bilinear_halfway_is_the_mean() {
    let (black, white, grey) = (0xff00_0000, 0xffff_ffff, 0xff80_8080);
    assert_eq!(bilinear([black, white, black, white], 128, 0), grey);
    assert_eq!(bilinear([black, black, white, white], 0, 128), grey);
    assert_eq!(bilinear([black, white, black, white], 0, 200), black);
    // stały kolor zostaje sobą przy każdej wadze
    for (fx, fy) in [(0, 0), (1, 1), (85, 170), (255, 255)] {
        assert_eq!(bilinear([0x8040_2010; 4], fx, fy), 0x8040_2010);
    }
    // przezroczysty sąsiad nie przyciemnia koloru po odjęciu alfy
    let clear = premultiplied_argb(u32::from_le_bytes([255, 0, 0, 0]));
    assert_eq!(bilinear([white, clear, white, clear], 128, 0), 0x8080_8080);
    assert_eq!((fade_argb(white, 128), fade_argb(white, 255)), (0x8080_8080, white));
}

#[test]
fn smooth_line_matches_every_pixel() {
    let texel = |x: usize, y: usize| {
        let a = (x * 90 + y * 70 + 20) as u8;
        [a, a / 2, a / 3, a]
    };
    for width in 1..5 {
        let row = |y| (0..width).flat_map(|x| texel(x, y)).collect::<Vec<u8>>();
        for (x, step) in [(-128, 40), (-64, 300), (600, -90)] {
            let mut out = [PremultipliedRgbaColor::default(); 40];
            smooth_line(&mut out, (&row(0), &row(1), 77), (x, step), 200, rgba_pair, argb);
            for (i, out) in out.into_iter().enumerate() {
                let at = (x + step * i as i32).clamp(0, (width as i32 - 1) << 8);
                let near = |dx: usize, y: usize| argb(u32::from_le_bytes(texel(((at >> 8) as usize + dx).min(width - 1), y)));
                let near = [near(0, 0), near(1, 0), near(0, 1), near(1, 1)];
                let color = u32::from_be_bytes([out.alpha, out.red, out.green, out.blue]);
                assert_eq!(color, fade_argb(bilinear(near, (at & 255) as u32, 77), 200), "{width} {x} {step} {i}");
            }
        }
    }
}

#[test]
fn a_fading_picture_matches_every_pixel() {
    let data: [u8; 40 * 4] = core::array::from_fn(|i| (i * 7919 >> 3) as u8);
    for (format, bpp) in [(TexturePixelFormat::Rgb, 3), (TexturePixelFormat::Rgba, 4)] {
        for alpha in [1, 120, 254] {
            let texture = super::SceneTexture {
                data: &data[..40 * bpp],
                format,
                pixel_stride: 40,
                extra: super::SceneTextureExtra {
                    colorize: Color::default(),
                    alpha,
                    rotation: Default::default(),
                    dx: Fixed::from_integer(1),
                    dy: Fixed::from_integer(1),
                    off_x: Fixed::default(),
                    off_y: Fixed::default(),
                },
            };
            let span = PhysicalRect::from_size(euclid::size2(40, 1));
            let under = Rgb8Pixel { r: 200, g: 90, b: 10 };
            let mut fast = [under; 40];
            draw_texture_line(&span, PhysicalLength::new(0), &texture, &mut fast, 0, 0);
            for (p, out) in data.chunks(bpp).zip(fast) {
                let a = if bpp == 4 { (p[3] as u32 * alpha as u32 / 255) as u8 } else { alpha };
                let mut slow = under;
                slow.blend(PremultipliedRgbaColor::premultiply(Color::from_argb_u8(a, p[0], p[1], p[2])));
                for (x, y) in [(slow.r, out.r), (slow.g, out.g), (slow.b, out.b)] {
                    assert!(x.abs_diff(y) <= 2, "{format:?} {alpha}: {slow:?} {out:?}");
                }
            }
        }
    }
}

#[test]
fn four_rgb_pixels_at_once_match_every_pixel() {
    for width in [1, 2, 5, 6, 7, 40] {
        let row = |y: usize| (0..width * 3).map(|i| (i * 37 + y * 91) as u8).collect::<Vec<u8>>();
        let rows = [row(0), row(1)];
        for (x, step) in [(-128, 40), (-4, 248), (5, 262), (0, 350), (-64, 700), (9000, -250)] {
            let mut out = [PremultipliedRgbaColor::default(); 75];
            smooth_line(&mut out, (&rows[0], &rows[1], 90), (x, step), 255, rgb_pair, |p| 0xff00_0000 | argb(p));
            for (i, out) in out.into_iter().enumerate() {
                let at = (x + step * i as i32).clamp(0, (width as i32 - 1) << 8);
                let near = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, y): (usize, usize)| {
                    let o = ((at >> 8) as usize + dx).min(width - 1) * 3;
                    u32::from_be_bytes([255, rows[y][o], rows[y][o + 1], rows[y][o + 2]])
                });
                let color = u32::from_be_bytes([out.alpha, out.red, out.green, out.blue]);
                assert_eq!(color, bilinear(near, (at & 255) as u32, 90), "{width} {x} {step} {i}");
            }
        }
    }
}

#[test]
fn argb_blending_matches_the_channels() {
    let pack = |c: PremultipliedRgbaColor| u32::from_be_bytes([c.alpha, c.red, c.green, c.blue]);
    for alpha in [0, 1, 15, 127, 128, 200, 254, 255] {
        let color = PremultipliedRgbaColor { red: alpha, green: alpha / 2, blue: alpha / 7, alpha };
        for target_alpha in [0u8, 1, 90, 254, 255] {
            // siedem pikseli: cztery w instrukcji wektorowej i trzy reszty
            let pixels: [_; 7] = core::array::from_fn(|i| PremultipliedRgbaColor {
                red: target_alpha,
                green: (target_alpha as usize * i / 7) as u8,
                blue: target_alpha / (i as u8 + 1),
                alpha: target_alpha,
            });
            let mut fast = pixels.map(pack);
            blend_argb_slice(&mut fast, color);
            for (mut pixel, fast) in pixels.into_iter().zip(fast) {
                pixel.blend(color);
                assert_eq!(pack(pixel), fast, "{color:?} on {pixel:?}");
            }
        }
    }
}

#[test]
fn radial_runs_match_every_pixel() {
    let stops = PremultipliedGradientStop::collect(
        [(0., 15), (0.3, 60), (0.5, 15), (1., 0)].into_iter().map(|(position, alpha)| {
            (PremultipliedRgbaColor { red: alpha, green: alpha / 2, blue: 0, alpha }, position)
        }),
    );
    for radius in [3., 40., 700., 5000.] {
        let g = super::RadialGradientCommand {
            stops: stops.clone(),
            runs: radial_runs(&stops, usize::MAX),
            center_x: 213.3,
            center_y: 5.,
            radius_x: radius,
            radius_y: radius / 2.,
        };
        let rect = PhysicalRect::from_size(euclid::size2(600, 40));
        for line in [0, 5, 39] {
            let row = |left: usize| {
                let mut row = alloc::vec![PremultipliedRgbaColor::default(); 600 - left];
                let line = PhysicalLength::new(line);
                draw_radial_gradient(&rect, line, &g, &mut row, left as i16, 0);
                row
            };
            let whole = row(0);
            for left in [1usize, 212, 213, 214, 500] {
                assert_eq!(row(left), whole[left..], "radius {radius}, line {line}, from {left}");
            }
            for (x, pixel) in whole.iter().enumerate() {
                let dx = (x as f32 - 212.8) / radius;
                let dy = (line as f32 - 4.5) / (radius / 2.);
                let distance = fixed_position((dx * dx + dy * dy).sqrt()).0;
                // f32 może przesunąć granicę o ułamek stopnia, więc sąsiednia odległość też jest dobra
                assert!(
                    (-2..=2).any(|d| {
                        let at = Fixed((distance + d).clamp(0, 1 << GradientPosition::SHIFT));
                        color_at_stops(&stops, at).1 == *pixel
                    }),
                    "radius {radius}, line {line}, x {x}: {pixel:?}"
                );
            }
        }
    }
}

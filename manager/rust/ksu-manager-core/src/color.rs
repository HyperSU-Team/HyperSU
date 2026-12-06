//! The colour maths behind `ui/theme/WallpaperContrastPolicy.kt`.
//!
//! That policy only uses two helpers of `androidx.compose.ui.graphics.Color`: `compositeOver` and
//! `luminance()`. Both are pure, and both are reproduced here operation for operation - `f32`
//! arithmetic where Compose composites, and the same widening to `f64` through the sRGB EOTF as
//! `luminance()` does - so a ported call returns the same bits as the Compose one.
//!
//! One detail is easy to miss: Compose stores an sRGB colour as 8 bits per channel, so *every*
//! `Color(...)` construction rounds: `copy(alpha = x)` rounds the alpha, and `compositeOver`
//! (`UncheckedColor`) rounds all four channels of its result. Doing the arithmetic here without
//! those roundings gives answers that differ in the last byte, which is enough to flip the 4.5
//! contrast comparison, so [`pack`] is applied at exactly the points Compose applies it. The tests
//! below pin the values against the real library rather than against a re-derivation.

/// The 8-bit sRGB quantisation Compose applies whenever it stores a colour:
/// `(channel.fastCoerceIn(0f, 1f) * 255f + 0.5f).toInt()`, read back as `byte / 255f`.
fn pack(channel: f32) -> f32 {
    let byte = (channel.clamp(0.0, 1.0) * 255.0 + 0.5) as i32;
    byte as f32 / 255.0
}

/// One sRGB colour, channels in `0..=1` like Compose's `Color.red`/`green`/`blue`/`alpha`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const WHITE: Rgba = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };

    pub const BLACK: Rgba = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    /// `Color(0xAARRGGBB)`: Compose stores each sRGB channel as `byte / 255f`.
    pub fn from_argb(argb: u32) -> Self {
        let channel = |shift: u32| ((argb >> shift) & 0xff) as f32 / 255.0;
        Self {
            r: channel(16),
            g: channel(8),
            b: channel(0),
            a: channel(24),
        }
    }

    /// `Color.Black.copy(alpha = alpha)`, including the rounding of the alpha.
    pub fn black_with_alpha(alpha: f32) -> Self {
        Self {
            a: pack(alpha),
            ..Self::BLACK
        }
    }
}

/// `Color.compositeOver`: Porter-Duff `source over`, both operands unpremultiplied.
pub fn composite_over(fg: Rgba, bg: Rgba) -> Rgba {
    let bg_a = bg.a;
    let fg_a = fg.a;
    let a = fg_a + (bg_a * (1.0 - fg_a));
    Rgba {
        r: pack(composite_component(fg.r, bg.r, fg_a, bg_a, a)),
        g: pack(composite_component(fg.g, bg.g, fg_a, bg_a, a)),
        b: pack(composite_component(fg.b, bg.b, fg_a, bg_a, a)),
        a: pack(a),
    }
}

fn composite_component(fg_c: f32, bg_c: f32, fg_a: f32, bg_a: f32, a: f32) -> f32 {
    if a == 0.0 {
        0.0
    } else {
        ((fg_c * fg_a) + ((bg_c * bg_a) * (1.0 - fg_a))) / a
    }
}

/// `Color.luminance()`: WCAG 2.0 relative luminance.
///
/// Compose applies the colour space's EOTF in `f64`, sums, narrows to `f32`, then clamps.
pub fn luminance(color: Rgba) -> f32 {
    let r = srgb_eotf(color.r as f64);
    let g = srgb_eotf(color.g as f64);
    let b = srgb_eotf(color.b as f64);
    let value = ((0.2126 * r) + (0.7152 * g) + (0.0722 * b)) as f32;
    value.clamp(0.0, 1.0)
}

/// The sRGB EOTF, as `androidx.compose.ui.graphics.colorspace.Eotf.SrgbEotf` applies it.
fn srgb_eotf(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Channel bits, for the colours Compose produced from float arguments.
    fn rgba(r: u32, g: u32, b: u32, a: u32) -> Rgba {
        Rgba {
            r: f32::from_bits(r),
            g: f32::from_bits(g),
            b: f32::from_bits(b),
            a: f32::from_bits(a),
        }
    }

    /// `Color.luminance()` output, bit for bit.
    #[test]
    fn luminance_matches_compose() {
        let cases = [
            (0xFFFEF7FF, 0x3f72b83a),
            (0xFF1D1B20, 0x3c3c4fb4),
            (0xFF49454F, 0x3d7f7a0b),
            (0xFF808080, 0x3e5d0a8b),
            (0xFFFFFFFF, 0x3f800000),
            (0xFF000000, 0x00000000),
            // `Color(0.1234f, 0.5678f, 0.9101f)` rounds to 31/145/232.
            (0xFF1F91E8, 0x3e870176),
        ];
        for (argb, expected) in cases {
            assert_eq!(
                luminance(Rgba::from_argb(argb)).to_bits(),
                expected,
                "luminance of {argb:#010x}"
            );
        }
    }

    #[test]
    fn argb_reads_as_byte_over_255() {
        assert_eq!(
            Rgba::from_argb(0xFF1F91E8),
            Rgba {
                r: 31.0 / 255.0,
                g: 145.0 / 255.0,
                b: 232.0 / 255.0,
                a: 1.0,
            }
        );
    }

    /// `(channel * 255f + 0.5f).toInt()`, then read back divided by 255.
    #[test]
    fn pack_matches_compose_rounding() {
        assert_eq!(pack(0.0), 0.0);
        assert_eq!(pack(0.2), 51.0 / 255.0);
        // 0.3 * 255 + 0.5 = 77.0, which is why a composite landing on 0.3 stores 77/255.
        assert_eq!(pack(0.3), 77.0 / 255.0);
        assert_eq!(pack(0.7), 179.0 / 255.0);
        assert_eq!(pack(1.0), 1.0);
        // Clamped before packing, so an out-of-range alpha cannot spill into red.
        assert_eq!(pack(1.5), 1.0);
        assert_eq!(pack(-0.2), 0.0);
        // `Color.Black.copy(alpha = 0.4f)` stores 102/255.
        assert_eq!(Rgba::black_with_alpha(0.4).a, 102.0 / 255.0);
    }

    /// `Color.compositeOver` output, bit for bit.
    #[test]
    fn composite_over_matches_compose() {
        let cases = [
            // Black at 40 % over white.
            (
                Rgba::black_with_alpha(0.4),
                Rgba::WHITE,
                rgba(0x3f19999a, 0x3f19999a, 0x3f19999a, 0x3f800000),
            ),
            // `Color(0xFF3366CC).copy(alpha = 0.75f)` over `Color(0xFF202020)`.
            (
                Rgba::from_argb(0xBF3366CC),
                Rgba::from_argb(0xFF202020),
                rgba(0x3e38b8b9, 0x3ea8a8a9, 0x3f21a1a2, 0x3f800000),
            ),
            // Two half-transparent float colours: (0.2, 0.4, 0.6, 0.5) over (0.1, 0.2, 0.3).
            (
                Rgba {
                    r: 51.0 / 255.0,
                    g: 102.0 / 255.0,
                    b: 153.0 / 255.0,
                    a: 128.0 / 255.0,
                },
                Rgba {
                    r: 26.0 / 255.0,
                    g: 51.0 / 255.0,
                    b: 77.0 / 255.0,
                    a: 1.0,
                },
                rgba(0x3e1c9c9d, 0x3e9a9a9b, 0x3ee6e6e7, 0x3f800000),
            ),
            // A fully transparent foreground leaves the background untouched.
            (
                rgba(0, 0, 0, 0),
                rgba(0x3f33b3b4, 0x3f4ccccd, 0x3f66e6e7, 0x3f800000),
                rgba(0x3f33b3b4, 0x3f4ccccd, 0x3f66e6e7, 0x3f800000),
            ),
        ];
        for (fg, bg, expected) in cases {
            assert_eq!(
                composite_over(fg, bg),
                expected,
                "compositing {fg:?} over {bg:?}"
            );
        }
    }
}

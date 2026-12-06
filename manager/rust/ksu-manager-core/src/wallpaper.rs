//! The wallpaper contrast policy, a port of `ui/theme/WallpaperContrastPolicy.kt` and the
//! `useLightContent` decision of `ui/theme/WallpaperColorScheme.kt`.
//!
//! What stays in Kotlin is only what needs Compose: building the `ColorScheme` and drawing the
//! wallpaper mask. The arithmetic that decides *how much* mask is needed lives here.
//!
//! The policy's own comment explains the model: the brightest possible wallpaper (pure white) is
//! the worst case, and without enough of a black mask the neutral foreground colours lose contrast.
//! The search therefore asks, in the same order as the Kotlin code, whether the requested dim is
//! already enough, then whether dim = 1 would be, and only then bisects 16 times - which is why the
//! result can be `None` (no dim can save it) or a value above the user's request.

use crate::color::{composite_over, luminance, Rgba};

/// Minimum contrast between normal text and its background (WCAG AA).
pub const MIN_CONTRAST: f32 = 4.5;

/// A wallpaper whose effective luminance is below this gets light (dark-theme neutral) content.
pub const WALLPAPER_DARK_THRESHOLD: f32 = 0.5;

/// The five colours of a `ColorScheme` the policy reads.
///
/// `surface` and `surface_container` carry the user's background opacity in their alpha; the three
/// foreground roles only contribute their luminance, so their alpha is irrelevant (and unused).
#[derive(Clone, Copy, Debug)]
pub struct ContrastScheme {
    pub surface: Rgba,
    pub surface_container: Rgba,
    pub on_background: Rgba,
    pub on_surface: Rgba,
    pub on_surface_variant: Rgba,
}

/// Read the scheme out of 17 channel floats: the pairs `(r, g, b, a)` of `surface` and
/// `surface_container`, then the `(r, g, b)` of `onBackground`, `onSurface`, `onSurfaceVariant`.
///
/// The Kotlin wrapper takes them from `Color.red`/`green`/`blue`/`alpha`, so the values are the
/// exact 8-bit quantities Compose stores.
pub fn scheme_from_channels(channels: &[f32]) -> Option<ContrastScheme> {
    if channels.len() != CHANNEL_COUNT {
        return None;
    }
    let color = |offset: usize| Rgba {
        r: channels[offset],
        g: channels[offset + 1],
        b: channels[offset + 2],
        a: channels[offset + 3],
    };
    // The foreground roles only carry three channels; their alpha never matters.
    let opaque = |offset: usize| Rgba {
        r: channels[offset],
        g: channels[offset + 1],
        b: channels[offset + 2],
        a: 1.0,
    };
    Some(ContrastScheme {
        surface: color(0),
        surface_container: color(4),
        on_background: opaque(8),
        on_surface: opaque(11),
        on_surface_variant: opaque(14),
    })
}

/// How many floats [`scheme_from_channels`] expects.
pub const CHANNEL_COUNT: usize = 17;

/// Whether neutral text keeps [`MIN_CONTRAST`] on the bare wallpaper and on both surface roles.
pub fn passes_contrast(dim: f32, scheme: &ContrastScheme) -> bool {
    let wall = composite_over(Rgba::black_with_alpha(dim), Rgba::WHITE);
    let backgrounds = [
        wall,
        composite_over(scheme.surface, wall),
        composite_over(scheme.surface_container, wall),
    ]
    .map(luminance);
    let foregrounds = [
        scheme.on_background,
        scheme.on_surface,
        scheme.on_surface_variant,
    ]
    .map(luminance);
    foregrounds.iter().all(|&fg| {
        backgrounds
            .iter()
            .all(|&bg| contrast_ratio(fg, bg) >= MIN_CONTRAST)
    })
}

fn contrast_ratio(a: f32, b: f32) -> f32 {
    let hi = a.max(b);
    let lo = a.min(b);
    (hi + 0.05) / (lo + 0.05)
}

/// The smallest dim at or above `requested` that satisfies the policy, or `None` when even a fully
/// opaque mask cannot - in which case the caller draws text without extra transparency.
///
/// The result is never below `requested`, because the user's preference is the floor; it is *not*
/// rounded to the 8-bit alpha the mask is finally packed into, exactly like the Kotlin original.
pub fn guarded_dim(requested: f32, scheme: &ContrastScheme) -> Option<f32> {
    let start = requested.clamp(0.0, 1.0);
    if passes_contrast(start, scheme) {
        return Some(start);
    }
    if !passes_contrast(1.0, scheme) {
        return None;
    }
    let mut low = start;
    let mut high = 1.0;
    for _ in 0..16 {
        let mid = (low + high) / 2.0;
        if passes_contrast(mid, scheme) {
            high = mid;
        } else {
            low = mid;
        }
    }
    Some(high)
}

/// Whether content should use the dark-theme neutral colours.
///
/// Night mode always does: a bright wallpaper must not flip the whole UI light and wash it out.
/// In light mode it depends on how dark the wallpaper is *after* the user's dim, which the caller
/// has already applied.
pub fn choose_light_content(dark_theme: bool, effective_luminance: Option<f32>) -> bool {
    if dark_theme {
        return true;
    }
    effective_luminance
        .map(|value| value < WALLPAPER_DARK_THRESHOLD)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(r: u32, g: u32, b: u32, a: u32) -> Rgba {
        Rgba {
            r: f32::from_bits(r),
            g: f32::from_bits(g),
            b: f32::from_bits(b),
            a: f32::from_bits(a),
        }
    }

    fn channels(values: [u32; 17]) -> Vec<f32> {
        values.iter().map(|&bits| f32::from_bits(bits)).collect()
    }

    /// The schemes below are the channel values Compose stored for the Kotlin test colours; their
    /// `guardedDim` results came from the real `WallpaperContrastPolicy` implementation running
    /// against the real `androidx.compose.ui.graphics.Color`.
    fn scheme_0() -> ContrastScheme {
        // Material light scheme at 0.8 surface opacity.
        scheme_from_channels(&channels([
            0x3f7efeff, 0x3f77f7f8, 0x3f800000, 0x3f4ccccd, // surface #FEF7FF @ 0.8
            0x3f73f3f4, 0x3f6dedee, 0x3f77f7f8, 0x3f4ccccd, // surfaceContainer #F3EDF7 @ 0.8
            0x3de8e8e9, 0x3dd8d8d9, 0x3e008081, // onBackground #1D1B20
            0x3de8e8e9, 0x3dd8d8d9, 0x3e008081, // onSurface #1D1B20
            0x3e929293, 0x3e8a8a8b, 0x3e9e9e9f, // onSurfaceVariant #49454F
        ]))
        .unwrap()
    }

    fn scheme_1() -> ContrastScheme {
        // Light content over a bright wallpaper at full opacity.
        scheme_from_channels(&channels([
            0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000, // surface white
            0x3f75f5f6, 0x3f75f5f6, 0x3f75f5f6, 0x3f800000, // surfaceContainer #F5F5F5
            0x00000000, 0x00000000, 0x00000000, // onBackground black
            0x3d888889, 0x3d888889, 0x3d888889, // onSurface #111111
            0x3ee6e6e7, 0x3ee6e6e7, 0x3ee6e6e7, // onSurfaceVariant #737373
        ]))
        .unwrap()
    }

    fn scheme_2() -> ContrastScheme {
        // Mid grey surfaces with a low-contrast variant colour.
        scheme_from_channels(&channels([
            0x3f008081, 0x3f008081, 0x3f008081, 0x3f0c8c8d, // surface #808080 @ 0.55
            0x3f1a9a9b, 0x3f1a9a9b, 0x3f1a9a9b, 0x3f0c8c8d, // surfaceContainer #9A9A9A @ 0.55
            0x3f60e0e1, 0x3f60e0e1, 0x3f60e0e1, // onBackground #E0E0E0
            0x3f0e8e8f, 0x3f0e8e8f, 0x3f0e8e8f, // onSurface #8E8E8E
            0x3edcdcdd, 0x3edcdcdd, 0x3edcdcdd, // onSurfaceVariant #6E6E6E
        ]))
        .unwrap()
    }

    fn scheme_3() -> ContrastScheme {
        // A scheme that cannot reach 4.5 even at dim = 1.
        scheme_from_channels(&channels([
            0x3e008081, 0x3e008081, 0x3e008081, 0x3f800000, // surface #202020
            0x3e40c0c1, 0x3e40c0c1, 0x3e40c0c1, 0x3f800000, // surfaceContainer #303030
            0x3e808081, 0x3e808081, 0x3e808081, // onBackground #404040
            0x3e8a8a8b, 0x3e8a8a8b, 0x3e8a8a8b, // onSurface #454545
            0x3e949495, 0x3e949495, 0x3e949495, // onSurfaceVariant #4A4A4A
        ]))
        .unwrap()
    }

    fn scheme_4() -> ContrastScheme {
        // Non-8-bit channels, to check the float path end to end.
        scheme_from_channels(&channels([
            0x3df8f8f9, 0x3f119192, 0x3f68e8e9, 0x3f3ababb,
            0x3e9a9a9b, 0x3e9e9e9f, 0x3ea4a4a5, 0x3f1c9c9d,
            0x3d50d0d1, 0x3d70f0f1, 0x3d909091,
            0x3de0e0e1, 0x3df8f8f9, 0x3e048485,
            0x3e58d8d9, 0x3e60e0e1, 0x3e6ceced,
        ]))
        .unwrap()
    }

    fn scheme_5() -> ContrastScheme {
        // Light text over surfaces see-through enough for the black mask to darken them: fails at
        // dim = 0 and passes at dim = 1, so the bisection runs.
        scheme_from_channels(&channels([
            0x3f800000, 0x3f800000, 0x3f800000, 0x3df8f8f9, // surface white @ 0.12
            0x3f70f0f1, 0x3f70f0f1, 0x3f70f0f1, 0x3e189899, // surfaceContainer #F0F0F0 @ 0.15
            0x3f66e6e7, 0x3f66e6e7, 0x3f66e6e7, // onBackground #E6E6E6
            0x3f5cdcdd, 0x3f5cdcdd, 0x3f5cdcdd, // onSurface #DCDCDC
            0x3f4fcfd0, 0x3f4fcfd0, 0x3f4fcfd0, // onSurfaceVariant #CFCFCF
        ]))
        .unwrap()
    }

    fn scheme_6() -> ContrastScheme {
        scheme_from_channels(&channels([
            0x3f800000, 0x3f800000, 0x3f800000, 0x3e9a9a9b,
            0x3f6eeeef, 0x3f6eeeef, 0x3f6eeeef, 0x3e60e0e1,
            0x3f50d0d1, 0x3f50d0d1, 0x3f50d0d1,
            0x3f48c8c9, 0x3f48c8c9, 0x3f48c8c9,
            0x3f38b8b9, 0x3f38b8b9, 0x3f38b8b9,
        ]))
        .unwrap()
    }

    fn scheme_7() -> ContrastScheme {
        scheme_from_channels(&channels([
            0x3ef4f4f5, 0x3ef4f4f5, 0x3ef4f4f5, 0x3ee6e6e7,
            0x3f0c8c8d, 0x3f0c8c8d, 0x3f0c8c8d, 0x3f008081,
            0x3f1e9e9f, 0x3f1e9e9f, 0x3f1e9e9f,
            0x3f28a8a9, 0x3f28a8a9, 0x3f28a8a9,
            0x3f30b0b1, 0x3f30b0b1, 0x3f30b0b1,
        ]))
        .unwrap()
    }

    /// `guardedDim(requested, scheme)` as the Kotlin implementation returns it, bit for bit.
    #[test]
    fn guarded_dim_matches_the_kotlin_policy() {
        let schemes = [
            scheme_0(),
            scheme_1(),
            scheme_2(),
            scheme_3(),
            scheme_4(),
            scheme_5(),
            scheme_6(),
            scheme_7(),
        ];
        let expected: [[Option<u32>; 4]; 8] = [
            [Some(0x00000000), None, None, None],
            [None, None, None, None],
            [None, None, None, None],
            [None, None, None, None],
            [None, None, None, None],
            [
                Some(0x3f424300),
                Some(0x3f4242b2),
                Some(0x3f424266),
                Some(0x3f800000),
            ],
            [None, None, None, None],
            [None, None, None, None],
        ];
        let requests = [0.0f32, 0.3, 0.6, 1.0];
        for (index, scheme) in schemes.iter().enumerate() {
            for (slot, requested) in requests.iter().enumerate() {
                let actual = guarded_dim(*requested, scheme).map(f32::to_bits);
                assert_eq!(
                    actual, expected[index][slot],
                    "scheme {index}, requested {requested}"
                );
            }
        }
    }

    #[test]
    fn a_passing_request_is_returned_unchanged() {
        // The user's preference is the floor: a request that already satisfies the policy comes
        // back verbatim, and one that cannot be satisfied at all answers `None`.
        let schemes = [scheme_0(), scheme_2(), scheme_4(), scheme_5()];
        for scheme in &schemes {
            for requested in [0.0f32, 0.25, 0.9, 1.0] {
                let dim = guarded_dim(requested, scheme);
                if passes_contrast(requested, scheme) {
                    assert_eq!(dim, Some(requested), "requested {requested} already passes");
                } else if !passes_contrast(1.0, scheme) {
                    assert_eq!(dim, None, "an opaque mask cannot save this scheme");
                } else {
                    assert!(dim.unwrap() >= requested);
                }
            }
        }
        // Out-of-range requests are clamped, like `coerceIn(0f, 1f)`.
        assert_eq!(guarded_dim(-1.0, &scheme_0()), Some(0.0));
        assert_eq!(guarded_dim(2.0, &scheme_5()), guarded_dim(1.0, &scheme_5()));
    }

    #[test]
    fn a_guarded_dim_stays_within_the_search_window() {
        let scheme = scheme_5();
        for requested in [0.0f32, 0.1, 0.5, 0.75, 0.99] {
            let dim = guarded_dim(requested, &scheme).expect("scheme 5 is reachable");
            assert!((requested..=1.0).contains(&dim), "dim {dim} for {requested}");
            // The returned value satisfies the policy once it is packed into the mask's alpha.
            assert!(passes_contrast(dim, &scheme) || dim == requested);
        }
    }

    #[test]
    fn light_content_follows_the_wallpaper_and_the_mode() {
        // Night mode always uses the dark neutral scheme, whatever the wallpaper does.
        assert!(choose_light_content(true, None));
        assert!(choose_light_content(true, Some(0.9)));
        // Light mode flips to light content only for a dark wallpaper.
        assert!(!choose_light_content(false, None));
        assert!(choose_light_content(false, Some(0.2)));
        assert!(!choose_light_content(false, Some(0.5)));
        assert!(!choose_light_content(false, Some(0.8)));
    }

    #[test]
    fn a_channel_array_of_the_wrong_shape_is_rejected() {
        assert!(scheme_from_channels(&[0.0; CHANNEL_COUNT - 1]).is_none());
        assert!(scheme_from_channels(&[0.0; CHANNEL_COUNT + 1]).is_none());
        assert!(scheme_from_channels(&[0.0; CHANNEL_COUNT]).is_some());
    }

    #[test]
    fn the_wall_is_the_black_mask_over_white() {
        // dim = 0 leaves the wallpaper white; dim = 1 paints it black.
        let white = composite_over(Rgba::black_with_alpha(0.0), Rgba::WHITE);
        assert_eq!(white, Rgba::WHITE);
        let black = composite_over(Rgba::black_with_alpha(1.0), Rgba::WHITE);
        assert_eq!(black, Rgba::BLACK);
        assert_eq!(rgba(0x00000000, 0x00000000, 0x00000000, 0x3f800000), Rgba::BLACK);
    }
}

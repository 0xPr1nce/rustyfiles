//! GPUI snaps absolute offsets to device pixels, rounding half a pixel towards zero. The old half-pixel copies
//! landed under the white ink and left the tops of letters bare on a light picture. Use the eight neighbouring
//! pixels instead, with lighter corners and a faint second row below for the soft edge of the drop.
//!
//! The same nine copies work over the wallpaper and the selection fill, without sampling the picture or
//! blurring a texture per name.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
}

pub type Shadow = [Layer; 9];

/// Offsets in physical pixels. Keep the sides balanced so thin strokes stay centred.
const LAYERS: Shadow = [
    Layer { dx: -1.0, dy: -1.0, alpha: 0.18 },
    Layer { dx: 0.0, dy: -1.0, alpha: 0.34 },
    Layer { dx: 1.0, dy: -1.0, alpha: 0.18 },
    Layer { dx: -1.0, dy: 0.0, alpha: 0.36 },
    Layer { dx: 1.0, dy: 0.0, alpha: 0.36 },
    Layer { dx: -1.0, dy: 1.0, alpha: 0.26 },
    Layer { dx: 0.0, dy: 1.0, alpha: 0.50 },
    Layer { dx: 1.0, dy: 1.0, alpha: 0.26 },
    Layer { dx: 0.0, dy: 2.0, alpha: 0.18 },
];

pub const TEXT_ALPHA: f32 = 1.0;

/// The soft glow under each line of a name: a blurred, rounded dark patch the size of the words. The edge copies
/// above keep each stroke readable, but over a busy light picture (carved stone, foliage) the picture between
/// the letters still fought with them (the owner, 2026-12-23: "softer and bigger, not disturbing, but readable").
/// Explorer's own labels sit on such a blurred patch; this is the same idea drawn by the GPU's box shadow, with
/// no texture per name. Sizes are in ems of the label's font, so they follow the text size and the scale.
pub const GLOW_ALPHA: f32 = 0.42;
const GLOW_BLUR_EM: f32 = 0.6;
const GLOW_SPREAD_EM: f32 = 0.08;
const GLOW_PAD_EM: f32 = 0.2;

/// (blur radius, spread, horizontal padding) of the glow for a font of `font` logical pixels.
pub fn glow(font: f32) -> (f32, f32, f32) {
    (font * GLOW_BLUR_EM, font * GLOW_SPREAD_EM, font * GLOW_PAD_EM)
}

/// Convert once for all labels in the frame. Even in a scaled-down preview the nearest visible neighbour
/// is one pixel of the window's display.
pub fn layers(enabled: bool, window_scale: f32) -> Option<Shadow> {
    enabled.then(|| LAYERS.map(|l| Layer { dx: l.dx / window_scale, dy: l.dy / window_scale, ..l }))
}

/// Darkness one pixel beside a long, one-pixel-wide stroke. Only the copies that reach that row or
/// column contribute. Counting all nine copies hid the missing shadow above the text.
fn darkness_at(dx: f32, dy: f32) -> f32 {
    1.0 - LAYERS.iter().filter(|l| l.dx * dx + l.dy * dy == 1.0).map(|l| 1.0 - l.alpha).product::<f32>()
}

pub fn edge_darkness() -> f32 {
    darkness_at(0.0, -1.0).min(darkness_at(0.0, 1.0)).min(darkness_at(-1.0, 0.0)).min(darkness_at(1.0, 0.0))
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance (WCAG) of an sRGB colour, each channel 0..1.
pub fn luminance(rgb: (f32, f32, f32)) -> f32 {
    0.2126 * linear(rgb.0) + 0.7152 * linear(rgb.1) + 0.0722 * linear(rgb.2)
}

/// WCAG contrast ratio of two luminances.
pub fn contrast(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// A comparison in linear light. The renderer blends over encoded channels (see [`contrast_encoded_blend`]).
/// Both models assume full glyph coverage along a straight edge. Curves and antialiasing need a screen check.
pub fn contrast_beside_strokes(bg: (f32, f32, f32)) -> f32 {
    let under = luminance(bg) * (1.0 - edge_darkness());
    contrast(luminance((TEXT_ALPHA, TEXT_ALPHA, TEXT_ALPHA)), under)
}

/// The same contrast with the shadow blended the way the renderer does it: translucent black over the sRGB-encoded channels.
pub fn contrast_encoded_blend(bg: (f32, f32, f32)) -> f32 {
    let keep = 1.0 - edge_darkness();
    contrast(luminance((TEXT_ALPHA, TEXT_ALPHA, TEXT_ALPHA)), luminance((bg.0 * keep, bg.1 * keep, bg.2 * keep)))
}

/// The colour of the selection fill over the picture `bg`: `accent` at `alpha` (the view's `sel_bg`).
pub fn selected_over(bg: (f32, f32, f32), accent: (f32, f32, f32), alpha: f32) -> (f32, f32, f32) {
    let mix = |b: f32, a: f32| b * (1.0 - alpha) + a * alpha;
    (mix(bg.0, accent.0), mix(bg.1, accent.1), mix(bg.2, accent.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
    const MID: (f32, f32, f32) = (0.5, 0.5, 0.5);
    const BLACK: (f32, f32, f32) = (0.0, 0.0, 0.0);

    #[test]
    fn the_halo_reaches_every_side_and_falls_off_below_the_letters() {
        let top = darkness_at(0.0, -1.0);
        let side = darkness_at(-1.0, 0.0);
        let bottom = darkness_at(0.0, 1.0);
        assert!(top >= 0.55 && top < side && side < bottom, "{top} {side} {bottom}");
        assert_eq!(side, darkness_at(1.0, 0.0));
        assert!(bottom < 0.8, "keep some of the picture visible");
        assert!(LAYERS.iter().all(|l| l.dy < 2.0 || l.alpha <= 0.2), "no second dark edge");
    }

    #[test]
    fn the_name_reads_on_white_on_a_mid_tone_and_on_black() {
        assert!(contrast_encoded_blend(WHITE) >= 4.5, "{}", contrast_encoded_blend(WHITE));
        assert!(contrast_encoded_blend(MID) >= 7.0, "{}", contrast_encoded_blend(MID));
        assert!(contrast_encoded_blend(BLACK) >= 15.0, "{}", contrast_encoded_blend(BLACK));
        // and the shadow is no worse for any grey in between
        for g in 0..=20 {
            let v = g as f32 / 20.0;
            assert!(contrast_encoded_blend((v, v, v)) >= 4.5, "grey {v}");
        }
        // a saturated light picture (yellow, cyan) is the hard case after white
        for bg in [(1.0, 1.0, 0.0), (0.0, 1.0, 1.0), (1.0, 0.9, 0.2)] {
            assert!(contrast_encoded_blend(bg) >= 4.5, "{bg:?}");
        }
    }

    #[test]
    fn the_linear_model_is_the_cautious_one() {
        // Blending black over encoded values darkens a grey at least as much as blending in linear light.
        for g in 0..=20 {
            let v = g as f32 / 20.0;
            assert!(contrast_encoded_blend((v, v, v)) >= contrast_beside_strokes((v, v, v)) - 1e-4, "grey {v}");
        }
    }

    #[test]
    fn the_ink_does_not_depend_on_the_theme_and_the_selection_fill_keeps_it_readable() {
        // light-theme and dark-theme accents of Windows (a deep blue, a light blue) over a white and a mid-grey picture
        for accent in [(0.0, 0.47, 0.83), (0.38, 0.80, 1.0), (0.85, 0.2, 0.2)] {
            for bg in [WHITE, MID, BLACK] {
                let fill = selected_over(bg, accent, 0.34);
                assert!(contrast_encoded_blend(fill) >= 4.5, "accent {accent:?} over {bg:?}");
            }
        }
    }

    #[test]
    fn the_offsets_survive_gpui_pixel_snapping_at_each_display_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let snap = |v: f32| ((v * scale).abs() - 0.5).ceil().copysign(v) as i32;
            let shadow = layers(true, scale).unwrap();
            let offsets = shadow.map(|l| (snap(l.dx), snap(l.dy)));
            for y in -1..=1 {
                for x in -1..=1 {
                    if (x, y) != (0, 0) {
                        assert!(offsets.contains(&(x, y)), "missing ({x}, {y}) at {scale}");
                    }
                }
            }
            assert!(offsets.contains(&(0, 2)));
            assert!(shadow.iter().all(|l| l.alpha > 0.0 && l.alpha < 1.0));
        }
    }

    #[test]
    fn the_glow_is_soft_and_follows_the_text_size() {
        let (blur, spread, pad) = glow(12.0);
        assert!(blur >= 6.0 && blur <= 9.0, "soft enough to read as a halo, not a box: {blur}");
        assert!(spread < blur / 4.0, "mostly blur, hardly any solid edge");
        assert!(pad > 0.0 && pad < 4.0);
        assert_eq!(glow(24.0).0, 2.0 * blur, "twice the text, twice the blur");
        assert!(GLOW_ALPHA > 0.3 && GLOW_ALPHA < 0.55, "darkens the picture under the words without hiding it");
    }

    #[test]
    fn turning_off_listview_shadow_leaves_only_the_white_text() {
        assert!(layers(false, 1.0).is_none());
        assert_eq!(TEXT_ALPHA, 1.0);
    }
}

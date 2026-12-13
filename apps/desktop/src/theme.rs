//! Zedko Clinic palettes. `ui-kit` owns the mechanism; the product owns the values.
//! Chrome stays neutral so a status colour never reads as a brand colour.
//!
//! Values and the reasoning behind them live in `docs/DESIGN_SYSTEM.md`.

use std::sync::Arc;
use ui_kit::tokens::{Palette, Rgb};
use ui_shell::egui;

/// Light is the default: a clinic desk sits under ordinary room lighting.
/// Warm bone paper instead of sterile white, deep spruce as the one brand
/// accent, and terracotta-ink as the warning role (pending, follow-up due).
/// Pure terracotta `#C2593F` is only 3.99:1 on the canvas, so the ink-darkened
/// step `#984935` carries every text/fill use. Every semantic role clears
/// 4.5:1 against bg, surface and surface_alt.
pub const LIGHT: Palette = Palette {
    bg: Rgb::hex(0xf7_f4_ee),
    surface: Rgb::hex(0xff_fd_f9),
    surface_alt: Rgb::hex(0xef_e9_dd),
    text: Rgb::hex(0x18_1a_17),
    text_muted: Rgb::hex(0x55_60_52),
    accent: Rgb::hex(0x1b4332),
    accent_text: Rgb::hex(0xff_ff_ff),
    // surface.mix(accent, 0.18): a visible spruce wash, not a near-white tint.
    accent_soft: Rgb::hex(0xd6_dc_d5),
    border: Rgb::hex(0xde_d5_c2),
    border_strong: Rgb::hex(0x5c_66_50),
    danger: Rgb::hex(0xb9_1c_1c),
    // Teal-shifted from the spruce accent so "Paid" never reads as the brand.
    success: Rgb::hex(0x106b64),
    warning: Rgb::hex(0x98_49_35),
};

/// Dark is the spruce family at night: spruce-charcoal surfaces, bone text,
/// and a pale sage accent fill. Its ink must be dark: white on `#A3C4A8` is
/// only 1.91:1, while `#101511` clears 9.69:1.
pub const DARK: Palette = Palette {
    bg: Rgb::hex(0x10_15_11),
    surface: Rgb::hex(0x1b_22_1e),
    surface_alt: Rgb::hex(0x24_2e_28),
    text: Rgb::hex(0xf2_ef_e6),
    text_muted: Rgb::hex(0xa9_b8_a4),
    accent: Rgb::hex(0xa3_c4_a8),
    accent_text: Rgb::hex(0x10_15_11),
    // surface.mix(accent, 0.18).
    accent_soft: Rgb::hex(0x33_3f_37),
    border: Rgb::hex(0x33_41_3a),
    border_strong: Rgb::hex(0x8a_9a_8b),
    danger: Rgb::hex(0xf8_71_71),
    // Teal-mint, shifted from the sage accent so "Paid" is not the brand.
    success: Rgb::hex(0x5e_ea_d4),
    warning: Rgb::hex(0xe8_a3_3d),
};

pub const CONTRAST: Palette = Palette {
    bg: Rgb::hex(0x00_00_00),
    surface: Rgb::hex(0x0a_0a_0a),
    surface_alt: Rgb::hex(0x1a_1a_1a),
    text: Rgb::hex(0xff_ff_ff),
    text_muted: Rgb::hex(0xd9_d9_d9),
    accent: Rgb::hex(0xff_d4_00),
    accent_text: Rgb::hex(0x00_00_00),
    accent_soft: Rgb::hex(0x3d_33_00),
    border: Rgb::hex(0x59_59_59),
    border_strong: Rgb::hex(0xb3_b3_b3),
    danger: Rgb::hex(0xff_6b_6b),
    success: Rgb::hex(0x66_e0_a3),
    warning: Rgb::hex(0xff_b0_00),
};

/// Product typeface: Plus Jakarta Sans leads the proportional, medium and
/// semibold families. `ui-kit` installs Inter + JetBrains Mono on every
/// palette install, so the shell re-applies this after each install (and
/// once at startup); Inter stays next in every fallback chain, and the
/// mono/numeric families are untouched — JetBrains Mono keeps every number
/// tabular and slash-zeroed. Static 400/500/600 instances only: ab_glyph
/// does not apply variable-font axes, so a variable TTF would flatten the
/// medium/semibold steps. No light weights ship, per the clinical floor.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = ctx.fonts(|f| f.definitions().clone());
    fonts.font_data.insert(
        "plus-jakarta".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../fonts/PlusJakartaSans-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "plus-jakarta-medium".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../fonts/PlusJakartaSans-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "plus-jakarta-semibold".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../fonts/PlusJakartaSans-SemiBold.ttf"
        ))),
    );
    let lead = |family: &mut Vec<String>, name: &str| {
        if family.first().map(String::as_str) != Some(name) {
            family.insert(0, name.to_owned());
        }
    };
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        lead(family, "plus-jakarta");
    }
    if let Some(family) = fonts
        .families
        .get_mut(&egui::FontFamily::Name("medium".into()))
    {
        lead(family, "plus-jakarta-medium");
    }
    if let Some(family) = fonts
        .families
        .get_mut(&egui::FontFamily::Name("semibold".into()))
    {
        lead(family, "plus-jakarta-semibold");
    }
    ctx.set_fonts(fonts);
}

pub fn palette_for(theme: ui_kit::theme::Theme) -> (&'static Palette, bool) {
    match theme {
        ui_kit::theme::Theme::Light => (&LIGHT, false),
        ui_kit::theme::Theme::Dark => (&DARK, true),
        ui_kit::theme::Theme::Contrast => (&CONTRAST, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN_TEXT: f32 = 4.5;
    const MIN_CONTROL: f32 = 3.0;

    fn assert_roles(palette: &Palette) {
        for background in [palette.bg, palette.surface, palette.surface_alt] {
            for (name, color) in [
                ("text", palette.text),
                ("text_muted", palette.text_muted),
                ("accent as text", palette.accent),
                ("danger", palette.danger),
                ("success", palette.success),
                ("warning", palette.warning),
            ] {
                assert!(
                    color.contrast_ratio(background) >= MIN_TEXT,
                    "{name} must clear 4.5:1 on every surface"
                );
            }
            assert!(
                palette.border_strong.contrast_ratio(background) >= MIN_CONTROL,
                "input borders must clear 3:1 on every surface"
            );
        }
        assert!(
            palette.accent_text.contrast_ratio(palette.accent) >= MIN_TEXT,
            "button ink must clear 4.5:1 on the accent fill"
        );
        // The selection wash must be visible on the surfaces it lands on,
        // or a selected row reads as unselected.
        for background in [palette.surface, palette.surface_alt] {
            assert!(
                palette.accent_soft.contrast_ratio(background) > 1.05,
                "selection wash must be visible"
            );
        }
        // Accent ink (selected-row text) must stay readable on the wash.
        assert!(
            palette.accent.contrast_ratio(palette.accent_soft) >= MIN_TEXT
                || palette.accent_ink().contrast_ratio(palette.accent_soft) >= MIN_TEXT,
            "selected-row text must clear 4.5:1 on the wash"
        );
    }

    #[test]
    fn light_palette_is_readable() {
        assert_roles(&LIGHT);
    }

    #[test]
    fn dark_palette_is_readable() {
        assert_roles(&DARK);
    }

    #[test]
    fn contrast_palette_is_readable() {
        assert_roles(&CONTRAST);
    }
}

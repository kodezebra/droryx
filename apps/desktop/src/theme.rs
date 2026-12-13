//! Zedko Clinic palettes. `ui-kit` owns the mechanism; the product owns the values.
//! Chrome stays neutral so a status colour never reads as a brand colour.
//!
//! Values and the reasoning behind them live in `docs/DESIGN_SYSTEM.md`.

use std::sync::Arc;
use ui_kit::tokens::{Palette, Rgb};
use ui_shell::egui;

/// Desktop display density. The desk is mouse-first, not touch-first, so
/// the whole UI renders slightly under 100% by default: nominal token
/// sizes are unchanged (the 13px table floor still holds in points),
/// perceived size drops a few percent. Adjustable from the status bar.
pub const DESKTOP_ZOOM: f32 = 0.95;
pub const ZOOM_STEPS: &[f32] = &[0.80, 0.85, 0.90, 0.95, 1.0, 1.05, 1.10, 1.15];

/// Nearest ladder rung to a continuous value (slider drag positions).
pub fn snap_zoom(value: f32) -> f32 {
    *ZOOM_STEPS
        .iter()
        .min_by_key(|z| ((**z - value).abs() * 1000.0) as i64)
        .unwrap_or(&DESKTOP_ZOOM)
}

/// One step up/down the zoom ladder from `current`, clamped at the ends.
pub fn step_zoom(current: f32, up: bool) -> f32 {
    let nearest = ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by_key(|(_, z)| ((**z - current).abs() * 1000.0) as i64)
        .map(|(i, _)| i)
        .unwrap_or(ZOOM_STEPS.len() - 1);
    let next = if up {
        (nearest + 1).min(ZOOM_STEPS.len() - 1)
    } else {
        nearest.saturating_sub(1)
    };
    ZOOM_STEPS[next]
}

/// Light is the default — Nordic Mist: cool-neutral canvas, white cards,
/// deep indigo ink as the one brand accent, coral-ink as the warning role
/// (pending, overdue, follow-up due). Pure coral `#E15A46` is only 3.65:1
/// as text, so the deepened step `#B03D2C` carries every text/fill use.
/// Every semantic role clears 4.5:1 against bg, surface and surface_alt.
pub const LIGHT: Palette = Palette {
    bg: Rgb::hex(0xf3_f5_f7),
    surface: Rgb::hex(0xff_ff_ff),
    surface_alt: Rgb::hex(0xeb_ed_f0),
    text: Rgb::hex(0x11_18_27),
    text_muted: Rgb::hex(0x4b_55_63),
    accent: Rgb::hex(0x31_2e_81),
    accent_text: Rgb::hex(0xff_ff_ff),
    // surface.mix(accent, 0.16): a visible indigo wash.
    accent_soft: Rgb::hex(0xde_de_eb),
    border: Rgb::hex(0xd9_de_e6),
    border_strong: Rgb::hex(0x66_70_85),
    danger: Rgb::hex(0xb9_1c_1c),
    success: Rgb::hex(0x06_5f_46),
    warning: Rgb::hex(0xb0_3d_2c),
};

/// Dark is indigo-charcoal for night desks: deep blue-charcoal surfaces,
/// cool off-white text, and a pale indigo accent fill. Its ink must be
/// dark: white on `#A5B4FC` is only ~2:1, while `#121722` clears 8.99:1.
pub const DARK: Palette = Palette {
    bg: Rgb::hex(0x12_17_22),
    surface: Rgb::hex(0x1c_23_34),
    surface_alt: Rgb::hex(0x26_2f_45),
    text: Rgb::hex(0xee_f0_f6),
    text_muted: Rgb::hex(0xa8_b0_c4),
    accent: Rgb::hex(0xa5_b4_fc),
    accent_text: Rgb::hex(0x12_17_22),
    // surface.mix(accent, 0.18).
    accent_soft: Rgb::hex(0x35_3d_58),
    border: Rgb::hex(0x2e_38_52),
    border_strong: Rgb::hex(0x8b_94_ad),
    danger: Rgb::hex(0xf8_71_71),
    success: Rgb::hex(0x34_d3_99),
    warning: Rgb::hex(0xfb_bf_24),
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

/// Apply the desktop density zoom. Call with [`install_fonts`] wherever the
/// shell (re)installs the product display setup.
pub fn apply_zoom(ctx: &egui::Context, zoom: f32) {
    ctx.set_zoom_factor(zoom);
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

    #[test]
    fn zoom_steps_walk_and_clamp() {
        assert_eq!(step_zoom(DESKTOP_ZOOM, true), 1.0);
        assert_eq!(step_zoom(DESKTOP_ZOOM, false), 0.90);
        assert_eq!(step_zoom(1.15, true), 1.15);
        assert_eq!(step_zoom(0.80, false), 0.80);
        // An off-ladder saved value steps from its nearest rung.
        assert_eq!(step_zoom(0.92, true), 0.95);
        assert_eq!(step_zoom(0.92, false), 0.85);
        // Slider positions snap to the nearest rung and clamp to the ends.
        assert_eq!(snap_zoom(0.93), 0.95);
        assert_eq!(snap_zoom(0.92), 0.90);
        assert_eq!(snap_zoom(2.0), 1.15);
        assert_eq!(snap_zoom(0.1), 0.80);
    }
}

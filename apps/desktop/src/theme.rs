//! Zedko Clinic palettes. `ui-kit` owns the mechanism; the product owns the values.
//! Chrome stays neutral so a status colour never reads as a brand colour.
//!
//! Values and the reasoning behind them live in `docs/DESIGN_SYSTEM.md`.

use ui_kit::tokens::{Palette, Rgb};

/// Light is the default: a clinic desk sits under ordinary room lighting.
/// Every semantic role clears 4.5:1 against bg, surface and surface_alt.
pub const LIGHT: Palette = Palette {
    bg: Rgb::hex(0xf4_f6_f8),
    surface: Rgb::hex(0xff_ff_ff),
    surface_alt: Rgb::hex(0xee_f2_f6),
    text: Rgb::hex(0x0f_17_2a),
    text_muted: Rgb::hex(0x47_55_69),
    accent: Rgb::hex(0x0e_74_90),
    accent_text: Rgb::hex(0xff_ff_ff),
    accent_soft: Rgb::hex(0xec_fe_ff),
    border: Rgb::hex(0xe2_e8_f0),
    border_strong: Rgb::hex(0x64_74_8b),
    danger: Rgb::hex(0xb4_23_18),
    success: Rgb::hex(0x06_76_47),
    warning: Rgb::hex(0xb5_47_08),
};

/// Dark uses a light accent. Its ink must be dark: white on `#67E8F9` is 1.45:1.
pub const DARK: Palette = Palette {
    bg: Rgb::hex(0x0b_12_20),
    surface: Rgb::hex(0x13_1c_2b),
    surface_alt: Rgb::hex(0x1d_29_39),
    text: Rgb::hex(0xf8_fa_fc),
    text_muted: Rgb::hex(0xa9_b6_c8),
    accent: Rgb::hex(0x67_e8_f9),
    accent_text: Rgb::hex(0x0b_12_20),
    accent_soft: Rgb::hex(0x16_4e_63),
    border: Rgb::hex(0x2d_3a_4b),
    border_strong: Rgb::hex(0x7c_8a_a0),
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

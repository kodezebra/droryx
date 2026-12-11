//! Zedko Clinic palettes. `ui-kit` owns the mechanism; the product owns the values.
//! Chrome stays neutral so a status colour never reads as a brand colour.

use ui_kit::tokens::{Palette, Rgb};

pub const DARK: Palette = Palette {
    bg: Rgb::hex(0x0b_12_20),
    surface: Rgb::hex(0x13_1c_2b),
    surface_alt: Rgb::hex(0x1d_29_39),
    text: Rgb::hex(0xf9_fa_fb),
    text_muted: Rgb::hex(0x98_a2_b3),
    accent: Rgb::hex(0x25_63_eb),
    accent_text: Rgb::hex(0xff_ff_ff),
    accent_soft: Rgb::hex(0x1e_3a_63),
    border: Rgb::hex(0x2d_3a_4b),
    border_strong: Rgb::hex(0x66_70_85),
    danger: Rgb::hex(0xf9_70_66),
    success: Rgb::hex(0x32_d5_83),
    warning: Rgb::hex(0xfd_b0_22),
};

/// Light is the default: a clinic desk sits under ordinary room lighting.
pub const LIGHT: Palette = Palette {
    bg: Rgb::hex(0xf4_f5_f7),
    surface: Rgb::hex(0xff_ff_ff),
    surface_alt: Rgb::hex(0xee_f0_f3),
    text: Rgb::hex(0x10_18_28),
    text_muted: Rgb::hex(0x66_70_85),
    accent: Rgb::hex(0x25_63_eb),
    accent_text: Rgb::hex(0xff_ff_ff),
    accent_soft: Rgb::hex(0xe8_ef_fe),
    border: Rgb::hex(0xe4_e7_ec),
    border_strong: Rgb::hex(0x66_70_85),
    danger: Rgb::hex(0xb4_23_18),
    success: Rgb::hex(0x06_76_47),
    warning: Rgb::hex(0xb5_47_08),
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

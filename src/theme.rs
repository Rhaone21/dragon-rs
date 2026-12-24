//! Colours, sizes and fonts from `docs/UI-DESIGN.md`.

use std::{path::Path, sync::Arc};

use eframe::egui::{self, vec2, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
};

pub const BG: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0D);
/// Sunken areas inside a panel: tracks and unlit segments.
pub const WELL: Color32 = Color32::from_rgb(0x26, 0x26, 0x29);
pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x16, 0x18);
pub const RAISED: Color32 = Color32::from_rgb(0x34, 0x34, 0x38);
pub const HOVER: Color32 = Color32::from_rgb(0x42, 0x42, 0x47);
pub const LINE: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x30);
pub const ACCENT: Color32 = Color32::from_rgb(0xDB, 0x14, 0x2E);
/// Background of the selected mode.
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(0x3A, 0x10, 0x17);
pub const TEXT: Color32 = Color32::from_rgb(0xF3, 0xF2, 0xEF);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xA3, 0xA2, 0x9F);
/// GPU line in the graph, next to the CPU in `ACCENT`.
pub const SERIES_2: Color32 = Color32::from_rgb(0xD0, 0xCE, 0xC8);
pub const OK: Color32 = Color32::from_rgb(0x7F, 0xC9, 0x8F);
pub const WARN: Color32 = Color32::from_rgb(0xF5, 0xB0, 0x3D);
pub const HOT: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x4A);

pub const SIZE_READOUT: f32 = 76.0;
pub const SIZE_FIGURE: f32 = 34.0;
pub const SIZE_TITLE: f32 = 24.0;
pub const SIZE_HEADING: f32 = 16.0;
pub const SIZE_BODY: f32 = 14.0;
pub const SIZE_CAPTION: f32 = 12.5;
pub const RADIUS: u8 = 10;
pub const RADIUS_CONTROL: u8 = 7;
pub const GAP: f32 = 12.0;

/// Bahnschrift, the DIN face that ships with Windows: figures of equal width.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, file) in [
        (FontFamily::Proportional, "SegUIVar.ttf"),
        (FontFamily::Name("heading".into()), "seguisb.ttf"),
        (FontFamily::Name("display".into()), "bahnschrift.ttf"),
        (FontFamily::Name("icons".into()), "SegoeIcons.ttf"),
    ] {
        // The default fonts stay behind it as a fallback for missing files and characters.
        let mut chain = fallback.clone();
        if let Some(font) = windows_font(file) {
            fonts.font_data.insert(file.into(), Arc::new(font));
            chain.insert(0, file.into());
        }
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = BG;
        visuals.window_fill = WELL;
        visuals.window_stroke = Stroke::NONE;
        visuals.extreme_bg_color = WELL;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.5, TEXT);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (widget, fill) in [
            (&mut widgets.inactive, RAISED),
            (&mut widgets.hovered, HOVER),
            (&mut widgets.active, WELL),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.corner_radius = RADIUS_CONTROL.into();
            widget.expansion = 0.0;
        }
        style.animation_time = if animations_enabled() { 0.16 } else { 0.0 };
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 8.0);
        for (text, size) in [
            (TextStyle::Body, SIZE_BODY),
            (TextStyle::Button, SIZE_BODY),
            (TextStyle::Small, SIZE_CAPTION),
        ] {
            style.text_styles.insert(text, FontId::proportional(size));
        }
        style.text_styles.insert(TextStyle::Heading, heading(SIZE_HEADING));
    });
}

/// Read from Windows at run time; no font is shipped with the app.
fn windows_font(file: &str) -> Option<FontData> {
    let windows = std::env::var_os("SystemRoot")?;
    Some(FontData::from_owned(std::fs::read(Path::new(&windows).join("Fonts").join(file)).ok()?))
}

/// The "Animation effects" switch in the accessibility settings of Windows.
fn animations_enabled() -> bool {
    let mut enabled = 1i32;
    let target = (&raw mut enabled).cast();
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, target, 0) };
    enabled != 0
}

/// Colour and word, so the state does not depend on colour alone.
pub fn temperature(temp: u8) -> (Color32, &'static str) {
    match temp {
        0..=74 => (OK, "Normal"),
        75..=89 => (WARN, "Hangat"),
        _ => (HOT, "Panas"),
    }
}

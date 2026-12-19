#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::{App, Hsla, Window, rgb};
use kangpos_core::{HttpMethod, ThemePreference};
#[cfg(test)]
use studio_shell::theme::studio_highlight_theme;
pub use studio_shell::theme::{ArcSpaceTheme, StudioPalette, parse_hex_color};
use studio_shell::theme::{StudioThemeConfig, apply_studio_theme};

pub const KANGPOS_THEME_CONFIG: StudioThemeConfig = StudioThemeConfig {
    mono_font_size: 13.0,
    dark_property_color: "#82AAFF",
    light_property_color: "#1D4ED8",
    dark_theme_name: "KangPos Dark",
    light_theme_name: "KangPos Light",
};

pub fn method_color(method: HttpMethod, is_dark: bool) -> Hsla {
    if is_dark {
        match method {
            HttpMethod::GET => rgb(0x34D399).into(),
            HttpMethod::POST => rgb(0x60A5FA).into(),
            HttpMethod::PUT => rgb(0xFBBF24).into(),
            HttpMethod::PATCH => rgb(0xC084FC).into(),
            HttpMethod::DELETE => rgb(0xF87171).into(),
            HttpMethod::HEAD => rgb(0x38BDF8).into(),
            HttpMethod::OPTIONS => rgb(0x94A3B8).into(),
        }
    } else {
        match method {
            HttpMethod::GET => rgb(0x059669).into(),
            HttpMethod::POST => rgb(0x2563EB).into(),
            HttpMethod::PUT => rgb(0xB45309).into(),
            HttpMethod::PATCH => rgb(0x7C3AED).into(),
            HttpMethod::DELETE => rgb(0xDC2626).into(),
            HttpMethod::HEAD => rgb(0x0284C7).into(),
            HttpMethod::OPTIONS => rgb(0x475569).into(),
        }
    }
}

pub fn status_color(status: u16, palette: StudioPalette, is_dark: bool) -> Hsla {
    match status {
        200..=299 => palette.success,
        300..=399 => {
            if is_dark {
                rgb(0x38BDF8).into()
            } else {
                rgb(0x0284C7).into()
            }
        }
        400..=499 => palette.warning,
        _ => palette.danger,
    }
}

#[cfg(test)]
pub fn kangpos_highlight_theme(mode: ThemePreference) -> Arc<HighlightTheme> {
    studio_highlight_theme(mode, &KANGPOS_THEME_CONFIG)
}

pub fn apply_kangpos_theme(mode: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    apply_studio_theme(mode, &KANGPOS_THEME_CONFIG, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_highlight_themes_deserialize() {
        let dark = kangpos_highlight_theme(ThemePreference::Dark);
        assert_eq!(dark.name, "KangPos Dark");
        let light = kangpos_highlight_theme(ThemePreference::Light);
        assert_eq!(light.name, "KangPos Light");
    }
}

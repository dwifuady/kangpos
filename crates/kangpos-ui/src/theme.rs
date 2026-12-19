use std::sync::Arc;

use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Window, WindowAppearance, hsla, rgb, transparent_black};
use kangpos_core::{HttpMethod, ThemePreference};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudioPalette {
    pub card_bg: Hsla,
    pub card_border: Hsla,
    pub panel_bg: Hsla,
    pub modal_bg: Hsla,
    pub subtle_hover: Hsla,
    pub subtle_fill: Hsla,
    pub tab_active_bg: Hsla,
    pub chip_active_bg: Hsla,
    pub hairline: Hsla,
    pub hairline_subtle: Hsla,
    pub row_alt: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_on: Hsla,
    pub accent_soft: Hsla,
    pub selection: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcSpaceTheme {
    pub is_dark: bool,
    pub frame_bg: Hsla,
    pub frame_bg_solid: Hsla,
    pub url_bar_bg: Hsla,
    pub url_bar_hover: Hsla,
    pub url_bar_border: Hsla,
    pub tab_active_bg: Hsla,
    pub tab_active_border: Hsla,
    pub tab_hover_bg: Hsla,
    pub chrome_divider: Hsla,
    pub chrome_text: Hsla,
    pub chrome_text_secondary: Hsla,
    pub chrome_text_muted: Hsla,
    pub canvas_bg: Hsla,
    pub canvas_surface: Hsla,
    pub canvas_border: Hsla,
    pub dock_active_bg: Hsla,
    pub dock_hover_bg: Hsla,
    pub space_accent: Hsla,
    pub space_accent_soft: Hsla,
    pub palette_bg: Hsla,
    pub palette_surface: Hsla,
    pub palette_border: Hsla,
    pub palette_selected_bg: Hsla,
    pub palette_kbd_bg: Hsla,
}

impl ArcSpaceTheme {
    pub fn for_window(space_hex: &str, mode: ThemePreference, window: &Window) -> Self {
        let os_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let is_dark = StudioPalette::resolve_is_dark(mode, Some(window));
        Self::build(space_hex, is_dark, os_dark == is_dark)
    }

    pub fn build(space_hex: &str, is_dark: bool, native_mica_matches: bool) -> Self {
        let base = parse_hex_color(space_hex);
        let h = base.h;
        let base_s = base.s;

        if is_dark {
            let s_chrome = (base_s * 0.42).clamp(0.18, 0.36);
            let s_recessed = (base_s * 0.32).clamp(0.10, 0.26);
            let s_pill = (base_s * 0.22).clamp(0.08, 0.20);
            let s_accent = base_s.clamp(0.45, 0.85);
            let frame_alpha = if native_mica_matches { 0.86 } else { 0.98 };
            Self {
                is_dark: true,
                frame_bg: hsla(h, s_chrome, 0.145, frame_alpha),
                frame_bg_solid: hsla(h, s_chrome, 0.145, 1.0),
                url_bar_bg: hsla(h, s_recessed, 0.085, 0.56),
                url_bar_hover: hsla(h, s_recessed, 0.10, 0.72),
                url_bar_border: hsla(0.0, 0.0, 1.0, 0.085),
                tab_active_bg: hsla(h, s_pill, 0.90, 0.165),
                tab_active_border: hsla(0.0, 0.0, 1.0, 0.11),
                tab_hover_bg: hsla(0.0, 0.0, 1.0, 0.075),
                chrome_divider: hsla(0.0, 0.0, 1.0, 0.10),
                chrome_text: hsla(h, 0.14, 0.96, 0.97),
                chrome_text_secondary: hsla(h, 0.12, 0.90, 0.74),
                chrome_text_muted: hsla(h, 0.10, 0.84, 0.52),
                canvas_bg: hsla(h, 0.08, 0.105, 1.0),
                canvas_surface: hsla(h, 0.07, 0.132, 1.0),
                canvas_border: hsla(0.0, 0.0, 1.0, 0.095),
                dock_active_bg: hsla(0.0, 0.0, 1.0, 0.16),
                dock_hover_bg: hsla(0.0, 0.0, 1.0, 0.08),
                space_accent: hsla(h, s_accent, 0.66, 1.0),
                space_accent_soft: hsla(h, s_accent, 0.56, 0.18),
                palette_bg: hsla(h, (base_s * 0.18).clamp(0.06, 0.14), 0.135, 0.985),
                palette_surface: hsla(0.0, 0.0, 1.0, 0.055),
                palette_border: hsla(0.0, 0.0, 1.0, 0.13),
                palette_selected_bg: hsla(h, (base_s * 0.50).clamp(0.28, 0.55), 0.52, 0.24),
                palette_kbd_bg: hsla(0.0, 0.0, 1.0, 0.09),
            }
        } else {
            let s_chrome = (base_s * 0.50).clamp(0.24, 0.48);
            let s_recessed = (base_s * 0.30).clamp(0.08, 0.24);
            let s_accent = base_s.clamp(0.50, 0.85);
            let frame_alpha = if native_mica_matches { 0.90 } else { 0.99 };
            Self {
                is_dark: false,
                frame_bg: hsla(h, s_chrome, 0.895, frame_alpha),
                frame_bg_solid: hsla(h, s_chrome, 0.895, 1.0),
                url_bar_bg: hsla(h, s_recessed, 0.22, 0.075),
                url_bar_hover: hsla(h, s_recessed, 0.22, 0.115),
                url_bar_border: hsla(0.0, 0.0, 0.0, 0.07),
                tab_active_bg: hsla(0.0, 0.0, 1.0, 0.93),
                tab_active_border: hsla(0.0, 0.0, 0.0, 0.06),
                tab_hover_bg: hsla(0.0, 0.0, 0.0, 0.055),
                chrome_divider: hsla(0.0, 0.0, 0.0, 0.095),
                chrome_text: hsla(h, 0.22, 0.13, 0.95),
                chrome_text_secondary: hsla(h, 0.18, 0.20, 0.74),
                chrome_text_muted: hsla(h, 0.14, 0.26, 0.54),
                canvas_bg: rgb(0xFFFFFF).into(),
                canvas_surface: rgb(0xF7F8FA).into(),
                canvas_border: hsla(0.0, 0.0, 0.0, 0.095),
                dock_active_bg: hsla(0.0, 0.0, 1.0, 0.88),
                dock_hover_bg: hsla(0.0, 0.0, 0.0, 0.06),
                space_accent: hsla(h, s_accent, 0.40, 1.0),
                space_accent_soft: hsla(h, s_accent, 0.44, 0.13),
                palette_bg: hsla(h, 0.12, 0.985, 0.99),
                palette_surface: hsla(0.0, 0.0, 0.0, 0.04),
                palette_border: hsla(0.0, 0.0, 0.0, 0.11),
                palette_selected_bg: hsla(h, (base_s * 0.55).clamp(0.32, 0.60), 0.50, 0.14),
                palette_kbd_bg: hsla(0.0, 0.0, 0.0, 0.06),
            }
        }
    }
}

impl StudioPalette {
    pub fn resolve_is_dark(mode: ThemePreference, window: Option<&Window>) -> bool {
        match mode {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => window.is_none_or(|w| {
                matches!(
                    w.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                )
            }),
        }
    }

    pub fn for_mode(mode: ThemePreference) -> Self {
        let resolved = match mode {
            ThemePreference::Light => ThemePreference::Light,
            ThemePreference::Dark | ThemePreference::System => ThemePreference::Dark,
        };
        Self::build(resolved)
    }

    pub fn for_window(mode: ThemePreference, window: &Window) -> Self {
        let os_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let effective = match mode {
            ThemePreference::System => {
                if os_dark {
                    ThemePreference::Dark
                } else {
                    ThemePreference::Light
                }
            }
            other => other,
        };
        Self::build(effective)
    }

    fn build(mode: ThemePreference) -> Self {
        match mode {
            ThemePreference::Dark | ThemePreference::System => Self {
                card_bg: hsla(0.0, 0.0, 1.0, 0.052),
                card_border: hsla(0.0, 0.0, 1.0, 0.085),
                panel_bg: hsla(0.0, 0.0, 0.08, 0.34),
                modal_bg: rgb(0x28282B).into(),
                subtle_hover: hsla(0.0, 0.0, 1.0, 0.065),
                subtle_fill: hsla(0.0, 0.0, 1.0, 0.085),
                tab_active_bg: hsla(162.0 / 360.0, 0.50, 0.62, 0.16),
                chip_active_bg: hsla(0.0, 0.0, 1.0, 0.14),
                hairline: hsla(0.0, 0.0, 1.0, 0.085),
                hairline_subtle: hsla(0.0, 0.0, 1.0, 0.055),
                row_alt: hsla(0.0, 0.0, 1.0, 0.024),
                text_primary: rgb(0xF5F5F7).into(),
                text_secondary: hsla(0.0, 0.0, 1.0, 0.76),
                text_muted: hsla(0.0, 0.0, 1.0, 0.48),
                accent: rgb(0x2FD3A0).into(),
                accent_hover: rgb(0x45DFB0).into(),
                accent_on: rgb(0x04231A).into(),
                accent_soft: hsla(161.0 / 360.0, 0.80, 0.51, 0.16),
                selection: hsla(161.0 / 360.0, 0.75, 0.55, 0.25),
                success: rgb(0x22C55E).into(),
                warning: rgb(0xFBBF24).into(),
                danger: rgb(0xF87171).into(),
            },
            ThemePreference::Light => Self {
                card_bg: hsla(0.0, 0.0, 1.0, 0.72),
                card_border: hsla(0.0, 0.0, 0.0, 0.08),
                panel_bg: hsla(0.0, 0.0, 1.0, 0.48),
                modal_bg: rgb(0xF9F9FB).into(),
                subtle_hover: hsla(0.0, 0.0, 0.0, 0.045),
                subtle_fill: hsla(0.0, 0.0, 0.0, 0.06),
                tab_active_bg: hsla(162.0 / 360.0, 0.45, 0.50, 0.11),
                chip_active_bg: hsla(0.0, 0.0, 1.0, 0.85),
                hairline: hsla(0.0, 0.0, 0.0, 0.09),
                hairline_subtle: hsla(0.0, 0.0, 0.0, 0.055),
                row_alt: hsla(0.0, 0.0, 0.0, 0.022),
                text_primary: rgb(0x1A1A1A).into(),
                text_secondary: hsla(0.0, 0.0, 0.0, 0.72),
                text_muted: hsla(0.0, 0.0, 0.0, 0.48),
                accent: rgb(0x047857).into(),
                accent_hover: rgb(0x05805E).into(),
                accent_on: rgb(0xFFFFFF).into(),
                accent_soft: hsla(163.0 / 360.0, 0.93, 0.24, 0.12),
                selection: hsla(163.0 / 360.0, 0.85, 0.30, 0.20),
                success: rgb(0x15803D).into(),
                warning: rgb(0xB45309).into(),
                danger: rgb(0xDC2626).into(),
            },
        }
    }
}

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

const KANGPOS_DARK_HIGHLIGHT_JSON: &str = r##"{
    "name": "KangPos Dark",
    "appearance": "dark",
    "style": {
        "editor.background": "#00000000",
        "editor.gutter.background": "#FFFFFF05",
        "editor.foreground": "#F5F5F7",
        "editor.active_line.background": "#FFFFFF0A",
        "editor.line_number": "#7A7E8C",
        "editor.active_line_number": "#D8DBE4",
        "editor.invisible": "#FFFFFF24",
        "syntax": {
            "keyword": { "color": "#C792EA", "font_weight": 500 },
            "function": { "color": "#82AAFF" },
            "string": { "color": "#A5D6A7" },
            "string.escape": { "color": "#C3E88D" },
            "string.special": { "color": "#A5D6A7" },
            "number": { "color": "#F78C6C" },
            "boolean": { "color": "#F78C6C" },
            "constant": { "color": "#F78C6C" },
            "comment": { "color": "#8C93A6", "font_style": "italic" },
            "comment.doc": { "color": "#8C93A6", "font_style": "italic" },
            "type": { "color": "#FFCB6B" },
            "variable": { "color": "#F5F5F7" },
            "variable.special": { "color": "#FFCB6B" },
            "property": { "color": "#82AAFF" },
            "attribute": { "color": "#FFCB6B" },
            "operator": { "color": "#9CA3B8" },
            "punctuation": { "color": "#9BA2B8" },
            "punctuation.bracket": { "color": "#B0B6C8" },
            "punctuation.delimiter": { "color": "#9BA2B8" }
        }
    }
}"##;

const KANGPOS_LIGHT_HIGHLIGHT_JSON: &str = r##"{
    "name": "KangPos Light",
    "appearance": "light",
    "style": {
        "editor.background": "#00000000",
        "editor.gutter.background": "#00000005",
        "editor.foreground": "#1A1A1A",
        "editor.active_line.background": "#00000008",
        "editor.line_number": "#8C93A0",
        "editor.active_line_number": "#374151",
        "editor.invisible": "#0000001E",
        "syntax": {
            "keyword": { "color": "#7C3AED", "font_weight": 500 },
            "function": { "color": "#1D4ED8" },
            "string": { "color": "#047857" },
            "string.escape": { "color": "#059669" },
            "string.special": { "color": "#047857" },
            "number": { "color": "#B45309" },
            "boolean": { "color": "#B45309" },
            "constant": { "color": "#B45309" },
            "comment": { "color": "#6B7280", "font_style": "italic" },
            "comment.doc": { "color": "#6B7280", "font_style": "italic" },
            "type": { "color": "#92400E" },
            "variable": { "color": "#1A1A1A" },
            "variable.special": { "color": "#92400E" },
            "property": { "color": "#1D4ED8" },
            "attribute": { "color": "#92400E" },
            "operator": { "color": "#4B5563" },
            "punctuation": { "color": "#6B7280" },
            "punctuation.bracket": { "color": "#4B5563" },
            "punctuation.delimiter": { "color": "#6B7280" }
        }
    }
}"##;

pub fn kangpos_highlight_theme(mode: ThemePreference) -> Arc<HighlightTheme> {
    let json = match mode {
        ThemePreference::Dark | ThemePreference::System => KANGPOS_DARK_HIGHLIGHT_JSON,
        ThemePreference::Light => KANGPOS_LIGHT_HIGHLIGHT_JSON,
    };
    Arc::new(
        serde_json::from_str::<HighlightTheme>(json)
            .expect("embedded KangPos HighlightTheme JSON must be valid"),
    )
}

pub fn apply_kangpos_theme(mode: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    let is_dark = StudioPalette::resolve_is_dark(mode, window.as_deref());
    let resolved = if is_dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    };
    let gpui_mode = if is_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(gpui_mode, window, cx);

    let p = StudioPalette::for_mode(resolved);
    let highlight = kangpos_highlight_theme(resolved);

    Theme::update(cx, |theme| {
        theme.colors.background = p.modal_bg;
        theme.colors.foreground = p.text_primary;
        theme.colors.border = p.hairline;
        theme.colors.window_border = p.hairline;
        theme.colors.input = p.card_border;
        theme.colors.ring = p.accent;
        theme.colors.caret = p.accent;
        theme.colors.selection = p.selection;

        theme.colors.sidebar = transparent_black();
        theme.colors.sidebar_border = p.hairline;
        theme.colors.sidebar_foreground = p.text_primary;

        theme.colors.title_bar = transparent_black();
        theme.colors.title_bar_border = transparent_black();
        theme.colors.status_bar = transparent_black();
        theme.colors.status_bar_border = p.hairline_subtle;

        theme.colors.muted = p.subtle_fill;
        theme.colors.muted_foreground = p.text_muted;
        theme.colors.secondary = p.subtle_fill;
        theme.colors.secondary_foreground = p.text_primary;
        theme.colors.secondary_hover = p.subtle_hover;
        theme.colors.secondary_active = p.chip_active_bg;

        theme.colors.popover = p.modal_bg;
        theme.colors.popover_foreground = p.text_primary;

        theme.colors.primary = p.accent;
        theme.colors.primary_hover = p.accent_hover;
        theme.colors.primary_active = p.accent;
        theme.colors.primary_foreground = p.accent_on;
        theme.colors.button_primary = p.accent;
        theme.colors.button_primary_hover = p.accent_hover;
        theme.colors.button_primary_active = p.accent;
        theme.colors.button_primary_foreground = p.accent_on;

        theme.colors.danger = p.danger;
        theme.colors.button_danger = p.danger;
        theme.colors.button_danger_foreground = rgb(0xFFFFFF).into();
        theme.colors.success = p.success;
        theme.colors.warning = p.warning;

        theme.colors.list = transparent_black();
        theme.colors.list_hover = p.subtle_hover;
        theme.colors.list_active = p.accent_soft;
        theme.colors.list_active_border = p.accent;

        theme.colors.scrollbar = transparent_black();
        theme.colors.scrollbar_thumb = if is_dark {
            hsla(0.0, 0.0, 1.0, 0.18)
        } else {
            hsla(0.0, 0.0, 0.0, 0.18)
        };
        theme.colors.scrollbar_thumb_hover = if is_dark {
            hsla(0.0, 0.0, 1.0, 0.30)
        } else {
            hsla(0.0, 0.0, 0.0, 0.30)
        };

        theme.highlight_theme = highlight;
        theme.font_family = "Segoe UI Variable".into();
        theme.mono_font_family = "Cascadia Mono".into();
        theme.mono_font_size = gpui_kit::px(13.0);
    });
    cx.refresh_windows();
}

pub fn parse_hex_color(hex: &str) -> Hsla {
    let trimmed = hex.trim().trim_start_matches('#');
    if let Ok(value) = u32::from_str_radix(trimmed, 16) {
        rgb(value).into()
    } else {
        rgb(0x6366F1).into()
    }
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

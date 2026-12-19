use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, RenderImage, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, SvgRenderer, div, img, px, rgb,
};
use kangpos_core::http::{HttpResponse, ImageKind};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

const ZOOM_STEPS: &[f32] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
/// GPUI's `SvgRenderer` multiplies `ScaleFactor(1.0)` by `SMOOTH_SVG_SCALE_FACTOR` (2.0).
const GPUI_SVG_RASTER_SCALE: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageBackdrop {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageViewMode {
    #[default]
    Preview,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ImageZoom {
    #[default]
    Fit,
    Scale(f32),
}

#[derive(Clone)]
pub struct DecodedImage {
    pub render_image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub frame_count: usize,
}

pub struct ImageViewerState {
    pub generation: u64,
    pub kind: ImageKind,
    pub content_type: String,
    pub raw_bytes: Arc<Vec<u8>>,
    pub suggested_filename: String,
    pub decoded: Option<DecodedImage>,
    pub zoom: ImageZoom,
    pub backdrop: ImageBackdrop,
    pub view_mode: ImageViewMode,
    pub is_loading: bool,
    pub error: Option<String>,
    pub truncated_in_storage: bool,
}

impl ImageViewerState {
    pub fn new(
        generation: u64,
        kind: ImageKind,
        content_type: String,
        raw_bytes: Vec<u8>,
        suggested_filename: String,
        truncated_in_storage: bool,
    ) -> Self {
        Self {
            generation,
            kind,
            content_type,
            raw_bytes: Arc::new(raw_bytes),
            suggested_filename,
            decoded: None,
            zoom: ImageZoom::Fit,
            backdrop: ImageBackdrop::Auto,
            view_mode: ImageViewMode::Preview,
            is_loading: true,
            error: None,
            truncated_in_storage,
        }
    }

    pub fn zoom_in(&mut self) {
        let current = match self.zoom {
            ImageZoom::Fit => 1.0,
            ImageZoom::Scale(s) => s,
        };
        let next = ZOOM_STEPS
            .iter()
            .copied()
            .find(|&step| step > current + 0.001)
            .unwrap_or(*ZOOM_STEPS.last().unwrap());
        self.zoom = ImageZoom::Scale(next);
    }

    pub fn zoom_out(&mut self) {
        let current = match self.zoom {
            ImageZoom::Fit => 1.0,
            ImageZoom::Scale(s) => s,
        };
        let prev = ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&step| step < current - 0.001)
            .unwrap_or(ZOOM_STEPS[0]);
        self.zoom = ImageZoom::Scale(prev);
    }

    pub fn set_fit(&mut self) {
        self.zoom = ImageZoom::Fit;
    }

    pub fn set_actual_size(&mut self) {
        self.zoom = ImageZoom::Scale(1.0);
    }

    pub fn gpui_format(&self) -> Option<ImageFormat> {
        image_kind_to_gpui(self.kind)
    }
}

pub fn image_kind_to_gpui(kind: ImageKind) -> Option<ImageFormat> {
    match kind {
        ImageKind::Png => Some(ImageFormat::Png),
        ImageKind::Jpeg => Some(ImageFormat::Jpeg),
        ImageKind::Webp => Some(ImageFormat::Webp),
        ImageKind::Gif => Some(ImageFormat::Gif),
        ImageKind::Svg => Some(ImageFormat::Svg),
        ImageKind::Bmp => Some(ImageFormat::Bmp),
        ImageKind::Tiff => Some(ImageFormat::Tiff),
        ImageKind::Ico => Some(ImageFormat::Ico),
        ImageKind::Pnm => Some(ImageFormat::Pnm),
        ImageKind::Other => None,
    }
}

/// Suggest a clean image filename from `Content-Disposition` or the final URL.
pub fn suggest_image_filename(resp: &HttpResponse, kind: ImageKind) -> String {
    let ext = kind.extension();
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("content-disposition")
            && let Some(name) = parse_disposition_filename(v)
        {
            return sanitize_image_filename(&name, ext);
        }
    }
    if let Some(last) = resp
        .final_url
        .split(['?', '#'])
        .next()
        .and_then(|base| base.rsplit('/').next())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(':'))
    {
        return sanitize_image_filename(last, ext);
    }
    format!("response.{ext}")
}

fn parse_disposition_filename(header: &str) -> Option<String> {
    for part in header.split(';') {
        let trimmed = part.trim();
        let rest = trimmed
            .strip_prefix("filename=")
            .or_else(|| trimmed.strip_prefix("FILENAME="));
        if let Some(raw) = rest {
            let unquoted = raw.trim().trim_matches('"').trim_matches('\'').trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn sanitize_image_filename(raw: &str, default_ext: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return format!("response.{default_ext}");
    }
    let has_known_ext = cleaned
        .rsplit_once('.')
        .map(|(_, e)| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "webp"
                    | "gif"
                    | "svg"
                    | "bmp"
                    | "tif"
                    | "tiff"
                    | "ico"
                    | "pnm"
                    | "pbm"
                    | "pgm"
                    | "ppm"
                    | "avif"
                    | "heic"
                    | "heif"
            )
        })
        .unwrap_or(false);
    if has_known_ext {
        cleaned.to_string()
    } else {
        format!("{cleaned}.{default_ext}")
    }
}

/// Decode raw image bytes into a GPUI `RenderImage` on a background thread.
pub fn decode_image_bytes(
    kind: ImageKind,
    content_type: &str,
    bytes: Arc<Vec<u8>>,
    svg_renderer: SvgRenderer,
) -> Result<DecodedImage, String> {
    let Some(format) = image_kind_to_gpui(kind) else {
        return Err(format!(
            "Format `{content_type}` cannot be previewed natively — use Open or Save Image."
        ));
    };
    if bytes.is_empty() {
        return Err("Image response body is empty.".to_string());
    }

    let image = Image::from_bytes(format, bytes.as_slice().to_vec());
    let render_image = image
        .to_image_data(svg_renderer)
        .map_err(|e| format!("Could not decode {} image: {e}", kind.label()))?;

    let raw_size = render_image.size(0);
    let (width, height) = if kind.is_svg() {
        (
            ((raw_size.width.0 as f32) / GPUI_SVG_RASTER_SCALE)
                .round()
                .max(1.0) as u32,
            ((raw_size.height.0 as f32) / GPUI_SVG_RASTER_SCALE)
                .round()
                .max(1.0) as u32,
        )
    } else {
        (
            raw_size.width.0.max(1) as u32,
            raw_size.height.0.max(1) as u32,
        )
    };
    let frame_count = render_image.frame_count().max(1);

    Ok(DecodedImage {
        render_image,
        width,
        height,
        frame_count,
    })
}

pub fn render_image_viewer(
    state: &ImageViewerState,
    response_editor: &Entity<EditorState>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let is_svg = state.kind.is_svg();
    let is_preview = !is_svg || state.view_mode == ImageViewMode::Preview;
    let badge_text = match state.decoded.as_ref() {
        Some(d) if d.frame_count > 1 => format!(
            "{} · {} × {} · {}f",
            state.kind.label(),
            d.width,
            d.height,
            d.frame_count
        ),
        Some(d) => format!("{} · {} × {}", state.kind.label(), d.width, d.height),
        None if !state.kind.is_previewable() => state.content_type.clone(),
        None => state.kind.label().to_string(),
    };
    let zoom_label = match state.zoom {
        ImageZoom::Fit => "100%".to_string(),
        ImageZoom::Scale(s) => format!("{}%", (s * 100.0).round() as u32),
    };
    let is_fit = matches!(state.zoom, ImageZoom::Fit);
    let has_decoded = state.decoded.is_some();

    v_flex()
        .size_full()
        .overflow_hidden()
        // --- Image toolbar ---
        .child(
            h_flex()
                .h(px(34.0))
                .px(px(10.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .bg(arc.canvas_surface)
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(arc.space_accent_soft)
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(arc.space_accent)
                                .child(badge_text),
                        )
                        .when(is_svg, |row| {
                            row.child(
                                h_flex()
                                    .p(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(palette.subtle_fill)
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .id("img-mode-preview")
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded(px(4.5))
                                            .text_size(px(10.5))
                                            .cursor_pointer()
                                            .when(is_preview, |d| {
                                                d.bg(arc.canvas_bg)
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_primary)
                                            })
                                            .when(!is_preview, |d| d.text_color(palette.text_muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.image_set_view_mode(
                                                    ImageViewMode::Preview,
                                                    cx,
                                                );
                                            }))
                                            .child("Preview"),
                                    )
                                    .child(
                                        div()
                                            .id("img-mode-source")
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded(px(4.5))
                                            .text_size(px(10.5))
                                            .cursor_pointer()
                                            .when(!is_preview, |d| {
                                                d.bg(arc.canvas_bg)
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_primary)
                                            })
                                            .when(is_preview, |d| d.text_color(palette.text_muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.image_set_view_mode(ImageViewMode::Source, cx);
                                            }))
                                            .child("Source"),
                                    ),
                            )
                        })
                        .when(is_preview && has_decoded, |row| {
                            let backdrop_btn =
                                |id: &'static str,
                                 label: &'static str,
                                 mode: ImageBackdrop,
                                 cx: &mut Context<KangPosView>| {
                                    let active = state.backdrop == mode;
                                    div()
                                        .id(id)
                                        .px(px(6.5))
                                        .py(px(1.5))
                                        .rounded(px(4.5))
                                        .text_size(px(10.5))
                                        .cursor_pointer()
                                        .when(active, |d| {
                                            d.bg(arc.canvas_bg)
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(palette.text_primary)
                                        })
                                        .when(!active, |d| d.text_color(palette.text_muted))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.image_set_backdrop(mode, cx);
                                        }))
                                        .child(label)
                                };
                            row.child(
                                h_flex()
                                    .p(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(palette.subtle_fill)
                                    .gap(px(2.0))
                                    .child(backdrop_btn(
                                        "img-bg-auto",
                                        "Auto",
                                        ImageBackdrop::Auto,
                                        cx,
                                    ))
                                    .child(backdrop_btn(
                                        "img-bg-light",
                                        "Light",
                                        ImageBackdrop::Light,
                                        cx,
                                    ))
                                    .child(backdrop_btn(
                                        "img-bg-dark",
                                        "Dark",
                                        ImageBackdrop::Dark,
                                        cx,
                                    )),
                            )
                        }),
                )
                .when(is_preview && has_decoded, |row| {
                    row.child(
                        h_flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("img-zoom-fit")
                                    .h(px(24.0))
                                    .px(px(7.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .when(is_fit, |d| {
                                        d.bg(arc.space_accent_soft)
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(arc.space_accent)
                                    })
                                    .when(!is_fit, |d| {
                                        d.text_color(palette.text_secondary)
                                            .hover(|s| s.bg(palette.subtle_hover))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.image_zoom_fit(cx);
                                    }))
                                    .child("Fit"),
                            )
                            .child(
                                div()
                                    .id("img-zoom-out")
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(palette.text_secondary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.image_zoom_out(cx);
                                    }))
                                    .child("−"),
                            )
                            .child(
                                div()
                                    .id("img-zoom-actual")
                                    .h(px(24.0))
                                    .px(px(6.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .font_family(mono_font.clone())
                                    .text_size(px(11.0))
                                    .text_color(if is_fit {
                                        palette.text_muted
                                    } else {
                                        palette.text_primary
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.image_zoom_actual(cx);
                                    }))
                                    .child(zoom_label),
                            )
                            .child(
                                div()
                                    .id("img-zoom-in")
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(palette.text_secondary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.image_zoom_in(cx);
                                    }))
                                    .child("+"),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(4.0))
                        .when(state.kind.is_previewable(), |row| {
                            row.child(
                                h_flex()
                                    .id("img-copy-clipboard")
                                    .h(px(24.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.image_copy_to_clipboard(cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Copy)
                                            .size(px(11.5))
                                            .text_color(palette.text_secondary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(palette.text_secondary)
                                            .child("Copy"),
                                    ),
                            )
                        })
                        .child(
                            h_flex()
                                .id("img-open-external")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .items_center()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.image_open_externally(cx);
                                }))
                                .child(
                                    Icon::new(IconName::SquareArrowOutUpRight)
                                        .size(px(11.5))
                                        .text_color(palette.text_secondary),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(palette.text_secondary)
                                        .child("Open"),
                                ),
                        )
                        .child(
                            h_flex()
                                .id("img-save-file")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(palette.subtle_fill)
                                .hover(|s| s.bg(palette.subtle_hover))
                                .items_center()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.image_save_to_disk(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::CircleArrowDown)
                                        .size(px(11.5))
                                        .text_color(palette.accent),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_primary)
                                        .child("Save Image"),
                                ),
                        ),
                ),
        )
        // --- Image canvas (or SVG XML editor when in Source mode) ---
        .child(if !is_preview {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    Editor::new(response_editor)
                        .appearance(false)
                        .bordered(false)
                        .h_full(),
                )
                .into_any_element()
        } else {
            render_image_canvas(state, arc, palette)
        })
        .into_any_element()
}

fn render_image_canvas(
    state: &ImageViewerState,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
) -> AnyElement {
    if state.truncated_in_storage && state.error.is_some() {
        return v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .gap(px(6.0))
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(20.0))
                    .text_color(palette.warning),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .child("Saved image response was truncated in storage"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("Re-send the request to preview the full image."),
            )
            .into_any_element();
    }

    if let Some(err) = &state.error {
        return v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .gap(px(6.0))
            .child(Icon::new(IconName::CircleAlert).size(px(20.0)).text_color(
                if state.kind.is_previewable() {
                    palette.danger
                } else {
                    palette.warning
                },
            ))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .child(if state.kind.is_previewable() {
                        "Unable to preview image"
                    } else {
                        "Image preview not supported"
                    }),
            )
            .child(
                div()
                    .max_w(px(460.0))
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child(err.clone()),
            )
            .into_any_element();
    }

    if state.is_loading {
        return v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(Spinner::new())
            .child(
                div()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("Decoding image…"),
            )
            .into_any_element();
    }

    let Some(decoded) = state.decoded.as_ref() else {
        return div().flex_1().into_any_element();
    };

    let stage_bg = match state.backdrop {
        ImageBackdrop::Auto => arc.canvas_bg,
        ImageBackdrop::Light => rgb(0xFFFFFF).into(),
        ImageBackdrop::Dark => rgb(0x14161A).into(),
    };

    match state.zoom {
        ImageZoom::Fit => div()
            .id("img-canvas-fit")
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(stage_bg)
            .p(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                img(decoded.render_image.clone())
                    .id(("resp-img-fit", state.generation))
                    .size_full()
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::ScaleDown),
            )
            .into_any_element(),
        ImageZoom::Scale(scale) => {
            let w = (decoded.width as f32 * scale).max(1.0);
            let h = (decoded.height as f32 * scale).max(1.0);
            div()
                .id("img-canvas-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(stage_bg)
                .overflow_scroll()
                .p(px(16.0))
                .child(
                    v_flex().w_full().items_center().child(
                        div()
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .overflow_hidden()
                            .child(
                                img(decoded.render_image.clone())
                                    .id(("resp-img-zoom", state.generation))
                                    .w(px(w))
                                    .h(px(h)),
                            ),
                    ),
                )
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_response(content_type: &str, url: &str, disposition: Option<&str>) -> HttpResponse {
        let mut headers = Vec::new();
        if let Some(d) = disposition {
            headers.push(("content-disposition".into(), d.into()));
        }
        HttpResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: "HTTP/1.1".into(),
            headers,
            body: None,
            body_base64: None,
            content_type: Some(content_type.into()),
            size_bytes: 0,
            duration_ms: 8,
            truncated: false,
            final_url: url.into(),
        }
    }

    #[test]
    fn suggests_image_filename_from_disposition_or_url() {
        let with_disp = sample_response(
            "image/png",
            "https://api.example.com/v1/file",
            Some("inline; filename=\"logo.png\""),
        );
        assert_eq!(
            suggest_image_filename(&with_disp, ImageKind::Png),
            "logo.png"
        );

        let from_url_with_ext = sample_response(
            "image/webp",
            "https://cdn.example.com/assets/hero.webp?v=2",
            None,
        );
        assert_eq!(
            suggest_image_filename(&from_url_with_ext, ImageKind::Webp),
            "hero.webp"
        );

        let from_url_no_ext = sample_response(
            "image/jpeg",
            "https://api.example.com/users/42/avatar",
            None,
        );
        assert_eq!(
            suggest_image_filename(&from_url_no_ext, ImageKind::Jpeg),
            "avatar.jpg"
        );

        let bare_root = sample_response("image/svg+xml", "https://example.com/", None);
        assert_eq!(
            suggest_image_filename(&bare_root, ImageKind::Svg),
            "response.svg"
        );
    }

    #[test]
    fn zoom_steps_advance_and_clamp() {
        let mut state = ImageViewerState::new(
            1,
            ImageKind::Png,
            "image/png".into(),
            Vec::new(),
            "test.png".into(),
            false,
        );
        assert_eq!(state.zoom, ImageZoom::Fit);
        state.zoom_in();
        assert_eq!(state.zoom, ImageZoom::Scale(1.25));
        state.zoom_out();
        assert_eq!(state.zoom, ImageZoom::Scale(1.0));
        state.zoom_out();
        assert_eq!(state.zoom, ImageZoom::Scale(0.75));
        state.set_fit();
        assert_eq!(state.zoom, ImageZoom::Fit);
    }

    #[test]
    fn decodes_png_and_svg_assets_with_expected_dimensions() {
        let renderer = SvgRenderer::new(Arc::new(gpui_kit::assets::AllAssets));

        let png = include_bytes!("../assets/app_icon.png").to_vec();
        let decoded_png =
            decode_image_bytes(ImageKind::Png, "image/png", Arc::new(png), renderer.clone())
                .unwrap();
        assert_eq!(decoded_png.width, 88);
        assert_eq!(decoded_png.height, 88);
        assert_eq!(decoded_png.frame_count, 1);

        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60" viewBox="0 0 120 60"><rect width="120" height="60" fill="#DF571C"/></svg>"##.to_vec();
        let decoded_svg =
            decode_image_bytes(ImageKind::Svg, "image/svg+xml", Arc::new(svg), renderer).unwrap();
        assert_eq!(decoded_svg.width, 120);
        assert_eq!(decoded_svg.height, 60);
        assert_eq!(decoded_svg.frame_count, 1);
    }
}

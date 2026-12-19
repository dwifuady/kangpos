use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div, img, px, rgb,
};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use kangpos_core::http::HttpResponse;

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

pub const MAX_CONTINUOUS_PAGES: usize = 20;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const ZOOM_STEP: f32 = 0.25;
const TARGET_RASTER_SCALE: f32 = 2.0;
const MAX_RASTER_DIM_PX: f32 = 2200.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfPageMode {
    #[default]
    All,
    Single,
}

#[derive(Clone)]
pub struct RenderedPdfPage {
    pub index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub image: Arc<Image>,
}

pub struct RenderedPdfPageData {
    pub index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub png_bytes: Vec<u8>,
}

impl RenderedPdfPageData {
    pub fn into_rendered(self) -> RenderedPdfPage {
        RenderedPdfPage {
            index: self.index,
            width_pt: self.width_pt,
            height_pt: self.height_pt,
            image: Arc::new(Image::from_bytes(ImageFormat::Png, self.png_bytes)),
        }
    }
}

pub struct PdfViewerState {
    pub generation: u64,
    pub raw_bytes: Arc<Vec<u8>>,
    pub suggested_filename: String,
    pub page_count: usize,
    pub current_page: usize,
    pub mode: PdfPageMode,
    pub zoom: f32,
    pub pages: HashMap<usize, RenderedPdfPage>,
    pub rendering_pages: HashSet<usize>,
    pub is_loading: bool,
    pub error: Option<String>,
    pub truncated_in_storage: bool,
}

impl PdfViewerState {
    pub fn new(
        generation: u64,
        raw_bytes: Vec<u8>,
        suggested_filename: String,
        truncated_in_storage: bool,
    ) -> Self {
        Self {
            generation,
            raw_bytes: Arc::new(raw_bytes),
            suggested_filename,
            page_count: 0,
            current_page: 0,
            mode: PdfPageMode::All,
            zoom: 1.0,
            pages: HashMap::new(),
            rendering_pages: HashSet::new(),
            is_loading: true,
            error: None,
            truncated_in_storage,
        }
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom + ZOOM_STEP).min(MAX_ZOOM);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom - ZOOM_STEP).max(MIN_ZOOM);
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.0;
    }

    pub fn pages_to_display(&self) -> Vec<usize> {
        if self.page_count == 0 {
            return Vec::new();
        }
        match self.mode {
            PdfPageMode::All => (0..self.page_count.min(MAX_CONTINUOUS_PAGES)).collect(),
            PdfPageMode::Single => vec![self.current_page.min(self.page_count - 1)],
        }
    }
}

/// Suggest a clean `.pdf` filename from `Content-Disposition` or the final URL.
pub fn suggest_pdf_filename(resp: &HttpResponse) -> String {
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("content-disposition")
            && let Some(name) = parse_disposition_filename(v)
        {
            return ensure_pdf_extension(&name);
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
        return ensure_pdf_extension(last);
    }
    "response.pdf".to_string()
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

fn ensure_pdf_extension(raw: &str) -> String {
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
        return "response.pdf".to_string();
    }
    if cleaned.to_ascii_lowercase().ends_with(".pdf") {
        cleaned.to_string()
    } else {
        format!("{cleaned}.pdf")
    }
}

/// Parse a PDF document and rasterize the requested 0-based page indices to PNGs.
/// If `indices` is `None`, renders up to `MAX_CONTINUOUS_PAGES` (or only page 0 if
/// the document exceeds `MAX_CONTINUOUS_PAGES`).
pub fn parse_and_render_pdf(
    bytes: Arc<Vec<u8>>,
    indices: Option<Vec<usize>>,
) -> Result<(usize, Vec<RenderedPdfPageData>), String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("Could not parse PDF document: {e:?}"))?;
    let pages = pdf.pages();
    let page_count = pages.len();
    if page_count == 0 {
        return Err("PDF document contains no pages.".to_string());
    }

    let targets: Vec<usize> = match indices {
        Some(list) => list.into_iter().filter(|&i| i < page_count).collect(),
        None => {
            if page_count <= MAX_CONTINUOUS_PAGES {
                (0..page_count).collect()
            } else {
                vec![0]
            }
        }
    };

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();

    let mut out = Vec::with_capacity(targets.len());
    for idx in targets {
        let page = &pages[idx];
        let (width_pt, height_pt) = page.render_dimensions();
        let width_pt = width_pt.max(1.0);
        let height_pt = height_pt.max(1.0);
        let max_dim = width_pt.max(height_pt);
        let scale = (MAX_RASTER_DIM_PX / max_dim).clamp(0.5, TARGET_RASTER_SCALE);

        let pixmap = render(
            page,
            &cache,
            &interpreter_settings,
            &render_settings,
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let png_bytes = pixmap
            .into_png()
            .map_err(|e| format!("Failed to encode PDF page {}: {e}", idx + 1))?;
        out.push(RenderedPdfPageData {
            index: idx,
            width_pt,
            height_pt,
            png_bytes,
        });
    }

    Ok((page_count, out))
}

pub fn render_pdf_viewer(
    state: &PdfViewerState,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let zoom_pct = (state.zoom * 100.0).round() as u32;
    let page_count = state.page_count;
    let current_page = state.current_page;
    let can_all = page_count > 1 && page_count <= MAX_CONTINUOUS_PAGES;
    let show_nav = page_count > 1 && state.mode == PdfPageMode::Single;

    v_flex()
        .size_full()
        .overflow_hidden()
        // --- PDF toolbar ---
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
                                .text_size(px(10.5))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(arc.space_accent)
                                .child(if page_count == 0 {
                                    "PDF".to_string()
                                } else if page_count == 1 {
                                    "PDF · 1 page".to_string()
                                } else {
                                    format!("PDF · {page_count} pages")
                                }),
                        )
                        .when(show_nav, |row| {
                            let can_prev = current_page > 0;
                            let can_next = current_page + 1 < page_count;
                            row.child(
                                h_flex()
                                    .items_center()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .id("pdf-page-prev")
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(can_prev, |d| {
                                                d.cursor_pointer()
                                                    .hover(|s| s.bg(palette.subtle_hover))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.pdf_prev_page(cx);
                                                    }))
                                            })
                                            .when(!can_prev, |d| d.opacity(0.35))
                                            .child(
                                                Icon::new(IconName::ChevronLeft)
                                                    .size(px(12.5))
                                                    .text_color(palette.text_secondary),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .font_family(mono_font.clone())
                                            .text_size(px(11.0))
                                            .text_color(palette.text_primary)
                                            .child(format!(
                                                "{} / {}",
                                                current_page + 1,
                                                page_count
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("pdf-page-next")
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(can_next, |d| {
                                                d.cursor_pointer()
                                                    .hover(|s| s.bg(palette.subtle_hover))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.pdf_next_page(cx);
                                                    }))
                                            })
                                            .when(!can_next, |d| d.opacity(0.35))
                                            .child(
                                                Icon::new(IconName::ChevronRight)
                                                    .size(px(12.5))
                                                    .text_color(palette.text_secondary),
                                            ),
                                    ),
                            )
                        })
                        .when(can_all, |row| {
                            let is_all = state.mode == PdfPageMode::All;
                            row.child(
                                h_flex()
                                    .p(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(palette.subtle_fill)
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .id("pdf-mode-all")
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded(px(4.5))
                                            .text_size(px(10.5))
                                            .cursor_pointer()
                                            .when(is_all, |d| {
                                                d.bg(arc.canvas_bg)
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_primary)
                                            })
                                            .when(!is_all, |d| d.text_color(palette.text_muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pdf_set_mode(PdfPageMode::All, cx);
                                            }))
                                            .child("All"),
                                    )
                                    .child(
                                        div()
                                            .id("pdf-mode-single")
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded(px(4.5))
                                            .text_size(px(10.5))
                                            .cursor_pointer()
                                            .when(!is_all, |d| {
                                                d.bg(arc.canvas_bg)
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_primary)
                                            })
                                            .when(is_all, |d| d.text_color(palette.text_muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pdf_set_mode(PdfPageMode::Single, cx);
                                            }))
                                            .child("Single"),
                                    ),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("pdf-zoom-out")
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
                                    this.pdf_zoom_out(cx);
                                }))
                                .child("−"),
                        )
                        .child(
                            div()
                                .id("pdf-zoom-reset")
                                .h(px(24.0))
                                .px(px(6.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .font_family(mono_font.clone())
                                .text_size(px(11.0))
                                .text_color(palette.text_primary)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pdf_reset_zoom(cx);
                                }))
                                .child(format!("{zoom_pct}%")),
                        )
                        .child(
                            div()
                                .id("pdf-zoom-in")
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
                                    this.pdf_zoom_in(cx);
                                }))
                                .child("+"),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            h_flex()
                                .id("pdf-open-external")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .items_center()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pdf_open_externally(cx);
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
                                .id("pdf-save-file")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(palette.subtle_fill)
                                .hover(|s| s.bg(palette.subtle_hover))
                                .items_center()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.pdf_save_to_disk(window, cx);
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
                                        .child("Save PDF"),
                                ),
                        ),
                ),
        )
        // --- PDF document canvas ---
        .child(render_pdf_canvas(state, arc, palette))
        .into_any_element()
}

fn render_pdf_canvas(
    state: &PdfViewerState,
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
                    .child("Saved PDF response was truncated in storage"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("Re-send the request to render the full PDF document."),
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
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(20.0))
                    .text_color(palette.danger),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .child("Unable to render PDF"),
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

    if state.is_loading && state.pages.is_empty() {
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
                    .child("Rendering PDF…"),
            )
            .into_any_element();
    }

    let indices = state.pages_to_display();
    let zoom = state.zoom;
    let total = state.page_count;

    div()
        .id("pdf-pages-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(arc.canvas_bg)
        .overflow_scroll()
        .p(px(16.0))
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(16.0))
                .children(indices.into_iter().map(|idx| {
                    if let Some(page) = state.pages.get(&idx) {
                        let w = page.width_pt * zoom;
                        let h = page.height_pt * zoom;
                        v_flex()
                            .id(("pdf-page-card", idx))
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(w))
                                    .h(px(h))
                                    .rounded(px(4.0))
                                    .bg(rgb(0xFFFFFF))
                                    .border_1()
                                    .border_color(palette.hairline)
                                    .shadow_md()
                                    .overflow_hidden()
                                    .child(img(page.image.clone()).w(px(w)).h(px(h))),
                            )
                            .when(total > 1, |col| {
                                col.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(palette.text_muted)
                                        .child(format!("Page {} of {total}", page.index + 1)),
                                )
                            })
                            .into_any_element()
                    } else {
                        h_flex()
                            .id(("pdf-page-loading", idx))
                            .w(px(520.0 * zoom))
                            .h(px(320.0 * zoom))
                            .rounded(px(4.0))
                            .bg(arc.canvas_surface)
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .child(Spinner::new().xsmall())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .child(format!("Rendering page {}…", idx + 1)),
                            )
                            .into_any_element()
                    }
                })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal valid 1-page PDF 1.4 document with an empty Letter page.
    fn minimal_pdf() -> Vec<u8> {
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        let off1 = pdf.len();
        pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        let off2 = pdf.len();
        pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        let off3 = pdf.len();
        pdf.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>\nendobj\n",
        );
        let xref = pdf.len();
        pdf.extend_from_slice(
            format!(
                "xref\n0 4\n0000000000 65535 f \n{off1:010} 00000 n \n{off2:010} 00000 n \n{off3:010} 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn parses_and_rasterizes_minimal_pdf_to_png() {
        let (count, pages) = parse_and_render_pdf(Arc::new(minimal_pdf()), None).unwrap();
        assert_eq!(count, 1);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].width_pt, 200.0);
        assert_eq!(pages[0].height_pt, 100.0);
        // PNG magic bytes: 0x89 P N G
        assert_eq!(&pages[0].png_bytes[..4], b"\x89PNG");
    }

    #[test]
    fn suggests_filename_from_disposition_or_url() {
        let resp = HttpResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: "HTTP/1.1".into(),
            headers: vec![(
                "content-disposition".into(),
                "inline; filename=\"invoice-2026.pdf\"".into(),
            )],
            body: None,
            body_base64: None,
            content_type: Some("application/pdf".into()),
            size_bytes: 0,
            duration_ms: 10,
            truncated: false,
            final_url: "https://api.example.com/download".into(),
        };
        assert_eq!(suggest_pdf_filename(&resp), "invoice-2026.pdf");
    }
}

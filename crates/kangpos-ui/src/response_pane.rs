use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kangpos_core::StoredResponse;
use kangpos_core::request::{format_bytes, format_duration};

use crate::image_viewer::{ImageViewerState, render_image_viewer};
use crate::pdf_viewer::{PdfViewerState, render_pdf_viewer};
use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, status_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseTab {
    #[default]
    Body,
    Headers,
}

#[allow(clippy::too_many_arguments)]
pub fn render_response_pane(
    stored: &StoredResponse,
    response_editor: &Entity<EditorState>,
    pdf_viewer: Option<&PdfViewerState>,
    image_viewer: Option<&ImageViewerState>,
    active_tab: ResponseTab,
    pretty: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();

    v_flex()
        .size_full()
        .rounded(px(10.0))
        .bg(arc.canvas_surface)
        .border_1()
        .border_color(palette.hairline_subtle)
        .overflow_hidden()
        .child(render_response_header(
            stored, active_tab, pretty, arc, palette, &mono_font, cx,
        ))
        .child(render_response_content(
            stored,
            response_editor,
            pdf_viewer,
            image_viewer,
            active_tab,
            arc,
            palette,
            &mono_font,
            cx,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_response_header(
    stored: &StoredResponse,
    active_tab: ResponseTab,
    pretty: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let headers_count = stored.response.as_ref().map_or(0, |r| r.headers.len());
    let has_media_viewer = stored
        .response
        .as_ref()
        .is_some_and(|r| r.is_pdf() || r.is_image());

    let tab_btn =
        |id: &'static str, label: String, tab: ResponseTab, cx: &mut Context<KangPosView>| {
            let active = active_tab == tab;
            div()
                .id(id)
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(6.0))
                .text_xs()
                .font_weight(if active {
                    gpui_kit::FontWeight::SEMIBOLD
                } else {
                    gpui_kit::FontWeight::MEDIUM
                })
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(arc.space_accent_soft).text_color(arc.space_accent)
                })
                .when(!active, |d| {
                    d.text_color(palette.text_muted)
                        .hover(|s| s.bg(palette.subtle_hover).text_color(palette.text_primary))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_response_tab(tab, cx);
                }))
                .child(label)
        };

    h_flex()
        .h(px(38.0))
        .px(px(12.0))
        .border_b_1()
        .border_color(palette.hairline_subtle)
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(8.0))
                .when_some(stored.response.as_ref(), |row, resp| {
                    let sc = status_color(resp.status, palette, arc.is_dark);
                    row.child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(sc.opacity(0.16))
                            .font_family(mono_font.clone())
                            .text_size(px(11.0))
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(sc)
                            .child(format!("{} {}", resp.status, resp.status_text)),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(px(11.0))
                            .text_color(palette.text_secondary)
                            .child(format_duration(resp.duration_ms)),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(px(11.0))
                            .text_color(palette.text_muted)
                            .child(format_bytes(resp.size_bytes)),
                    )
                    .when(resp.truncated || stored.truncated, |r| {
                        r.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(palette.warning.opacity(0.16))
                                .text_size(px(10.0))
                                .text_color(palette.warning)
                                .child("Truncated"),
                        )
                    })
                })
                .when(stored.response.is_none() && stored.error.is_some(), |row| {
                    row.child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(palette.danger.opacity(0.16))
                            .text_size(px(11.0))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(palette.danger)
                            .child("Error"),
                    )
                })
                .child(div().w(px(1.0)).h(px(14.0)).bg(palette.hairline))
                .child(tab_btn(
                    "resp-tab-body",
                    "Body".to_string(),
                    ResponseTab::Body,
                    cx,
                ))
                .child(tab_btn(
                    "resp-tab-headers",
                    format!("Headers ({headers_count})"),
                    ResponseTab::Headers,
                    cx,
                )),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(4.0))
                .when(
                    stored.response.is_some()
                        && active_tab == ResponseTab::Body
                        && !has_media_viewer,
                    |row| {
                        row.child(
                            div()
                                .id("resp-toggle-pretty")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .bg(if pretty {
                                    palette.subtle_fill
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .hover(|s| s.bg(palette.subtle_hover))
                                .text_size(px(11.0))
                                .text_color(palette.text_secondary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_response_pretty(window, cx);
                                }))
                                .child(if pretty { "Pretty" } else { "Raw" }),
                        )
                        .child(
                            h_flex()
                                .id("resp-copy-body")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .items_center()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.copy_response_body(cx);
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
                    },
                )
                .child(
                    div()
                        .id("resp-collapse-btn")
                        .size(px(24.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.subtle_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_response_pane(cx);
                        }))
                        .child(
                            Icon::new(IconName::X)
                                .size(px(12.5))
                                .text_color(palette.text_muted),
                        ),
                ),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_response_content(
    stored: &StoredResponse,
    response_editor: &Entity<EditorState>,
    pdf_viewer: Option<&PdfViewerState>,
    image_viewer: Option<&ImageViewerState>,
    active_tab: ResponseTab,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    if let Some(err) = &stored.error {
        return v_flex()
            .flex_1()
            .p(px(16.0))
            .gap(px(8.0))
            .child(
                h_flex()
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .bg(palette.danger.opacity(0.12))
                    .border_1()
                    .border_color(palette.danger.opacity(0.30))
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .size(px(15.0))
                            .text_color(palette.danger),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(palette.danger)
                            .child(err.clone()),
                    ),
            )
            .child(
                div()
                    .font_family(mono_font.clone())
                    .text_size(px(11.0))
                    .text_color(palette.text_muted)
                    .child(format!("{} {}", stored.method, stored.url)),
            )
            .into_any_element();
    }

    let Some(resp) = &stored.response else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(palette.text_muted)
            .child("Send a request to inspect the response.")
            .into_any_element();
    };

    match active_tab {
        ResponseTab::Body => {
            if resp.is_pdf()
                && let Some(pdf_state) = pdf_viewer
            {
                return render_pdf_viewer(pdf_state, arc, palette, cx);
            }
            if resp.is_image()
                && let Some(img_state) = image_viewer
            {
                return render_image_viewer(img_state, response_editor, arc, palette, cx);
            }
            if resp.body.is_none() && resp.body_base64.is_some() {
                return v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .child("Binary Response"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_muted)
                            .child(format!(
                                "{} · {}",
                                resp.content_type
                                    .as_deref()
                                    .unwrap_or("application/octet-stream"),
                                format_bytes(resp.size_bytes)
                            )),
                    )
                    .into_any_element();
            }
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
        }
        ResponseTab::Headers => v_flex()
            .id("resp-headers-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(10.0))
            .gap(px(2.0))
            .children(resp.headers.iter().enumerate().map(|(i, (k, v))| {
                let val_copy = v.clone();
                h_flex()
                    .id(("resp-hdr-row", i))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .when(i % 2 == 1, |d| d.bg(palette.row_alt))
                    .hover(|s| s.bg(palette.subtle_hover))
                    .items_center()
                    .gap(px(12.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.copy_text_to_clipboard(&val_copy, "Copied header value", cx);
                    }))
                    .child(
                        div()
                            .w(px(200.0))
                            .flex_shrink_0()
                            .font_family(mono_font.clone())
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(arc.space_accent)
                            .truncate()
                            .child(k.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono_font.clone())
                            .text_xs()
                            .text_color(palette.text_primary)
                            .truncate()
                            .child(v.clone()),
                    )
            }))
            .into_any_element(),
    }
}

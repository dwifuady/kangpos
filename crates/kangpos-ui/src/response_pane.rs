use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Editor, EditorState, Input, InputState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kangpos_core::StoredResponse;
use kangpos_core::request::{format_bytes, format_duration};
use kangpos_core::response_tools::{
    DiffDisplayRow, DiffLineKind, JsonTable, ResponseDiff, filter_diff_hunks,
};
use kangpos_core::scripts::ScriptExecutionReport;

use crate::image_viewer::{ImageViewerState, render_image_viewer};
use crate::pdf_viewer::{PdfViewerState, render_pdf_viewer};
use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, status_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseTab {
    #[default]
    Body,
    Headers,
    Tests,
    Console,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseBodyViewMode {
    #[default]
    Code,
    Table,
    Diff,
}

#[derive(Debug, Clone)]
pub struct ResponseToolsProps<'a> {
    pub body_view_mode: ResponseBodyViewMode,
    pub filter_bar_open: bool,
    pub is_json_response: bool,
    pub json_path_input: &'a Entity<InputState>,
    pub json_path_query: &'a str,
    pub json_path_status: Option<&'a str>,
    pub json_path_error: Option<&'a str>,
    pub search_input: &'a Entity<InputState>,
    pub search_query: &'a str,
    pub search_match_count: usize,
    pub search_match_index: usize,
    pub table: Option<&'a JsonTable>,
    pub table_sort_col: Option<usize>,
    pub table_sort_asc: bool,
    pub previous_response: Option<&'a StoredResponse>,
    pub diff: Option<&'a ResponseDiff>,
    pub diff_changes_only: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_response_pane(
    stored: &StoredResponse,
    response_editor: &Entity<EditorState>,
    pdf_viewer: Option<&PdfViewerState>,
    image_viewer: Option<&ImageViewerState>,
    active_tab: ResponseTab,
    pretty: bool,
    tools: ResponseToolsProps<'_>,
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
            stored, active_tab, pretty, &tools, arc, palette, &mono_font, cx,
        ))
        .child(render_response_content(
            stored,
            response_editor,
            pdf_viewer,
            image_viewer,
            active_tab,
            &tools,
            arc,
            palette,
            &mono_font,
            cx,
        ))
        .into_any_element()
}

fn console_entry_count(report: Option<&ScriptExecutionReport>) -> usize {
    let Some(r) = report else {
        return 0;
    };
    r.logs.len() + usize::from(r.before_error.is_some()) + usize::from(r.after_error.is_some())
}

#[allow(clippy::too_many_arguments)]
fn render_response_header(
    stored: &StoredResponse,
    active_tab: ResponseTab,
    pretty: bool,
    tools: &ResponseToolsProps<'_>,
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
    let is_text_body = stored
        .response
        .as_ref()
        .is_some_and(|r| r.body.is_some() && !has_media_viewer);
    let report = stored.script_report.as_ref();
    let test_total = report.map_or(0, |r| r.tests.len());
    let test_passed = report.map_or(0, |r| r.passed_count());
    let test_failed = report.map_or(0, |r| r.failed_count());
    let console_count = console_entry_count(report);
    let can_show_table = is_text_body && tools.is_json_response && tools.table.is_some();
    let can_show_diff = is_text_body && tools.previous_response.is_some() && tools.diff.is_some();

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
                .gap(px(6.0))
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
                .child(
                    div()
                        .w(px(1.0))
                        .h(px(14.0))
                        .mx(px(2.0))
                        .bg(palette.hairline),
                )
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
                ))
                .when(test_total > 0, |row| {
                    let active = active_tab == ResponseTab::Tests;
                    let tint = if test_failed > 0 {
                        palette.danger
                    } else {
                        palette.success
                    };
                    row.child(
                        div()
                            .id("resp-tab-tests")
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
                            .bg(tint.opacity(if active { 0.22 } else { 0.12 }))
                            .text_color(tint)
                            .hover(|s| s.bg(tint.opacity(0.24)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_response_tab(ResponseTab::Tests, cx);
                            }))
                            .child(format!("Tests ({test_passed}/{test_total})")),
                    )
                })
                .when(console_count > 0, |row| {
                    row.child(tab_btn(
                        "resp-tab-console",
                        format!("Console ({console_count})"),
                        ResponseTab::Console,
                        cx,
                    ))
                }),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(4.0))
                .when(active_tab == ResponseTab::Body && is_text_body, |row| {
                    row.when(can_show_table || can_show_diff, |r| {
                        let code_active = tools.body_view_mode == ResponseBodyViewMode::Code;
                        let table_active = tools.body_view_mode == ResponseBodyViewMode::Table;
                        let diff_active = tools.body_view_mode == ResponseBodyViewMode::Diff;
                        r.child(
                            h_flex()
                                .p(px(2.0))
                                .rounded(px(6.0))
                                .bg(palette.subtle_fill)
                                .border_1()
                                .border_color(palette.hairline_subtle)
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("resp-mode-code")
                                        .h(px(20.0))
                                        .px(px(6.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(3.0))
                                        .cursor_pointer()
                                        .when(code_active, |d| {
                                            d.bg(arc.space_accent_soft).text_color(arc.space_accent)
                                        })
                                        .when(!code_active, |d| {
                                            d.text_color(palette.text_muted)
                                                .hover(|s| s.text_color(palette.text_primary))
                                        })
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_response_body_view_mode(
                                                ResponseBodyViewMode::Code,
                                                cx,
                                            );
                                        }))
                                        .child(Icon::new(IconName::Code).size(px(11.0)))
                                        .child("Code"),
                                )
                                .when(can_show_table, |seg| {
                                    seg.child(
                                        div()
                                            .id("resp-mode-table")
                                            .h(px(20.0))
                                            .px(px(6.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(3.0))
                                            .cursor_pointer()
                                            .when(table_active, |d| {
                                                d.bg(arc.space_accent_soft)
                                                    .text_color(arc.space_accent)
                                            })
                                            .when(!table_active, |d| {
                                                d.text_color(palette.text_muted)
                                                    .hover(|s| s.text_color(palette.text_primary))
                                            })
                                            .text_size(px(10.5))
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_response_body_view_mode(
                                                    ResponseBodyViewMode::Table,
                                                    cx,
                                                );
                                            }))
                                            .child(Icon::new(IconName::Table).size(px(11.0)))
                                            .child("Table"),
                                    )
                                })
                                .when(can_show_diff, |seg| {
                                    let (diff_added, diff_removed) =
                                        tools.diff.map(|d| (d.added, d.removed)).unwrap_or((0, 0));
                                    seg.child(
                                        h_flex()
                                            .id("resp-mode-diff")
                                            .h(px(20.0))
                                            .px(px(6.0))
                                            .rounded(px(4.0))
                                            .items_center()
                                            .gap(px(4.0))
                                            .cursor_pointer()
                                            .when(diff_active, |d| {
                                                d.bg(arc.space_accent_soft)
                                                    .text_color(arc.space_accent)
                                            })
                                            .when(!diff_active, |d| {
                                                d.text_color(palette.text_muted)
                                                    .hover(|s| s.text_color(palette.text_primary))
                                            })
                                            .text_size(px(10.5))
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_response_body_view_mode(
                                                    ResponseBodyViewMode::Diff,
                                                    cx,
                                                );
                                            }))
                                            .child("Diff")
                                            .child(if diff_added == 0 && diff_removed == 0 {
                                                div()
                                                    .text_size(px(9.5))
                                                    .text_color(palette.text_muted)
                                                    .child("Same")
                                                    .into_any_element()
                                            } else {
                                                h_flex()
                                                    .font_family(mono_font.clone())
                                                    .text_size(px(9.5))
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_color(palette.success)
                                                            .child(format!("+{diff_added}")),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_color(palette.danger)
                                                            .child(format!("-{diff_removed}")),
                                                    )
                                                    .into_any_element()
                                            }),
                                    )
                                }),
                        )
                    })
                    .when(tools.body_view_mode != ResponseBodyViewMode::Diff, |r| {
                        r.child(
                            div()
                                .id("resp-toggle-filter-bar")
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .when(tools.filter_bar_open, |d| d.bg(arc.space_accent_soft))
                                .when(!tools.filter_bar_open, |d| {
                                    d.hover(|s| s.bg(palette.subtle_hover))
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_response_filter_bar(window, cx);
                                }))
                                .child(Icon::new(IconName::Search).size(px(12.0)).text_color(
                                    if tools.filter_bar_open {
                                        arc.space_accent
                                    } else {
                                        palette.text_secondary
                                    },
                                )),
                        )
                    })
                    .when(
                        matches!(
                            tools.body_view_mode,
                            ResponseBodyViewMode::Code | ResponseBodyViewMode::Diff
                        ),
                        |r| {
                            r.child(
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
                        },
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
                })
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
    tools: &ResponseToolsProps<'_>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    if active_tab == ResponseTab::Tests {
        return render_tests_tab(stored.script_report.as_ref(), arc, palette, mono_font);
    }
    if active_tab == ResponseTab::Console {
        return render_console_tab(stored.script_report.as_ref(), arc, palette, mono_font);
    }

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

            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .when(
                    tools.filter_bar_open && tools.body_view_mode != ResponseBodyViewMode::Diff,
                    |col| col.child(render_filter_search_bar(tools, arc, palette, mono_font, cx)),
                )
                .child(
                    if tools.body_view_mode == ResponseBodyViewMode::Diff
                        && let Some(prev) = tools.previous_response
                        && let Some(diff) = tools.diff
                    {
                        render_response_diff_view(
                            prev,
                            stored,
                            diff,
                            tools.diff_changes_only,
                            arc,
                            palette,
                            mono_font,
                            cx,
                        )
                    } else if tools.body_view_mode == ResponseBodyViewMode::Table
                        && let Some(table) = tools.table
                    {
                        render_json_table_view(
                            table,
                            tools.table_sort_col,
                            tools.table_sort_asc,
                            arc,
                            palette,
                            mono_font,
                            cx,
                        )
                    } else {
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                Editor::new(response_editor)
                                    .appearance(false)
                                    .bordered(false)
                                    .readonly(true)
                                    .h_full(),
                            )
                            .into_any_element()
                    },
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
        ResponseTab::Tests | ResponseTab::Console => unreachable!(),
    }
}

fn render_filter_search_bar(
    tools: &ResponseToolsProps<'_>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let show_search = tools.body_view_mode == ResponseBodyViewMode::Code;
    let search_label = if tools.search_query.is_empty() {
        None
    } else if tools.search_match_count == 0 {
        Some("No matches".to_string())
    } else {
        Some(format!(
            "{} / {}",
            tools.search_match_index + 1,
            tools.search_match_count
        ))
    };

    h_flex()
        .h(px(36.0))
        .px(px(10.0))
        .bg(arc.canvas_surface)
        .border_b_1()
        .border_color(palette.hairline_subtle)
        .items_center()
        .gap(px(8.0))
        .when(tools.is_json_response, |bar| {
            bar.child(
                h_flex()
                    .flex_1()
                    .min_w(px(140.0))
                    .h(px(25.0))
                    .px(px(7.0))
                    .rounded(px(6.0))
                    .bg(palette.subtle_fill)
                    .border_1()
                    .border_color(if tools.json_path_error.is_some() {
                        palette.danger.opacity(0.6)
                    } else {
                        palette.hairline_subtle
                    })
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(px(10.0))
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(arc.space_accent)
                            .child("$"),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(tools.json_path_input)
                                .appearance(false)
                                .bordered(false),
                        ),
                    )
                    .when_some(tools.json_path_error, |field, err| {
                        field.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(palette.danger.opacity(0.14))
                                .text_size(px(9.5))
                                .text_color(palette.danger)
                                .truncate()
                                .max_w(px(160.0))
                                .child(err.to_string()),
                        )
                    })
                    .when(tools.json_path_error.is_none(), |field| {
                        field.when_some(tools.json_path_status, |f, status| {
                            f.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(10.0))
                                    .text_color(palette.text_muted)
                                    .child(status.to_string()),
                            )
                        })
                    })
                    .when(!tools.json_path_query.is_empty(), |field| {
                        field.child(
                            div()
                                .id("resp-jsonpath-clear")
                                .size(px(16.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_response_json_path(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(10.5))
                                        .text_color(palette.text_muted),
                                ),
                        )
                    }),
            )
        })
        .when(show_search, |bar| {
            bar.child(
                h_flex()
                    .flex_1()
                    .min_w(px(140.0))
                    .h(px(25.0))
                    .px(px(7.0))
                    .rounded(px(6.0))
                    .bg(palette.subtle_fill)
                    .border_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        Icon::new(IconName::Search)
                            .size(px(11.5))
                            .text_color(palette.text_muted),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(tools.search_input)
                                .appearance(false)
                                .bordered(false),
                        ),
                    )
                    .when_some(search_label, |field, label| {
                        let empty = tools.search_match_count == 0;
                        field.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.0))
                                .text_color(if empty {
                                    palette.danger
                                } else {
                                    palette.text_muted
                                })
                                .child(label),
                        )
                    })
                    .when(tools.search_match_count > 0, |field| {
                        field
                            .child(
                                div()
                                    .id("resp-search-prev")
                                    .size(px(18.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.step_response_search_match(-1, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::ChevronUp)
                                            .size(px(11.5))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("resp-search-next")
                                    .size(px(18.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.step_response_search_match(1, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::ChevronDown)
                                            .size(px(11.5))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                    })
                    .when(!tools.search_query.is_empty(), |field| {
                        field.child(
                            div()
                                .id("resp-search-clear")
                                .size(px(16.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_response_search(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(10.5))
                                        .text_color(palette.text_muted),
                                ),
                        )
                    }),
            )
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_response_diff_view(
    prev: &StoredResponse,
    curr: &StoredResponse,
    diff: &ResponseDiff,
    changes_only: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let prev_resp = prev.response.as_ref();
    let curr_resp = curr.response.as_ref();

    let status_transition = match (prev_resp, curr_resp) {
        (Some(p), Some(c)) => Some((p.status, c.status)),
        _ => None,
    };
    let duration_delta = match (prev_resp, curr_resp) {
        (Some(p), Some(c)) => {
            let delta = c.duration_ms as i128 - p.duration_ms as i128;
            let sign = if delta > 0 { "+" } else { "" };
            Some(format!(
                "{} → {} ({sign}{delta} ms)",
                format_duration(p.duration_ms),
                format_duration(c.duration_ms),
            ))
        }
        _ => None,
    };
    let size_delta = match (prev_resp, curr_resp) {
        (Some(p), Some(c)) => {
            let delta = c.size_bytes as isize - p.size_bytes as isize;
            let delta_str = if delta == 0 {
                "0 B".to_string()
            } else if delta > 0 {
                format!("+{}", format_bytes(delta as usize))
            } else {
                format!("-{}", format_bytes((-delta) as usize))
            };
            Some(format!(
                "{} → {} ({delta_str})",
                format_bytes(p.size_bytes),
                format_bytes(c.size_bytes),
            ))
        }
        _ => None,
    };

    let rows: Vec<DiffDisplayRow> = if changes_only {
        filter_diff_hunks(&diff.lines, 3)
    } else {
        diff.lines
            .iter()
            .cloned()
            .map(DiffDisplayRow::Line)
            .collect()
    };

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(
            h_flex()
                .flex_shrink_0()
                .min_h(px(34.0))
                .px(px(12.0))
                .py(px(5.0))
                .bg(arc.canvas_surface)
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(10.0))
                        .flex_wrap()
                        .when_some(status_transition, |row, (old_s, new_s)| {
                            let old_c = status_color(old_s, palette, arc.is_dark);
                            let new_c = status_color(new_s, palette, arc.is_dark);
                            let changed = old_s != new_s;
                            row.child(
                                h_flex()
                                    .font_family(mono_font.clone())
                                    .text_size(px(10.5))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(div().text_color(old_c).child(old_s.to_string()))
                                    .child(div().text_color(palette.text_muted).child("→"))
                                    .child(
                                        div()
                                            .text_color(if changed { new_c } else { old_c })
                                            .child(new_s.to_string()),
                                    ),
                            )
                        })
                        .when_some(duration_delta, |row, text| {
                            row.child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(10.5))
                                    .text_color(palette.text_secondary)
                                    .child(text),
                            )
                        })
                        .when_some(size_delta, |row, text| {
                            row.child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(10.5))
                                    .text_color(palette.text_muted)
                                    .child(text),
                            )
                        })
                        .child(
                            h_flex()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_color(palette.success)
                                        .child(format!("+{}", diff.added)),
                                )
                                .child(
                                    div()
                                        .text_color(palette.danger)
                                        .child(format!("-{}", diff.removed)),
                                ),
                        )
                        .when(diff.truncated, |row| {
                            row.child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(palette.warning.opacity(0.16))
                                    .text_size(px(9.5))
                                    .text_color(palette.warning)
                                    .child("Simplified diff"),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            h_flex()
                                .p(px(2.0))
                                .rounded(px(6.0))
                                .bg(palette.subtle_fill)
                                .border_1()
                                .border_color(palette.hairline_subtle)
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("resp-diff-changes-only")
                                        .h(px(20.0))
                                        .px(px(7.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .when(changes_only, |d| {
                                            d.bg(arc.space_accent_soft).text_color(arc.space_accent)
                                        })
                                        .when(!changes_only, |d| {
                                            d.text_color(palette.text_muted)
                                                .hover(|s| s.text_color(palette.text_primary))
                                        })
                                        .text_size(px(10.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_diff_changes_only(true, cx);
                                        }))
                                        .child("Changes only"),
                                )
                                .child(
                                    div()
                                        .id("resp-diff-all-lines")
                                        .h(px(20.0))
                                        .px(px(7.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .when(!changes_only, |d| {
                                            d.bg(arc.space_accent_soft).text_color(arc.space_accent)
                                        })
                                        .when(changes_only, |d| {
                                            d.text_color(palette.text_muted)
                                                .hover(|s| s.text_color(palette.text_primary))
                                        })
                                        .text_size(px(10.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_diff_changes_only(false, cx);
                                        }))
                                        .child("All"),
                                ),
                        )
                        .child(
                            div()
                                .id("resp-diff-clear")
                                .h(px(24.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .text_size(px(10.5))
                                .text_color(palette.text_secondary)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_previous_response(cx);
                                }))
                                .child("Clear diff"),
                        ),
                ),
        )
        .child(if diff.added == 0 && diff.removed == 0 {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .child(
                    Icon::new(IconName::CircleCheck)
                        .size(px(18.0))
                        .text_color(palette.success),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(palette.text_primary)
                        .child("Responses are identical"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(palette.text_muted)
                        .child(format!("{} unchanged lines", diff.unchanged)),
                )
                .into_any_element()
        } else {
            div()
                .id("resp-diff-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_scroll()
                .child(v_flex().w_full().children(rows.into_iter().enumerate().map(
                    |(idx, row)| {
                        match row {
                            DiffDisplayRow::Separator { hidden_lines } => h_flex()
                                .id(("resp-diff-sep", idx))
                                .w_full()
                                .px(px(12.0))
                                .py(px(4.0))
                                .bg(palette.subtle_fill.opacity(0.65))
                                .border_y_1()
                                .border_color(palette.hairline_subtle)
                                .items_center()
                                .justify_center()
                                .font_family(mono_font.clone())
                                .text_size(px(10.0))
                                .text_color(palette.text_muted)
                                .child(format!(
                                    "··· {hidden_lines} unchanged {} ···",
                                    if hidden_lines == 1 { "line" } else { "lines" }
                                ))
                                .into_any_element(),
                            DiffDisplayRow::Line(line) => {
                                let (bg, prefix, prefix_color, text_color) = match line.kind {
                                    DiffLineKind::Added => (
                                        palette.success.opacity(if arc.is_dark {
                                            0.14
                                        } else {
                                            0.11
                                        }),
                                        "+",
                                        palette.success,
                                        palette.text_primary,
                                    ),
                                    DiffLineKind::Removed => (
                                        palette.danger.opacity(if arc.is_dark {
                                            0.14
                                        } else {
                                            0.11
                                        }),
                                        "-",
                                        palette.danger,
                                        palette.text_primary,
                                    ),
                                    DiffLineKind::Equal => (
                                        gpui_kit::transparent_black(),
                                        " ",
                                        palette.text_muted,
                                        palette.text_secondary,
                                    ),
                                };
                                let old_num =
                                    line.old_line.map(|n| n.to_string()).unwrap_or_default();
                                let new_num =
                                    line.new_line.map(|n| n.to_string()).unwrap_or_default();

                                h_flex()
                                    .id(("resp-diff-line", idx))
                                    .w_full()
                                    .min_h(px(20.0))
                                    .bg(bg)
                                    .items_start()
                                    .font_family(mono_font.clone())
                                    .text_size(px(11.0))
                                    .child(
                                        div()
                                            .w(px(42.0))
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .text_size(px(10.0))
                                            .text_color(palette.text_muted)
                                            .child(old_num),
                                    )
                                    .child(
                                        div()
                                            .w(px(42.0))
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .border_l_1()
                                            .border_r_1()
                                            .border_color(palette.hairline_subtle.opacity(0.6))
                                            .text_size(px(10.0))
                                            .text_color(palette.text_muted)
                                            .child(new_num),
                                    )
                                    .child(
                                        div()
                                            .w(px(18.0))
                                            .flex_shrink_0()
                                            .pl(px(6.0))
                                            .py(px(1.5))
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(prefix_color)
                                            .child(prefix),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .pr(px(12.0))
                                            .py(px(1.5))
                                            .text_color(text_color)
                                            .whitespace_nowrap()
                                            .child(if line.text.is_empty() {
                                                " ".to_string()
                                            } else {
                                                line.text
                                            }),
                                    )
                                    .into_any_element()
                            }
                        }
                    },
                )))
                .into_any_element()
        })
        .into_any_element()
}

fn render_json_table_view(
    table: &JsonTable,
    sort_col: Option<usize>,
    sort_asc: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mut indices: Vec<usize> = (0..table.rows.len()).collect();
    if let Some(col_idx) = sort_col {
        indices.sort_by(|&a, &b| {
            let va = table.rows[a].get(col_idx).map(String::as_str).unwrap_or("");
            let vb = table.rows[b].get(col_idx).map(String::as_str).unwrap_or("");
            let ord = match (va.parse::<f64>(), vb.parse::<f64>()) {
                (Ok(na), Ok(nb)) => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
                _ => va.to_ascii_lowercase().cmp(&vb.to_ascii_lowercase()),
            };
            if sort_asc { ord } else { ord.reverse() }
        });
    }

    let badge_text = match &table.source_path {
        Some(path) => format!("Showing {path} ({} rows)", table.rows.len()),
        None => format!(
            "{} rows · {} columns",
            table.rows.len(),
            table.columns.len()
        ),
    };

    const INDEX_COL_W: f32 = 44.0;
    const DATA_COL_W: f32 = 160.0;
    let total_width = INDEX_COL_W + (table.columns.len() as f32) * DATA_COL_W;

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(
            h_flex()
                .h(px(26.0))
                .px(px(12.0))
                .bg(arc.canvas_surface)
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(10.5))
                        .text_color(palette.text_muted)
                        .child(badge_text),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(palette.text_muted)
                        .child("Click header to sort · Click cell to copy"),
                ),
        )
        .child(
            div()
                .id("resp-table-hscroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_x_scroll()
                .child(
                    v_flex()
                        .min_w(px(total_width))
                        .h_full()
                        // Sticky header row
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .h(px(30.0))
                                .bg(palette.subtle_fill)
                                .border_b_1()
                                .border_color(palette.hairline)
                                .items_center()
                                .child(
                                    div()
                                        .w(px(INDEX_COL_W))
                                        .flex_shrink_0()
                                        .px(px(8.0))
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.0))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.text_muted)
                                        .child("#"),
                                )
                                .children(table.columns.iter().enumerate().map(|(ci, col)| {
                                    let is_sorted = sort_col == Some(ci);
                                    h_flex()
                                        .id(("resp-tbl-hdr", ci))
                                        .w(px(DATA_COL_W))
                                        .flex_shrink_0()
                                        .h_full()
                                        .px(px(8.0))
                                        .border_l_1()
                                        .border_color(palette.hairline_subtle)
                                        .items_center()
                                        .justify_between()
                                        .gap(px(4.0))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_response_table_sort(ci, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.5))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(if is_sorted {
                                                    arc.space_accent
                                                } else {
                                                    palette.text_primary
                                                })
                                                .truncate()
                                                .child(col.clone()),
                                        )
                                        .when(is_sorted, |hdr| {
                                            hdr.child(
                                                Icon::new(if sort_asc {
                                                    IconName::ArrowUp
                                                } else {
                                                    IconName::ArrowDown
                                                })
                                                .size(px(11.0))
                                                .text_color(arc.space_accent),
                                            )
                                        })
                                })),
                        )
                        // Scrollable rows
                        .child(
                            v_flex()
                                .id("resp-table-vscroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(indices.into_iter().enumerate().map(
                                    |(display_idx, row_idx)| {
                                        let row = &table.rows[row_idx];
                                        h_flex()
                                            .h(px(28.0))
                                            .items_center()
                                            .border_b_1()
                                            .border_color(palette.hairline_subtle.opacity(0.6))
                                            .when(display_idx % 2 == 1, |r| r.bg(palette.row_alt))
                                            .child(
                                                div()
                                                    .w(px(INDEX_COL_W))
                                                    .flex_shrink_0()
                                                    .px(px(8.0))
                                                    .font_family(mono_font.clone())
                                                    .text_size(px(10.0))
                                                    .text_color(palette.text_muted)
                                                    .child((row_idx + 1).to_string()),
                                            )
                                            .children(row.iter().enumerate().map(
                                                |(ci, cell_val)| {
                                                    let copy_val = cell_val.clone();
                                                    let cell_id = row_idx * 10_000 + ci;
                                                    div()
                                                        .id(("resp-tbl-cell", cell_id))
                                                        .w(px(DATA_COL_W))
                                                        .flex_shrink_0()
                                                        .h_full()
                                                        .px(px(8.0))
                                                        .border_l_1()
                                                        .border_color(palette.hairline_subtle)
                                                        .flex()
                                                        .items_center()
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(palette.subtle_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.copy_text_to_clipboard(
                                                                    &copy_val,
                                                                    "Copied cell value",
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .font_family(mono_font.clone())
                                                                .text_size(px(11.0))
                                                                .text_color(if cell_val == "null" {
                                                                    palette.text_muted
                                                                } else {
                                                                    palette.text_primary
                                                                })
                                                                .truncate()
                                                                .child(cell_val.clone()),
                                                        )
                                                },
                                            ))
                                    },
                                )),
                        ),
                ),
        )
        .into_any_element()
}

fn render_tests_tab(
    report: Option<&ScriptExecutionReport>,
    _arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
) -> AnyElement {
    let Some(rep) = report else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(palette.text_muted)
            .child("No script tests were executed for this request.")
            .into_any_element();
    };

    v_flex()
        .id("resp-tests-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(12.0))
        .gap(px(6.0))
        .when_some(rep.before_error.as_ref(), |col, err| {
            col.child(render_script_error_banner(
                "Before-request script error",
                err,
                palette,
                mono_font,
            ))
        })
        .when_some(rep.after_error.as_ref(), |col, err| {
            col.child(render_script_error_banner(
                "After-response script error",
                err,
                palette,
                mono_font,
            ))
        })
        .when(rep.tests.is_empty(), |col| {
            col.child(
                div()
                    .py(px(16.0))
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("No pm.test() assertions ran."),
            )
        })
        .children(rep.tests.iter().map(|t| {
            let color = if t.passed {
                palette.success
            } else {
                palette.danger
            };
            h_flex()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(7.0))
                .bg(color.opacity(0.08))
                .border_1()
                .border_color(color.opacity(0.24))
                .items_start()
                .gap(px(8.0))
                .child(
                    Icon::new(if t.passed {
                        IconName::CircleCheck
                    } else {
                        IconName::CircleAlert
                    })
                    .size(px(14.0))
                    .text_color(color),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .child(t.name.clone()),
                        )
                        .when_some(t.error.as_ref(), |inner, err| {
                            inner.child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(11.0))
                                    .text_color(palette.danger)
                                    .child(err.clone()),
                            )
                        }),
                )
        }))
        .into_any_element()
}

fn render_console_tab(
    report: Option<&ScriptExecutionReport>,
    _arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
) -> AnyElement {
    let Some(rep) = report else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(palette.text_muted)
            .child("No console output recorded.")
            .into_any_element();
    };

    v_flex()
        .id("resp-console-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(10.0))
        .gap(px(3.0))
        .when_some(rep.before_error.as_ref(), |col, err| {
            col.child(render_script_error_banner(
                "Before-request script error",
                err,
                palette,
                mono_font,
            ))
        })
        .when_some(rep.after_error.as_ref(), |col, err| {
            col.child(render_script_error_banner(
                "After-response script error",
                err,
                palette,
                mono_font,
            ))
        })
        .children(rep.logs.iter().enumerate().map(|(i, entry)| {
            let level_color = match entry.level.as_str() {
                "error" => palette.danger,
                "warn" => palette.warning,
                "info" => palette.accent,
                _ => palette.text_muted,
            };
            let msg_color = match entry.level.as_str() {
                "error" => palette.danger,
                "warn" => palette.warning,
                _ => palette.text_primary,
            };
            h_flex()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .when(i % 2 == 1, |d| d.bg(palette.row_alt))
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(38.0))
                        .flex_shrink_0()
                        .font_family(mono_font.clone())
                        .text_size(px(10.0))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(level_color)
                        .child(entry.level.to_ascii_uppercase()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(mono_font.clone())
                        .text_size(px(11.0))
                        .text_color(msg_color)
                        .child(entry.message.clone()),
                )
        }))
        .into_any_element()
}

fn render_script_error_banner(
    label: &str,
    error: &str,
    palette: StudioPalette,
    mono_font: &SharedString,
) -> AnyElement {
    h_flex()
        .p(px(10.0))
        .rounded(px(7.0))
        .bg(palette.danger.opacity(0.12))
        .border_1()
        .border_color(palette.danger.opacity(0.28))
        .items_start()
        .gap(px(8.0))
        .child(
            Icon::new(IconName::CircleAlert)
                .size(px(14.0))
                .text_color(palette.danger),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.danger)
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(11.0))
                        .text_color(palette.danger)
                        .child(error.to_string()),
                ),
        )
        .into_any_element()
}

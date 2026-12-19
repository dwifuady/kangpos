use std::collections::HashMap;

use chrono::{DateTime, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, div, px,
};
use kangpos_core::request::{format_bytes, format_duration, pretty_format_json};
use kangpos_core::storage::{HistoryEntry, HistoryStatusFilter};
use kangpos_core::{HttpMethod, StoredResponse};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, method_color, status_color};
use studio_shell::motion::animate_page_enter;

pub struct HistoryPageState {
    pub search_input: Entity<InputState>,
    pub search_query: String,
    pub all_spaces: bool,
    pub status_filter: HistoryStatusFilter,
    pub entries: Vec<HistoryEntry>,
    pub selected_id: Option<String>,
    pub _search_sub: Subscription,
}

impl HistoryPageState {
    pub fn selected_entry(&self) -> Option<&HistoryEntry> {
        let id = self.selected_id.as_deref()?;
        self.entries.iter().find(|e| e.id == id)
    }
}

fn day_group_label(sent_at: &str, today: NaiveDate) -> String {
    let parsed_date = DateTime::parse_from_rfc3339(sent_at)
        .ok()
        .map(|dt| dt.with_timezone(&Local).date_naive());
    match parsed_date {
        Some(d) if d == today => "Today".to_string(),
        Some(d) if d.succ_opt() == Some(today) => "Yesterday".to_string(),
        Some(d) => d.format("%b %d, %Y").to_string(),
        None => "Earlier".to_string(),
    }
}

fn format_time_hms(sent_at: &str) -> String {
    DateTime::parse_from_rfc3339(sent_at)
        .ok()
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_else(|| sent_at.chars().take(8).collect())
}

fn format_response_preview(entry: &HistoryEntry) -> String {
    if let Some(err) = &entry.error {
        return err.clone();
    }
    let Some(val) = entry.response.as_ref() else {
        return "No response recorded.".to_string();
    };
    let stored = StoredResponse::from_value(val);
    let body = stored
        .as_ref()
        .and_then(|s| s.response.as_ref())
        .and_then(|r| r.body.as_deref())
        .or_else(|| {
            val.get("response")
                .and_then(|r| r.get("body"))
                .and_then(|b| b.as_str())
        });
    match body {
        Some(raw) if !raw.is_empty() => {
            let formatted = pretty_format_json(raw).unwrap_or_else(|| raw.to_string());
            const MAX_PREVIEW_CHARS: usize = 8_000;
            if formatted.chars().count() > MAX_PREVIEW_CHARS {
                let mut out: String = formatted.chars().take(MAX_PREVIEW_CHARS).collect();
                out.push_str("\n… (truncated in preview — open in a new tab for full body)");
                out
            } else {
                formatted
            }
        }
        Some(_) => "(empty body)".to_string(),
        None => {
            let has_binary = stored
                .as_ref()
                .and_then(|s| s.response.as_ref())
                .is_some_and(|r| r.body_base64.is_some());
            if has_binary {
                "(binary response — open in a new tab to inspect)".to_string()
            } else {
                "(no body)".to_string()
            }
        }
    }
}

pub fn render_history_page(
    page: &HistoryPageState,
    space_names: &HashMap<String, String>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> impl IntoElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let today = Local::now().date_naive();
    let selected = page.selected_entry();

    let scope_btn = |id: &'static str,
                     label: &'static str,
                     active: bool,
                     all: bool,
                     cx: &mut Context<KangPosView>| {
        div()
            .id(id)
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(7.0))
            .flex()
            .items_center()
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
                d.text_color(palette.text_secondary)
                    .hover(|s| s.bg(palette.subtle_hover).text_color(palette.text_primary))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_history_scope(all, cx);
            }))
            .child(label)
    };

    let filter_btn = |id: &'static str,
                      label: &'static str,
                      filter: HistoryStatusFilter,
                      cx: &mut Context<KangPosView>| {
        let active = page.status_filter == filter;
        div()
            .id(id)
            .h(px(26.0))
            .px(px(9.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .text_size(px(11.0))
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
                this.set_history_filter(filter, cx);
            }))
            .child(label)
    };

    // Group entries by day in existing descending order.
    let mut list_elements: Vec<AnyElement> = Vec::new();
    let mut last_day: Option<String> = None;
    for entry in &page.entries {
        let day = day_group_label(&entry.sent_at, today);
        if last_day.as_deref() != Some(day.as_str()) {
            list_elements.push(
                div()
                    .px(px(12.0))
                    .pt(if last_day.is_none() {
                        px(6.0)
                    } else {
                        px(14.0)
                    })
                    .pb(px(4.0))
                    .text_size(px(10.0))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(palette.text_muted)
                    .child(day.to_uppercase())
                    .into_any_element(),
            );
            last_day = Some(day);
        }

        let is_selected = page.selected_id.as_deref() == Some(entry.id.as_str());
        let method = HttpMethod::parse(&entry.method).unwrap_or(HttpMethod::GET);
        let mc = method_color(method, arc.is_dark);
        let row_id = entry.id.clone();
        let del_id = entry.id.clone();
        let space_label = if page.all_spaces {
            space_names.get(&entry.space_id).cloned()
        } else {
            None
        };

        list_elements.push(
            h_flex()
                .id(SharedString::from(format!("hist-row-{}", entry.id)))
                .group("hist-row")
                .h(px(42.0))
                .px(px(10.0))
                .mx(px(6.0))
                .rounded(px(8.0))
                .items_center()
                .gap(px(8.0))
                .cursor_pointer()
                .when(is_selected, |d| {
                    d.bg(arc.space_accent_soft)
                        .border_1()
                        .border_color(arc.space_accent.opacity(0.28))
                })
                .when(!is_selected, |d| {
                    d.border_1()
                        .border_color(gpui_kit::transparent_black())
                        .hover(|s| s.bg(palette.subtle_hover))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_history_entry(row_id.clone(), cx);
                }))
                .child(
                    div()
                        .w(px(38.0))
                        .flex_shrink_0()
                        .font_family(mono_font.clone())
                        .text_size(px(10.0))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(mc)
                        .child(method.short_label()),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(1.0))
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(mono_font.clone())
                                        .text_xs()
                                        .text_color(palette.text_primary)
                                        .truncate()
                                        .child(entry.url.clone()),
                                )
                                .when_some(
                                    entry
                                        .template_name
                                        .as_ref()
                                        .filter(|n| !n.trim().is_empty()),
                                    |row, tpl_name| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(palette.subtle_fill)
                                                .text_size(px(9.5))
                                                .text_color(palette.text_secondary)
                                                .child(tpl_name.clone()),
                                        )
                                    },
                                )
                                .when_some(space_label, |row, sname| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(arc.space_accent_soft)
                                            .text_size(px(9.5))
                                            .text_color(arc.space_accent)
                                            .child(sname),
                                    )
                                }),
                        )
                        .when_some(entry.error.as_ref(), |col, err| {
                            col.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(palette.danger)
                                    .truncate()
                                    .child(err.clone()),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(if let Some(status) = entry.status {
                            let sc = status_color(status, palette, arc.is_dark);
                            div()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(sc.opacity(0.15))
                                .font_family(mono_font.clone())
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(sc)
                                .child(status.to_string())
                                .into_any_element()
                        } else {
                            div()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(palette.danger.opacity(0.15))
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.danger)
                                .child("ERR")
                                .into_any_element()
                        })
                        .child(
                            div()
                                .w(px(52.0))
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(palette.text_secondary)
                                .child(format_duration(entry.duration_ms as u128)),
                        )
                        .child(
                            div()
                                .w(px(56.0))
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(palette.text_muted)
                                .child(format_bytes(entry.size_bytes as usize)),
                        )
                        .child(
                            div()
                                .w(px(56.0))
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(palette.text_muted)
                                .child(format_time_hms(&entry.sent_at)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("hist-del-{}", entry.id)))
                                .size(px(22.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .opacity(0.5)
                                .hover(|s| s.opacity(1.0).bg(palette.danger.opacity(0.16)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.delete_history_entry(del_id.clone(), cx);
                                }))
                                .child(
                                    Icon::new(IconName::Trash)
                                        .size(px(12.0))
                                        .text_color(palette.text_muted),
                                ),
                        ),
                )
                .into_any_element(),
        );
    }

    animate_page_enter(
        v_flex()
            .size_full()
            .rounded(px(11.0))
            .overflow_hidden()
            // Top toolbar
            .child(
                h_flex()
                    .h(px(48.0))
                    .px(px(14.0))
                    .rounded_t(px(11.0))
                    .bg(arc.canvas_surface)
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        h_flex()
                            .flex_1()
                            .max_w(px(340.0))
                            .h(px(30.0))
                            .px(px(8.0))
                            .rounded(px(7.0))
                            .bg(palette.subtle_fill)
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Icon::new(IconName::Search)
                                    .size(px(13.0))
                                    .text_color(palette.text_muted),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&page.search_input)
                                        .appearance(false)
                                        .bordered(false),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .p(px(2.0))
                            .rounded(px(8.0))
                            .bg(palette.subtle_fill)
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .gap(px(2.0))
                            .child(scope_btn(
                                "hist-scope-space",
                                "This Space",
                                !page.all_spaces,
                                false,
                                cx,
                            ))
                            .child(scope_btn(
                                "hist-scope-all",
                                "All Spaces",
                                page.all_spaces,
                                true,
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(3.0))
                            .child(filter_btn(
                                "hist-flt-all",
                                "All",
                                HistoryStatusFilter::All,
                                cx,
                            ))
                            .child(filter_btn(
                                "hist-flt-2xx",
                                "2xx",
                                HistoryStatusFilter::Success2xx,
                                cx,
                            ))
                            .child(filter_btn(
                                "hist-flt-err",
                                "4xx/5xx",
                                HistoryStatusFilter::ClientServerError,
                                cx,
                            ))
                            .child(filter_btn(
                                "hist-flt-net",
                                "Errors",
                                HistoryStatusFilter::NetworkError,
                                cx,
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(palette.text_muted)
                            .child(format!("{} entries", page.entries.len())),
                    )
                    .child(
                        h_flex()
                            .id("hist-clear-btn")
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(palette.hairline)
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(palette.danger.opacity(0.12))
                                    .border_color(palette.danger.opacity(0.35))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_history_entries(cx);
                            }))
                            .child(
                                Icon::new(IconName::Trash)
                                    .size(px(12.0))
                                    .text_color(palette.text_secondary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(palette.text_secondary)
                                    .child("Clear"),
                            ),
                    ),
            )
            // Body: list on left + detail preview on right
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .id("hist-list-scroll")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .pb(px(16.0))
                            .gap(px(2.0))
                            .child(if list_elements.is_empty() {
                                v_flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .py(px(64.0))
                                    .gap(px(8.0))
                                    .child(
                                        Icon::new(IconName::Clock)
                                            .size(px(28.0))
                                            .text_color(palette.text_muted.opacity(0.6)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(palette.text_secondary)
                                            .child("No request history yet"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(palette.text_muted)
                                            .child("Send a request to record it here."),
                                    )
                                    .into_any_element()
                            } else {
                                v_flex()
                                    .gap(px(2.0))
                                    .children(list_elements)
                                    .into_any_element()
                            }),
                    )
                    .child(render_history_detail(
                        selected, &mono_font, arc, palette, cx,
                    )),
            ),
        "history-page-enter",
    )
}

fn render_history_detail(
    selected: Option<&HistoryEntry>,
    mono_font: &SharedString,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let Some(entry) = selected else {
        return v_flex()
            .w(px(400.0))
            .flex_shrink_0()
            .h_full()
            .rounded_br(px(11.0))
            .bg(arc.canvas_surface)
            .border_l_1()
            .border_color(palette.hairline_subtle)
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(palette.text_muted)
            .child("Select a request to inspect details.")
            .into_any_element();
    };

    let method = HttpMethod::parse(&entry.method).unwrap_or(HttpMethod::GET);
    let mc = method_color(method, arc.is_dark);
    let stored = entry.response.as_ref().and_then(StoredResponse::from_value);
    let headers: Vec<(String, String)> = stored
        .as_ref()
        .and_then(|s| s.response.as_ref())
        .map(|r| r.headers.clone())
        .unwrap_or_default();
    let script_report = stored.as_ref().and_then(|s| s.script_report.as_ref());
    let preview = format_response_preview(entry);
    let open_entry = entry.clone();

    v_flex()
        .w(px(420.0))
        .flex_shrink_0()
        .h_full()
        .rounded_br(px(11.0))
        .bg(arc.canvas_surface)
        .border_l_1()
        .border_color(palette.hairline_subtle)
        .overflow_hidden()
        .child(
            v_flex()
                .p(px(14.0))
                .gap(px(10.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .child(
                    h_flex()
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
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(mc.opacity(0.15))
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(mc)
                                        .child(method.as_str()),
                                )
                                .child(if let Some(status) = entry.status {
                                    let sc = status_color(status, palette, arc.is_dark);
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(sc.opacity(0.15))
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(sc)
                                        .child(format!("{status} {}", entry.status_text))
                                        .into_any_element()
                                } else {
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(palette.danger.opacity(0.15))
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.danger)
                                        .child("Error")
                                        .into_any_element()
                                }),
                        )
                        .child(
                            h_flex()
                                .id("hist-open-new-tab")
                                .h(px(28.0))
                                .px(px(10.0))
                                .rounded(px(7.0))
                                .bg(arc.space_accent)
                                .items_center()
                                .gap(px(5.0))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_history_entry_in_new_tab(&open_entry, window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::ExternalLink)
                                        .size(px(12.0))
                                        .text_color(gpui_kit::white()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(gpui_kit::white())
                                        .child("Open in New Tab"),
                                ),
                        ),
                )
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_xs()
                        .text_color(palette.text_primary)
                        .child(entry.url.clone()),
                )
                .child(
                    h_flex()
                        .gap(px(10.0))
                        .text_size(px(11.0))
                        .text_color(palette.text_muted)
                        .child(format_duration(entry.duration_ms as u128))
                        .child("·")
                        .child(format_bytes(entry.size_bytes as usize))
                        .child("·")
                        .child(format_time_hms(&entry.sent_at))
                        .when_some(script_report.filter(|r| !r.tests.is_empty()), |row, rep| {
                            let all_ok = rep.failed_count() == 0;
                            let color = if all_ok {
                                palette.success
                            } else {
                                palette.danger
                            };
                            row.child("·").child(
                                div()
                                    .text_color(color)
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .child(format!(
                                        "Tests {}/{}",
                                        rep.passed_count(),
                                        rep.tests.len()
                                    )),
                            )
                        }),
                ),
        )
        .child(
            v_flex()
                .id("hist-detail-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .gap(px(12.0))
                .when(!headers.is_empty(), |col| {
                    col.child(
                        v_flex()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_muted)
                                    .child(format!("RESPONSE HEADERS ({})", headers.len())),
                            )
                            .child(
                                v_flex()
                                    .rounded(px(7.0))
                                    .bg(palette.subtle_fill)
                                    .border_1()
                                    .border_color(palette.hairline_subtle)
                                    .p(px(8.0))
                                    .gap(px(3.0))
                                    .children(headers.iter().take(10).map(|(k, v)| {
                                        h_flex()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .w(px(120.0))
                                                    .flex_shrink_0()
                                                    .font_family(mono_font.clone())
                                                    .text_size(px(10.5))
                                                    .text_color(arc.space_accent)
                                                    .truncate()
                                                    .child(k.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .font_family(mono_font.clone())
                                                    .text_size(px(10.5))
                                                    .text_color(palette.text_secondary)
                                                    .truncate()
                                                    .child(v.clone()),
                                            )
                                    }))
                                    .when(headers.len() > 10, |box_el| {
                                        box_el.child(
                                            div()
                                                .pt(px(2.0))
                                                .text_size(px(10.0))
                                                .text_color(palette.text_muted)
                                                .child(format!(
                                                    "… and {} more",
                                                    headers.len() - 10
                                                )),
                                        )
                                    }),
                            ),
                    )
                })
                .child(
                    v_flex()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_muted)
                                .child(if entry.error.is_some() {
                                    "ERROR"
                                } else {
                                    "RESPONSE BODY"
                                }),
                        )
                        .child(
                            div()
                                .p(px(10.0))
                                .rounded(px(7.0))
                                .bg(if entry.error.is_some() {
                                    palette.danger.opacity(0.08)
                                } else {
                                    palette.subtle_fill
                                })
                                .border_1()
                                .border_color(if entry.error.is_some() {
                                    palette.danger.opacity(0.28)
                                } else {
                                    palette.hairline_subtle
                                })
                                .font_family(mono_font.clone())
                                .text_size(px(11.0))
                                .text_color(if entry.error.is_some() {
                                    palette.danger
                                } else {
                                    palette.text_primary
                                })
                                .child(preview),
                        ),
                ),
        )
        .into_any_element()
}

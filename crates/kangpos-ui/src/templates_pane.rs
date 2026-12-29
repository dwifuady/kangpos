use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, UniformListScrollHandle, WeakEntity, Window, div, px, uniform_list,
};
use kangpos_core::folder_tree::{FolderNode, build_folder_tree};
use kangpos_core::storage::{Template, TemplateFolder};
use kangpos_core::{HttpMethod, RequestSpec};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, method_color};

#[derive(Debug, Clone)]
pub struct DraggedTemplate {
    pub id: String,
    pub name: String,
    pub method: HttpMethod,
    pub folder: String,
    pub is_pinned: bool,
}

#[derive(Debug, Clone)]
pub struct DraggedFolder {
    pub id: String,
    pub path: String,
    pub name: String,
}

struct DraggedTemplateGhost {
    name: SharedString,
    method: HttpMethod,
    is_dark: bool,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
    mono_font: SharedString,
}

impl Render for DraggedTemplateGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_md()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .font_family(self.mono_font.clone())
                    .text_size(px(9.5))
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(method_color(self.method, self.is_dark))
                    .child(self.method.short_label()),
            )
            .child(
                div()
                    .max_w(px(200.0))
                    .truncate()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(self.text)
                    .child(self.name.clone()),
            )
    }
}

struct DraggedFolderGhost {
    name: SharedString,
    accent: Hsla,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
}

impl Render for DraggedFolderGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_md()
            .items_center()
            .gap(px(6.0))
            .child(
                Icon::new(IconName::Folder)
                    .size(px(12.0))
                    .text_color(self.accent),
            )
            .child(
                div()
                    .max_w(px(200.0))
                    .truncate()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(self.text)
                    .child(self.name.clone()),
            )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemplateFilterMode {
    #[default]
    All,
    Pinned,
    Method(HttpMethod),
}

#[derive(Debug, Clone)]
pub enum TemplateRow {
    PinnedGroup {
        count: SharedString,
        expanded: bool,
    },
    PinnedTemplate {
        id: SharedString,
        name: SharedString,
        folder: Option<SharedString>,
        method: HttpMethod,
    },
    Folder {
        id: Option<SharedString>,
        path: SharedString,
        name: SharedString,
        depth: usize,
        count: SharedString,
        expanded: bool,
        can_delete: bool,
    },
    Template {
        id: SharedString,
        name: SharedString,
        folder: SharedString,
        method: HttpMethod,
        is_pinned: bool,
        depth: usize,
    },
    EmptyHint {
        message: SharedString,
        depth: usize,
    },
}

#[derive(Debug, Clone, Default)]
pub struct TemplatesBuildResult {
    pub rows: Vec<TemplateRow>,
    pub total_templates: usize,
    pub pinned_count: usize,
    pub matched_templates: usize,
}

fn template_method(tpl: &Template) -> HttpMethod {
    tpl.request
        .get("method")
        .and_then(|v| v.as_str())
        .and_then(HttpMethod::parse)
        .unwrap_or(HttpMethod::GET)
}

fn template_url(tpl: &Template) -> &str {
    tpl.request
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn matches_query_and_filter(
    tpl: &Template,
    query_lower: &str,
    filter_mode: TemplateFilterMode,
) -> bool {
    let method = template_method(tpl);
    match filter_mode {
        TemplateFilterMode::All => {}
        TemplateFilterMode::Pinned => {
            if !tpl.is_pinned {
                return false;
            }
        }
        TemplateFilterMode::Method(m) => {
            if method != m {
                return false;
            }
        }
    }
    if query_lower.is_empty() {
        return true;
    }
    tpl.name.to_ascii_lowercase().contains(query_lower)
        || tpl.folder.to_ascii_lowercase().contains(query_lower)
        || method.as_str().to_ascii_lowercase().contains(query_lower)
        || template_url(tpl).to_ascii_lowercase().contains(query_lower)
}

pub fn build_template_rows(
    templates: &[Template],
    folders: &[TemplateFolder],
    collapsed_folders: &HashSet<String>,
    pinned_expanded: bool,
    filter_mode: TemplateFilterMode,
    filter_query: &str,
) -> TemplatesBuildResult {
    let total_templates = templates.len();
    let pinned_count = templates.iter().filter(|t| t.is_pinned).count();
    let query = filter_query.trim().to_ascii_lowercase();
    let filtering = !query.is_empty() || filter_mode != TemplateFilterMode::All;

    let folder_id_by_path: HashMap<&str, &str> = folders
        .iter()
        .map(|f| (f.path.as_str(), f.id.as_str()))
        .collect();
    let folder_order: Vec<String> = folders.iter().map(|f| f.path.clone()).collect();

    let mut rows = Vec::with_capacity(templates.len() + folders.len() + 8);

    // Pinned section at top (when in All or Pinned mode and there are pinned templates).
    if matches!(
        filter_mode,
        TemplateFilterMode::All | TemplateFilterMode::Pinned
    ) {
        let mut pinned: Vec<&Template> = templates
            .iter()
            .filter(|t| t.is_pinned && matches_query_and_filter(t, &query, filter_mode))
            .collect();
        pinned.sort_by(|a, b| {
            a.sort_order.cmp(&b.sort_order).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });

        if filter_mode == TemplateFilterMode::Pinned {
            if pinned.is_empty() {
                rows.push(TemplateRow::EmptyHint {
                    message: SharedString::from(if query.is_empty() {
                        "No pinned requests yet. Hover any template and click Pin."
                    } else {
                        "No pinned requests match this filter."
                    }),
                    depth: 0,
                });
            } else {
                for tpl in &pinned {
                    rows.push(TemplateRow::PinnedTemplate {
                        id: SharedString::from(tpl.id.clone()),
                        name: SharedString::from(tpl.name.clone()),
                        folder: (!tpl.folder.is_empty())
                            .then(|| SharedString::from(tpl.folder.clone())),
                        method: template_method(tpl),
                    });
                }
            }
            return TemplatesBuildResult {
                rows,
                total_templates,
                pinned_count,
                matched_templates: pinned.len(),
            };
        }

        if !pinned.is_empty() {
            let expanded = !query.is_empty() || pinned_expanded;
            rows.push(TemplateRow::PinnedGroup {
                count: SharedString::from(pinned.len().to_string()),
                expanded,
            });
            if expanded {
                for tpl in &pinned {
                    rows.push(TemplateRow::PinnedTemplate {
                        id: SharedString::from(tpl.id.clone()),
                        name: SharedString::from(tpl.name.clone()),
                        folder: (!tpl.folder.is_empty())
                            .then(|| SharedString::from(tpl.folder.clone())),
                        method: template_method(tpl),
                    });
                }
            }
        }
    }

    let filtered_templates: Vec<Template> = templates
        .iter()
        .filter(|t| matches_query_and_filter(t, &query, filter_mode))
        .cloned()
        .collect();
    let matched_templates = filtered_templates.len();

    let (roots, loose) = if filtering {
        build_folder_tree(&filtered_templates, &folder_order)
    } else {
        build_folder_tree(templates, &folder_order)
    };

    fn push_folder(
        node: &FolderNode,
        filtering: bool,
        collapsed_folders: &HashSet<String>,
        folder_id_by_path: &HashMap<&str, &str>,
        rows: &mut Vec<TemplateRow>,
    ) {
        if filtering && node.total == 0 {
            return;
        }
        let expanded = filtering || !collapsed_folders.contains(&node.path);
        let can_delete = node.templates.is_empty() && node.children.is_empty();
        rows.push(TemplateRow::Folder {
            id: folder_id_by_path
                .get(node.path.as_str())
                .map(|id| SharedString::from((*id).to_string())),
            path: SharedString::from(node.path.clone()),
            name: SharedString::from(node.name.clone()),
            depth: node.depth,
            count: SharedString::from(node.total.to_string()),
            expanded,
            can_delete,
        });
        if !expanded {
            return;
        }
        for child in &node.children {
            push_folder(child, filtering, collapsed_folders, folder_id_by_path, rows);
        }
        for tpl in &node.templates {
            rows.push(TemplateRow::Template {
                id: SharedString::from(tpl.id.clone()),
                name: SharedString::from(tpl.name.clone()),
                folder: SharedString::from(tpl.folder.clone()),
                method: template_method(tpl),
                is_pinned: tpl.is_pinned,
                depth: node.depth + 1,
            });
        }
        if node.children.is_empty() && node.templates.is_empty() {
            rows.push(TemplateRow::EmptyHint {
                message: SharedString::from("Empty folder"),
                depth: node.depth + 1,
            });
        }
    }

    for root in &roots {
        push_folder(
            root,
            filtering,
            collapsed_folders,
            &folder_id_by_path,
            &mut rows,
        );
    }

    for tpl in &loose {
        rows.push(TemplateRow::Template {
            id: SharedString::from(tpl.id.clone()),
            name: SharedString::from(tpl.name.clone()),
            folder: SharedString::from(""),
            method: template_method(tpl),
            is_pinned: tpl.is_pinned,
            depth: 0,
        });
    }

    if rows.is_empty() {
        rows.push(TemplateRow::EmptyHint {
            message: SharedString::from(if filtering {
                "No templates match this filter."
            } else {
                "No templates yet. Save a request or import Postman / OpenAPI."
            }),
            depth: 0,
        });
    }

    TemplatesBuildResult {
        rows,
        total_templates,
        pinned_count,
        matched_templates,
    }
}

pub struct TemplatesPaneSync<'a> {
    pub rows: &'a Arc<Vec<TemplateRow>>,
    pub rows_gen: u64,
    pub total_templates: usize,
    pub pinned_count: usize,
    pub matched_templates: usize,
    pub filter_mode: TemplateFilterMode,
    pub has_filter: bool,
    pub arc: ArcSpaceTheme,
    pub palette: StudioPalette,
}

pub struct TemplatesPaneView {
    studio: WeakEntity<KangPosView>,
    filter_input: Entity<InputState>,
    _filter_sub: Subscription,
    scroll_handle: UniformListScrollHandle,
    hovered_row: Option<usize>,
    rows: Arc<Vec<TemplateRow>>,
    rows_gen: u64,
    total_templates: usize,
    pinned_count: usize,
    matched_templates: usize,
    count_label: SharedString,
    filter_mode: TemplateFilterMode,
    has_filter: bool,
    arc: Option<ArcSpaceTheme>,
    palette: Option<StudioPalette>,
}

impl TemplatesPaneView {
    pub fn new(
        studio: WeakEntity<KangPosView>,
        filter_input: Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _filter_sub = cx.observe(&filter_input, |_, _, cx| cx.notify());
        Self {
            studio,
            filter_input,
            _filter_sub,
            scroll_handle: UniformListScrollHandle::new(),
            hovered_row: None,
            rows: Arc::new(Vec::new()),
            rows_gen: 0,
            total_templates: 0,
            pinned_count: 0,
            matched_templates: 0,
            count_label: SharedString::from("0"),
            filter_mode: TemplateFilterMode::All,
            has_filter: false,
            arc: None,
            palette: None,
        }
    }

    pub fn needs_sync(&self, next: &TemplatesPaneSync<'_>) -> bool {
        self.rows_gen != next.rows_gen
            || self.total_templates != next.total_templates
            || self.pinned_count != next.pinned_count
            || self.matched_templates != next.matched_templates
            || self.filter_mode != next.filter_mode
            || self.has_filter != next.has_filter
            || self.arc != Some(next.arc)
            || self.palette != Some(next.palette)
    }

    pub fn sync(&mut self, next: TemplatesPaneSync<'_>, cx: &mut Context<Self>) {
        if self.rows_gen != next.rows_gen {
            self.rows = Arc::clone(next.rows);
            self.rows_gen = next.rows_gen;
            self.hovered_row = None;
        }
        self.total_templates = next.total_templates;
        self.pinned_count = next.pinned_count;
        self.matched_templates = next.matched_templates;
        self.filter_mode = next.filter_mode;
        self.has_filter = next.has_filter;
        self.count_label = if next.has_filter || next.filter_mode != TemplateFilterMode::All {
            SharedString::from(format!(
                "{} / {}",
                next.matched_templates, next.total_templates
            ))
        } else {
            SharedString::from(next.total_templates.to_string())
        };
        self.arc = Some(next.arc);
        self.palette = Some(next.palette);
        cx.notify();
    }

    fn set_hovered_row(&mut self, idx: usize, hovered: bool, cx: &mut Context<Self>) {
        let next = if hovered {
            Some(idx)
        } else if self.hovered_row == Some(idx) {
            None
        } else {
            return;
        };
        if self.hovered_row != next {
            self.hovered_row = next;
            cx.notify();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        idx: usize,
        row: &TemplateRow,
        is_hovered: bool,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            TemplateRow::PinnedGroup { count, expanded } => {
                let expanded = *expanded;
                let count = count.clone();
                h_flex()
                    .id(("tpl-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .px_1p5()
                    .rounded(px(6.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .drag_over::<DraggedTemplate>(move |style, dragged, _, _| {
                        if !dragged.is_pinned {
                            style
                                .bg(arc.space_accent_soft)
                                .border_1()
                                .border_color(arc.space_accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(cx.listener(|this, dragged: &DraggedTemplate, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.pin_and_reorder_template(&dragged.id, None, cx);
                        });
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.toggle_pinned_templates_group(cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(12.0))
                                .text_color(palette.text_muted),
                            )
                            .child(
                                Icon::new(IconName::Pin)
                                    .size(px(12.0))
                                    .text_color(arc.space_accent),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child("Pinned Requests"),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py(px(0.5))
                            .rounded(px(4.0))
                            .bg(arc.space_accent_soft)
                            .text_size(px(10.0))
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(arc.space_accent)
                            .child(count),
                    )
                    .into_any_element()
            }
            TemplateRow::PinnedTemplate {
                id,
                name,
                folder,
                method,
            } => {
                let id_open = id.clone();
                let id_unpin = id.clone();
                let id_rename = id.clone();
                let id_delete = id.clone();
                let id_drag = id.clone();
                let id_over = id.clone();
                let id_drop = id.clone();
                let name = name.clone();
                let name_drag = name.clone();
                let folder = folder.clone();
                let folder_drag = folder.as_ref().map(|f| f.to_string()).unwrap_or_default();
                let method_val = *method;
                let m_color = method_color(*method, arc.is_dark);
                let mono_ghost = mono_font.clone();
                let payload = DraggedTemplate {
                    id: id_drag.to_string(),
                    name: name_drag.to_string(),
                    method: method_val,
                    folder: folder_drag,
                    is_pinned: true,
                };

                h_flex()
                    .id(("tpl-row", idx))
                    .relative()
                    .h(px(30.0))
                    .w_full()
                    .pl(px(16.0))
                    .pr_1p5()
                    .rounded(px(6.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .when(is_hovered, |s| s.bg(palette.subtle_hover))
                    .on_hover(cx.listener(move |this, &hovered, _, cx| {
                        this.set_hovered_row(idx, hovered, cx);
                    }))
                    .on_drag(payload, move |dragged, _, _, cx| {
                        cx.new(|_| DraggedTemplateGhost {
                            name: SharedString::from(dragged.name.clone()),
                            method: dragged.method,
                            is_dark: arc.is_dark,
                            bg: palette.modal_bg,
                            border: palette.card_border,
                            text: palette.text_primary,
                            mono_font: mono_ghost.clone(),
                        })
                    })
                    .drag_over::<DraggedTemplate>(move |style, dragged, _, _| {
                        if dragged.id != id_over.as_ref() {
                            style.border_t_2().border_color(arc.space_accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTemplate, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.pin_and_reorder_template(
                                &dragged.id,
                                Some(id_drop.as_ref()),
                                cx,
                            );
                        });
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.open_template_in_new_tab(id_open.as_ref(), window, cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(34.0))
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(px(9.5))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(m_color)
                                    .child(method.short_label()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(palette.text_primary)
                                    .child(name),
                            )
                            .when_some((!is_hovered).then_some(folder).flatten(), |row, f| {
                                row.child(
                                    div()
                                        .max_w(px(72.0))
                                        .truncate()
                                        .text_size(px(10.0))
                                        .text_color(palette.text_muted)
                                        .child(f),
                                )
                            }),
                    )
                    .when(is_hovered, |row| {
                        row.child(render_template_hover_actions(
                            idx, id_unpin, id_rename, id_delete, true, palette, cx,
                        ))
                    })
                    .into_any_element()
            }
            TemplateRow::Folder {
                id,
                path,
                name,
                depth,
                count,
                expanded,
                can_delete,
            } => {
                let path_toggle = path.clone();
                let path_add = path.clone();
                let path_drop_tpl = path.clone();
                let path_over_folder = path.clone();
                let path_drop_folder = path.clone();
                let folder_id_rename = id.clone();
                let folder_id_delete = id.clone();
                let folder_id_drag = id.clone();
                let folder_id_drop = id.clone();
                let name = name.clone();
                let name_drag = name.clone();
                let count = count.clone();
                let expanded = *expanded;
                let can_delete = *can_delete;
                let left_pad = px(6.0 + (*depth as f32) * 14.0);

                h_flex()
                    .id(("tpl-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_1p5()
                    .rounded(px(6.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .when(is_hovered, |s| s.bg(palette.subtle_hover))
                    .on_hover(cx.listener(move |this, &hovered, _, cx| {
                        this.set_hovered_row(idx, hovered, cx);
                    }))
                    .when_some(folder_id_drag, |el, fid| {
                        let payload = DraggedFolder {
                            id: fid.to_string(),
                            path: path.to_string(),
                            name: name_drag.to_string(),
                        };
                        el.on_drag(payload, move |dragged, _, _, cx| {
                            cx.new(|_| DraggedFolderGhost {
                                name: SharedString::from(dragged.name.clone()),
                                accent: arc.space_accent,
                                bg: palette.modal_bg,
                                border: palette.card_border,
                                text: palette.text_primary,
                            })
                        })
                    })
                    .drag_over::<DraggedTemplate>(move |style, _, _, _| {
                        style
                            .bg(arc.space_accent_soft)
                            .border_1()
                            .border_color(arc.space_accent)
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTemplate, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.move_template_to_folder(
                                &dragged.id,
                                path_drop_tpl.as_ref(),
                                None,
                                cx,
                            );
                        });
                    }))
                    .drag_over::<DraggedFolder>(move |style, dragged, _, _| {
                        let target = path_over_folder.as_ref();
                        let invalid = target == dragged.path
                            || target.starts_with(&format!("{} / ", dragged.path));
                        if !invalid {
                            style
                                .bg(arc.space_accent_soft)
                                .border_1()
                                .border_color(arc.space_accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedFolder, _, cx| {
                        let target_path = path_drop_folder.as_ref();
                        if target_path == dragged.path
                            || target_path.starts_with(&format!("{} / ", dragged.path))
                        {
                            return;
                        }
                        let target_id = folder_id_drop.as_ref().map(|s| s.as_ref());
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.move_or_reorder_folder(
                                &dragged.id,
                                &dragged.path,
                                target_id,
                                target_path,
                                cx,
                            );
                        });
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.toggle_template_folder(path_toggle.as_ref(), cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(11.5))
                                .text_color(palette.text_muted),
                            )
                            .child(
                                Icon::new(if expanded {
                                    IconName::FolderOpen
                                } else {
                                    IconName::Folder
                                })
                                .size(px(12.5))
                                .text_color(palette.text_secondary),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child(name),
                            ),
                    )
                    .child(if is_hovered {
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .id(("tpl-folder-new", idx))
                                    .size(px(20.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(palette.subtle_fill))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("New template in folder")
                                            .text_xs()
                                            .build(window, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.open_new_template_modal(
                                                Some(path_add.to_string()),
                                                window,
                                                cx,
                                            );
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .size(px(11.0))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .when_some(folder_id_rename, |row, fid| {
                                row.child(
                                    div()
                                        .id(("tpl-folder-rename", idx))
                                        .size(px(20.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(palette.subtle_fill))
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Rename folder")
                                                .text_xs()
                                                .build(window, cx)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            let _ = this.studio.update(cx, |studio, cx| {
                                                studio.open_rename_folder_modal(
                                                    fid.as_ref(),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }))
                                        .child(
                                            Icon::new(IconName::Pencil)
                                                .size(px(10.5))
                                                .text_color(palette.text_secondary),
                                        ),
                                )
                            })
                            .when_some(
                                can_delete.then_some(folder_id_delete).flatten(),
                                |row, fid| {
                                    row.child(
                                        div()
                                            .id(("tpl-folder-del", idx))
                                            .size(px(20.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .hover(|s| s.bg(palette.danger.opacity(0.18)))
                                            .tooltip(|window, cx| {
                                                Tooltip::new("Delete empty folder")
                                                    .text_xs()
                                                    .build(window, cx)
                                            })
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                let _ = this.studio.update(cx, |studio, cx| {
                                                    studio.delete_template_folder(fid.as_ref(), cx);
                                                });
                                            }))
                                            .child(
                                                Icon::new(IconName::Trash)
                                                    .size(px(10.5))
                                                    .text_color(palette.danger),
                                            ),
                                    )
                                },
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py(px(0.5))
                            .rounded(px(4.0))
                            .bg(palette.subtle_fill)
                            .text_size(px(10.0))
                            .text_color(palette.text_muted)
                            .child(count)
                            .into_any_element()
                    })
                    .into_any_element()
            }
            TemplateRow::Template {
                id,
                name,
                folder,
                method,
                is_pinned,
                depth,
            } => {
                let id_open = id.clone();
                let id_pin = id.clone();
                let id_rename = id.clone();
                let id_delete = id.clone();
                let id_over = id.clone();
                let id_drop = id.clone();
                let folder_drop = folder.clone();
                let name = name.clone();
                let is_pinned = *is_pinned;
                let left_pad = px(8.0 + (*depth as f32) * 14.0);
                let m_color = method_color(*method, arc.is_dark);
                let mono_ghost = mono_font.clone();
                let payload = DraggedTemplate {
                    id: id.to_string(),
                    name: name.to_string(),
                    method: *method,
                    folder: folder.to_string(),
                    is_pinned,
                };

                h_flex()
                    .id(("tpl-row", idx))
                    .h(px(30.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_1p5()
                    .rounded(px(6.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .when(is_hovered, |s| s.bg(palette.subtle_hover))
                    .on_hover(cx.listener(move |this, &hovered, _, cx| {
                        this.set_hovered_row(idx, hovered, cx);
                    }))
                    .on_drag(payload, move |dragged, _, _, cx| {
                        cx.new(|_| DraggedTemplateGhost {
                            name: SharedString::from(dragged.name.clone()),
                            method: dragged.method,
                            is_dark: arc.is_dark,
                            bg: palette.modal_bg,
                            border: palette.card_border,
                            text: palette.text_primary,
                            mono_font: mono_ghost.clone(),
                        })
                    })
                    .drag_over::<DraggedTemplate>(move |style, dragged, _, _| {
                        if dragged.id != id_over.as_ref() {
                            style.border_t_2().border_color(arc.space_accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTemplate, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.move_template_to_folder(
                                &dragged.id,
                                folder_drop.as_ref(),
                                Some(id_drop.as_ref()),
                                cx,
                            );
                        });
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.open_template_in_new_tab(id_open.as_ref(), window, cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(34.0))
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(px(9.5))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(m_color)
                                    .child(method.short_label()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(palette.text_primary)
                                    .child(name),
                            ),
                    )
                    .child(if is_hovered {
                        render_template_hover_actions(
                            idx, id_pin, id_rename, id_delete, is_pinned, palette, cx,
                        )
                        .into_any_element()
                    } else if is_pinned {
                        Icon::new(IconName::Pin)
                            .size(px(10.5))
                            .text_color(arc.space_accent)
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    })
                    .into_any_element()
            }
            TemplateRow::EmptyHint { message, depth } => div()
                .id(("tpl-row", idx))
                .h(px(28.0))
                .w_full()
                .pl(px(12.0 + (*depth as f32) * 14.0))
                .pr_2()
                .flex()
                .items_center()
                .text_size(px(11.0))
                .text_color(palette.text_muted)
                .truncate()
                .child(message.clone())
                .into_any_element(),
        }
    }
}

fn render_template_hover_actions(
    idx: usize,
    id_pin: SharedString,
    id_rename: SharedString,
    id_delete: SharedString,
    is_pinned: bool,
    palette: StudioPalette,
    cx: &mut Context<TemplatesPaneView>,
) -> impl IntoElement {
    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .child(
            div()
                .id(("tpl-pin", idx))
                .size(px(20.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(palette.subtle_fill))
                .tooltip(move |window, cx| {
                    Tooltip::new(if is_pinned {
                        "Unpin request"
                    } else {
                        "Pin request"
                    })
                    .text_xs()
                    .build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let _ = this.studio.update(cx, |studio, cx| {
                        studio.toggle_template_pin(id_pin.as_ref(), cx);
                    });
                }))
                .child(
                    Icon::new(if is_pinned {
                        IconName::PinOff
                    } else {
                        IconName::Pin
                    })
                    .size(px(11.0))
                    .text_color(if is_pinned {
                        palette.accent
                    } else {
                        palette.text_secondary
                    }),
                ),
        )
        .child(
            div()
                .id(("tpl-rename", idx))
                .size(px(20.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(palette.subtle_fill))
                .tooltip(|window, cx| {
                    Tooltip::new("Rename or move template")
                        .text_xs()
                        .build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let _ = this.studio.update(cx, |studio, cx| {
                        studio.open_rename_template_modal(id_rename.as_ref(), window, cx);
                    });
                }))
                .child(
                    Icon::new(IconName::Pencil)
                        .size(px(10.5))
                        .text_color(palette.text_secondary),
                ),
        )
        .child(
            div()
                .id(("tpl-del", idx))
                .size(px(20.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(palette.danger.opacity(0.18)))
                .tooltip(|window, cx| Tooltip::new("Delete template").text_xs().build(window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let _ = this.studio.update(cx, |studio, cx| {
                        studio.delete_template(id_delete.as_ref(), cx);
                    });
                }))
                .child(
                    Icon::new(IconName::Trash)
                        .size(px(10.5))
                        .text_color(palette.danger),
                ),
        )
}

impl Render for TemplatesPaneView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(arc) = self.arc else {
            return div().size_full().into_any_element();
        };
        let Some(palette) = self.palette else {
            return div().size_full().into_any_element();
        };
        let mono_font = cx.theme().mono_font_family.clone();
        let row_count = self.rows.len();
        let filter_mode = self.filter_mode;
        let pinned_count = self.pinned_count;

        let chip = |id: &'static str,
                    label: String,
                    active: bool,
                    mode: TemplateFilterMode,
                    cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(6.0))
                .text_size(px(10.5))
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
                    let _ = this.studio.update(cx, |studio, cx| {
                        studio.set_template_filter_mode(mode, cx);
                    });
                }))
                .child(label)
        };

        v_flex()
            .size_full()
            .rounded_tl(px(11.0))
            .bg(arc.canvas_surface)
            .border_r_1()
            .border_color(palette.hairline_subtle)
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(42.0))
                    .px(px(12.0))
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Icon::new(IconName::Layers)
                                    .size(px(13.5))
                                    .text_color(arc.space_accent),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .truncate()
                                    .child("Templates"),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(palette.subtle_fill)
                                    .text_size(px(10.0))
                                    .text_color(palette.text_muted)
                                    .child(self.count_label.clone()),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .id("tpl-pane-new-folder")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("New folder").text_xs().build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.open_new_folder_modal(window, cx);
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::FolderPlus)
                                            .size(px(13.0))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tpl-pane-new-template")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("New template").text_xs().build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.open_new_template_modal(None, window, cx);
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .size(px(13.5))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tpl-pane-import")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Import Postman / OpenAPI")
                                            .text_xs()
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.trigger_import_dialog(window, cx);
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::FolderOpen)
                                            .size(px(13.0))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tpl-pane-export")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Export to Postman")
                                            .text_xs()
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.trigger_export_postman_collection(window, cx);
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::Download)
                                            .size(px(13.0))
                                            .text_color(palette.text_secondary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tpl-pane-close")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Close Templates pane (Ctrl+B)")
                                            .text_xs()
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.toggle_templates_pane(cx);
                                        });
                                    }))
                                    .child(
                                        Icon::new(IconName::X)
                                            .size(px(13.0))
                                            .text_color(palette.text_muted),
                                    ),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .px(px(10.0))
                    .py(px(8.0))
                    .gap(px(6.0))
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .child(
                        h_flex()
                            .h(px(28.0))
                            .px(px(7.0))
                            .rounded(px(7.0))
                            .bg(arc.canvas_bg)
                            .border_1()
                            .border_color(palette.hairline)
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Icon::new(IconName::Search)
                                    .size(px(12.0))
                                    .text_color(palette.text_muted),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.filter_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .xsmall(),
                                ),
                            )
                            .when(self.has_filter, |row| {
                                row.child(
                                    div()
                                        .id("tpl-filter-clear")
                                        .size(px(18.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Clear filter").text_xs().build(window, cx)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let _ = this.studio.update(cx, |studio, cx| {
                                                studio.clear_templates_filter(window, cx);
                                            });
                                        }))
                                        .child(
                                            Icon::new(IconName::X)
                                                .size(px(11.0))
                                                .text_color(palette.text_muted),
                                        ),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(4.0))
                            .flex_wrap()
                            .child(chip(
                                "tpl-chip-all",
                                "All".to_string(),
                                filter_mode == TemplateFilterMode::All,
                                TemplateFilterMode::All,
                                cx,
                            ))
                            .child(chip(
                                "tpl-chip-pinned",
                                if pinned_count > 0 {
                                    format!("Pinned ({pinned_count})")
                                } else {
                                    "Pinned".to_string()
                                },
                                filter_mode == TemplateFilterMode::Pinned,
                                TemplateFilterMode::Pinned,
                                cx,
                            ))
                            .child(chip(
                                "tpl-chip-get",
                                "GET".to_string(),
                                filter_mode == TemplateFilterMode::Method(HttpMethod::GET),
                                TemplateFilterMode::Method(HttpMethod::GET),
                                cx,
                            ))
                            .child(chip(
                                "tpl-chip-post",
                                "POST".to_string(),
                                filter_mode == TemplateFilterMode::Method(HttpMethod::POST),
                                TemplateFilterMode::Method(HttpMethod::POST),
                                cx,
                            )),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(px(6.0))
                    .pt(px(6.0))
                    .pb(px(4.0))
                    .gap(px(4.0))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                uniform_list(
                                    "templates-pane-list",
                                    row_count,
                                    cx.processor(move |this, range: Range<usize>, _window, cx| {
                                        range
                                            .map(|idx| {
                                                let row = &this.rows[idx];
                                                this.render_row(
                                                    idx,
                                                    row,
                                                    this.hovered_row == Some(idx),
                                                    arc,
                                                    palette,
                                                    &mono_font,
                                                    cx,
                                                )
                                            })
                                            .collect()
                                    }),
                                )
                                .track_scroll(&self.scroll_handle)
                                .size_full(),
                            )
                            .child(Scrollbar::vertical(&self.scroll_handle)),
                    )
                    .child(
                        h_flex()
                            .id("tpl-root-drop-zone")
                            .flex_shrink_0()
                            .h(px(26.0))
                            .w_full()
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(gpui_kit::transparent_black())
                            .items_center()
                            .justify_center()
                            .text_size(px(10.0))
                            .text_color(palette.text_muted.opacity(0.6))
                            .drag_over::<DraggedTemplate>(move |style, dragged, _, _| {
                                if !dragged.folder.is_empty() {
                                    style
                                        .bg(arc.space_accent_soft)
                                        .border_1()
                                        .border_color(arc.space_accent)
                                        .text_color(arc.space_accent)
                                } else {
                                    style
                                }
                            })
                            .on_drop(cx.listener(|this, dragged: &DraggedTemplate, _, cx| {
                                if !dragged.folder.is_empty() {
                                    let _ = this.studio.update(cx, |studio, cx| {
                                        studio.move_template_to_folder(&dragged.id, "", None, cx);
                                    });
                                }
                            }))
                            .drag_over::<DraggedFolder>(move |style, dragged, _, _| {
                                if dragged.path.contains(" / ") {
                                    style
                                        .bg(arc.space_accent_soft)
                                        .border_1()
                                        .border_color(arc.space_accent)
                                        .text_color(arc.space_accent)
                                } else {
                                    style
                                }
                            })
                            .on_drop(cx.listener(|this, dragged: &DraggedFolder, _, cx| {
                                if dragged.path.contains(" / ") {
                                    let _ = this.studio.update(cx, |studio, cx| {
                                        studio.move_or_reorder_folder(
                                            &dragged.id,
                                            &dragged.path,
                                            None,
                                            "",
                                            cx,
                                        );
                                    });
                                }
                            }))
                            .child("Drop here to move to root"),
                    ),
            )
            .into_any_element()
    }
}

/// Helper to create a blank template request spec with optional folder.
pub fn default_new_template_request() -> RequestSpec {
    RequestSpec {
        method: HttpMethod::GET,
        url: "{{baseUrl}}/".into(),
        ..Default::default()
    }
}

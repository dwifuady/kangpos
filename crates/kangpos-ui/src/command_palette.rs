use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kangpos_core::{HttpMethod, ThemePreference};

use crate::motion::animate_card_enter;
use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, method_color, parse_hex_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    #[default]
    NewTab,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteSection {
    NewTabTemplates,
    QuickActions,
    Environments,
    OpenTabs,
    Spaces,
    Commands,
}

impl PaletteSection {
    pub fn heading(self) -> &'static str {
        match self {
            Self::NewTabTemplates => "NEW TAB · TEMPLATES",
            Self::QuickActions => "QUICK ACTIONS",
            Self::Environments => "ENVIRONMENTS",
            Self::OpenTabs => "OPEN TABS",
            Self::Spaces => "SPACES",
            Self::Commands => "COMMANDS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteAction {
    NewBlankTab,
    NewTabFromTemplate(String),
    SwitchTab(String),
    SwitchSpace(String),
    SwitchEnvironment(Option<String>),
    SendRequest,
    UpdateTemplate,
    SaveAsTemplate,
    CopyAsCurl,
    ImportCurlFromClipboard,
    ToggleRail,
    ToggleTemplatesPane,
    ToggleResponsePane,
    ManageEnvironments,
    ImportFile,
    CreateSpace,
    EditSpace,
    OpenHistory,
    OpenSettings,
    CheckForUpdates,
    SetTheme(ThemePreference),
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub section: PaletteSection,
    pub title: String,
    pub subtitle: Option<String>,
    pub method: Option<HttpMethod>,
    pub badge: Option<String>,
    pub shortcut: Option<&'static str>,
    pub icon: IconName,
    pub icon_tint: Option<Hsla>,
    pub keywords: String,
    pub action: PaletteAction,
}

#[derive(Debug, Clone)]
pub struct PaletteTemplateSummary {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub method: HttpMethod,
    pub url: String,
    pub is_pinned: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteTabSummary {
    pub id: String,
    pub title: String,
    pub method: HttpMethod,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteEnvSummary {
    pub id: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteSpaceSummary {
    pub id: String,
    pub name: String,
    pub color: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteSnapshot {
    pub space_color: Hsla,
    pub has_active_tab: bool,
    pub active_tab_has_template: bool,
    pub is_dark: bool,
    pub templates: Vec<PaletteTemplateSummary>,
    pub tabs: Vec<PaletteTabSummary>,
    pub environments: Vec<PaletteEnvSummary>,
    pub spaces: Vec<PaletteSpaceSummary>,
}

fn score_item(query_lower: &str, item: &PaletteItem) -> Option<i32> {
    if query_lower.is_empty() {
        return Some(100);
    }
    let title = item.title.to_ascii_lowercase();
    let sub = item
        .subtitle
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let kw = item.keywords.to_ascii_lowercase();

    if title == query_lower {
        return Some(1000);
    }
    if title.starts_with(query_lower) {
        return Some(750);
    }
    if title.contains(query_lower) {
        return Some(500);
    }
    let combined = format!("{title} {sub} {kw}");
    let tokens: Vec<&str> = query_lower.split_whitespace().collect();
    if tokens.iter().all(|tok| combined.contains(tok)) {
        return Some(350);
    }
    None
}

pub fn build_palette_items(
    mode: PaletteMode,
    snapshot: &PaletteSnapshot,
    query: &str,
) -> Vec<PaletteItem> {
    let q = query.trim().to_ascii_lowercase();
    let mut all = Vec::new();

    // Blank request is always the first option in NewTab mode (KangPos rule 7).
    all.push(PaletteItem {
        id: "new-blank".into(),
        section: PaletteSection::NewTabTemplates,
        title: "Blank request".into(),
        subtitle: Some("Open an empty request tab".into()),
        method: None,
        badge: None,
        shortcut: Some("Ctrl+T"),
        icon: IconName::Plus,
        icon_tint: Some(snapshot.space_color),
        keywords: "blank new empty request tab".into(),
        action: PaletteAction::NewBlankTab,
    });

    // Pinned templates first, then all others.
    let mut sorted_templates = snapshot.templates.clone();
    sorted_templates.sort_by(|a, b| {
        b.is_pinned
            .cmp(&a.is_pinned)
            .then_with(|| a.folder.cmp(&b.folder))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });

    for tpl in &sorted_templates {
        let subtitle = if tpl.folder.is_empty() {
            (!tpl.url.is_empty()).then(|| tpl.url.clone())
        } else {
            Some(tpl.folder.clone())
        };
        all.push(PaletteItem {
            id: format!("tpl-{}", tpl.id),
            section: PaletteSection::NewTabTemplates,
            title: tpl.name.clone(),
            subtitle,
            method: Some(tpl.method),
            badge: tpl.is_pinned.then(|| "Pinned".into()),
            shortcut: None,
            icon: IconName::Globe,
            icon_tint: None,
            keywords: format!(
                "{} {} {} {}",
                tpl.method.as_str(),
                tpl.folder,
                tpl.url,
                tpl.name
            ),
            action: PaletteAction::NewTabFromTemplate(tpl.id.clone()),
        });
    }

    if mode == PaletteMode::Commands {
        if snapshot.has_active_tab {
            all.push(PaletteItem {
                id: "cmd-send".into(),
                section: PaletteSection::QuickActions,
                title: "Send Request".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: Some("Ctrl+Enter"),
                icon: IconName::Play,
                icon_tint: Some(snapshot.space_color),
                keywords: "send run execute request".into(),
                action: PaletteAction::SendRequest,
            });
            if snapshot.active_tab_has_template {
                all.push(PaletteItem {
                    id: "cmd-update-tpl".into(),
                    section: PaletteSection::QuickActions,
                    title: "Update Template from Tab".into(),
                    subtitle: Some("Write current tab changes back to its template".into()),
                    method: None,
                    badge: None,
                    shortcut: Some("Ctrl+S"),
                    icon: IconName::Check,
                    icon_tint: None,
                    keywords: "update save template".into(),
                    action: PaletteAction::UpdateTemplate,
                });
            }
            all.push(PaletteItem {
                id: "cmd-save-tpl".into(),
                section: PaletteSection::QuickActions,
                title: "Save as New Template…".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Layers,
                icon_tint: None,
                keywords: "save new template".into(),
                action: PaletteAction::SaveAsTemplate,
            });
            all.push(PaletteItem {
                id: "cmd-curl".into(),
                section: PaletteSection::QuickActions,
                title: "Copy Request as cURL".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Copy,
                icon_tint: None,
                keywords: "copy curl export command".into(),
                action: PaletteAction::CopyAsCurl,
            });
        }

        for env in &snapshot.environments {
            all.push(PaletteItem {
                id: format!("env-{}", env.id),
                section: PaletteSection::Environments,
                title: env.name.clone(),
                subtitle: Some("Switch active environment".into()),
                method: None,
                badge: env.is_active.then(|| "Active".into()),
                shortcut: None,
                icon: IconName::Key,
                icon_tint: env.is_active.then_some(snapshot.space_color),
                keywords: format!("environment env {}", env.name),
                action: PaletteAction::SwitchEnvironment(Some(env.id.clone())),
            });
        }

        for tab in &snapshot.tabs {
            all.push(PaletteItem {
                id: format!("tab-{}", tab.id),
                section: PaletteSection::OpenTabs,
                title: tab.title.clone(),
                subtitle: Some("Switch to open tab".into()),
                method: Some(tab.method),
                badge: tab.is_active.then(|| "Current".into()),
                shortcut: None,
                icon: IconName::FileCode,
                icon_tint: None,
                keywords: format!("tab {} {}", tab.method.as_str(), tab.title),
                action: PaletteAction::SwitchTab(tab.id.clone()),
            });
        }

        for space in &snapshot.spaces {
            all.push(PaletteItem {
                id: format!("space-{}", space.id),
                section: PaletteSection::Spaces,
                title: space.name.clone(),
                subtitle: Some("Switch workspace".into()),
                method: None,
                badge: space.is_active.then(|| "Active".into()),
                shortcut: None,
                icon: IconName::Box,
                icon_tint: Some(parse_hex_color(&space.color)),
                keywords: format!("space workspace {}", space.name),
                action: PaletteAction::SwitchSpace(space.id.clone()),
            });
        }

        all.extend([
            PaletteItem {
                id: "cmd-import-curl".into(),
                section: PaletteSection::Commands,
                title: "Import cURL from Clipboard".into(),
                subtitle: Some("Parse a copied cURL command into a request".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::ClipboardPaste,
                icon_tint: None,
                keywords: "import paste curl clipboard bash cmd".into(),
                action: PaletteAction::ImportCurlFromClipboard,
            },
            PaletteItem {
                id: "cmd-history".into(),
                section: PaletteSection::Commands,
                title: "Open Request History".into(),
                subtitle: Some("Browse, filter, and reopen past requests".into()),
                method: None,
                badge: None,
                shortcut: Some("Ctrl+H"),
                icon: IconName::Clock,
                icon_tint: None,
                keywords: "history log recent requests past runs".into(),
                action: PaletteAction::OpenHistory,
            },
            PaletteItem {
                id: "cmd-manage-envs".into(),
                section: PaletteSection::Commands,
                title: "Manage Environments…".into(),
                subtitle: Some("Edit environment variables and secrets".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Key,
                icon_tint: None,
                keywords: "environment variables secrets".into(),
                action: PaletteAction::ManageEnvironments,
            },
            PaletteItem {
                id: "cmd-import".into(),
                section: PaletteSection::Commands,
                title: "Import Postman / OpenAPI…".into(),
                subtitle: Some("Import JSON or YAML collection, environment, or spec".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::FolderOpen,
                icon_tint: None,
                keywords: "import postman openapi swagger json yaml".into(),
                action: PaletteAction::ImportFile,
            },
            PaletteItem {
                id: "cmd-toggle-templates".into(),
                section: PaletteSection::Commands,
                title: "Toggle Templates Pane".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: Some("Ctrl+B"),
                icon: IconName::Layers,
                icon_tint: None,
                keywords: "toggle templates pinned schema pane drawer".into(),
                action: PaletteAction::ToggleTemplatesPane,
            },
            PaletteItem {
                id: "cmd-toggle-rail".into(),
                section: PaletteSection::Commands,
                title: "Toggle Left Sidebar".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: Some("Ctrl+\\"),
                icon: IconName::PanelLeftClose,
                icon_tint: None,
                keywords: "toggle sidebar rail".into(),
                action: PaletteAction::ToggleRail,
            },
            PaletteItem {
                id: "cmd-toggle-response".into(),
                section: PaletteSection::Commands,
                title: "Toggle Response Pane".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::PanelBottomOpen,
                icon_tint: None,
                keywords: "toggle response results pane".into(),
                action: PaletteAction::ToggleResponsePane,
            },
            PaletteItem {
                id: "cmd-new-space".into(),
                section: PaletteSection::Commands,
                title: "New Space…".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Plus,
                icon_tint: None,
                keywords: "create new space workspace".into(),
                action: PaletteAction::CreateSpace,
            },
            PaletteItem {
                id: "cmd-edit-space".into(),
                section: PaletteSection::Commands,
                title: "Space Settings & Folder Sync…".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Link,
                icon_tint: None,
                keywords: "space settings folder sync yaml git".into(),
                action: PaletteAction::EditSpace,
            },
            PaletteItem {
                id: "cmd-settings".into(),
                section: PaletteSection::Commands,
                title: "Open Settings".into(),
                subtitle: None,
                method: None,
                badge: None,
                shortcut: Some("Ctrl+,"),
                icon: IconName::Settings,
                icon_tint: None,
                keywords: "settings preferences theme timeout".into(),
                action: PaletteAction::OpenSettings,
            },
            PaletteItem {
                id: "cmd-check-updates".into(),
                section: PaletteSection::Commands,
                title: "Check for Updates".into(),
                subtitle: Some("Check GitHub Releases for a newer KangPos build".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::CircleArrowDown,
                icon_tint: None,
                keywords: "update upgrade release version check".into(),
                action: PaletteAction::CheckForUpdates,
            },
            PaletteItem {
                id: "cmd-theme-toggle".into(),
                section: PaletteSection::Commands,
                title: if snapshot.is_dark {
                    "Switch to Light Theme".into()
                } else {
                    "Switch to Dark Theme".into()
                },
                subtitle: None,
                method: None,
                badge: None,
                shortcut: None,
                icon: if snapshot.is_dark {
                    IconName::Sun
                } else {
                    IconName::Moon
                },
                icon_tint: None,
                keywords: "theme dark light appearance".into(),
                action: PaletteAction::SetTheme(if snapshot.is_dark {
                    ThemePreference::Light
                } else {
                    ThemePreference::Dark
                }),
            },
        ]);
    }

    if q.is_empty() {
        return all;
    }

    let mut scored: Vec<(i32, usize, PaletteItem)> = all
        .into_iter()
        .enumerate()
        .filter_map(|(idx, item)| score_item(&q, &item).map(|s| (s, idx, item)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, item)| item).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn render_command_palette(
    mode: PaletteMode,
    input: &Entity<InputState>,
    scroll_handle: &ScrollHandle,
    items: &[PaletteItem],
    selected_idx: usize,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let mut rows: Vec<AnyElement> = Vec::with_capacity(items.len() + 6);
    let mut last_section: Option<PaletteSection> = None;

    for (idx, item) in items.iter().enumerate() {
        if last_section != Some(item.section) {
            last_section = Some(item.section);
            rows.push(
                div()
                    .px(px(12.0))
                    .pt(if idx == 0 { px(4.0) } else { px(10.0) })
                    .pb(px(4.0))
                    .text_size(px(10.0))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(palette.text_muted)
                    .child(item.section.heading())
                    .into_any_element(),
            );
        }

        let is_selected = idx == selected_idx;
        let action = item.action.clone();
        rows.push(
            h_flex()
                .id(gpui_kit::SharedString::from(format!(
                    "palette-item-{}",
                    item.id
                )))
                .h(px(36.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .cursor_pointer()
                .when(is_selected, |d| d.bg(arc.palette_selected_bg))
                .when(!is_selected, |d| d.hover(|s| s.bg(palette.subtle_hover)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.execute_palette_action(action.clone(), window, cx);
                }))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(if let Some(m) = item.method {
                            div()
                                .w(px(38.0))
                                .flex_shrink_0()
                                .font_family(mono_font.clone())
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(method_color(m, arc.is_dark))
                                .child(m.short_label())
                                .into_any_element()
                        } else {
                            Icon::new(item.icon)
                                .size(px(14.0))
                                .text_color(item.icon_tint.unwrap_or(palette.text_secondary))
                                .into_any_element()
                        })
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .truncate()
                                .child(item.title.clone()),
                        )
                        .when_some(item.subtitle.clone(), |row, sub| {
                            row.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_muted)
                                    .child(sub),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(6.0))
                        .when_some(item.badge.clone(), |row, b| {
                            row.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(arc.space_accent_soft)
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(arc.space_accent)
                                    .child(b),
                            )
                        })
                        .when_some(item.shortcut, |row, sc| {
                            row.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(arc.palette_kbd_bg)
                                    .text_size(px(10.0))
                                    .text_color(palette.text_muted)
                                    .child(sc),
                            )
                        }),
                )
                .into_any_element(),
        );
    }

    let item_count = items.len();

    div()
        .id("palette-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.42))
        .flex()
        .justify_center()
        .pt(px(72.0))
        .occlude()
        .on_key_down(
            cx.listener(move |this, event: &gpui_kit::KeyDownEvent, _, cx| {
                if item_count == 0 {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "down" => {
                        this.step_palette_selection(1, item_count, cx);
                    }
                    "up" => {
                        this.step_palette_selection(-1, item_count, cx);
                    }
                    _ => {}
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_command_palette(window, cx);
            }),
        )
        .child(animate_card_enter(
            v_flex()
                .id("palette-card")
                .w(px(580.0))
                .max_h(px(460.0))
                .rounded(px(14.0))
                .bg(arc.palette_bg)
                .border_1()
                .border_color(arc.palette_border)
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .h(px(46.0))
                        .px(px(14.0))
                        .border_b_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            Icon::new(match mode {
                                PaletteMode::NewTab => IconName::Plus,
                                PaletteMode::Commands => IconName::Search,
                            })
                            .size(px(15.0))
                            .text_color(arc.space_accent),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(input).appearance(false).bordered(false)),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(arc.palette_kbd_bg)
                                .text_size(px(10.0))
                                .text_color(palette.text_muted)
                                .child("Esc"),
                        ),
                )
                .child(
                    div()
                        .id("palette-results-scroll")
                        .flex_1()
                        .min_h(px(80.0))
                        .overflow_y_scroll()
                        .track_scroll(scroll_handle)
                        .p(px(6.0))
                        .child(if rows.is_empty() {
                            div()
                                .py(px(28.0))
                                .flex()
                                .justify_center()
                                .text_xs()
                                .text_color(palette.text_muted)
                                .child("No matching templates or commands.")
                                .into_any_element()
                        } else {
                            v_flex().gap(px(1.0)).children(rows).into_any_element()
                        }),
                )
                .child(
                    h_flex()
                        .h(px(30.0))
                        .px(px(14.0))
                        .border_t_1()
                        .border_color(palette.hairline_subtle)
                        .items_center()
                        .justify_between()
                        .text_size(px(10.5))
                        .text_color(palette.text_muted)
                        .child("↑↓ Navigate · Enter Select · Esc Close")
                        .child(match mode {
                            PaletteMode::NewTab => "New Tab Picker",
                            PaletteMode::Commands => "Command Palette",
                        }),
                ),
            "palette-card-enter",
            -10.0,
        ))
        .into_any_element()
}

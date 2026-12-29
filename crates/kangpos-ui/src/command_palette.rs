use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kangpos_core::{HttpMethod, ThemePreference};
use studio_shell::palette::{
    PaletteShellProps, child_index_for_sectioned_item, render_palette_shell, score_palette_match,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, method_color, parse_hex_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    #[default]
    NewTab,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteScope {
    #[default]
    All,
    Templates,
    Environments,
    Commands,
    Tabs,
}

impl PaletteScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Templates,
        Self::Environments,
        Self::Commands,
        Self::Tabs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Templates => "Templates",
            Self::Environments => "Environments",
            Self::Commands => "Commands",
            Self::Tabs => "Tabs & Spaces",
        }
    }

    pub fn prefix_hint(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Templates => Some("/"),
            Self::Environments => Some("@"),
            Self::Commands => Some(">"),
            Self::Tabs => Some("#"),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Templates,
            Self::Templates => Self::Environments,
            Self::Environments => Self::Commands,
            Self::Commands => Self::Tabs,
            Self::Tabs => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Tabs,
            Self::Templates => Self::All,
            Self::Environments => Self::Templates,
            Self::Commands => Self::Environments,
            Self::Tabs => Self::Commands,
        }
    }
}

pub fn parse_query_scope(scope: PaletteScope, raw_query: &str) -> (PaletteScope, &str) {
    let trimmed = raw_query.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        (PaletteScope::Commands, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('@') {
        (PaletteScope::Environments, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('/') {
        (PaletteScope::Templates, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('#') {
        (PaletteScope::Tabs, rest.trim())
    } else {
        (scope, trimmed)
    }
}

pub fn strip_scope_prefix(raw_query: &str) -> &str {
    let trimmed = raw_query.trim_start();
    trimmed
        .strip_prefix('>')
        .or_else(|| trimmed.strip_prefix('@'))
        .or_else(|| trimmed.strip_prefix('/'))
        .or_else(|| trimmed.strip_prefix('#'))
        .map(str::trim_start)
        .unwrap_or(raw_query)
}

pub fn child_index_for_palette_item(items: &[PaletteItem], item_idx: usize) -> usize {
    child_index_for_sectioned_item(items.iter().map(|it| it.section), item_idx)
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
    ExportPostmanCollection,
    ExportPostmanEnvironment,
    CreateSpace,
    EditSpace,
    ManageWorkspaces,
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
    score_palette_match(
        query_lower,
        &item.title,
        item.subtitle.as_deref(),
        &item.keywords,
    )
}

pub fn build_palette_items(
    mode: PaletteMode,
    scope: PaletteScope,
    snapshot: &PaletteSnapshot,
    raw_query: &str,
) -> Vec<PaletteItem> {
    let (effective_scope, stripped) = parse_query_scope(scope, raw_query);
    let q = stripped.to_ascii_lowercase();
    let mut all = Vec::new();

    let include_templates = matches!(effective_scope, PaletteScope::All | PaletteScope::Templates);
    let include_commands = match effective_scope {
        PaletteScope::Commands => true,
        PaletteScope::All => mode == PaletteMode::Commands || !q.is_empty(),
        _ => false,
    };
    let include_envs = match effective_scope {
        PaletteScope::Environments => true,
        PaletteScope::All => mode == PaletteMode::Commands || !q.is_empty(),
        _ => false,
    };
    let include_tabs_and_spaces = match effective_scope {
        PaletteScope::Tabs => true,
        PaletteScope::All => mode == PaletteMode::Commands || !q.is_empty(),
        _ => false,
    };

    if include_templates {
        // Blank request is always the first option in Templates / NewTab (KangPos rule 7).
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
    }

    if include_commands && snapshot.has_active_tab {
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

    if include_envs {
        let has_active_env = snapshot.environments.iter().any(|e| e.is_active);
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
        if effective_scope == PaletteScope::Environments {
            if has_active_env {
                all.push(PaletteItem {
                    id: "env-clear-active".into(),
                    section: PaletteSection::Environments,
                    title: "No Environment".into(),
                    subtitle: Some("Clear the active environment for this space".into()),
                    method: None,
                    badge: None,
                    shortcut: None,
                    icon: IconName::X,
                    icon_tint: None,
                    keywords: "clear none disable environment env".into(),
                    action: PaletteAction::SwitchEnvironment(None),
                });
            }
            all.push(PaletteItem {
                id: "env-scope-manage".into(),
                section: PaletteSection::Environments,
                title: "Manage Environments…".into(),
                subtitle: Some("Create, edit variables, and manage secrets".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Settings,
                icon_tint: None,
                keywords: "manage create edit environment variables secrets".into(),
                action: PaletteAction::ManageEnvironments,
            });
            all.push(PaletteItem {
                id: "env-scope-export".into(),
                section: PaletteSection::Environments,
                title: "Export Active Environment to Postman…".into(),
                subtitle: Some("Save active environment as Postman Environment JSON".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Download,
                icon_tint: None,
                keywords: "export postman environment env json".into(),
                action: PaletteAction::ExportPostmanEnvironment,
            });
        }
    }

    if include_tabs_and_spaces {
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
    }

    if include_commands {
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
                id: "cmd-export-postman-collection".into(),
                section: PaletteSection::Commands,
                title: "Export Space to Postman Collection…".into(),
                subtitle: Some("Save templates and folders as Postman Collection v2.1 JSON".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Download,
                icon_tint: None,
                keywords: "export postman collection json backup share".into(),
                action: PaletteAction::ExportPostmanCollection,
            },
            PaletteItem {
                id: "cmd-export-postman-env".into(),
                section: PaletteSection::Commands,
                title: "Export Active Environment to Postman…".into(),
                subtitle: Some(
                    "Save active environment as Postman Environment JSON (secrets omitted)".into(),
                ),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Download,
                icon_tint: None,
                keywords: "export postman environment env variables json".into(),
                action: PaletteAction::ExportPostmanEnvironment,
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
                id: "cmd-manage-workspaces".into(),
                section: PaletteSection::Commands,
                title: "Manage Workspaces".into(),
                subtitle: Some("Reorder, hide, edit, or delete workspaces".into()),
                method: None,
                badge: None,
                shortcut: None,
                icon: IconName::Folder,
                icon_tint: None,
                keywords: "manage workspaces spaces organize hide show reorder".into(),
                action: PaletteAction::ManageWorkspaces,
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
    active_scope: PaletteScope,
    input: &Entity<InputState>,
    scroll_handle: &ScrollHandle,
    items: &[PaletteItem],
    selected_idx: usize,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let raw_query = input.read(cx).value();
    let (effective_scope, _) = parse_query_scope(active_scope, raw_query.as_str());

    let scope_row = h_flex()
        .px(px(14.0))
        .py(px(7.0))
        .gap(px(5.0))
        .items_center()
        .border_b_1()
        .border_color(palette.hairline_subtle)
        .children(PaletteScope::ALL.iter().copied().map(|scope| {
            let is_active = effective_scope == scope;
            let is_manual = active_scope == scope;
            h_flex()
                .id(SharedString::from(format!(
                    "palette-scope-{}",
                    scope.label()
                )))
                .px(px(9.0))
                .py(px(3.5))
                .rounded(px(7.0))
                .gap(px(4.0))
                .items_center()
                .cursor_pointer()
                .text_size(px(11.5))
                .font_weight(if is_active {
                    gpui_kit::FontWeight::SEMIBOLD
                } else {
                    gpui_kit::FontWeight::MEDIUM
                })
                .when(is_active, |el| {
                    el.bg(arc.space_accent_soft).text_color(arc.space_accent)
                })
                .when(!is_active, |el| {
                    el.text_color(palette.text_muted)
                        .hover(|s| s.bg(palette.subtle_hover).text_color(palette.text_primary))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let target = if is_manual && scope != PaletteScope::All {
                        PaletteScope::All
                    } else {
                        scope
                    };
                    this.set_palette_scope(target, window, cx);
                }))
                .when_some(scope.prefix_hint(), |row, hint| {
                    row.child(div().text_size(px(10.5)).opacity(0.65).child(hint))
                })
                .child(scope.label())
        }))
        .into_any_element();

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
    let item_count_label = if item_count == 1 {
        "1 item".to_string()
    } else {
        format!("{item_count} items")
    };
    let entity_keys = cx.entity().downgrade();
    let entity_dismiss = cx.entity().downgrade();

    render_palette_shell(
        PaletteShellProps {
            backdrop_id: "palette-backdrop".into(),
            card_id: "palette-card".into(),
            enter_id: "palette-card-enter".into(),
            scroll_id: "palette-results-scroll".into(),
            icon: match mode {
                PaletteMode::NewTab => IconName::Search,
                PaletteMode::Commands => IconName::Command,
            },
            width: 580.0,
            max_height: 492.0,
            top_padding: 72.0,
            empty_text: "No matching templates, environments, or commands.".into(),
            footer_left: "↑↓ Navigate · ↵ Select · Tab Filter · Esc Close".into(),
            footer_right: item_count_label.into(),
        },
        Some(input),
        scroll_handle,
        Some(scope_row),
        rows,
        arc,
        palette,
        move |event, _, cx| {
            if item_count == 0 {
                return;
            }
            let _ = entity_keys.update(cx, |this, cx| match event.keystroke.key.as_str() {
                "down" => this.step_palette_selection(1, item_count, cx),
                "up" => this.step_palette_selection(-1, item_count, cx),
                _ => {}
            });
        },
        move |_, window, cx| {
            let _ = entity_dismiss.update(cx, |this, cx| {
                this.close_command_palette(window, cx);
            });
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> PaletteSnapshot {
        PaletteSnapshot {
            space_color: parse_hex_color("#6366F1"),
            has_active_tab: true,
            active_tab_has_template: true,
            is_dark: true,
            templates: vec![PaletteTemplateSummary {
                id: "t1".into(),
                name: "Get Orders".into(),
                folder: "Orders".into(),
                method: HttpMethod::GET,
                url: "{{baseUrl}}/orders".into(),
                is_pinned: true,
            }],
            tabs: vec![PaletteTabSummary {
                id: "tab1".into(),
                title: "Get Orders".into(),
                method: HttpMethod::GET,
                is_active: true,
            }],
            environments: vec![PaletteEnvSummary {
                id: "e1".into(),
                name: "Production".into(),
                is_active: true,
            }],
            spaces: vec![PaletteSpaceSummary {
                id: "s1".into(),
                name: "Payments".into(),
                color: "#6366F1".into(),
                is_active: true,
            }],
        }
    }

    #[test]
    fn scope_prefix_parsing_overrides_manual_scope() {
        assert_eq!(
            parse_query_scope(PaletteScope::All, ">export"),
            (PaletteScope::Commands, "export")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "@prod"),
            (PaletteScope::Environments, "prod")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "/orders"),
            (PaletteScope::Templates, "orders")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "#payments"),
            (PaletteScope::Tabs, "payments")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::Commands, "theme"),
            (PaletteScope::Commands, "theme")
        );
    }

    #[test]
    fn scoped_palette_filters_to_matching_sections() {
        let snap = sample_snapshot();

        let cmds = build_palette_items(PaletteMode::NewTab, PaletteScope::All, &snap, ">export");
        assert!(!cmds.is_empty());
        assert!(cmds.iter().all(|i| {
            matches!(
                i.section,
                PaletteSection::Commands | PaletteSection::QuickActions
            )
        }));

        let envs = build_palette_items(PaletteMode::Commands, PaletteScope::All, &snap, "@prod");
        assert!(!envs.is_empty());
        assert!(
            envs.iter()
                .all(|i| i.section == PaletteSection::Environments)
        );

        let tpls = build_palette_items(PaletteMode::Commands, PaletteScope::All, &snap, "/order");
        assert_eq!(tpls.len(), 1);
        assert_eq!(tpls[0].section, PaletteSection::NewTabTemplates);

        let tabs = build_palette_items(PaletteMode::Commands, PaletteScope::All, &snap, "#pay");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].section, PaletteSection::Spaces);
    }
}

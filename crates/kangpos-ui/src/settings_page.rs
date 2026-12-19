use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use kangpos_core::ThemePreference;
use kangpos_core::http::SendOptions;
use studio_shell::settings::{
    SettingsNavItem, find_mcp_binary, render_about_card, render_settings_shell,
    render_updates_settings_section,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};
use crate::update_banner::UpdateState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Appearance,
    Requests,
    Mcp,
    Updates,
    About,
}

pub struct SettingsPageState {
    pub active_section: SettingsSection,
    pub section_gen: u64,
    pub nav_collapsed: bool,
}

impl Default for SettingsPageState {
    fn default() -> Self {
        Self {
            active_section: SettingsSection::Appearance,
            section_gen: 0,
            nav_collapsed: false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_page(
    page: &SettingsPageState,
    theme_pref: ThemePreference,
    animations_enabled: bool,
    check_for_updates: bool,
    update: &UpdateState,
    send_options: SendOptions,
    db_path: &Path,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    window: &mut Window,
    cx: &mut Context<KangPosView>,
) -> impl IntoElement {
    let active_section = page.active_section;
    let nav_items = vec![
        SettingsNavItem {
            id: "appearance",
            label: "Appearance",
            icon: IconName::Palette,
            selected: active_section == SettingsSection::Appearance,
        },
        SettingsNavItem {
            id: "requests",
            label: "HTTP Requests",
            icon: IconName::Globe,
            selected: active_section == SettingsSection::Requests,
        },
        SettingsNavItem {
            id: "mcp",
            label: "MCP Server",
            icon: IconName::Terminal,
            selected: active_section == SettingsSection::Mcp,
        },
        SettingsNavItem {
            id: "updates",
            label: "Updates",
            icon: IconName::CircleArrowDown,
            selected: active_section == SettingsSection::Updates,
        },
        SettingsNavItem {
            id: "about",
            label: "About",
            icon: IconName::Info,
            selected: active_section == SettingsSection::About,
        },
    ];
    let content = match active_section {
        SettingsSection::Appearance => {
            render_appearance_section(theme_pref, animations_enabled, arc, palette, cx)
        }
        SettingsSection::Requests => render_requests_section(send_options, arc, palette, cx),
        SettingsSection::Mcp => render_mcp_section(arc, palette, cx),
        SettingsSection::Updates => render_updates_section(check_for_updates, update, palette, cx),
        SettingsSection::About => render_about_section(db_path, palette, cx),
    };
    let entity_toggle = cx.entity().downgrade();
    let entity_select = cx.entity().downgrade();

    render_settings_shell(
        page.nav_collapsed,
        page.section_gen,
        arc,
        palette,
        nav_items,
        content,
        window,
        cx,
        move |_, _, cx| {
            let _ = entity_toggle.update(cx, |this, cx| {
                if let Some(p) = this.settings_page.as_mut() {
                    p.nav_collapsed = !p.nav_collapsed;
                }
                cx.notify();
            });
        },
        move |id, _, cx| {
            let section = match id {
                "appearance" => SettingsSection::Appearance,
                "requests" => SettingsSection::Requests,
                "mcp" => SettingsSection::Mcp,
                "updates" => SettingsSection::Updates,
                _ => SettingsSection::About,
            };
            let _ = entity_select.update(cx, |this, cx| {
                if let Some(p) = this.settings_page.as_mut() {
                    p.active_section = section;
                    p.section_gen = p.section_gen.wrapping_add(1);
                }
                cx.notify();
            });
        },
    )
}

fn render_appearance_section(
    theme_pref: ThemePreference,
    animations_enabled: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let theme_card = |id: &'static str,
                      label: &'static str,
                      icon: IconName,
                      pref: ThemePreference,
                      cx: &mut Context<KangPosView>| {
        let active = theme_pref == pref;
        h_flex()
            .id(id)
            .h(px(40.0))
            .px(px(14.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(if active {
                arc.space_accent
            } else {
                palette.hairline
            })
            .bg(if active {
                arc.space_accent_soft
            } else {
                palette.card_bg
            })
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_theme_preference(pref, window, cx);
            }))
            .child(Icon::new(icon).size(px(14.0)).text_color(if active {
                arc.space_accent
            } else {
                palette.text_secondary
            }))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(if active {
                        arc.space_accent
                    } else {
                        palette.text_primary
                    })
                    .child(label),
            )
    };

    v_flex()
        .max_w(px(620.0))
        .gap(px(20.0))
        .child(
            v_flex()
                .gap(px(4.0))
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child("Appearance"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child("Match Larik SQL Studio's Mica frame and space-tinted theme."),
                ),
        )
        .child(
            v_flex()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child("Theme"),
                )
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .child(theme_card(
                            "theme-system",
                            "System",
                            IconName::SunMoon,
                            ThemePreference::System,
                            cx,
                        ))
                        .child(theme_card(
                            "theme-dark",
                            "Dark",
                            IconName::Moon,
                            ThemePreference::Dark,
                            cx,
                        ))
                        .child(theme_card(
                            "theme-light",
                            "Light",
                            IconName::Sun,
                            ThemePreference::Light,
                            cx,
                        )),
                ),
        )
        .child(
            h_flex()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .child("Interface Animations"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(palette.text_muted)
                                .child(
                                    "Smooth transitions for drawers, modals, and space switching.",
                                ),
                        ),
                )
                .child(
                    Switch::new("settings-animations-switch")
                        .checked(animations_enabled)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_animations_enabled(*checked, cx);
                        })),
                ),
        )
        .into_any_element()
}

fn render_requests_section(
    opts: SendOptions,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let timeout_choices: &[(u64, &str)] = &[
        (10_000, "10 s"),
        (30_000, "30 s"),
        (60_000, "60 s"),
        (120_000, "2 min"),
        (0, "No limit"),
    ];

    v_flex()
        .max_w(px(620.0))
        .gap(px(16.0))
        .child(
            v_flex()
                .gap(px(4.0))
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child("HTTP Requests"),
                )
                .child(
                    div().text_xs().text_color(palette.text_muted).child(
                        "Defaults for outgoing HTTP requests via reqwest + native TLS roots.",
                    ),
                ),
        )
        .child(
            v_flex()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(palette.text_primary)
                        .child("Request Timeout"),
                )
                .child(h_flex().gap(px(6.0)).children(timeout_choices.iter().map(
                    |(ms, label)| {
                        let ms = *ms;
                        let active = opts.timeout_ms == ms;
                        div()
                            .id(SharedString::from(format!("timeout-opt-{ms}")))
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(if active {
                                arc.space_accent_soft
                            } else {
                                palette.subtle_fill
                            })
                            .text_xs()
                            .font_weight(if active {
                                gpui_kit::FontWeight::SEMIBOLD
                            } else {
                                gpui_kit::FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                arc.space_accent
                            } else {
                                palette.text_secondary
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.update_send_options(|o| o.timeout_ms = ms, cx);
                            }))
                            .child(*label)
                    },
                ))),
        )
        .child(
            h_flex()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .child("Follow Redirects"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(palette.text_muted)
                                .child("Automatically follow up to 10 HTTP 3xx redirects."),
                        ),
                )
                .child(
                    Switch::new("settings-redirects-switch")
                        .checked(opts.follow_redirects)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.update_send_options(|o| o.follow_redirects = *checked, cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .child("Verify TLS Certificates"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(palette.text_muted)
                                .child(
                                    "Trusts both bundled roots and the Windows certificate store.",
                                ),
                        ),
                )
                .child(
                    Switch::new("settings-tls-switch")
                        .checked(opts.verify_tls)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.update_send_options(|o| o.verify_tls = *checked, cx);
                        })),
                ),
        )
        .into_any_element()
}

fn render_updates_section(
    check_for_updates: bool,
    update: &UpdateState,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let entity_toggle = cx.entity().downgrade();
    let entity_check = cx.entity().downgrade();
    render_updates_settings_section(
        "KangPos",
        "KangPos checks GitHub Releases once at launch. No workspace data or request details are sent.",
        check_for_updates,
        update,
        palette,
        move |enabled, _, cx| {
            let _ = entity_toggle.update(cx, |this, cx| {
                this.set_check_for_updates(enabled, cx);
            });
        },
        move |_, _, cx| {
            let _ = entity_check.update(cx, |this, cx| {
                this.check_for_updates_now(cx);
            });
        },
    )
}

fn resolve_mcp_binary_path() -> (String, bool) {
    if let Some(path) = find_mcp_binary("kangpos-mcp") {
        return (path.display().to_string(), true);
    }
    let bin_name = if cfg!(windows) {
        "kangpos-mcp.exe"
    } else {
        "kangpos-mcp"
    };
    (bin_name.to_string(), false)
}

fn build_mcp_config_json(command: &str, read_only: bool) -> String {
    let mut server = serde_json::Map::new();
    server.insert(
        "command".to_string(),
        serde_json::Value::String(command.to_string()),
    );
    if read_only {
        server.insert("args".to_string(), serde_json::json!(["--read-only"]));
    }
    let root = serde_json::json!({
        "mcpServers": {
            "kangpos": server
        }
    });
    serde_json::to_string_pretty(&root).unwrap_or_default()
}

fn render_mcp_section(
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let (mcp_path, mcp_exists) = resolve_mcp_binary_path();
    let config_json = build_mcp_config_json(&mcp_path, false);
    let readonly_config_json = build_mcp_config_json(&mcp_path, true);
    let path_for_copy = mcp_path.clone();
    let config_for_copy = config_json.clone();
    let readonly_for_copy = readonly_config_json.clone();

    div()
        .id("settings-mcp-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            v_flex()
                .max_w(px(640.0))
                .gap(px(18.0))
                .pb_6()
                .child(
                    v_flex()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child("MCP Server"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_muted)
                                .child(
                                    "Connect AI coding agents (Claude, Codex, Cursor, T3 Code) directly to your local KangPos workspaces over stdio.",
                                ),
                        ),
                )
        .child(
            v_flex()
                .p(px(14.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .gap(px(10.0))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.text_secondary)
                                        .child("Server Binary"),
                                )
                                .child(
                                    h_flex()
                                        .px(px(7.0))
                                        .h(px(20.0))
                                        .rounded(px(999.0))
                                        .items_center()
                                        .gap(px(4.0))
                                        .bg(if mcp_exists {
                                            arc.space_accent_soft
                                        } else {
                                            palette.subtle_hover
                                        })
                                        .child(
                                            Icon::new(if mcp_exists {
                                                IconName::CircleCheck
                                            } else {
                                                IconName::CircleAlert
                                            })
                                            .size(px(11.0))
                                            .text_color(if mcp_exists {
                                                arc.space_accent
                                            } else {
                                                palette.text_muted
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .text_color(if mcp_exists {
                                                    arc.space_accent
                                                } else {
                                                    palette.text_muted
                                                })
                                                .child(if mcp_exists {
                                                    "Ready"
                                                } else {
                                                    "Not found beside app"
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            Button::new("mcp-copy-path")
                                .outline()
                                .small()
                                .icon(Icon::new(IconName::Copy).size(px(12.0)))
                                .label("Copy Binary Path")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy_text_to_clipboard(
                                        &path_for_copy,
                                        "Copied MCP binary path",
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(arc.canvas_surface)
                        .border_1()
                        .border_color(palette.hairline_subtle)
                        .font_family(SharedString::from("Consolas"))
                        .text_size(px(11.5))
                        .text_color(palette.text_primary)
                        .child(SharedString::from(mcp_path)),
                ),
        )
        .child(
            v_flex()
                .p(px(14.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .gap(px(10.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child("Client Configuration JSON"),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(arc.canvas_surface)
                        .border_1()
                        .border_color(palette.hairline_subtle)
                        .font_family(SharedString::from("Consolas"))
                        .text_size(px(11.5))
                        .text_color(palette.text_primary)
                        .child(SharedString::from(config_json)),
                )
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .child(
                            Button::new("mcp-copy-config")
                                .primary()
                                .small()
                                .icon(Icon::new(IconName::Copy).size(px(12.0)))
                                .label("Copy Config JSON")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy_text_to_clipboard(
                                        &config_for_copy,
                                        "Copied MCP config JSON",
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("mcp-copy-readonly-config")
                                .outline()
                                .small()
                                .icon(Icon::new(IconName::Shield).size(px(12.0)))
                                .label("Copy Read-Only Config")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy_text_to_clipboard(
                                        &readonly_for_copy,
                                        "Copied read-only MCP config",
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
        .child(
            v_flex()
                .p(px(14.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child("Capabilities"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child(
                            "Agents can inspect spaces, folders, templates, history, and environments (with secret values masked), author and reorganize templates & folders, import cURL or OpenAPI/Postman specs, and execute requests with live UI sync and YAML folder sync.",
                        ),
                ),
        ),
        )
        .into_any_element()
}

fn render_about_section(
    db_path: &Path,
    palette: StudioPalette,
    cx: &Context<KangPosView>,
) -> AnyElement {
    render_about_card(
        "KangPos",
        "A template-first API client built with Rust & GPUI.",
        env!("CARGO_PKG_VERSION"),
        "MIT licensed",
        "Spaces, templates, environments, and history are stored in this SQLite database:",
        db_path,
        None,
        palette,
        cx,
    )
}

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use kangpos_core::ThemePreference;
use kangpos_core::http::SendOptions;

use crate::motion::{animate_page_enter, animate_section_enter, transition_px};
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
    let target_nav_width = if page.nav_collapsed {
        px(56.0)
    } else {
        px(210.0)
    };
    let nav_width = transition_px("settings-nav-width", target_nav_width, 160, window, cx);
    let collapsed = page.nav_collapsed;
    let active_section = page.active_section;
    let section_gen = page.section_gen;

    animate_page_enter(
        h_flex()
            .size_full()
            .rounded(px(11.0))
            .overflow_hidden()
            .child(
                v_flex()
                    .w(nav_width)
                    .h_full()
                    .flex_shrink_0()
                    .rounded_tl(px(11.0))
                    .rounded_bl(px(11.0))
                    .bg(arc.canvas_surface)
                    .border_r_1()
                    .border_color(palette.hairline_subtle)
                    .p(px(10.0))
                    .gap(px(3.0))
                    .child(
                        div()
                            .id("settings-nav-toggle")
                            .size(px(32.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.subtle_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(p) = this.settings_page.as_mut() {
                                    p.nav_collapsed = !p.nav_collapsed;
                                }
                                cx.notify();
                            }))
                            .child(
                                Icon::new(if collapsed {
                                    IconName::PanelLeftOpen
                                } else {
                                    IconName::PanelLeftClose
                                })
                                .size(px(14.5))
                                .text_color(palette.text_secondary),
                            ),
                    )
                    .child(div().h(px(6.0)))
                    .child(render_nav_item(
                        "appearance",
                        "Appearance",
                        IconName::Palette,
                        SettingsSection::Appearance,
                        active_section == SettingsSection::Appearance,
                        collapsed,
                        arc,
                        palette,
                        cx,
                    ))
                    .child(render_nav_item(
                        "requests",
                        "HTTP Requests",
                        IconName::Globe,
                        SettingsSection::Requests,
                        active_section == SettingsSection::Requests,
                        collapsed,
                        arc,
                        palette,
                        cx,
                    ))
                    .child(render_nav_item(
                        "mcp",
                        "MCP Server",
                        IconName::Terminal,
                        SettingsSection::Mcp,
                        active_section == SettingsSection::Mcp,
                        collapsed,
                        arc,
                        palette,
                        cx,
                    ))
                    .child(render_nav_item(
                        "updates",
                        "Updates",
                        IconName::CircleArrowDown,
                        SettingsSection::Updates,
                        active_section == SettingsSection::Updates,
                        collapsed,
                        arc,
                        palette,
                        cx,
                    ))
                    .child(render_nav_item(
                        "about",
                        "About",
                        IconName::Info,
                        SettingsSection::About,
                        active_section == SettingsSection::About,
                        collapsed,
                        arc,
                        palette,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_6()
                    .pt_4()
                    .pb_5()
                    .overflow_hidden()
                    .child(animate_section_enter(
                        div().size_full().child(match active_section {
                            SettingsSection::Appearance => render_appearance_section(
                                theme_pref,
                                animations_enabled,
                                arc,
                                palette,
                                cx,
                            ),
                            SettingsSection::Requests => {
                                render_requests_section(send_options, arc, palette, cx)
                            }
                            SettingsSection::Mcp => render_mcp_section(arc, palette, cx),
                            SettingsSection::Updates => {
                                render_updates_section(check_for_updates, update, palette, cx)
                            }
                            SettingsSection::About => render_about_section(db_path, palette),
                        }),
                        ElementId::NamedInteger("settings-section-enter".into(), section_gen),
                    )),
            ),
        "settings-page-enter",
    )
}

#[allow(clippy::too_many_arguments)]
fn render_nav_item(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    section: SettingsSection,
    selected: bool,
    collapsed: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("settings-nav-{id}")))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(10.0))
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .when(selected, |d| d.bg(arc.space_accent_soft))
        .when(!selected, |d| d.hover(|s| s.bg(palette.subtle_hover)))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(p) = this.settings_page.as_mut() {
                p.active_section = section;
                p.section_gen = p.section_gen.wrapping_add(1);
            }
            cx.notify();
        }))
        .child(Icon::new(icon).size(px(14.5)).text_color(if selected {
            arc.space_accent
        } else {
            palette.text_secondary
        }))
        .when(!collapsed, |row| {
            row.child(
                div()
                    .text_xs()
                    .font_weight(if selected {
                        gpui_kit::FontWeight::SEMIBOLD
                    } else {
                        gpui_kit::FontWeight::MEDIUM
                    })
                    .text_color(if selected {
                        arc.space_accent
                    } else {
                        palette.text_primary
                    })
                    .child(label),
            )
        })
        .into_any_element()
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
    let supported = update.supported();
    let busy = update.busy();
    let status = update.status_line(check_for_updates);
    let version = update.current_version().to_string();

    div()
        .id("settings-updates-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            v_flex()
                .max_w(px(640.0))
                .gap(px(14.0))
                .pb_6()
                .child(
                    v_flex()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child("Updates"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_muted)
                                .child(
                                    "KangPos can check GitHub Releases and install a newer build without leaving the app.",
                                ),
                        ),
                )
                .when(!supported, |col| {
                    col.child(
                        v_flex()
                            .p(px(14.0))
                            .gap(px(4.0))
                            .rounded(px(10.0))
                            .bg(palette.card_bg)
                            .border_1()
                            .border_color(palette.card_border)
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child("Automatic updates are off for this build"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .child(format!(
                                        "This build cannot replace its own files, so install new releases manually. Installed version {version}."
                                    )),
                            ),
                    )
                })
                .when(supported, |col| {
                    col.child(
                        v_flex()
                            .p(px(16.0))
                            .gap(px(14.0))
                            .rounded(px(10.0))
                            .bg(palette.card_bg)
                            .border_1()
                            .border_color(palette.card_border)
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_primary)
                                                    .child("Check for updates automatically"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(palette.text_muted)
                                                    .child(
                                                        "KangPos checks GitHub Releases once at launch. No workspace data or request details are sent.",
                                                    ),
                                            ),
                                    )
                                    .child(
                                        Switch::new("settings-updates-switch")
                                            .checked(check_for_updates)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.set_check_for_updates(*checked, cx);
                                            })),
                                    ),
                            )
                            .child(div().h(px(1.0)).w_full().bg(palette.card_border))
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(palette.text_secondary)
                                                    .child(SharedString::from(status)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(palette.text_muted)
                                                    .child(format!("Installed version {version}")),
                                            ),
                                    )
                                    .child(
                                        Button::new("updates-check-now")
                                            .outline()
                                            .small()
                                            .label("Check now")
                                            .disabled(busy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.check_for_updates_now(cx);
                                            })),
                                    ),
                            ),
                    )
                })
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.text_muted)
                        .child(
                            "Downloads are verified against the SHA-256 checksums published with each release. An update that fails verification is never installed.",
                        ),
                ),
        )
        .into_any_element()
}

fn resolve_mcp_binary_path() -> (String, bool) {
    let bin_name = if cfg!(windows) {
        "kangpos-mcp.exe"
    } else {
        "kangpos-mcp"
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(bin_name);
        let exists = candidate.exists();
        return (candidate.display().to_string(), exists);
    }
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

fn render_about_section(db_path: &Path, palette: StudioPalette) -> AnyElement {
    v_flex()
        .max_w(px(620.0))
        .gap(px(14.0))
        .child(
            div()
                .text_base()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(palette.text_primary)
                .child("KangPos"),
        )
        .child(
            div()
                .text_xs()
                .text_color(palette.text_secondary)
                .child(format!(
                    "Version {} · Template-first API client built with Rust & GPUI.",
                    env!("CARGO_PKG_VERSION")
                )),
        )
        .child(
            v_flex()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child("SQLite Database Path"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child(db_path.display().to_string()),
                ),
        )
        .into_any_element()
}

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px, rgb,
};
use kangpos_core::importers::ImportResult;
use kangpos_core::storage::Environment;
use kangpos_core::sync::SyncStatus;
use kangpos_core::{EnvVariable, SPACE_COLORS, env_variables_from_value};

use crate::completion::filter_folder_suggestions;
use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, parse_hex_color};
use crate::var_highlight::{sync_input_var_tokens, var_highlighted_input_simple};
use studio_shell::motion::animate_card_enter;
pub use studio_shell::rail::{WORKSPACE_ICONS, workspace_icon_name};

pub fn workspace_monogram(name: &str) -> String {
    studio_core::workspace_monogram(name, "K")
}

// ---------------------------------------------------------------------------
// Environment Editor Modal

pub struct EnvVarRowInputs {
    pub key: Entity<InputState>,
    pub value: Entity<InputState>,
    pub enabled: bool,
    pub secret: bool,
}

pub struct EnvModalState {
    pub selected_env_id: Option<String>,
    pub name_input: Entity<InputState>,
    pub rows: Vec<EnvVarRowInputs>,
}

impl EnvModalState {
    pub fn open(
        environments: &[Environment],
        active_env_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<KangPosView>,
    ) -> Self {
        let initial = active_env_id
            .and_then(|id| environments.iter().find(|e| e.id == id))
            .or_else(|| environments.first());
        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Environment name (e.g. Production, Dev)")
                .default_value(initial.map(|e| e.name.clone()).unwrap_or_default())
        });
        let rows = initial
            .map(|env| build_env_rows(&env_variables_from_value(&env.variables), window, cx))
            .unwrap_or_default();
        let state = Self {
            selected_env_id: initial.map(|e| e.id.clone()),
            name_input,
            rows,
        };
        state.sync_row_var_tokens(cx);
        state
    }

    pub fn load_env(
        &mut self,
        env: &Environment,
        window: &mut Window,
        cx: &mut Context<KangPosView>,
    ) {
        self.selected_env_id = Some(env.id.clone());
        self.name_input.update(cx, |s, cx| {
            s.set_value(env.name.clone(), window, cx);
        });
        self.rows = build_env_rows(&env_variables_from_value(&env.variables), window, cx);
        self.sync_row_var_tokens(cx);
    }

    pub fn sync_row_var_tokens(&self, cx: &mut gpui_kit::App) {
        let vars = self.collect_vars(cx);
        let empty_params = Vec::new();
        let empty_values = kangpos_core::ParamValues::new();
        let ctx = kangpos_core::variables::ResolveContext {
            params: &empty_params,
            param_values: &empty_values,
            env: &vars,
            locals: None,
        };
        for row in &self.rows {
            if !row.secret {
                sync_input_var_tokens(&row.value, &ctx, cx);
            }
        }
    }

    pub fn collect_vars(&self, cx: &gpui_kit::App) -> Vec<EnvVariable> {
        self.rows
            .iter()
            .filter_map(|r| {
                let key = r.key.read(cx).value().trim().to_string();
                let value = r.value.read(cx).value().to_string();
                if key.is_empty() && value.is_empty() {
                    return None;
                }
                Some(EnvVariable {
                    key,
                    value,
                    enabled: r.enabled,
                    secret: r.secret.then_some(true),
                })
            })
            .collect()
    }
}

pub fn build_env_rows(
    vars: &[EnvVariable],
    window: &mut Window,
    cx: &mut Context<KangPosView>,
) -> Vec<EnvVarRowInputs> {
    vars.iter()
        .map(|v| {
            let secret = v.is_secret();
            let key = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("variableName")
                    .default_value(v.key.clone())
            });
            let value = cx.new(|cx| {
                let mut s = InputState::new(window, cx)
                    .placeholder("value")
                    .default_value(v.value.clone());
                if secret {
                    s = s.masked(true);
                }
                s
            });
            EnvVarRowInputs {
                key,
                value,
                enabled: v.enabled,
                secret,
            }
        })
        .collect()
}

pub fn render_env_modal(
    modal: &EnvModalState,
    environments: &[Environment],
    active_env_id: Option<&str>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();

    div()
        .id("env-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.48))
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
            this.close_env_modal(window, cx);
        }))
        .child(animate_card_enter(
            v_flex()
                .id("env-modal-card")
                .w(px(720.0))
                .h(px(500.0))
                .rounded(px(14.0))
                .bg(palette.modal_bg)
                .border_1()
                .border_color(palette.card_border)
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .h(px(46.0))
                        .px(px(16.0))
                        .border_b_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Icon::new(IconName::Key)
                                        .size(px(15.0))
                                        .text_color(arc.space_accent),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.text_primary)
                                        .child("Environments"),
                                ),
                        )
                        .child(
                            div()
                                .id("env-modal-close")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_env_modal(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(14.0))
                                        .text_color(palette.text_muted),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .child(
                            // Left environment list
                            v_flex()
                                .w(px(190.0))
                                .h_full()
                                .border_r_1()
                                .border_color(palette.hairline)
                                .p(px(10.0))
                                .gap(px(4.0))
                                .child(
                                    h_flex()
                                        .id("env-create-btn")
                                        .h(px(30.0))
                                        .px(px(8.0))
                                        .mb(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(palette.subtle_fill)
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .items_center()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.create_new_environment(window, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Plus)
                                                .size(px(12.5))
                                                .text_color(palette.accent),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .text_color(palette.text_primary)
                                                .child("New environment"),
                                        ),
                                )
                                .children(environments.iter().map(|env| {
                                    let selected =
                                        modal.selected_env_id.as_deref() == Some(env.id.as_str());
                                    let is_active = active_env_id == Some(env.id.as_str());
                                    let eid = env.id.clone();
                                    h_flex()
                                        .id(SharedString::from(format!("env-list-{}", env.id)))
                                        .h(px(32.0))
                                        .px(px(8.0))
                                        .rounded(px(7.0))
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .when(selected, |d| d.bg(arc.space_accent_soft))
                                        .when(!selected, |d| d.hover(|s| s.bg(palette.subtle_hover)))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.select_env_in_modal(&eid, window, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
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
                                                .child(env.name.clone()),
                                        )
                                        .when(is_active, |row| {
                                            row.child(
                                                div()
                                                    .size(px(6.0))
                                                    .rounded_full()
                                                    .bg(palette.success),
                                            )
                                        })
                                })),
                        )
                        .child(
                            // Right variable editor
                            if let Some(sel_id) = modal.selected_env_id.clone() {
                                let sel_del = sel_id.clone();
                                let sel_act = sel_id.clone();
                                let sel_exp = sel_id.clone();
                                let is_active = active_env_id == Some(sel_id.as_str());
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .p(px(14.0))
                                    .gap(px(10.0))
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                h_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .h(px(32.0))
                                                    .px(px(10.0))
                                                    .rounded(px(7.0))
                                                    .bg(arc.canvas_bg)
                                                    .border_1()
                                                    .border_color(palette.hairline)
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(&modal.name_input)
                                                                .appearance(false)
                                                                .bordered(false)
                                                                .small(),
                                                        ),
                                                    ),
                                            )
                                            .when(!is_active, |row| {
                                                row.child(
                                                    div()
                                                        .id("env-set-active")
                                                        .h(px(32.0))
                                                        .px(px(10.0))
                                                        .rounded(px(7.0))
                                                        .bg(palette.subtle_fill)
                                                        .hover(|s| s.bg(palette.subtle_hover))
                                                        .flex()
                                                        .items_center()
                                                        .cursor_pointer()
                                                        .text_xs()
                                                        .text_color(palette.text_primary)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.set_active_environment(
                                                                    Some(sel_act.clone()),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child("Set Active"),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .id("env-delete-btn")
                                                    .size(px(32.0))
                                                    .rounded(px(7.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(palette.danger.opacity(0.16)))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.delete_environment(
                                                                &sel_del, window, cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(
                                                        Icon::new(IconName::Trash)
                                                            .size(px(13.0))
                                                            .text_color(palette.danger),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .id("env-vars-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .gap(px(6.0))
                                            .children(modal.rows.iter().enumerate().map(
                                                |(idx, row)| {
                                                    let enabled = row.enabled;
                                                    let secret = row.secret;
                                                    h_flex()
                                                        .id(("env-var-row", idx))
                                                        .gap(px(6.0))
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .id(("env-var-chk", idx))
                                                                .size(px(20.0))
                                                                .rounded(px(5.0))
                                                                .border_1()
                                                                .border_color(if enabled {
                                                                    palette.accent
                                                                } else {
                                                                    palette.hairline
                                                                })
                                                                .bg(if enabled {
                                                                    palette.accent_soft
                                                                } else {
                                                                    arc.canvas_bg
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.toggle_env_modal_row_enabled(idx, cx);
                                                                    },
                                                                ))
                                                                .when(enabled, |d| {
                                                                    d.child(
                                                                        Icon::new(IconName::Check)
                                                                            .size(px(11.0))
                                                                            .text_color(palette.accent),
                                                                    )
                                                                }),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .w(px(150.0))
                                                                .h(px(28.0))
                                                                .px(px(8.0))
                                                                .rounded(px(6.0))
                                                                .bg(arc.canvas_bg)
                                                                .border_1()
                                                                .border_color(palette.hairline)
                                                                .items_center()
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .font_family(
                                                                            mono_font.clone(),
                                                                        )
                                                                        .child(
                                                                            Input::new(&row.key)
                                                                                .appearance(false)
                                                                                .bordered(false)
                                                                                .xsmall(),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .h(px(28.0))
                                                                .px(px(8.0))
                                                                .rounded(px(6.0))
                                                                .bg(arc.canvas_bg)
                                                                .border_1()
                                                                .border_color(palette.hairline)
                                                                .items_center()
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .font_family(
                                                                            mono_font.clone(),
                                                                        )
                                                                        .child(
                                                                            var_highlighted_input_simple(
                                                                                &row.value,
                                                                                mono_font.clone(),
                                                                                arc,
                                                                                palette,
                                                                            )
                                                                            .xsmall(),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("env-var-secret", idx))
                                                                .size(px(26.0))
                                                                .rounded(px(6.0))
                                                                .bg(if secret {
                                                                    palette.warning.opacity(0.18)
                                                                } else {
                                                                    palette.subtle_fill
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.toggle_env_modal_row_secret(idx, window, cx);
                                                                    },
                                                                ))
                                                                .child(
                                                                    Icon::new(IconName::Lock)
                                                                        .size(px(11.5))
                                                                        .text_color(if secret {
                                                                            palette.warning
                                                                        } else {
                                                                            palette.text_muted
                                                                        }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("env-var-del", idx))
                                                                .size(px(24.0))
                                                                .rounded(px(5.0))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .hover(|s| {
                                                                    s.bg(palette
                                                                        .danger
                                                                        .opacity(0.16))
                                                                })
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.remove_env_modal_row(
                                                                            idx, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(
                                                                    Icon::new(IconName::Trash)
                                                                        .size(px(11.5))
                                                                        .text_color(
                                                                            palette.text_muted,
                                                                        ),
                                                                ),
                                                        )
                                                },
                                            ))
                                            .child(
                                                h_flex().pt(px(4.0)).child(
                                                    h_flex()
                                                        .id("env-var-add")
                                                        .h(px(28.0))
                                                        .px(px(10.0))
                                                        .rounded(px(6.0))
                                                        .bg(palette.subtle_fill)
                                                        .hover(|s| s.bg(palette.subtle_hover))
                                                        .items_center()
                                                        .gap(px(5.0))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.add_env_modal_row(window, cx);
                                                            },
                                                        ))
                                                        .child(
                                                            Icon::new(IconName::Plus)
                                                                .size(px(12.0))
                                                                .text_color(palette.text_secondary),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(palette.text_secondary)
                                                                .child("Add variable"),
                                                        ),
                                                ),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .pt(px(8.0))
                                            .border_t_1()
                                            .border_color(palette.hairline_subtle)
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(palette.text_muted)
                                                    .child("Secret values stay local and are omitted from folder sync."),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap(px(8.0))
                                                    .child(
                                                        h_flex()
                                                            .id("env-export-postman-btn")
                                                            .h(px(30.0))
                                                            .px(px(10.0))
                                                            .rounded(px(7.0))
                                                            .bg(palette.subtle_fill)
                                                            .hover(|s| s.bg(palette.subtle_hover))
                                                            .items_center()
                                                            .gap(px(5.0))
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .text_color(palette.text_primary)
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.trigger_export_postman_environment(
                                                                        Some(sel_exp.clone()),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(IconName::Download)
                                                                    .size(px(12.0))
                                                                    .text_color(palette.text_secondary),
                                                            )
                                                            .child("Export Postman"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("env-save-btn")
                                                            .h(px(30.0))
                                                            .px(px(14.0))
                                                            .rounded(px(7.0))
                                                            .bg(palette.accent)
                                                            .hover(|s| s.bg(palette.accent_hover))
                                                            .flex()
                                                            .items_center()
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .font_weight(
                                                                gpui_kit::FontWeight::SEMIBOLD,
                                                            )
                                                            .text_color(palette.accent_on)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.save_env_modal(cx);
                                                                },
                                                            ))
                                                            .child("Save"),
                                                    ),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .child("Create an environment on the left to add variables.")
                                    .into_any_element()
                            },
                        ),
                ),
            "env-modal-enter",
            -8.0,
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Space Settings & Folder Sync Modal

pub struct SpaceModalState {
    pub space_id: Option<String>,
    pub name_input: Entity<InputState>,
    pub color: String,
    pub icon: Option<String>,
    pub sync_dir: Option<String>,
    pub can_delete: bool,
    pub confirming_delete: bool,
}

impl SpaceModalState {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        space_id: Option<String>,
        name: &str,
        color: &str,
        icon: Option<String>,
        sync_dir: Option<String>,
        can_delete: bool,
        window: &mut Window,
        cx: &mut Context<KangPosView>,
    ) -> Self {
        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Space name (e.g. Payments, Internal API)")
                .default_value(name.to_string())
        });
        Self {
            space_id,
            name_input,
            color: color.to_string(),
            icon,
            sync_dir,
            can_delete,
            confirming_delete: false,
        }
    }
}

pub fn render_space_modal(
    modal: &SpaceModalState,
    sync_status: Option<&SyncStatus>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let is_edit = modal.space_id.is_some();

    div()
        .id("space-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.48))
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_space_modal(window, cx);
            }),
        )
        .child(animate_card_enter(
            v_flex()
                .id("space-modal-card")
                .w(px(500.0))
                .rounded(px(14.0))
                .bg(palette.modal_bg)
                .border_1()
                .border_color(palette.card_border)
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .h(px(46.0))
                        .px(px(16.0))
                        .border_b_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child(if is_edit {
                                    "Space Settings"
                                } else {
                                    "New Space"
                                }),
                        )
                        .child(
                            div()
                                .id("space-modal-close")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_space_modal(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(14.0))
                                        .text_color(palette.text_muted),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p(px(16.0))
                        .gap(px(14.0))
                        .child(
                            v_flex()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_secondary)
                                        .child("Name"),
                                )
                                .child(
                                    h_flex()
                                        .h(px(34.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(arc.canvas_bg)
                                        .border_1()
                                        .border_color(palette.hairline)
                                        .items_center()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(&modal.name_input)
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .small(),
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_secondary)
                                        .child("Space Color"),
                                )
                                .child(h_flex().gap(px(6.0)).flex_wrap().children(
                                    SPACE_COLORS.iter().enumerate().map(|(i, (_, hex))| {
                                        let selected = modal.color.eq_ignore_ascii_case(hex);
                                        let hex_str = (*hex).to_string();
                                        div()
                                            .id(("space-color-swatch", i))
                                            .size(px(24.0))
                                            .rounded_full()
                                            .bg(parse_hex_color(hex))
                                            .border_2()
                                            .border_color(if selected {
                                                palette.text_primary
                                            } else {
                                                gpui_kit::transparent_black()
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(m) = this.space_modal.as_mut() {
                                                    m.color = hex_str.clone();
                                                    cx.notify();
                                                }
                                            }))
                                    }),
                                )),
                        )
                        .child(
                            v_flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_secondary)
                                        .child("Icon"),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(5.0))
                                        .flex_wrap()
                                        .child({
                                            let selected = modal.icon.is_none();
                                            div()
                                                .id("space-icon-none")
                                                .h(px(28.0))
                                                .px(px(8.0))
                                                .rounded(px(7.0))
                                                .bg(if selected {
                                                    arc.space_accent_soft
                                                } else {
                                                    palette.subtle_fill
                                                })
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(if selected {
                                                    arc.space_accent
                                                } else {
                                                    palette.text_secondary
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(m) = this.space_modal.as_mut() {
                                                        m.icon = None;
                                                        cx.notify();
                                                    }
                                                }))
                                                .child("Letter")
                                        })
                                        .children(WORKSPACE_ICONS.iter().enumerate().map(
                                            |(i, (id, _, icon))| {
                                                let selected = modal.icon.as_deref() == Some(*id);
                                                let id_str = (*id).to_string();
                                                div()
                                                    .id(("space-icon-opt", i))
                                                    .size(px(28.0))
                                                    .rounded(px(7.0))
                                                    .bg(if selected {
                                                        arc.space_accent_soft
                                                    } else {
                                                        palette.subtle_fill
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(m) = this.space_modal.as_mut() {
                                                            m.icon = Some(id_str.clone());
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(
                                                        Icon::new(*icon).size(px(13.5)).text_color(
                                                            if selected {
                                                                arc.space_accent
                                                            } else {
                                                                palette.text_secondary
                                                            },
                                                        ),
                                                    )
                                            },
                                        )),
                                ),
                        )
                        .when(is_edit, |col| {
                            col.child(
                                v_flex()
                                    .p(px(10.0))
                                    .rounded(px(9.0))
                                    .bg(arc.canvas_bg)
                                    .border_1()
                                    .border_color(palette.hairline_subtle)
                                    .gap(px(8.0))
                                    .child(
                                        h_flex().items_center().justify_between().child(
                                            h_flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    Icon::new(IconName::Link)
                                                        .size(px(13.0))
                                                        .text_color(arc.space_accent),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                        .text_color(palette.text_primary)
                                                        .child("Folder Sync (YAML / Git)"),
                                                ),
                                        ),
                                    )
                                    .child(if let Some(dir) = &modal.sync_dir {
                                        v_flex()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(palette.text_secondary)
                                                    .truncate()
                                                    .child(dir.clone()),
                                            )
                                            .when_some(
                                                sync_status
                                                    .filter(|s| s.missing || !s.errors.is_empty()),
                                                |box_el, st| {
                                                    box_el.child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(palette.warning)
                                                            .child(if st.missing {
                                                                "Linked folder not found on disk."
                                                                    .to_string()
                                                            } else {
                                                                format!(
                                                                    "{} file sync error(s)",
                                                                    st.errors.len()
                                                                )
                                                            }),
                                                    )
                                                },
                                            )
                                            .child(
                                                h_flex()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .id("space-sync-reload")
                                                            .px(px(9.0))
                                                            .py(px(4.0))
                                                            .rounded(px(6.0))
                                                            .bg(palette.subtle_fill)
                                                            .hover(|s| s.bg(palette.subtle_hover))
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .text_color(palette.text_primary)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.reload_space_sync(cx);
                                                                },
                                                            ))
                                                            .child("Reload from disk"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("space-sync-unlink")
                                                            .px(px(9.0))
                                                            .py(px(4.0))
                                                            .rounded(px(6.0))
                                                            .bg(palette.danger.opacity(0.14))
                                                            .hover(|s| {
                                                                s.bg(palette.danger.opacity(0.22))
                                                            })
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .text_color(palette.danger)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.unlink_space_folder(cx);
                                                                },
                                                            ))
                                                            .child("Unlink"),
                                                    ),
                                            )
                                            .into_any_element()
                                    } else {
                                        h_flex()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("space-sync-link")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(palette.subtle_fill)
                                                    .hover(|s| s.bg(palette.subtle_hover))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .text_color(palette.text_primary)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.pick_link_space_folder(window, cx);
                                                    }))
                                                    .child("Link to folder…"),
                                            )
                                            .child(
                                                div()
                                                    .id("space-sync-open")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(palette.subtle_fill)
                                                    .hover(|s| s.bg(palette.subtle_hover))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .text_color(palette.text_secondary)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.pick_open_synced_workspace(window, cx);
                                                    }))
                                                    .child("Open synced folder…"),
                                            )
                                            .into_any_element()
                                    }),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_t_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .justify_between()
                        .child(if modal.can_delete && is_edit {
                            if modal.confirming_delete {
                                h_flex()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("space-confirm-delete")
                                            .h(px(30.0))
                                            .px(px(10.0))
                                            .rounded(px(7.0))
                                            .bg(palette.danger)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.confirm_delete_space_modal(window, cx);
                                            }))
                                            .child("Confirm delete"),
                                    )
                                    .child(
                                        div()
                                            .id("space-cancel-delete")
                                            .h(px(30.0))
                                            .px(px(8.0))
                                            .rounded(px(7.0))
                                            .bg(palette.subtle_fill)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(palette.text_secondary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(m) = this.space_modal.as_mut() {
                                                    m.confirming_delete = false;
                                                    cx.notify();
                                                }
                                            }))
                                            .child("Cancel"),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .id("space-delete-trigger")
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .hover(|s| s.bg(palette.danger.opacity(0.14)))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(palette.danger)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(m) = this.space_modal.as_mut() {
                                            m.confirming_delete = true;
                                            cx.notify();
                                        }
                                    }))
                                    .child("Delete space")
                                    .into_any_element()
                            }
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            h_flex()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("space-modal-cancel")
                                        .h(px(30.0))
                                        .px(px(12.0))
                                        .rounded(px(7.0))
                                        .bg(palette.subtle_fill)
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(palette.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_space_modal(window, cx);
                                        }))
                                        .child("Cancel"),
                                )
                                .child(
                                    div()
                                        .id("space-modal-save")
                                        .h(px(30.0))
                                        .px(px(14.0))
                                        .rounded(px(7.0))
                                        .bg(palette.accent)
                                        .hover(|s| s.bg(palette.accent_hover))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.accent_on)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.save_space_modal(window, cx);
                                        }))
                                        .child(if is_edit { "Save" } else { "Create" }),
                                ),
                        ),
                ),
            "space-modal-enter",
            -8.0,
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Template / Folder Prompt Modal

#[derive(Debug, Clone)]
pub enum PromptModalKind {
    SaveTabAsTemplate,
    NewTemplate,
    RenameTemplate { template_id: String },
    NewFolder,
    RenameFolder { folder_id: String },
}

pub struct PromptModalState {
    pub kind: PromptModalKind,
    pub primary_input: Entity<InputState>,
    pub folder_input: Option<Entity<InputState>>,
    pub existing_folders: Vec<String>,
    pub is_pinned: bool,
    pub _subs: Vec<Subscription>,
}

pub fn render_prompt_modal(
    modal: &PromptModalState,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let (title, primary_label, submit_label) = match &modal.kind {
        PromptModalKind::SaveTabAsTemplate => {
            ("Save as New Template", "Template name", "Save Template")
        }
        PromptModalKind::NewTemplate => ("New Template", "Template name", "Create"),
        PromptModalKind::RenameTemplate { .. } => ("Edit Template", "Template name", "Save"),
        PromptModalKind::NewFolder => (
            "New Folder",
            "Folder path (e.g. Contacts / Admin)",
            "Create Folder",
        ),
        PromptModalKind::RenameFolder { .. } => ("Rename Folder", "Folder path", "Rename"),
    };
    let show_pin_toggle = matches!(
        modal.kind,
        PromptModalKind::SaveTabAsTemplate
            | PromptModalKind::NewTemplate
            | PromptModalKind::RenameTemplate { .. }
    );

    div()
        .id("prompt-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.48))
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_prompt_modal(window, cx);
            }),
        )
        .child(animate_card_enter(
            v_flex()
                .id("prompt-modal-card")
                .w(px(440.0))
                .rounded(px(14.0))
                .bg(palette.modal_bg)
                .border_1()
                .border_color(palette.card_border)
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .h(px(44.0))
                        .px(px(16.0))
                        .border_b_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .id("prompt-modal-close")
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_prompt_modal(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(13.5))
                                        .text_color(palette.text_muted),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p(px(16.0))
                        .gap(px(12.0))
                        .child(
                            v_flex()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_secondary)
                                        .child(primary_label),
                                )
                                .child(
                                    h_flex()
                                        .h(px(34.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(arc.canvas_bg)
                                        .border_1()
                                        .border_color(palette.hairline)
                                        .items_center()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(&modal.primary_input)
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .small(),
                                            ),
                                        ),
                                )
                                .when(
                                    modal.folder_input.is_none()
                                        && !modal.existing_folders.is_empty(),
                                    |col| {
                                        let typed = modal.primary_input.read(cx).value();
                                        let matches = filter_folder_suggestions(
                                            &modal.existing_folders,
                                            typed.as_str(),
                                        );
                                        col.when(!matches.is_empty(), |col| {
                                            col.child(render_folder_suggestions(
                                                &matches, arc, palette, cx,
                                            ))
                                        })
                                    },
                                ),
                        )
                        .when_some(modal.folder_input.as_ref(), |col, folder_inp| {
                            let typed = folder_inp.read(cx).value();
                            let matches =
                                filter_folder_suggestions(&modal.existing_folders, typed.as_str());
                            col.child(
                                v_flex()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(palette.text_secondary)
                                            .child("Folder (optional, e.g. Contacts / Admin)"),
                                    )
                                    .child(
                                        h_flex()
                                            .h(px(34.0))
                                            .px(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(arc.canvas_bg)
                                            .border_1()
                                            .border_color(palette.hairline)
                                            .items_center()
                                            .child(
                                                div().flex_1().min_w_0().child(
                                                    Input::new(folder_inp)
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .small(),
                                                ),
                                            ),
                                    )
                                    .when(!matches.is_empty(), |col| {
                                        col.child(render_folder_suggestions(
                                            &matches, arc, palette, cx,
                                        ))
                                    }),
                            )
                        })
                        .when(show_pin_toggle, |col| {
                            let pinned = modal.is_pinned;
                            col.child(
                                h_flex()
                                    .id("prompt-pin-toggle")
                                    .items_center()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(m) = this.prompt_modal.as_mut() {
                                            m.is_pinned = !m.is_pinned;
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .size(px(18.0))
                                            .rounded(px(5.0))
                                            .border_1()
                                            .border_color(if pinned {
                                                palette.accent
                                            } else {
                                                palette.hairline
                                            })
                                            .bg(if pinned {
                                                palette.accent_soft
                                            } else {
                                                arc.canvas_bg
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(pinned, |d| {
                                                d.child(
                                                    Icon::new(IconName::Check)
                                                        .size(px(11.0))
                                                        .text_color(palette.accent),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(palette.text_secondary)
                                            .child("Pin to Pinned Requests in Templates pane"),
                                    ),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_t_1()
                        .border_color(palette.hairline)
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("prompt-modal-cancel")
                                .h(px(30.0))
                                .px(px(12.0))
                                .rounded(px(7.0))
                                .bg(palette.subtle_fill)
                                .hover(|s| s.bg(palette.subtle_hover))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_prompt_modal(window, cx);
                                }))
                                .child("Cancel"),
                        )
                        .child(
                            div()
                                .id("prompt-modal-submit")
                                .h(px(30.0))
                                .px(px(14.0))
                                .rounded(px(7.0))
                                .bg(palette.accent)
                                .hover(|s| s.bg(palette.accent_hover))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.accent_on)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_prompt_modal(window, cx);
                                }))
                                .child(submit_label),
                        ),
                ),
            "prompt-modal-enter",
            -8.0,
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Import Preview Modal

pub struct ImportModalState {
    pub file_name: String,
    pub result: ImportResult,
}

pub fn render_import_modal(
    modal: &ImportModalState,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let res = &modal.result;
    div()
        .id("import-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.48))
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_import_modal(window, cx);
            }),
        )
        .child(animate_card_enter(
            v_flex()
                .id("import-modal-card")
                .w(px(500.0))
                .max_h(px(460.0))
                .rounded(px(14.0))
                .bg(palette.modal_bg)
                .border_1()
                .border_color(palette.card_border)
                .shadow_lg()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .h(px(44.0))
                        .px(px(16.0))
                        .border_b_1()
                        .border_color(palette.hairline)
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child(format!("Import {}", res.kind.label())),
                        )
                        .child(
                            div()
                                .id("import-modal-close")
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_import_modal(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(13.5))
                                        .text_color(palette.text_muted),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p(px(16.0))
                        .gap(px(12.0))
                        .child(
                            v_flex()
                                .p(px(12.0))
                                .rounded(px(9.0))
                                .bg(arc.canvas_bg)
                                .border_1()
                                .border_color(palette.hairline_subtle)
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.text_primary)
                                        .child(res.name.clone()),
                                )
                                .child(div().text_xs().text_color(palette.text_muted).child(
                                    format!(
                                        "{} · {} template(s), {} environment(s)",
                                        modal.file_name,
                                        res.templates.len(),
                                        res.environments.len()
                                    ),
                                )),
                        )
                        .when(!res.warnings.is_empty(), |col| {
                            col.child(
                                v_flex()
                                    .id("import-warnings-scroll")
                                    .max_h(px(180.0))
                                    .overflow_y_scroll()
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(palette.warning.opacity(0.12))
                                    .border_1()
                                    .border_color(palette.warning.opacity(0.30))
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(palette.warning)
                                            .child(format!("Warnings ({})", res.warnings.len())),
                                    )
                                    .children(res.warnings.iter().map(|w| {
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(palette.text_secondary)
                                            .child(format!("• {w}"))
                                    })),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_t_1()
                        .border_color(palette.hairline)
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("import-modal-cancel")
                                .h(px(30.0))
                                .px(px(12.0))
                                .rounded(px(7.0))
                                .bg(palette.subtle_fill)
                                .hover(|s| s.bg(palette.subtle_hover))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_import_modal(window, cx);
                                }))
                                .child("Cancel"),
                        )
                        .child(
                            div()
                                .id("import-modal-confirm")
                                .h(px(30.0))
                                .px(px(14.0))
                                .rounded(px(7.0))
                                .bg(palette.accent)
                                .hover(|s| s.bg(palette.accent_hover))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.accent_on)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_import_modal(window, cx);
                                }))
                                .child("Import into Space"),
                        ),
                ),
            "import-modal-enter",
            -8.0,
        ))
        .into_any_element()
}

fn render_folder_suggestions(
    matches: &[String],
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    h_flex()
        .flex_wrap()
        .gap(px(5.0))
        .pt(px(2.0))
        .children(matches.iter().enumerate().map(|(idx, folder)| {
            let folder_click = folder.clone();
            let is_top = idx == 0;
            h_flex()
                .id(("folder-suggest-chip", idx))
                .h(px(24.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(if is_top {
                    arc.space_accent_soft
                } else {
                    palette.subtle_fill
                })
                .hover(|s| s.bg(palette.subtle_hover))
                .items_center()
                .gap(px(5.0))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.apply_folder_suggestion(folder_click.clone(), window, cx);
                    }),
                )
                .child(
                    Icon::new(IconName::Folder)
                        .size(px(11.0))
                        .text_color(if is_top {
                            arc.space_accent
                        } else {
                            palette.text_muted
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(if is_top {
                            arc.space_accent
                        } else {
                            palette.text_secondary
                        })
                        .child(SharedString::from(folder.clone())),
                )
                .when(is_top, |chip| {
                    chip.child(
                        div()
                            .px(px(4.0))
                            .py(px(0.5))
                            .rounded(px(3.5))
                            .bg(arc.canvas_bg.opacity(0.75))
                            .text_size(px(9.0))
                            .text_color(palette.text_muted)
                            .child("Tab"),
                    )
                })
        }))
        .into_any_element()
}

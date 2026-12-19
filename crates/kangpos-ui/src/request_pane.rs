use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Editor, EditorState, Input, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use kangpos_core::request::unused_params;
use kangpos_core::variables::{
    ResolveContext, VariableSource, classify_variable, extract_variables, missing_required_params,
    param_value,
};
use kangpos_core::{
    ApiKeyLocation, AuthSpec, BodyFieldKind, BodyType, EnvVariable, HttpMethod, InputType,
    ParamValues, RequestSpec,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette, method_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequestSection {
    #[default]
    Query,
    Headers,
    Body,
    Auth,
    Inputs,
    Scripts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScriptTab {
    #[default]
    Before,
    After,
}

#[derive(Clone)]
pub struct KvRowInputs {
    pub key: Entity<InputState>,
    pub value: Entity<InputState>,
}

#[derive(Clone)]
pub struct ParamDefInputs {
    pub name: Entity<InputState>,
    pub default: Entity<InputState>,
    pub options: Entity<InputState>,
}

pub struct RequestEditors {
    pub url_input: Entity<InputState>,
    pub body_editor: Entity<EditorState>,
    pub script_before_editor: Entity<EditorState>,
    pub script_after_editor: Entity<EditorState>,
    pub query_inputs: Vec<KvRowInputs>,
    pub header_inputs: Vec<KvRowInputs>,
    pub body_field_inputs: Vec<KvRowInputs>,
    pub param_value_inputs: HashMap<String, Entity<InputState>>,
    pub param_def_inputs: Vec<ParamDefInputs>,
    pub auth_bearer_input: Entity<InputState>,
    pub auth_basic_user_input: Entity<InputState>,
    pub auth_basic_pass_input: Entity<InputState>,
    pub auth_apikey_key_input: Entity<InputState>,
    pub auth_apikey_val_input: Entity<InputState>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_request_pane(
    spec: &RequestSpec,
    param_values: &ParamValues,
    env_vars: &[EnvVariable],
    editors: &RequestEditors,
    active_section: RequestSection,
    active_script_tab: ScriptTab,
    method_dropdown_open: bool,
    is_sending: bool,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let m_color = method_color(spec.method, arc.is_dark);

    let resolve_ctx = ResolveContext {
        params: &spec.params,
        param_values,
        env: env_vars,
        locals: None,
    };
    let url_vars = extract_variables(&spec.url);
    let missing_required = missing_required_params(&spec.params, param_values);
    let unused = unused_params(spec);

    let enabled_query_count = spec
        .query
        .iter()
        .filter(|r| r.enabled && !r.key.trim().is_empty())
        .count();
    let enabled_headers_count = spec
        .headers
        .iter()
        .filter(|r| r.enabled && !r.key.trim().is_empty())
        .count();

    v_flex()
        .relative()
        .size_full()
        .rounded(px(10.0))
        .bg(arc.canvas_surface)
        .border_1()
        .border_color(palette.hairline_subtle)
        .overflow_hidden()
        // --- Method + URL bar ---
        .child(
            v_flex()
                .px(px(12.0))
                .pt(px(10.0))
                .pb(px(8.0))
                .gap(px(6.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(8.0))
                        .items_center()
                        .child(
                            div()
                                .id("req-method-trigger")
                                .h(px(34.0))
                                .px(px(10.0))
                                .min_w(px(84.0))
                                .rounded(px(8.0))
                                .bg(arc.canvas_bg)
                                .border_1()
                                .border_color(palette.hairline)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_method_dropdown(cx);
                                }))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(m_color)
                                        .child(spec.method.as_str()),
                                )
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(11.5))
                                        .text_color(palette.text_muted),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .h(px(34.0))
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(arc.canvas_bg)
                                .border_1()
                                .border_color(palette.hairline)
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(mono_font.clone())
                                        .child(
                                            Input::new(&editors.url_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .small(),
                                        ),
                                ),
                        )
                        .child(if is_sending {
                            h_flex()
                                .id("req-cancel-btn")
                                .h(px(34.0))
                                .px(px(14.0))
                                .rounded(px(8.0))
                                .bg(palette.danger)
                                .hover(|s| s.bg(palette.danger.opacity(0.88)))
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_active_request(cx);
                                }))
                                .child(Spinner::new().xsmall())
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .child("Cancel"),
                                )
                                .into_any_element()
                        } else {
                            let blocked = !missing_required.is_empty();
                            h_flex()
                                .id("req-send-btn")
                                .h(px(34.0))
                                .px(px(16.0))
                                .rounded(px(8.0))
                                .bg(if blocked {
                                    palette.subtle_fill
                                } else {
                                    palette.accent
                                })
                                .when(!blocked, |d| {
                                    d.cursor_pointer().hover(|s| s.bg(palette.accent_hover))
                                })
                                .items_center()
                                .gap(px(6.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_active_request(cx);
                                }))
                                .child(Icon::new(IconName::Play).size(px(12.5)).text_color(
                                    if blocked {
                                        palette.text_muted
                                    } else {
                                        palette.accent_on
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(if blocked {
                                            palette.text_muted
                                        } else {
                                            palette.accent_on
                                        })
                                        .child("Send"),
                                )
                                .into_any_element()
                        }),
                )
                .when(!url_vars.is_empty(), |col| {
                    col.child(h_flex().items_center().gap(px(6.0)).flex_wrap().children(
                        url_vars.into_iter().map(|name| {
                            let src = classify_variable(&name, &resolve_ctx);
                            let (fg, bg) = match src {
                                VariableSource::Param => (arc.space_accent, arc.space_accent_soft),
                                VariableSource::Env => {
                                    let c: gpui_kit::Hsla = if arc.is_dark {
                                        rgb(0x60A5FA).into()
                                    } else {
                                        rgb(0x2563EB).into()
                                    };
                                    (c, c.opacity(0.14))
                                }
                                VariableSource::Dynamic => {
                                    let c: gpui_kit::Hsla = if arc.is_dark {
                                        rgb(0xC084FC).into()
                                    } else {
                                        rgb(0x7C3AED).into()
                                    };
                                    (c, c.opacity(0.14))
                                }
                                VariableSource::Unresolved => {
                                    (palette.danger, palette.danger.opacity(0.15))
                                }
                            };
                            let resolved = match src {
                                VariableSource::Param => spec
                                    .params
                                    .iter()
                                    .find(|p| p.name == name)
                                    .map(|p| param_value(p, param_values).to_string())
                                    .unwrap_or_default(),
                                VariableSource::Env => {
                                    let is_secret = env_vars
                                        .iter()
                                        .any(|v| v.enabled && v.key == name && v.is_secret());
                                    if is_secret {
                                        "••••••".to_string()
                                    } else {
                                        kangpos_core::variables::env_lookup(env_vars, &name)
                                            .unwrap_or("")
                                            .to_string()
                                    }
                                }
                                VariableSource::Dynamic => "dynamic".to_string(),
                                VariableSource::Unresolved => "unresolved".to_string(),
                            };
                            h_flex()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(bg)
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(format!("{{{{{name}}}}}")),
                                )
                                .when(!resolved.is_empty(), |chip| {
                                    chip.child(
                                        div()
                                            .max_w(px(180.0))
                                            .truncate()
                                            .text_size(px(10.5))
                                            .text_color(palette.text_secondary)
                                            .child(format!("= {resolved}")),
                                    )
                                })
                        }),
                    ))
                }),
        )
        // --- Inputs form (when template declares params) ---
        .when(!spec.params.is_empty(), |col| {
            col.child(render_inputs_form(
                spec,
                param_values,
                editors,
                &missing_required,
                &unused,
                arc,
                palette,
                &mono_font,
                cx,
            ))
        })
        // --- Section tabs ---
        .child(
            h_flex()
                .h(px(34.0))
                .px(px(10.0))
                .gap(px(2.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .child(render_section_tab(
                    "Query",
                    (enabled_query_count > 0).then(|| enabled_query_count.to_string()),
                    active_section == RequestSection::Query,
                    RequestSection::Query,
                    arc,
                    palette,
                    cx,
                ))
                .child(render_section_tab(
                    "Headers",
                    (enabled_headers_count > 0).then(|| enabled_headers_count.to_string()),
                    active_section == RequestSection::Headers,
                    RequestSection::Headers,
                    arc,
                    palette,
                    cx,
                ))
                .child(render_section_tab(
                    "Body",
                    (spec.body.body_type != BodyType::None)
                        .then(|| spec.body.body_type.label().to_string()),
                    active_section == RequestSection::Body,
                    RequestSection::Body,
                    arc,
                    palette,
                    cx,
                ))
                .child(render_section_tab(
                    "Auth",
                    (!matches!(spec.auth, AuthSpec::None)).then(|| spec.auth.label().to_string()),
                    active_section == RequestSection::Auth,
                    RequestSection::Auth,
                    arc,
                    palette,
                    cx,
                ))
                .child(render_section_tab(
                    "Inputs",
                    (!spec.params.is_empty()).then(|| spec.params.len().to_string()),
                    active_section == RequestSection::Inputs,
                    RequestSection::Inputs,
                    arc,
                    palette,
                    cx,
                ))
                .child(render_section_tab(
                    "Scripts",
                    (!spec.scripts.before.trim().is_empty()
                        || !spec.scripts.after.trim().is_empty())
                    .then(|| "•".to_string()),
                    active_section == RequestSection::Scripts,
                    RequestSection::Scripts,
                    arc,
                    palette,
                    cx,
                )),
        )
        // --- Active section body ---
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(match active_section {
                    RequestSection::Query => render_kv_section(
                        "query",
                        &spec.query,
                        &editors.query_inputs,
                        "Query parameter",
                        "Value",
                        arc,
                        palette,
                        &mono_font,
                        cx,
                    ),
                    RequestSection::Headers => render_kv_section(
                        "header",
                        &spec.headers,
                        &editors.header_inputs,
                        "Header name",
                        "Value",
                        arc,
                        palette,
                        &mono_font,
                        cx,
                    ),
                    RequestSection::Body => {
                        render_body_section(spec, editors, arc, palette, &mono_font, cx)
                    }
                    RequestSection::Auth => render_auth_section(spec, editors, arc, palette, cx),
                    RequestSection::Inputs => {
                        render_param_defs_section(spec, editors, arc, palette, &mono_font, cx)
                    }
                    RequestSection::Scripts => {
                        render_scripts_section(editors, active_script_tab, arc, palette, cx)
                    }
                }),
        )
        // --- Method dropdown overlay ---
        .when(method_dropdown_open, |el| {
            el.child(
                v_flex()
                    .id("req-method-menu")
                    .absolute()
                    .top(px(46.0))
                    .left(px(12.0))
                    .w(px(116.0))
                    .p(px(4.0))
                    .rounded(px(8.0))
                    .bg(palette.modal_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.close_method_dropdown(cx);
                    }))
                    .children(HttpMethod::ALL.into_iter().map(|m| {
                        let active = spec.method == m;
                        let mc = method_color(m, arc.is_dark);
                        h_flex()
                            .id(SharedString::from(format!("method-opt-{}", m.as_str())))
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .when(active, |d| d.bg(palette.subtle_fill))
                            .hover(|s| s.bg(palette.subtle_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_request_method(m, cx);
                            }))
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(mc)
                                    .child(m.as_str()),
                            )
                            .when(active, |d| {
                                d.child(
                                    Icon::new(IconName::Check)
                                        .size(px(11.0))
                                        .text_color(palette.accent),
                                )
                            })
                    })),
            )
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_inputs_form(
    spec: &RequestSpec,
    param_values: &ParamValues,
    editors: &RequestEditors,
    missing_required: &[&kangpos_core::TemplateParam],
    unused: &[kangpos_core::TemplateParam],
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let missing_names: Vec<&str> = missing_required.iter().map(|p| p.name.as_str()).collect();
    let unused_names: Vec<&str> = unused.iter().map(|p| p.name.as_str()).collect();

    v_flex()
        .px(px(12.0))
        .py(px(8.0))
        .gap(px(6.0))
        .bg(arc.canvas_bg.opacity(0.45))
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
                                .text_size(px(11.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_secondary)
                                .child("Inputs"),
                        )
                        .when(!missing_required.is_empty(), |row| {
                            row.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(palette.danger.opacity(0.16))
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(palette.danger)
                                    .child(format!("{} required", missing_required.len())),
                            )
                        }),
                )
                .when(!unused.is_empty(), |row| {
                    row.child(
                        h_flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(palette.warning)
                                    .child(format!("{} unused", unused.len())),
                            )
                            .child(
                                div()
                                    .id("inputs-add-unused-query")
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(palette.warning.opacity(0.16))
                                    .hover(|s| s.bg(palette.warning.opacity(0.25)))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(palette.warning)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_unused_params_as_query(window, cx);
                                    }))
                                    .child("Add as query params"),
                            ),
                    )
                }),
        )
        .child(
            div()
                .id("inputs-form-rows")
                .max_h(px(140.0))
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .gap(px(5.0))
                        .children(spec.params.iter().enumerate().map(|(i, p)| {
                            let is_missing = missing_names.contains(&p.name.as_str());
                            let is_unused = unused_names.contains(&p.name.as_str());
                            let current = param_value(p, param_values).to_string();
                            let pname = p.name.clone();

                            h_flex()
                                .id(("input-param-row", i))
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    h_flex()
                                        .w(px(140.0))
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .text_color(if is_missing {
                                                    palette.danger
                                                } else {
                                                    arc.space_accent
                                                })
                                                .truncate()
                                                .child(p.name.clone()),
                                        )
                                        .when(p.required, |d| {
                                            d.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(palette.danger)
                                                    .child("*"),
                                            )
                                        })
                                        .when(is_unused, |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(9.5))
                                                    .text_color(palette.warning)
                                                    .child("(unused)"),
                                            )
                                        }),
                                )
                                .child(if p.is_select() && !p.options_slice().is_empty() {
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap(px(4.0))
                                        .flex_wrap()
                                        .children(p.options_slice().iter().enumerate().map(
                                            |(oi, opt)| {
                                                let selected = current == *opt;
                                                let pname_click = pname.clone();
                                                let opt_click = opt.clone();
                                                div()
                                                    .id((
                                                        SharedString::from(format!(
                                                            "param-opt-{i}-{oi}"
                                                        )),
                                                        oi,
                                                    ))
                                                    .px(px(8.0))
                                                    .py(px(3.0))
                                                    .rounded(px(6.0))
                                                    .text_xs()
                                                    .cursor_pointer()
                                                    .border_1()
                                                    .border_color(if selected {
                                                        arc.space_accent
                                                    } else {
                                                        palette.hairline
                                                    })
                                                    .bg(if selected {
                                                        arc.space_accent_soft
                                                    } else {
                                                        arc.canvas_bg
                                                    })
                                                    .text_color(if selected {
                                                        arc.space_accent
                                                    } else {
                                                        palette.text_secondary
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_param_select_value(
                                                            &pname_click,
                                                            &opt_click,
                                                            cx,
                                                        );
                                                    }))
                                                    .child(opt.clone())
                                            },
                                        ))
                                        .into_any_element()
                                } else if let Some(input) = editors.param_value_inputs.get(&p.name)
                                {
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(28.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(arc.canvas_bg)
                                        .border_1()
                                        .border_color(if is_missing {
                                            palette.danger.opacity(0.6)
                                        } else {
                                            palette.hairline
                                        })
                                        .items_center()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(input)
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .xsmall(),
                                            ),
                                        )
                                        .into_any_element()
                                } else {
                                    div().flex_1().into_any_element()
                                })
                        })),
                ),
        )
        .into_any_element()
}

fn render_section_tab(
    label: &'static str,
    badge: Option<String>,
    active: bool,
    section: RequestSection,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> impl IntoElement {
    h_flex()
        .id(SharedString::from(format!("req-sec-{label}")))
        .h(px(26.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .items_center()
        .gap(px(5.0))
        .cursor_pointer()
        .when(active, |d| d.bg(arc.space_accent_soft))
        .hover(|s| s.bg(palette.subtle_hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_request_section(section, cx);
        }))
        .child(
            div()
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
                .child(label),
        )
        .when_some(badge, |row, b| {
            row.child(
                div()
                    .px(px(4.5))
                    .py(px(0.5))
                    .rounded(px(4.0))
                    .bg(if active {
                        arc.space_accent.opacity(0.2)
                    } else {
                        palette.subtle_fill
                    })
                    .text_size(px(10.0))
                    .text_color(if active {
                        arc.space_accent
                    } else {
                        palette.text_muted
                    })
                    .child(b),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn render_kv_section(
    kind: &'static str,
    rows: &[kangpos_core::KeyValue],
    inputs: &[KvRowInputs],
    key_hdr: &'static str,
    val_hdr: &'static str,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let is_query = kind == "query";
    v_flex()
        .id(SharedString::from(format!("kv-scroll-{kind}")))
        .size_full()
        .overflow_y_scroll()
        .p(px(10.0))
        .gap(px(6.0))
        .child(
            h_flex()
                .px(px(4.0))
                .gap(px(8.0))
                .text_size(px(10.5))
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(palette.text_muted)
                .child(div().w(px(22.0)))
                .child(div().flex_1().child(key_hdr))
                .child(div().flex_1().child(val_hdr))
                .child(div().w(px(24.0))),
        )
        .children(
            rows.iter()
                .zip(inputs.iter())
                .enumerate()
                .map(|(idx, (row, inp))| {
                    let enabled = row.enabled;
                    h_flex()
                        .id((SharedString::from(format!("kv-row-{kind}")), idx))
                        .gap(px(8.0))
                        .items_center()
                        .child(
                            div()
                                .id((SharedString::from(format!("kv-chk-{kind}")), idx))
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
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_query {
                                        this.toggle_query_row(idx, window, cx);
                                    } else {
                                        this.toggle_header_row(idx, cx);
                                    }
                                }))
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
                                .flex_1()
                                .min_w_0()
                                .h(px(28.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(arc.canvas_bg)
                                .border_1()
                                .border_color(palette.hairline)
                                .items_center()
                                .when(!enabled, |d| d.opacity(0.55))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(mono_font.clone())
                                        .child(
                                            Input::new(&inp.key)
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
                                .when(!enabled, |d| d.opacity(0.55))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(mono_font.clone())
                                        .child(
                                            Input::new(&inp.value)
                                                .appearance(false)
                                                .bordered(false)
                                                .xsmall(),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id((SharedString::from(format!("kv-del-{kind}")), idx))
                                .size(px(24.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.danger.opacity(0.16)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_query {
                                        this.remove_query_row(idx, window, cx);
                                    } else {
                                        this.remove_header_row(idx, window, cx);
                                    }
                                }))
                                .child(
                                    Icon::new(IconName::Trash)
                                        .size(px(12.0))
                                        .text_color(palette.text_muted),
                                ),
                        )
                }),
        )
        .child(
            h_flex().pt(px(2.0)).child(
                h_flex()
                    .id(SharedString::from(format!("kv-add-{kind}")))
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .bg(palette.subtle_fill)
                    .hover(|s| s.bg(palette.subtle_hover))
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if is_query {
                            this.add_query_row(window, cx);
                        } else {
                            this.add_header_row(window, cx);
                        }
                    }))
                    .child(
                        Icon::new(IconName::Plus)
                            .size(px(12.0))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(palette.text_secondary)
                            .child(if is_query {
                                "Add query param"
                            } else {
                                "Add header"
                            }),
                    ),
            ),
        )
        .into_any_element()
}

fn render_body_section(
    spec: &RequestSpec,
    editors: &RequestEditors,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let body_type = spec.body.body_type;
    v_flex()
        .size_full()
        .overflow_hidden()
        .child(
            h_flex()
                .h(px(34.0))
                .px(px(10.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(h_flex().items_center().gap(px(4.0)).children(
                    BodyType::ALL.into_iter().map(|bt| {
                        let active = body_type == bt;
                        div()
                            .id(SharedString::from(format!("body-type-{}", bt.label())))
                            .px(px(8.0))
                            .py(px(2.5))
                            .rounded(px(6.0))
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
                                d.text_color(palette.text_muted).hover(|s| {
                                    s.bg(palette.subtle_hover).text_color(palette.text_primary)
                                })
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_body_type(bt, window, cx);
                            }))
                            .child(bt.label())
                    }),
                ))
                .when(body_type == BodyType::Json, |row| {
                    row.child(
                        h_flex()
                            .id("body-format-json")
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .items_center()
                            .gap(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.subtle_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.format_body_json(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::Braces)
                                    .size(px(11.5))
                                    .text_color(palette.text_secondary),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_secondary)
                                    .child("Format JSON"),
                            ),
                    )
                }),
        )
        .child(match body_type {
            BodyType::None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(palette.text_muted)
                .child("This request has no body.")
                .into_any_element(),
            BodyType::Json | BodyType::Text | BodyType::Xml => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    Editor::new(&editors.body_editor)
                        .appearance(false)
                        .bordered(false)
                        .h_full(),
                )
                .into_any_element(),
            BodyType::FormUrlencoded | BodyType::Multipart => {
                let is_multipart = body_type == BodyType::Multipart;
                v_flex()
                    .id("body-fields-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(10.0))
                    .gap(px(6.0))
                    .children(
                        spec.body
                            .fields
                            .iter()
                            .zip(editors.body_field_inputs.iter())
                            .enumerate()
                            .map(|(idx, (field, inp))| {
                                let enabled = field.enabled;
                                let is_file = field.kind == BodyFieldKind::File;
                                h_flex()
                                    .id(("body-field-row", idx))
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(
                                        div()
                                            .id(("body-field-chk", idx))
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
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.toggle_body_field(idx, cx);
                                            }))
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
                                                    .font_family(mono_font.clone())
                                                    .child(
                                                        Input::new(&inp.key)
                                                            .appearance(false)
                                                            .bordered(false)
                                                            .xsmall(),
                                                    ),
                                            ),
                                    )
                                    .when(is_multipart, |row| {
                                        row.child(
                                            div()
                                                .id(("body-field-kind", idx))
                                                .h(px(28.0))
                                                .px(px(8.0))
                                                .rounded(px(6.0))
                                                .bg(palette.subtle_fill)
                                                .hover(|s| s.bg(palette.subtle_hover))
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(palette.text_secondary)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_body_field_kind(idx, cx);
                                                }))
                                                .child(if is_file { "File" } else { "Text" }),
                                        )
                                    })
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
                                                    .font_family(mono_font.clone())
                                                    .child(
                                                        Input::new(&inp.value)
                                                            .appearance(false)
                                                            .bordered(false)
                                                            .xsmall(),
                                                    ),
                                            ),
                                    )
                                    .when(is_multipart && is_file, |row| {
                                        row.child(
                                            div()
                                                .id(("body-field-pick", idx))
                                                .h(px(28.0))
                                                .px(px(8.0))
                                                .rounded(px(6.0))
                                                .bg(palette.subtle_fill)
                                                .hover(|s| s.bg(palette.subtle_hover))
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(palette.text_primary)
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.pick_multipart_file(idx, window, cx);
                                                    },
                                                ))
                                                .child("Browse…"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(("body-field-del", idx))
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.danger.opacity(0.16)))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.remove_body_field(idx, window, cx);
                                            }))
                                            .child(
                                                Icon::new(IconName::Trash)
                                                    .size(px(12.0))
                                                    .text_color(palette.text_muted),
                                            ),
                                    )
                            }),
                    )
                    .child(
                        h_flex().pt(px(2.0)).child(
                            h_flex()
                                .id("body-field-add")
                                .h(px(28.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .bg(palette.subtle_fill)
                                .hover(|s| s.bg(palette.subtle_hover))
                                .items_center()
                                .gap(px(5.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_body_field(window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Plus)
                                        .size(px(12.0))
                                        .text_color(palette.text_secondary),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(palette.text_secondary)
                                        .child("Add field"),
                                ),
                        ),
                    )
                    .into_any_element()
            }
        })
        .into_any_element()
}

fn render_auth_section(
    spec: &RequestSpec,
    editors: &RequestEditors,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let auth_kind = match &spec.auth {
        AuthSpec::None => 0,
        AuthSpec::Bearer { .. } => 1,
        AuthSpec::Basic { .. } => 2,
        AuthSpec::ApiKey { .. } => 3,
    };

    let pill =
        |id: &'static str, label: &'static str, idx: usize, cx: &mut Context<KangPosView>| {
            let active = auth_kind == idx;
            div()
                .id(id)
                .px(px(9.0))
                .py(px(3.5))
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
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_auth_kind(idx, window, cx);
                }))
                .child(label)
        };

    let field_row = |label: &'static str, input: &Entity<InputState>| {
        v_flex()
            .gap(px(4.0))
            .max_w(px(480.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(palette.text_secondary)
                    .child(label),
            )
            .child(
                h_flex()
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded(px(7.0))
                    .bg(arc.canvas_bg)
                    .border_1()
                    .border_color(palette.hairline)
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(input).appearance(false).bordered(false).small()),
                    ),
            )
    };

    v_flex()
        .size_full()
        .p(px(12.0))
        .gap(px(12.0))
        .child(
            h_flex()
                .items_center()
                .gap(px(4.0))
                .child(pill("auth-none", "None", 0, cx))
                .child(pill("auth-bearer", "Bearer Token", 1, cx))
                .child(pill("auth-basic", "Basic Auth", 2, cx))
                .child(pill("auth-apikey", "API Key", 3, cx)),
        )
        .child(match &spec.auth {
            AuthSpec::None => div()
                .text_xs()
                .text_color(palette.text_muted)
                .child("No authentication header or query parameter will be added.")
                .into_any_element(),
            AuthSpec::Bearer { .. } => v_flex()
                .gap(px(8.0))
                .child(field_row(
                    "Token (supports {{variables}})",
                    &editors.auth_bearer_input,
                ))
                .into_any_element(),
            AuthSpec::Basic { .. } => v_flex()
                .gap(px(10.0))
                .child(field_row("Username", &editors.auth_basic_user_input))
                .child(field_row("Password", &editors.auth_basic_pass_input))
                .into_any_element(),
            AuthSpec::ApiKey { location, .. } => {
                let in_query = *location == ApiKeyLocation::Query;
                v_flex()
                    .gap(px(10.0))
                    .child(field_row(
                        "Key name (e.g. X-API-Key)",
                        &editors.auth_apikey_key_input,
                    ))
                    .child(field_row(
                        "Value (supports {{variables}})",
                        &editors.auth_apikey_val_input,
                    ))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(palette.text_secondary)
                                    .child("Send in:"),
                            )
                            .child(
                                div()
                                    .id("auth-apikey-header")
                                    .px(px(9.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if !in_query {
                                        arc.space_accent_soft
                                    } else {
                                        palette.subtle_fill
                                    })
                                    .text_color(if !in_query {
                                        arc.space_accent
                                    } else {
                                        palette.text_secondary
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_apikey_location(ApiKeyLocation::Header, cx);
                                    }))
                                    .child("Header"),
                            )
                            .child(
                                div()
                                    .id("auth-apikey-query")
                                    .px(px(9.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if in_query {
                                        arc.space_accent_soft
                                    } else {
                                        palette.subtle_fill
                                    })
                                    .text_color(if in_query {
                                        arc.space_accent
                                    } else {
                                        palette.text_secondary
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_apikey_location(ApiKeyLocation::Query, cx);
                                    }))
                                    .child("Query Params"),
                            ),
                    )
                    .into_any_element()
            }
        })
        .into_any_element()
}

fn render_param_defs_section(
    spec: &RequestSpec,
    editors: &RequestEditors,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    mono_font: &SharedString,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    v_flex()
        .id("param-defs-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(10.0))
        .gap(px(8.0))
        .child(
            div()
                .text_xs()
                .text_color(palette.text_muted)
                .child("Declare template inputs here. Reference them anywhere as {{name}} — they appear as a form at the top of the tab."),
        )
        .children(
            spec.params
                .iter()
                .zip(editors.param_def_inputs.iter())
                .enumerate()
                .map(|(idx, (param, inp))| {
                    let is_select = param.input_type == Some(InputType::Select);
                    let required = param.required;
                    v_flex()
                        .id(("param-def-row", idx))
                        .p(px(8.0))
                        .rounded(px(8.0))
                        .bg(arc.canvas_bg)
                        .border_1()
                        .border_color(palette.hairline_subtle)
                        .gap(px(6.0))
                        .child(
                            h_flex()
                                .gap(px(8.0))
                                .items_center()
                                .child(
                                    h_flex()
                                        .w(px(140.0))
                                        .h(px(28.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(arc.canvas_surface)
                                        .border_1()
                                        .border_color(palette.hairline)
                                        .items_center()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(mono_font.clone())
                                                .child(
                                                    Input::new(&inp.name)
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
                                        .bg(arc.canvas_surface)
                                        .border_1()
                                        .border_color(palette.hairline)
                                        .items_center()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(&inp.default)
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .xsmall(),
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("param-def-type", idx))
                                        .h(px(26.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(palette.subtle_fill)
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(palette.text_secondary)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_param_def_type(idx, cx);
                                        }))
                                        .child(if is_select { "Select" } else { "Text" }),
                                )
                                .child(
                                    div()
                                        .id(("param-def-req", idx))
                                        .h(px(26.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(if required {
                                            palette.danger.opacity(0.16)
                                        } else {
                                            palette.subtle_fill
                                        })
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(if required {
                                            palette.danger
                                        } else {
                                            palette.text_muted
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_param_def_required(idx, cx);
                                        }))
                                        .child("Required"),
                                )
                                .child(
                                    div()
                                        .id(("param-def-del", idx))
                                        .size(px(24.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.danger.opacity(0.16)))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.remove_param_def(idx, window, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Trash)
                                                .size(px(12.0))
                                                .text_color(palette.text_muted),
                                        ),
                                ),
                        )
                        .when(is_select, |card| {
                            card.child(
                                h_flex()
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(arc.canvas_surface)
                                    .border_1()
                                    .border_color(palette.hairline)
                                    .items_center()
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&inp.options)
                                                .appearance(false)
                                                .bordered(false)
                                                .xsmall(),
                                        ),
                                    ),
                            )
                        })
                }),
        )
        .child(
            h_flex().pt(px(2.0)).child(
                h_flex()
                    .id("param-def-add")
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .bg(palette.subtle_fill)
                    .hover(|s| s.bg(palette.subtle_hover))
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.add_param_def(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Plus)
                            .size(px(12.0))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(palette.text_secondary)
                            .child("Add input"),
                    ),
            ),
        )
        .into_any_element()
}

fn render_scripts_section(
    editors: &RequestEditors,
    active_script_tab: ScriptTab,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let tab_btn =
        |id: &'static str, label: &'static str, tab: ScriptTab, cx: &mut Context<KangPosView>| {
            let active = active_script_tab == tab;
            div()
                .id(id)
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(6.0))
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
                    this.set_script_tab(tab, cx);
                }))
                .child(label)
        };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(
            h_flex()
                .h(px(34.0))
                .px(px(10.0))
                .border_b_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(tab_btn(
                            "script-before",
                            "Before Request",
                            ScriptTab::Before,
                            cx,
                        ))
                        .child(tab_btn(
                            "script-after",
                            "After Response",
                            ScriptTab::After,
                            cx,
                        )),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(palette.text_muted)
                        .child("Saved with template & folder sync"),
                ),
        )
        .child(
            div().flex_1().min_h_0().w_full().child(
                Editor::new(match active_script_tab {
                    ScriptTab::Before => &editors.script_before_editor,
                    ScriptTab::After => &editors.script_after_editor,
                })
                .appearance(false)
                .bordered(false)
                .h_full(),
            ),
        )
        .into_any_element()
}

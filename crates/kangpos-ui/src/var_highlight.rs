// Inline {{variable}} highlighting for single-line InputState fields (URL bar,
// query params, headers, form body fields, auth), TextDecoration highlighting
// for the multi-line Request Body EditorState, hover tooltips, and URL preview
// syntax tokenization.

use std::ops::Range;

use gpui_kit::component::input::{
    EditorState, InlineToken, InlineTokenContext, InlineTokenHoverEvent, Input, InputContent,
    InputState, TextDecoration, TextDecorationCollection,
};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, FontWeight, HighlightStyle, Hsla, IntoElement,
    ParentElement as _, Pixels, SharedString, Styled as _, UnderlineStyle, WeakEntity, div, px,
    rgb,
};
use kangpos_core::variables::{
    ResolveContext, VariableSource, classify_variable, env_lookup, find_placeholders, param_value,
};
use kangpos_core::{EnvVariable, InputType, ParamValues, RequestSpec};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

/// Return `(foreground, background, border)` colors for a variable placeholder source.
pub fn var_source_colors(
    source: VariableSource,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
) -> (Hsla, Hsla, Hsla) {
    match source {
        VariableSource::Param => (
            arc.space_accent,
            arc.space_accent
                .opacity(if arc.is_dark { 0.18 } else { 0.14 }),
            arc.space_accent
                .opacity(if arc.is_dark { 0.40 } else { 0.34 }),
        ),
        VariableSource::Env => {
            let fg: Hsla = if arc.is_dark {
                rgb(0x60A5FA).into()
            } else {
                rgb(0x2563EB).into()
            };
            (
                fg,
                fg.opacity(if arc.is_dark { 0.16 } else { 0.12 }),
                fg.opacity(if arc.is_dark { 0.40 } else { 0.34 }),
            )
        }
        VariableSource::Dynamic => {
            let fg: Hsla = if arc.is_dark {
                rgb(0xC084FC).into()
            } else {
                rgb(0x7C3AED).into()
            };
            (
                fg,
                fg.opacity(if arc.is_dark { 0.16 } else { 0.12 }),
                fg.opacity(if arc.is_dark { 0.40 } else { 0.34 }),
            )
        }
        VariableSource::Unresolved => (
            palette.danger,
            palette
                .danger
                .opacity(if arc.is_dark { 0.18 } else { 0.13 }),
            palette
                .danger
                .opacity(if arc.is_dark { 0.44 } else { 0.38 }),
        ),
    }
}

pub fn var_source_label(source: VariableSource) -> &'static str {
    match source {
        VariableSource::Param => "Input",
        VariableSource::Env => "Env",
        VariableSource::Dynamic => "Dynamic",
        VariableSource::Unresolved => "Unresolved",
    }
}

pub fn encode_var_token_id(source: VariableSource, name: &str) -> String {
    let prefix = match source {
        VariableSource::Param => "param",
        VariableSource::Env => "env",
        VariableSource::Dynamic => "dyn",
        VariableSource::Unresolved => "unresolved",
    };
    format!("{prefix}:{name}")
}

pub fn decode_var_token_id(id: &str) -> (VariableSource, &str) {
    if let Some(rest) = id.strip_prefix("param:") {
        (VariableSource::Param, rest)
    } else if let Some(rest) = id.strip_prefix("env:") {
        (VariableSource::Env, rest)
    } else if let Some(rest) = id.strip_prefix("dyn:") {
        (VariableSource::Dynamic, rest)
    } else if let Some(rest) = id.strip_prefix("unresolved:") {
        (VariableSource::Unresolved, rest)
    } else {
        (VariableSource::Unresolved, id)
    }
}

/// Build an `InputContent` with atomic inline tokens for every `{{var}}` placeholder
/// that does not split `selected_range`.
pub fn build_var_input_content(
    text: &str,
    selected_range: Range<usize>,
    ctx: &ResolveContext<'_>,
) -> InputContent {
    let mut content = InputContent::new(text.to_string());
    for (start, end, name) in find_placeholders(text) {
        let splits_start = start < selected_range.start && selected_range.start < end;
        let splits_end = start < selected_range.end && selected_range.end < end;
        if splits_start || splits_end {
            continue;
        }
        let source = classify_variable(&name, ctx);
        let id = encode_var_token_id(source, &name);
        let raw_slice = &text[start..end];
        let token = InlineToken::new(id, raw_slice).with_label(raw_slice);
        if let Ok(next) = content.clone().with_token(start..end, token) {
            content = next;
        }
    }
    content
}

/// Sync inline `{{var}}` tokens on a single-line `InputState`.
pub fn sync_input_var_tokens(input: &Entity<InputState>, ctx: &ResolveContext<'_>, cx: &mut App) {
    input.update(cx, |state, cx| {
        let text = state.value().to_string();
        let sel = state.selected_range();
        let content = build_var_input_content(&text, sel, ctx);
        let _ = state.set_tokens(content, cx);
    });
}

/// Build `TextDecoration` spans for every `{{var}}` placeholder in a multi-line body editor.
pub fn build_body_var_decorations(
    text: &str,
    ctx: &ResolveContext<'_>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
) -> Vec<TextDecoration> {
    find_placeholders(text)
        .into_iter()
        .map(|(start, end, name)| {
            let source = classify_variable(&name, ctx);
            let (fg, bg, _) = var_source_colors(source, arc, palette);
            let style = HighlightStyle {
                color: Some(fg),
                background_color: Some(bg),
                font_weight: Some(FontWeight::MEDIUM),
                underline: (source == VariableSource::Unresolved).then(|| UnderlineStyle {
                    color: Some(fg),
                    thickness: px(1.0),
                    wavy: true,
                }),
                ..Default::default()
            };
            TextDecoration::new(start..end, style)
        })
        .collect()
}

/// Sync `{{var}}` text decorations on an `EditorState`'s `TextDecorationCollection`.
pub fn sync_editor_var_decorations(
    editor: &Entity<EditorState>,
    collection: &TextDecorationCollection,
    ctx: &ResolveContext<'_>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut App,
) {
    let text = editor.read(cx).text().to_string();
    let decorations = build_body_var_decorations(&text, ctx, arc, palette);
    collection.set(decorations, cx);
}

/// Render a single `{{var}}` inline token pill inside an `Input`.
fn render_var_inline_token(
    tok_ctx: &InlineTokenContext,
    mono_font: &SharedString,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &App,
) -> AnyElement {
    let (source, _name) = decode_var_token_id(tok_ctx.token().id().as_ref());
    let (fg, bg, border) = var_source_colors(source, arc, palette);
    let selected = tok_ctx.is_selected();

    div()
        .flex()
        .items_center()
        .px(px(3.5))
        .h(tok_ctx.line_height())
        .max_w(tok_ctx.available_width())
        .rounded(px(4.0))
        .border_1()
        .bg(if selected { cx.theme().selection } else { bg })
        .border_color(if selected {
            cx.theme().selection.alpha(1.0)
        } else {
            border
        })
        .font_family(mono_font.clone())
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when(tok_ctx.is_disabled(), |d| d.opacity(0.5))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(tok_ctx.token().label().clone()),
        )
        .into_any_element()
}

/// Build an `Input` wired with colored `{{var}}` inline tokens and hover preview callbacks.
pub fn var_highlighted_input(
    state: &Entity<InputState>,
    mono_font: SharedString,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    studio: WeakEntity<KangPosView>,
) -> Input {
    let mono_for_tok = mono_font.clone();
    Input::new(state)
        .appearance(false)
        .bordered(false)
        .token(move |tok_ctx, _window, cx| {
            render_var_inline_token(tok_ctx, &mono_for_tok, arc, palette, cx)
        })
        .on_token_hover(move |ev: &InlineTokenHoverEvent, _window, cx| {
            let hovered = ev.is_hovered();
            let token_id = ev.token().id().to_string();
            let bounds = ev.bounds();
            let _ = studio.update(cx, |this, cx| {
                this.handle_var_token_hover(token_id, bounds, hovered, cx);
            });
        })
}

/// Build a colored `Input` for contexts without a studio hover tooltip (e.g. inside modals).
pub fn var_highlighted_input_simple(
    state: &Entity<InputState>,
    mono_font: SharedString,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
) -> Input {
    Input::new(state)
        .appearance(false)
        .bordered(false)
        .token(move |tok_ctx, _window, cx| {
            render_var_inline_token(tok_ctx, &mono_font, arc, palette, cx)
        })
}

// ---------------------------------------------------------------------------
// Floating hover preview tooltip for {{var}} inline tokens

#[derive(Clone, Debug)]
pub struct VarHoverTooltipState {
    pub token_id: String,
    pub name: String,
    pub source: VariableSource,
    pub bounds: Bounds<Pixels>,
}

pub fn resolve_var_preview_text(
    name: &str,
    source: VariableSource,
    spec: &RequestSpec,
    param_values: &ParamValues,
    env_vars: &[EnvVariable],
) -> String {
    match source {
        VariableSource::Param => spec
            .params
            .iter()
            .find(|p| p.name == name)
            .map(|p| {
                let val = param_value(p, param_values);
                if val.is_empty() {
                    "(empty)".to_string()
                } else if p.effective_type() == InputType::Secret {
                    "••••••".to_string()
                } else {
                    val.to_string()
                }
            })
            .unwrap_or_else(|| "(empty)".to_string()),
        VariableSource::Env => {
            let is_secret = env_vars
                .iter()
                .any(|v| v.enabled && v.key == name && v.is_secret());
            if is_secret {
                "••••••".to_string()
            } else {
                match env_lookup(env_vars, name) {
                    Some(v) if !v.is_empty() => v.to_string(),
                    _ => "(empty)".to_string(),
                }
            }
        }
        VariableSource::Dynamic => match name {
            "$guid" | "$randomUUID" => "Random UUID v4 (generated on send)".to_string(),
            "$timestamp" => "Unix timestamp in seconds (generated on send)".to_string(),
            "$isoTimestamp" => "ISO-8601 UTC timestamp (generated on send)".to_string(),
            "$randomInt" => "Random integer 0–1000 (generated on send)".to_string(),
            _ => "Generated on send".to_string(),
        },
        VariableSource::Unresolved => {
            "Not defined in active environment or template inputs".to_string()
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_var_hover_tooltip(
    tooltip: &VarHoverTooltipState,
    spec: &RequestSpec,
    param_values: &ParamValues,
    env_vars: &[EnvVariable],
    window_size: gpui_kit::Size<Pixels>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let (fg, bg, border) = var_source_colors(tooltip.source, arc, palette);
    let preview =
        resolve_var_preview_text(&tooltip.name, tooltip.source, spec, param_values, env_vars);

    let est_w = 290.0_f32;
    let est_h = 56.0_f32;
    let max_left = (f32::from(window_size.width) - est_w - 10.0).max(8.0);
    let left = f32::from(tooltip.bounds.origin.x).clamp(8.0, max_left);
    let below_y = f32::from(tooltip.bounds.bottom()) + 6.0;
    let top = if below_y + est_h + 10.0 > f32::from(window_size.height) {
        (f32::from(tooltip.bounds.top()) - est_h - 6.0).max(8.0)
    } else {
        below_y
    };

    v_flex()
        .absolute()
        .left(px(left))
        .top(px(top))
        .max_w(px(340.0))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(palette.modal_bg)
        .border_1()
        .border_color(palette.card_border)
        .shadow_md()
        .gap(px(4.0))
        .child(
            h_flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(var_source_label(tooltip.source)),
                )
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .truncate()
                        .child(format!("{{{{{}}}}}", tooltip.name)),
                ),
        )
        .child(
            div()
                .font_family(mono_font)
                .text_size(px(10.5))
                .text_color(if tooltip.source == VariableSource::Unresolved {
                    palette.danger
                } else {
                    palette.text_secondary
                })
                .truncate()
                .child(preview),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// URL Preview Syntax Tokenization

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlSpanKind {
    Scheme,
    Host,
    Path,
    Punctuation,
    QueryKey,
    QueryValue,
    Fragment,
    UnresolvedVar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlSpan {
    pub text: String,
    pub kind: UrlSpanKind,
}

/// Tokenize a resolved (or partially resolved) URL into syntax-colored spans
/// so scheme, host, path, query keys/values, fragments, and any remaining
/// unresolved `{{var}}` placeholders are visually distinguished.
pub fn tokenize_url_preview(url: &str) -> Vec<UrlSpan> {
    let mut out = Vec::new();
    let placeholders = find_placeholders(url);

    // First split around any remaining unresolved `{{var}}` placeholders,
    // and classify URL structure across the text.
    let (without_frag, frag) = match url.find('#') {
        Some(idx) => (&url[..idx], Some(&url[idx..])),
        None => (url, None),
    };
    let (before_query, query) = match without_frag.find('?') {
        Some(idx) => (&without_frag[..idx], Some(&without_frag[idx..])),
        None => (without_frag, None),
    };

    let push_with_vars =
        |slice: &str, base_offset: usize, default_kind: UrlSpanKind, out: &mut Vec<UrlSpan>| {
            if slice.is_empty() {
                return;
            }
            let slice_end = base_offset + slice.len();
            let mut cursor = base_offset;
            for (ps, pe, _) in &placeholders {
                if *pe <= base_offset || *ps >= slice_end {
                    continue;
                }
                let s = (*ps).max(base_offset);
                let e = (*pe).min(slice_end);
                if s > cursor {
                    out.push(UrlSpan {
                        text: url[cursor..s].to_string(),
                        kind: default_kind,
                    });
                }
                out.push(UrlSpan {
                    text: url[s..e].to_string(),
                    kind: UrlSpanKind::UnresolvedVar,
                });
                cursor = e;
            }
            if cursor < slice_end {
                out.push(UrlSpan {
                    text: url[cursor..slice_end].to_string(),
                    kind: default_kind,
                });
            }
        };

    // Scheme + Host + Path
    let mut offset = 0usize;
    let rest = if let Some(idx) = before_query.find("://") {
        let scheme_end = idx + 3;
        push_with_vars(
            &before_query[..scheme_end],
            0,
            UrlSpanKind::Scheme,
            &mut out,
        );
        offset = scheme_end;
        &before_query[scheme_end..]
    } else {
        before_query
    };

    if !rest.is_empty() {
        match rest.find('/') {
            Some(slash) => {
                push_with_vars(&rest[..slash], offset, UrlSpanKind::Host, &mut out);
                push_with_vars(&rest[slash..], offset + slash, UrlSpanKind::Path, &mut out);
            }
            None => {
                push_with_vars(rest, offset, UrlSpanKind::Host, &mut out);
            }
        }
    }

    // Query string: `?key=val&key2=val2`
    if let Some(qs) = query {
        let qs_base = before_query.len();
        out.push(UrlSpan {
            text: "?".to_string(),
            kind: UrlSpanKind::Punctuation,
        });
        let mut pair_offset = qs_base + 1;
        for (i, pair) in qs[1..].split('&').enumerate() {
            if i > 0 {
                out.push(UrlSpan {
                    text: "&".to_string(),
                    kind: UrlSpanKind::Punctuation,
                });
                pair_offset += 1;
            }
            if let Some(eq) = pair.find('=') {
                push_with_vars(&pair[..eq], pair_offset, UrlSpanKind::QueryKey, &mut out);
                out.push(UrlSpan {
                    text: "=".to_string(),
                    kind: UrlSpanKind::Punctuation,
                });
                push_with_vars(
                    &pair[eq + 1..],
                    pair_offset + eq + 1,
                    UrlSpanKind::QueryValue,
                    &mut out,
                );
            } else {
                push_with_vars(pair, pair_offset, UrlSpanKind::QueryKey, &mut out);
            }
            pair_offset += pair.len();
        }
    }

    // Fragment: `#section`
    if let Some(f) = frag {
        let frag_base = without_frag.len();
        push_with_vars(f, frag_base, UrlSpanKind::Fragment, &mut out);
    }

    out
}

pub fn render_highlighted_url_preview(
    url: &str,
    mono_font: &SharedString,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
) -> AnyElement {
    let spans = tokenize_url_preview(url);
    let query_key_color: Hsla = if arc.is_dark {
        rgb(0x7DD3FC).into()
    } else {
        rgb(0x0369A1).into()
    };

    h_flex()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .font_family(mono_font.clone())
        .text_size(px(10.5))
        .children(spans.into_iter().map(|span| {
            match span.kind {
                UrlSpanKind::Scheme => div()
                    .flex_shrink_0()
                    .text_color(palette.text_muted)
                    .child(span.text),
                UrlSpanKind::Host => div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_primary)
                    .child(span.text),
                UrlSpanKind::Path => div()
                    .flex_shrink_0()
                    .text_color(palette.text_secondary)
                    .child(span.text),
                UrlSpanKind::Punctuation => div()
                    .flex_shrink_0()
                    .text_color(palette.text_muted)
                    .child(span.text),
                UrlSpanKind::QueryKey => div()
                    .flex_shrink_0()
                    .text_color(query_key_color)
                    .child(span.text),
                UrlSpanKind::QueryValue => div()
                    .flex_shrink_0()
                    .text_color(palette.text_primary)
                    .child(span.text),
                UrlSpanKind::Fragment => div()
                    .flex_shrink_0()
                    .text_color(palette.text_muted)
                    .child(span.text),
                UrlSpanKind::UnresolvedVar => div()
                    .flex_shrink_0()
                    .px(px(3.0))
                    .rounded(px(3.5))
                    .bg(palette.danger.opacity(0.16))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.danger)
                    .child(span.text),
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kangpos_core::TemplateParam;

    #[test]
    fn builds_inline_tokens_classified_by_source_and_skips_active_selection() {
        let params = vec![TemplateParam {
            name: "userId".into(),
            default: "42".into(),
            ..Default::default()
        }];
        let values = ParamValues::new();
        let env = vec![EnvVariable {
            key: "base_url".into(),
            value: "https://api.example.com".into(),
            enabled: true,
            secret: None,
        }];
        let ctx = ResolveContext {
            params: &params,
            param_values: &values,
            env: &env,
            locals: None,
        };

        let url = "{{base_url}}/users/{{userId}}/{{$guid}}/{{missing}}";
        let content = build_var_input_content(url, url.len()..url.len(), &ctx);
        assert_eq!(content.tokens().len(), 4);
        assert_eq!(
            decode_var_token_id(content.tokens()[0].token().id().as_ref()),
            (VariableSource::Env, "base_url")
        );
        assert_eq!(
            decode_var_token_id(content.tokens()[1].token().id().as_ref()),
            (VariableSource::Param, "userId")
        );
        assert_eq!(
            decode_var_token_id(content.tokens()[2].token().id().as_ref()),
            (VariableSource::Dynamic, "$guid")
        );
        assert_eq!(
            decode_var_token_id(content.tokens()[3].token().id().as_ref()),
            (VariableSource::Unresolved, "missing")
        );

        // Cursor strictly inside `{{base_url}}` skips tokenizing that span to avoid SplitsSelection.
        let editing_inside = build_var_input_content(url, 4..4, &ctx);
        assert_eq!(editing_inside.tokens().len(), 3);
        assert_eq!(
            decode_var_token_id(editing_inside.tokens()[0].token().id().as_ref()),
            (VariableSource::Param, "userId")
        );
    }

    #[test]
    fn tokenizes_url_preview_into_scheme_host_path_query_and_unresolved_vars() {
        let spans =
            tokenize_url_preview("https://api.example.com/v1/{{missing}}?page=1&token={{bad}}#top");
        assert_eq!(
            spans,
            vec![
                UrlSpan {
                    text: "https://".into(),
                    kind: UrlSpanKind::Scheme
                },
                UrlSpan {
                    text: "api.example.com".into(),
                    kind: UrlSpanKind::Host
                },
                UrlSpan {
                    text: "/v1/".into(),
                    kind: UrlSpanKind::Path
                },
                UrlSpan {
                    text: "{{missing}}".into(),
                    kind: UrlSpanKind::UnresolvedVar
                },
                UrlSpan {
                    text: "?".into(),
                    kind: UrlSpanKind::Punctuation
                },
                UrlSpan {
                    text: "page".into(),
                    kind: UrlSpanKind::QueryKey
                },
                UrlSpan {
                    text: "=".into(),
                    kind: UrlSpanKind::Punctuation
                },
                UrlSpan {
                    text: "1".into(),
                    kind: UrlSpanKind::QueryValue
                },
                UrlSpan {
                    text: "&".into(),
                    kind: UrlSpanKind::Punctuation
                },
                UrlSpan {
                    text: "token".into(),
                    kind: UrlSpanKind::QueryKey
                },
                UrlSpan {
                    text: "=".into(),
                    kind: UrlSpanKind::Punctuation
                },
                UrlSpan {
                    text: "{{bad}}".into(),
                    kind: UrlSpanKind::UnresolvedVar
                },
                UrlSpan {
                    text: "#top".into(),
                    kind: UrlSpanKind::Fragment
                },
            ]
        );
    }
}

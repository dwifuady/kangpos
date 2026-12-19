use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, RwLock};

use anyhow::Result;
use gpui_kit::component::input::{CompletionProvider, InputState, Rope, RopeExt};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Point, SharedString, Styled as _, Task, Window, div, px,
};
use kangpos_core::storage::{Template, TemplateFolder, normalize_folder_path};
use kangpos_core::variables::{DYNAMIC_VARIABLES, param_value};
use kangpos_core::{EnvVariable, ParamValues, TemplateParam};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Range, TextEdit,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

const POPOVER_WIDTH: f32 = 310.0;
const MAX_VISIBLE_ITEMS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableKind {
    Input,
    Env,
    Dynamic,
}

impl VariableKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Input => "Input",
            Self::Env => "Env",
            Self::Dynamic => "Dynamic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSuggestion {
    pub name: String,
    pub kind: VariableKind,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct VariableCompletionSnapshot {
    pub params: Vec<(String, String)>,
    pub env_vars: Vec<(String, String, bool)>,
}

impl VariableCompletionSnapshot {
    pub fn from_active(
        params: &[TemplateParam],
        param_values: &ParamValues,
        env_vars: &[EnvVariable],
    ) -> Self {
        let params = params
            .iter()
            .filter(|p| !p.name.trim().is_empty())
            .map(|p| {
                let current = param_value(p, param_values);
                let detail = if !current.is_empty() {
                    current.to_string()
                } else if let Some(desc) = p.description.as_deref().filter(|d| !d.trim().is_empty())
                {
                    desc.to_string()
                } else {
                    "template input".to_string()
                };
                (p.name.trim().to_string(), detail)
            })
            .collect();

        let env_vars = env_vars
            .iter()
            .filter(|v| v.enabled && !v.key.trim().is_empty())
            .map(|v| (v.key.trim().to_string(), v.value.clone(), v.is_secret()))
            .collect();

        Self { params, env_vars }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableMatch {
    /// Byte offset of the opening `{{`.
    pub replace_start: usize,
    /// Byte offset right after cursor (or after an immediate closing `}}`).
    pub replace_end: usize,
    pub prefix: String,
    pub items: Vec<VariableSuggestion>,
}

fn dynamic_description(name: &str) -> &'static str {
    match name {
        "$guid" | "$randomUUID" => "Random UUID v4",
        "$timestamp" => "Unix timestamp (seconds)",
        "$isoTimestamp" => "ISO-8601 UTC timestamp",
        "$randomInt" => "Random integer 0–1000",
        _ => "Dynamic value",
    }
}

fn truncate_preview(raw: &str, max_chars: usize) -> String {
    let clean = raw.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Inspect `text` at `cursor_byte` to see if the caret is inside an unclosed
/// `{{prefix` variable reference, returning ranked suggestions.
pub fn match_variable_completion(
    text: &str,
    cursor_byte: usize,
    snapshot: &VariableCompletionSnapshot,
) -> Option<VariableMatch> {
    let mut cursor = cursor_byte.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let before = &text[..cursor];
    let open_idx = before.rfind("{{")?;
    let typed = &before[open_idx + 2..];

    // Abort if there is already a closing brace, nested opening brace, or newline.
    if typed.contains('}') || typed.contains('{') || typed.contains('\n') || typed.contains('\r') {
        return None;
    }

    // Consume an immediate closing `}}` right after the caret so we don't leave `}}}}`.
    let after = &text[cursor..];
    let replace_end = if after.starts_with("}}") {
        cursor + 2
    } else if after.starts_with('}') {
        cursor + 1
    } else {
        cursor
    };

    let prefix_lower = typed.trim_start().to_ascii_lowercase();
    let mut seen = HashSet::new();
    let mut scored: Vec<(u8, usize, VariableSuggestion)> = Vec::new();
    let mut order = 0usize;

    let mut consider = |name: String, kind: VariableKind, detail: String| {
        if !seen.insert(name.clone()) {
            return;
        }
        let lower = name.to_ascii_lowercase();
        let rank = if prefix_lower.is_empty() {
            match kind {
                VariableKind::Input => 0,
                VariableKind::Env => 1,
                VariableKind::Dynamic => 2,
            }
        } else if lower == prefix_lower {
            0
        } else if lower.starts_with(&prefix_lower) {
            1
        } else if lower.contains(&prefix_lower) {
            2
        } else {
            return;
        };
        scored.push((rank, order, VariableSuggestion { name, kind, detail }));
        order += 1;
    };

    for (name, detail) in &snapshot.params {
        consider(
            name.clone(),
            VariableKind::Input,
            truncate_preview(detail, 28),
        );
    }
    for (key, value, is_secret) in &snapshot.env_vars {
        let preview = if *is_secret {
            "••••••".to_string()
        } else if value.is_empty() {
            "(empty)".to_string()
        } else {
            truncate_preview(value, 28)
        };
        consider(key.clone(), VariableKind::Env, preview);
    }
    for &dyn_name in DYNAMIC_VARIABLES {
        consider(
            dyn_name.to_string(),
            VariableKind::Dynamic,
            dynamic_description(dyn_name).to_string(),
        );
    }

    if scored.is_empty() {
        return None;
    }

    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    let items = scored.into_iter().map(|(_, _, s)| s).collect();

    Some(VariableMatch {
        replace_start: open_idx,
        replace_end,
        prefix: typed.to_string(),
        items,
    })
}

/// Apply a variable completion replacement to `text`, returning `(new_text, new_cursor_byte)`.
pub fn apply_variable_completion(
    text: &str,
    replace_start: usize,
    replace_end: usize,
    var_name: &str,
) -> (String, usize) {
    let start = replace_start.min(text.len());
    let end = replace_end.clamp(start, text.len());
    let inserted = format!("{{{{{var_name}}}}}");
    let mut out = String::with_capacity(text.len() + inserted.len());
    out.push_str(&text[..start]);
    out.push_str(&inserted);
    let new_cursor = out.len();
    out.push_str(&text[end..]);
    (out, new_cursor)
}

/// Collect all existing normalized folder paths (including intermediate parents)
/// from `template_folders` and `templates`, sorted alphabetically.
pub fn collect_existing_folders(
    template_folders: &[TemplateFolder],
    templates: &[Template],
) -> Vec<String> {
    let mut set = BTreeSet::new();
    let mut add_path = |raw: &str| {
        let norm = normalize_folder_path(raw);
        if norm.is_empty() {
            return;
        }
        let mut accum = String::new();
        for seg in norm.split('/').map(str::trim).filter(|s| !s.is_empty()) {
            if !accum.is_empty() {
                accum.push_str(" / ");
            }
            accum.push_str(seg);
            set.insert(accum.clone());
        }
    };
    for f in template_folders {
        add_path(&f.path);
    }
    for t in templates {
        add_path(&t.folder);
    }
    set.into_iter().collect()
}

/// Filter existing folders by the user's typed input (prefix matches ranked first,
/// then substring matches). Hides the suggestion if the user already typed an
/// exact match with no deeper subfolders.
pub fn filter_folder_suggestions(existing: &[String], typed: &str) -> Vec<String> {
    let norm = normalize_folder_path(typed);
    let query = norm.to_ascii_lowercase();
    if query.is_empty() {
        return existing.iter().take(6).cloned().collect();
    }
    let mut prefix_matches = Vec::new();
    let mut contains_matches = Vec::new();
    for folder in existing {
        let lower = folder.to_ascii_lowercase();
        if lower == query {
            continue;
        }
        if lower.starts_with(&query) {
            prefix_matches.push(folder.clone());
        } else if lower.contains(&query) {
            contains_matches.push(folder.clone());
        }
    }
    prefix_matches.extend(contains_matches);
    prefix_matches.truncate(6);
    prefix_matches
}

// ---------------------------------------------------------------------------
// Native LSP CompletionProvider for multi-line EditorState (Request Body)

pub struct KangPosVariableCompletionProvider {
    snapshot: Arc<RwLock<VariableCompletionSnapshot>>,
}

impl KangPosVariableCompletionProvider {
    pub fn new(snapshot: Arc<RwLock<VariableCompletionSnapshot>>) -> Self {
        Self { snapshot }
    }
}

impl CompletionProvider for KangPosVariableCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let rope = text.clone();
        let snap = self.snapshot.read().map(|g| g.clone()).unwrap_or_default();

        cx.background_executor().spawn(async move {
            let full = rope.to_string();
            let Some(m) = match_variable_completion(&full, offset, &snap) else {
                return Ok(CompletionResponse::Array(Vec::new()));
            };
            let start_pos = rope.offset_to_position(m.replace_start);
            let end_pos = rope.offset_to_position(m.replace_end);
            let replace_range = Range::new(start_pos, end_pos);

            let items: Vec<CompletionItem> = m
                .items
                .into_iter()
                .enumerate()
                .map(|(idx, s)| {
                    let insert = format!("{{{{{}}}}}", s.name);
                    CompletionItem {
                        label: s.name.clone(),
                        kind: Some(match s.kind {
                            VariableKind::Input => CompletionItemKind::FIELD,
                            VariableKind::Env => CompletionItemKind::VARIABLE,
                            VariableKind::Dynamic => CompletionItemKind::FUNCTION,
                        }),
                        detail: Some(format!("{} · {}", s.kind.badge(), s.detail)),
                        filter_text: Some(format!("{{{{{}}}}}", s.name)),
                        sort_text: Some(format!("{idx:04}")),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range: replace_range,
                            new_text: insert,
                        })),
                        ..Default::default()
                    }
                })
                .collect();

            Ok(CompletionResponse::Array(items))
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        matches!(new_text, "{" | "$")
            || new_text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    }
}

// ---------------------------------------------------------------------------
// Floating variable autocomplete popover for all single-line InputState fields

#[derive(Clone)]
pub struct VarAutocompleteState {
    pub target_input: Entity<InputState>,
    pub anchor: Point<Pixels>,
    pub flip_above: bool,
    pub replace_start: usize,
    pub replace_end: usize,
    pub items: Vec<VariableSuggestion>,
    pub selected: usize,
}

impl VarAutocompleteState {
    pub fn step(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let len = self.items.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
    }
}

pub fn render_var_autocomplete_popover(
    state: &VarAutocompleteState,
    window_size: gpui_kit::Size<Pixels>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let visible_count = state.items.len().min(MAX_VISIBLE_ITEMS);
    let est_height = 28.0 * visible_count as f32 + 34.0;
    let max_left = (f32::from(window_size.width) - POPOVER_WIDTH - 12.0).max(8.0);
    let left = f32::from(state.anchor.x).clamp(8.0, max_left);
    let top = if state.flip_above {
        (f32::from(state.anchor.y) - est_height - 4.0).max(8.0)
    } else {
        let max_top = (f32::from(window_size.height) - est_height - 12.0).max(8.0);
        f32::from(state.anchor.y).clamp(8.0, max_top)
    };

    v_flex()
        .id("var-autocomplete-popover")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(POPOVER_WIDTH))
        .p(px(5.0))
        .rounded(px(10.0))
        .bg(palette.modal_bg)
        .border_1()
        .border_color(palette.card_border)
        .shadow_lg()
        .gap(px(2.0))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(
            state
                .items
                .iter()
                .take(MAX_VISIBLE_ITEMS)
                .enumerate()
                .map(|(idx, item)| {
                    let is_selected = idx == state.selected;
                    let badge_color = match item.kind {
                        VariableKind::Input => arc.space_accent,
                        VariableKind::Env => palette.success,
                        VariableKind::Dynamic => palette.warning,
                    };
                    h_flex()
                        .id(("var-ac-item", idx))
                        .h(px(28.0))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .when(is_selected, |d| d.bg(arc.space_accent_soft))
                        .when(!is_selected, |d| d.hover(|s| s.bg(palette.subtle_hover)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.accept_var_autocomplete_at(idx, window, cx);
                            }),
                        )
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(badge_color.opacity(0.15))
                                        .text_size(px(9.5))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(badge_color)
                                        .flex_shrink_0()
                                        .child(item.kind.badge()),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(11.5))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(if is_selected {
                                            arc.space_accent
                                        } else {
                                            palette.text_primary
                                        })
                                        .truncate()
                                        .child(SharedString::from(item.name.clone())),
                                ),
                        )
                        .child(
                            div()
                                .max_w(px(115.0))
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(palette.text_muted)
                                .truncate()
                                .child(SharedString::from(item.detail.clone())),
                        )
                }),
        )
        .child(
            h_flex()
                .px(px(6.0))
                .pt(px(3.0))
                .border_t_1()
                .border_color(palette.hairline_subtle)
                .items_center()
                .justify_between()
                .text_size(px(9.5))
                .text_color(palette.text_muted)
                .child("↑↓ navigate · Tab/Enter insert")
                .child("Esc close"),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> VariableCompletionSnapshot {
        VariableCompletionSnapshot {
            params: vec![
                ("searchQuery".into(), "coffee".into()),
                ("base_url".into(), "override".into()),
            ],
            env_vars: vec![
                ("base_url".into(), "https://api.example.com".into(), false),
                ("api_token".into(), "secret123".into(), true),
            ],
        }
    }

    #[test]
    fn matches_variables_inside_double_braces_and_deduplicates_inputs_over_env() {
        let snap = sample_snapshot();
        let text = "https://example.com?q={{base";
        let m = match_variable_completion(text, text.len(), &snap).unwrap();
        assert_eq!(m.replace_start, text.len() - 6);
        assert_eq!(m.replace_end, text.len());
        // `base_url` appears once, as Input (shadowing Env).
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.items[0].name, "base_url");
        assert_eq!(m.items[0].kind, VariableKind::Input);

        // Secrets are masked in preview detail.
        let tok_text = "Bearer {{api";
        let tok = match_variable_completion(tok_text, tok_text.len(), &snap).unwrap();
        assert_eq!(tok.items[0].name, "api_token");
        assert_eq!(tok.items[0].detail, "••••••");

        // Closed placeholders do not trigger.
        let closed = "{{base_url}}/items";
        assert!(match_variable_completion(closed, closed.len(), &snap).is_none());
    }

    #[test]
    fn applying_variable_completion_replaces_and_consumes_closing_braces() {
        let (out, cursor) = apply_variable_completion("{{ba}}/items", 0, 6, "base_url");
        assert_eq!(out, "{{base_url}}/items");
        assert_eq!(cursor, "{{base_url}}".len());
    }

    #[test]
    fn folder_suggestions_include_parents_and_rank_prefix_first() {
        let folders = vec![TemplateFolder {
            id: "f1".into(),
            space_id: "s1".into(),
            path: "Contacts/Admin".into(),
            sort_order: 0,
            created_at: String::new(),
            updated_at: String::new(),
        }];
        let templates = vec![Template {
            id: "t1".into(),
            space_id: "s1".into(),
            name: "Search".into(),
            folder: "Products/Search".into(),
            request: serde_json::json!({}),
            sort_order: 0,
            is_pinned: false,
            created_at: String::new(),
            updated_at: String::new(),
        }];
        let all = collect_existing_folders(&folders, &templates);
        assert_eq!(
            all,
            vec![
                "Contacts",
                "Contacts / Admin",
                "Products",
                "Products / Search"
            ]
        );

        assert_eq!(
            filter_folder_suggestions(&all, "con"),
            vec!["Contacts", "Contacts / Admin"]
        );
        // Exact match with no deeper children hides itself, while parent still shows child.
        assert_eq!(
            filter_folder_suggestions(&all, "Contacts"),
            vec!["Contacts / Admin"]
        );
        assert!(filter_folder_suggestions(&all, "Contacts/Admin").is_empty());
    }
}

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use gpui_kit::assets::IconName;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::input::{
    EditorState, Input, InputEvent, InputState, Position, TextareaState,
};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FocusHandle, Focusable, Hsla,
    Image, ImageFormat, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent,
    MouseButton, ParentElement as _, PathPromptOptions, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, Subscription,
    Window, WindowControlArea, actions, div, px, transparent_black,
};
use kangpos_core::exporters::postman::{
    PostmanCollectionExportOptions, export_postman_collection, export_postman_environment,
};
use kangpos_core::folder_tree::{folder_name, folder_parent};
use kangpos_core::http::{HttpState, SendOptions, send as http_send};
use kangpos_core::importers::curl::{looks_like_curl, parse_curl};
use kangpos_core::importers::parse_import_text;
use kangpos_core::request::{
    add_params_as_query, build_request, format_url_with_query, normalize_url_query,
    pretty_format_json, sync_query_from_url, tab_title, to_curl, to_send_input, unused_params,
    url_without_query,
};
use kangpos_core::response_tools::{
    JsonTable, ResponseDiff, diff_lines, evaluate_json_path, extract_json_table,
    normalize_body_for_diff,
};
use kangpos_core::scripts::{
    ScriptExecOptions, ScriptExecutionReport, run_after_script_with_options,
    run_before_script_with_options,
};
use kangpos_core::storage::{
    CreateHistoryInput, CreateTabInput, CreateTemplateInput, DatabaseManager, Environment,
    HistoryEntry, HistoryStatusFilter, Space, SpaceCounts, Tab, Template, TemplateFolder,
    TemplateOrderInput, UpdateEnvironmentInput, UpdateSpaceInput, UpdateTabInput,
    UpdateTemplateInput, normalize_folder_path,
};
use kangpos_core::sync::{self, SyncManager};
use kangpos_core::variables::{
    ResolveContext, default_param_values, missing_required_params, parse_options,
};
use kangpos_core::{
    ApiKeyLocation, AuthSpec, BodyField, BodyFieldKind, BodyType, DEFAULT_SPACE_COLOR, EnvVariable,
    HttpMethod, InputType, KeyValue, ParamValues, RequestSpec, SPACE_COLORS, StoredResponse,
    TemplateParam, ThemePreference, WindowMode, WindowPlacementState, env_variables_from_value,
    env_variables_to_value, param_values_from_value, param_values_to_value,
};
use serde_json::json;

use crate::command_palette::{
    PaletteAction, PaletteEnvSummary, PaletteItem, PaletteMode, PaletteScope, PaletteSnapshot,
    PaletteSpaceSummary, PaletteTabSummary, PaletteTemplateSummary, build_palette_items,
    child_index_for_palette_item, parse_query_scope, render_command_palette, strip_scope_prefix,
};
use crate::completion::{
    KangPosVariableCompletionProvider, VarAutocompleteState, VariableCompletionSnapshot,
    apply_variable_completion, collect_existing_folders, filter_folder_suggestions,
    match_variable_completion, render_var_autocomplete_popover,
};
use crate::history_page::{HistoryPageState, render_history_page};
use crate::image_viewer::{
    ImageBackdrop, ImageViewMode, ImageViewerState, decode_image_bytes, suggest_image_filename,
    to_preview_image_kind,
};
use crate::modals::{
    EnvModalState, EnvVarRowInputs, ImportModalState, PromptModalKind, PromptModalState,
    SpaceModalState, render_env_modal, render_import_modal, render_prompt_modal,
    render_space_modal, workspace_icon_name, workspace_monogram,
};
use crate::pdf_viewer::{
    MAX_CONTINUOUS_PAGES, PdfPageMode, PdfViewerState, parse_and_render_pdf, suggest_pdf_filename,
};
use crate::request_pane::{
    InputsPanelMode, KvRowInputs, ParamDefInputs, RequestEditors, RequestPaneState, RequestSection,
    ScriptTab, render_request_pane,
};
use crate::response_pane::{
    ResponseBodyViewMode, ResponseTab, ResponseToolsProps, render_response_pane,
};
use crate::script_completion::{
    KangPosScriptCompletionProvider, ScriptCompletionSnapshot, ScriptPhase,
};
use crate::settings_page::{SettingsPageState, render_settings_page};
use crate::templates_pane::{
    TemplateFilterMode, TemplateRow, TemplatesPaneSync, TemplatesPaneView, build_template_rows,
    default_new_template_request,
};
use studio_shell::frame::{render_rounded_canvas, render_subpage_frame};
use studio_shell::motion::{
    SPACE_SWITCH_MS, TAB_SWITCH_MS, animate_drawer_enter, apply_animation_preference, is_animating,
    sample_oneshot,
};
use studio_shell::rail::{
    RAIL_PEEK_CLOSE_DELAY_MS, RAIL_PEEK_OPEN_DELAY_MS, RailPeekEffect, RailPeekRender,
    RailPeekState, SpaceSwipeGesture, ensure_index_in_footer_window, footer_space_window,
    render_rail_container, render_rail_peek_trigger,
};
use studio_shell::window::render_arc_studio_top_chrome;

use crate::theme::{
    ArcSpaceTheme, StudioPalette, apply_kangpos_theme, method_color, parse_hex_color,
};
use crate::update_banner::{UpdateState, new_update_state, render_update_banner};
use crate::var_highlight::{
    VarHoverTooltipState, decode_var_token_id, render_var_hover_tooltip,
    sync_editor_var_decorations, sync_input_var_tokens,
};
use crate::workspaces_page::render_manage_workspaces_page;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app_icon.png");

actions!(
    kangpos,
    [
        OpenNewTabPicker,
        OpenCommandPalette,
        SendRequestAction,
        SaveOrUpdateTemplate,
        CloseActiveTab,
        ToggleTemplatesPane,
        ToggleLeftRail,
        OpenSettingsAction,
        OpenHistoryAction,
        FocusResponseSearchAction,
        NextTabAction,
        PrevTabAction,
        DismissOverlay,
    ]
);

pub fn bind_kangpos_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-t", OpenNewTabPicker, None),
        KeyBinding::new("ctrl-n", OpenNewTabPicker, None),
        KeyBinding::new("ctrl-k", OpenCommandPalette, None),
        KeyBinding::new("ctrl-enter", SendRequestAction, None),
        KeyBinding::new("ctrl-s", SaveOrUpdateTemplate, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("ctrl-b", ToggleTemplatesPane, None),
        KeyBinding::new("ctrl-\\", ToggleLeftRail, None),
        KeyBinding::new("ctrl-,", OpenSettingsAction, None),
        KeyBinding::new("ctrl-h", OpenHistoryAction, None),
        KeyBinding::new("ctrl-f", FocusResponseSearchAction, None),
        KeyBinding::new("ctrl-tab", NextTabAction, None),
        KeyBinding::new("ctrl-shift-tab", PrevTabAction, None),
        KeyBinding::new("escape", DismissOverlay, None),
    ]);
}

#[derive(Clone)]
struct DraggedTab {
    space_id: String,
    tab_id: String,
    label: SharedString,
    accent: Hsla,
}

#[derive(Clone)]
struct DraggedSpace {
    space_id: String,
    name: SharedString,
    accent: Hsla,
}

pub(crate) struct DragGhostView {
    pub(crate) label: SharedString,
    pub(crate) accent: Hsla,
    pub(crate) bg: Hsla,
    pub(crate) border: Hsla,
    pub(crate) text: Hsla,
}

impl Render for DragGhostView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_md()
            .items_center()
            .gap(px(6.0))
            .child(div().size(px(7.0)).rounded_full().bg(self.accent))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(self.text)
                    .child(self.label.clone()),
            )
    }
}

pub struct KangPosView {
    focus_handle: FocusHandle,
    pub(crate) db: Arc<DatabaseManager>,
    sync_manager: Arc<SyncManager>,
    http_state: Arc<HttpState>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
    app_icon: Arc<Image>,

    // Persisted workspace data
    spaces: Vec<Space>,
    active_space_id: String,
    environments: Vec<Environment>,
    templates: Vec<Template>,
    template_folders: Vec<TemplateFolder>,
    tabs: Vec<Tab>,
    active_tab_id: Option<String>,

    // Active tab live request / response state
    active_request: RequestSpec,
    active_param_values: ParamValues,
    active_response: Option<StoredResponse>,
    pdf_viewer: Option<PdfViewerState>,
    pdf_render_gen: u64,
    image_viewer: Option<ImageViewerState>,
    image_render_gen: u64,
    request_editors: RequestEditors,
    response_editor: Entity<EditorState>,
    _editor_subs: Vec<Subscription>,
    _query_subs: Vec<Subscription>,
    suppress_sync: bool,
    var_completion_snapshot: Arc<RwLock<VariableCompletionSnapshot>>,
    script_completion_snapshot: Arc<RwLock<ScriptCompletionSnapshot>>,
    var_autocomplete: Option<VarAutocompleteState>,
    var_hover_tooltip: Option<VarHoverTooltipState>,
    template_just_updated_tab: Option<String>,
    template_updated_gen: u64,

    // In-flight request tracking
    in_flight_tab_id: Option<String>,
    in_flight_request_id: Option<String>,

    // UI preferences & chrome state
    theme: ThemePreference,
    animations_enabled: bool,
    pub(crate) check_for_updates: bool,
    pub(crate) update: UpdateState,
    send_options: SendOptions,
    rail_open: bool,
    templates_pane_open: bool,
    templates_pane_width: f32,
    response_pane_visible: bool,
    response_tab: ResponseTab,
    response_pretty: bool,
    response_body_view_mode: ResponseBodyViewMode,
    response_filter_bar_open: bool,
    response_json_path_input: Entity<InputState>,
    _response_json_path_sub: Subscription,
    response_json_path_query: String,
    response_json_path_status: Option<String>,
    response_json_path_error: Option<String>,
    response_search_input: Entity<InputState>,
    _response_search_sub: Subscription,
    response_search_query: String,
    response_search_match_count: usize,
    response_search_index: usize,
    response_parsed_json: Option<serde_json::Value>,
    response_table: Option<JsonTable>,
    response_table_sort_col: Option<usize>,
    response_table_sort_asc: bool,
    response_rendered_text: String,
    previous_responses: HashMap<String, StoredResponse>,
    diff_changes_only: bool,
    response_diff_cache: Option<ResponseDiff>,
    request_section: RequestSection,
    script_tab: ScriptTab,
    method_dropdown_open: bool,
    inputs_panel_mode: InputsPanelMode,
    open_param_dropdown: Option<String>,
    open_param_type_picker: Option<usize>,
    revealed_secret_params: HashSet<String>,
    footer_space_offset: usize,

    // Templates pane (schema pane slot)
    templates_pane: Entity<TemplatesPaneView>,
    _templates_filter_input: Entity<InputState>,
    _templates_filter_sub: Subscription,
    templates_filter_query: String,
    templates_filter_mode: TemplateFilterMode,
    collapsed_folders: HashSet<String>,
    pinned_templates_expanded: bool,
    template_rows: Arc<Vec<TemplateRow>>,
    template_rows_gen: u64,
    templates_total: usize,
    templates_pinned_count: usize,
    templates_matched: usize,

    // Flyouts, overlays, and modals
    workspace_dropdown_open: bool,
    env_dropdown_open: bool,
    palette_open: bool,
    palette_mode: PaletteMode,
    palette_scope: PaletteScope,
    palette_input: Entity<InputState>,
    _palette_sub: Subscription,
    palette_scroll: ScrollHandle,
    palette_selected: usize,
    pub env_modal: Option<EnvModalState>,
    pub space_modal: Option<SpaceModalState>,
    pub prompt_modal: Option<PromptModalState>,
    pub import_modal: Option<ImportModalState>,
    pub settings_page: Option<SettingsPageState>,
    pub history_page: Option<HistoryPageState>,
    managing_workspaces: bool,
    workspace_counts: HashMap<String, SpaceCounts>,

    // Inline tab rename
    renaming_tab_id: Option<String>,
    rename_tab_input: Entity<InputState>,
    _rename_tab_sub: Subscription,
    hovered_tab_id: Option<String>,

    // Animation counters & status notice
    rail_toggle_gen: u64,
    rail_peek: RailPeekState,
    space_swipe: SpaceSwipeGesture,
    space_switch_gen: u64,
    space_switch_dir: f32,
    tab_switch_gen: u64,
    status_notice: Option<String>,
    last_db_data_version: i64,
    _bounds_sub: Subscription,
}

impl Focusable for KangPosView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl KangPosView {
    pub fn new(
        db: Arc<DatabaseManager>,
        sync_manager: Arc<SyncManager>,
        tokio_rt: Arc<tokio::runtime::Runtime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app_icon = Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON_PNG.to_vec()));
        let app_state = db.get_app_state().unwrap_or_default();

        let theme = app_state
            .get("theme")
            .and_then(|v| serde_json::from_value::<ThemePreference>(v.clone()).ok())
            .unwrap_or(ThemePreference::Dark);
        let animations_enabled = app_state
            .get("animations_enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let check_for_updates = app_state
            .get("check_for_updates")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let updates_root = db
            .db_path()
            .parent()
            .map(|p| p.join("updates"))
            .unwrap_or_else(|| std::env::temp_dir().join("kangpos-updates"));
        let update = new_update_state(updates_root);
        let send_options = app_state
            .get("send_options")
            .and_then(|v| serde_json::from_value::<SendOptions>(v.clone()).ok())
            .unwrap_or_default();
        let rail_open = app_state
            .get("rail_open")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let templates_pane_open = app_state
            .get("templates_pane_open")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let templates_pane_width = app_state
            .get("templates_pane_width")
            .and_then(|v| v.as_f64())
            .map(|w| (w as f32).clamp(240.0, 480.0))
            .unwrap_or(276.0);

        apply_kangpos_theme(theme, Some(window), cx);
        apply_animation_preference(animations_enabled, cx);

        // Load or bootstrap spaces.
        let mut spaces = db.list_spaces().unwrap_or_default();
        if spaces.is_empty() {
            let created = db
                .create_space("Default", Some(DEFAULT_SPACE_COLOR))
                .expect("failed to create initial space");
            // Seed a helpful sample template + environment on brand-new installs so the UI shines immediately.
            let _ = db.create_environment(
                &created.id,
                "Example",
                &json!([
                    {"key": "baseUrl", "value": "https://jsonplaceholder.typicode.com", "enabled": true}
                ]),
            );
            if let Ok(envs) = db.list_environments(&created.id)
                && let Some(env) = envs.first()
            {
                let _ = db.update_space(
                    &created.id,
                    UpdateSpaceInput {
                        active_environment_id: Some(Some(env.id.clone())),
                        ..Default::default()
                    },
                );
            }
            let sample_spec = RequestSpec {
                method: HttpMethod::GET,
                url: "{{baseUrl}}/posts/{{postId}}".into(),
                params: vec![TemplateParam {
                    name: "postId".into(),
                    label: None,
                    default: "1".into(),
                    required: true,
                    description: Some("Post ID to fetch".into()),
                    placeholder: None,
                    input_type: None,
                    options: None,
                }],
                ..Default::default()
            };
            let _ = db.create_templates(vec![CreateTemplateInput {
                space_id: created.id.clone(),
                name: "Get Post".into(),
                folder: "Sample".into(),
                request: sample_spec.to_value(),
                is_pinned: true,
            }]);
            spaces = db.list_spaces().unwrap_or_default();
        }

        let last_space = app_state
            .get("last_space_id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let active_space_id = last_space
            .filter(|id| spaces.iter().any(|s| s.id == *id))
            .or_else(|| spaces.iter().find(|s| !s.is_hidden).map(|s| s.id.clone()))
            .unwrap_or_else(|| spaces[0].id.clone());

        let environments = db.list_environments(&active_space_id).unwrap_or_default();
        let templates = db.list_templates(&active_space_id).unwrap_or_default();
        let template_folders = db
            .list_template_folders(&active_space_id)
            .unwrap_or_default();
        let mut tabs = db.list_tabs(&active_space_id).unwrap_or_default();
        if tabs.is_empty() {
            let initial_tab = if let Some(first_tpl) = templates.first() {
                let spec = RequestSpec::from_value(&first_tpl.request);
                let defaults = default_param_values(&spec.params);
                db.create_tab(CreateTabInput {
                    space_id: active_space_id.clone(),
                    template_id: Some(first_tpl.id.clone()),
                    template_name: Some(first_tpl.name.clone()),
                    request: spec.to_value(),
                    param_values: param_values_to_value(&defaults),
                })
            } else {
                db.create_tab(CreateTabInput {
                    space_id: active_space_id.clone(),
                    template_id: None,
                    template_name: None,
                    request: RequestSpec::default().to_value(),
                    param_values: json!({}),
                })
            };
            if let Ok(tab) = initial_tab {
                tabs.push(tab);
            }
        }

        let last_tab = app_state
            .get("last_tab_id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let active_tab_id = last_tab
            .filter(|id| tabs.iter().any(|t| t.id == *id))
            .or_else(|| tabs.first().map(|t| t.id.clone()));

        let (mut active_request, active_param_values, active_response) = active_tab_id
            .as_deref()
            .and_then(|id| tabs.iter().find(|t| t.id == id))
            .map(|t| {
                (
                    RequestSpec::from_value(&t.request),
                    param_values_from_value(&t.param_values),
                    t.response.as_ref().and_then(StoredResponse::from_value),
                )
            })
            .unwrap_or_else(|| (RequestSpec::default(), ParamValues::new(), None));
        normalize_url_query(&mut active_request);

        let response_pane_visible = active_response.is_some();

        let initial_env_vars = spaces
            .iter()
            .find(|s| s.id == active_space_id)
            .and_then(|s| s.active_environment_id.as_deref())
            .and_then(|eid| environments.iter().find(|e| e.id == eid))
            .map(|e| env_variables_from_value(&e.variables))
            .unwrap_or_default();
        let var_completion_snapshot =
            Arc::new(RwLock::new(VariableCompletionSnapshot::from_active(
                &active_request.params,
                &active_param_values,
                &initial_env_vars,
            )));
        let script_completion_snapshot =
            Arc::new(RwLock::new(ScriptCompletionSnapshot::from_active(
                &active_request,
                &active_param_values,
                &initial_env_vars,
                active_response.as_ref().and_then(|r| r.response.as_ref()),
            )));

        let empty_revealed = HashSet::new();
        let (request_editors, editor_subs, query_subs) = build_request_editors(
            &active_request,
            &active_param_values,
            &empty_revealed,
            Arc::clone(&var_completion_snapshot),
            Arc::clone(&script_completion_snapshot),
            window,
            cx,
        );

        let initial_resp_text = active_response
            .as_ref()
            .and_then(|r| r.response.as_ref())
            .and_then(|r| r.body.as_deref())
            .map(|b| pretty_format_json(b).unwrap_or_else(|| b.to_string()))
            .unwrap_or_default();
        let response_editor = cx.new(|cx| {
            let mut ed = EditorState::new(window, cx)
                .language("json")
                .default_value(initial_resp_text.clone());
            ed.set_readonly(true, cx);
            ed
        });
        let response_json_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("JSONPath filter, e.g. $.data[*].name")
        });
        let _response_json_path_sub = cx.subscribe_in(
            &response_json_path_input,
            window,
            |this, entity, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.response_json_path_query = entity.read(cx).value().to_string();
                    this.response_table_sort_col = None;
                    this.recompute_response_tools(Some(window), cx);
                }
            },
        );
        let response_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in response…"));
        let _response_search_sub = cx.subscribe(
            &response_search_input,
            |this, entity, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.response_search_query = entity.read(cx).value().to_string();
                    this.refresh_response_search_matches(true, cx);
                }
                InputEvent::PressEnter { shift, .. } => {
                    let delta = if *shift { -1 } else { 1 };
                    this.step_response_search_match(delta, cx);
                }
                _ => {}
            },
        );

        let templates_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter templates, folders, URL…"));
        let _templates_filter_sub = cx.subscribe(
            &templates_filter_input,
            |this, entity, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.templates_filter_query = entity.read(cx).value().to_string();
                    this.rebuild_template_rows(cx);
                }
            },
        );

        let weak_self = cx.entity().downgrade();
        let templates_pane =
            cx.new(|cx| TemplatesPaneView::new(weak_self, templates_filter_input.clone(), cx));

        let palette_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Type a command, template, environment, tab, or space…")
        });
        let _palette_sub = cx.subscribe_in(
            &palette_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.palette_selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.confirm_palette_selection(window, cx);
                }
                _ => {}
            },
        );

        let rename_tab_input = cx.new(|cx| InputState::new(window, cx).placeholder("Tab title"));
        let _rename_tab_sub = cx.subscribe_in(
            &rename_tab_input,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_tab_rename(cx),
                InputEvent::Blur => this.commit_tab_rename(cx),
                _ => {}
            },
        );

        let db_bounds = Arc::clone(&db);
        let _bounds_sub = cx.observe_window_bounds(window, move |_, window, cx| {
            let wb = window.window_bounds();
            let (mode, bounds) = match wb {
                gpui_kit::WindowBounds::Windowed(b) => (WindowMode::Windowed, b),
                gpui_kit::WindowBounds::Maximized(b) => (WindowMode::Maximized, b),
                gpui_kit::WindowBounds::Fullscreen(b) => (WindowMode::Fullscreen, b),
            };
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let x = f32::from(bounds.origin.x);
            let y = f32::from(bounds.origin.y);
            if x.is_finite() && y.is_finite() && w >= 200.0 && h >= 200.0 {
                let display_uuid = window
                    .display(cx)
                    .and_then(|d| d.uuid().ok().map(|u| u.to_string()));
                db_bounds.save_window_placement(&WindowPlacementState {
                    x,
                    y,
                    width: w,
                    height: h,
                    mode,
                    display_uuid,
                });
            }
        });

        let initial_db_data_version = db.data_version().unwrap_or(0);
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            db,
            sync_manager: Arc::clone(&sync_manager),
            http_state: Arc::new(HttpState::default()),
            tokio_rt,
            app_icon,
            spaces,
            active_space_id,
            environments,
            templates,
            template_folders,
            tabs,
            active_tab_id,
            active_request,
            active_param_values,
            active_response,
            pdf_viewer: None,
            pdf_render_gen: 0,
            image_viewer: None,
            image_render_gen: 0,
            request_editors,
            response_editor,
            _editor_subs: editor_subs,
            _query_subs: query_subs,
            suppress_sync: false,
            var_completion_snapshot,
            script_completion_snapshot,
            var_autocomplete: None,
            var_hover_tooltip: None,
            template_just_updated_tab: None,
            template_updated_gen: 0,
            in_flight_tab_id: None,
            in_flight_request_id: None,
            theme,
            animations_enabled,
            check_for_updates,
            update,
            send_options,
            rail_open,
            templates_pane_open,
            templates_pane_width,
            response_pane_visible,
            response_tab: ResponseTab::Body,
            response_pretty: true,
            response_body_view_mode: ResponseBodyViewMode::Code,
            response_filter_bar_open: false,
            response_json_path_input,
            _response_json_path_sub,
            response_json_path_query: String::new(),
            response_json_path_status: None,
            response_json_path_error: None,
            response_search_input,
            _response_search_sub,
            response_search_query: String::new(),
            response_search_match_count: 0,
            response_search_index: 0,
            response_parsed_json: None,
            response_table: None,
            response_table_sort_col: None,
            response_table_sort_asc: true,
            response_rendered_text: initial_resp_text,
            previous_responses: HashMap::new(),
            diff_changes_only: true,
            response_diff_cache: None,
            request_section: RequestSection::Query,
            script_tab: ScriptTab::Before,
            method_dropdown_open: false,
            inputs_panel_mode: InputsPanelMode::Normal,
            open_param_dropdown: None,
            open_param_type_picker: None,
            revealed_secret_params: HashSet::new(),
            footer_space_offset: 0,
            templates_pane,
            _templates_filter_input: templates_filter_input,
            _templates_filter_sub,
            templates_filter_query: String::new(),
            templates_filter_mode: TemplateFilterMode::All,
            collapsed_folders: HashSet::new(),
            pinned_templates_expanded: true,
            template_rows: Arc::new(Vec::new()),
            template_rows_gen: 0,
            templates_total: 0,
            templates_pinned_count: 0,
            templates_matched: 0,
            workspace_dropdown_open: false,
            env_dropdown_open: false,
            palette_open: false,
            palette_mode: PaletteMode::NewTab,
            palette_scope: PaletteScope::All,
            palette_input,
            _palette_sub,
            palette_scroll: ScrollHandle::new(),
            palette_selected: 0,
            env_modal: None,
            space_modal: None,
            prompt_modal: None,
            import_modal: None,
            settings_page: None,
            history_page: None,
            managing_workspaces: false,
            workspace_counts: HashMap::new(),
            renaming_tab_id: None,
            rename_tab_input,
            _rename_tab_sub,
            hovered_tab_id: None,
            rail_toggle_gen: 0,
            rail_peek: RailPeekState::default(),
            space_swipe: SpaceSwipeGesture::default(),
            space_switch_gen: 0,
            space_switch_dir: 1.0,
            tab_switch_gen: 0,
            status_notice: None,
            last_db_data_version: initial_db_data_version,
            _bounds_sub,
        };
        view.ensure_active_space_in_footer_window();
        view.rebuild_template_rows(cx);
        view.sync_all_var_highlights(cx);
        view.recompute_response_tools(Some(window), cx);
        view.sync_pdf_viewer(cx);
        view.sync_image_viewer(cx);
        view.focus_handle.focus(window, cx);

        if view.update.supported() && view.check_for_updates {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1200))
                    .await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.run_launch_update_check(cx);
                });
            })
            .detach();
        }

        // Start folder sync watchers & listen for disk changes.
        let sync_for_start = Arc::clone(&sync_manager);
        view.tokio_rt.spawn(async move {
            sync_for_start.start_all();
        });
        let mut rx = sync_manager.subscribe();
        cx.spawn(async move |weak, cx| {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = weak.update(cx, |this, cx| {
                            if ev.space_id == this.active_space_id && ev.changed {
                                this.reload_active_space_data(cx);
                                this.set_notice("Reloaded synced folder changes", cx);
                            } else {
                                cx.notify();
                            }
                        });
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
        .detach();

        // Poll SQLite PRAGMA data_version so external writers (e.g. kangpos-mcp)
        // trigger a live refresh without spurious reloads from our own writes.
        let db_for_poll = Arc::clone(&view.db);
        let mut last_seen_version = initial_db_data_version;
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1200))
                    .await;
                if weak.upgrade().is_none() {
                    break;
                }
                if let Ok(ver) = db_for_poll.data_version()
                    && ver != last_seen_version
                {
                    last_seen_version = ver;
                    let res = weak.update(cx, |this, cx| {
                        this.last_db_data_version = ver;
                        this.reload_active_space_data(cx);
                        if this.history_page.is_some() {
                            this.refresh_history_entries(cx);
                        }
                        if this.managing_workspaces {
                            this.workspace_counts = this.db.space_counts().unwrap_or_default();
                        }
                    });
                    if res.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();

        view
    }

    // ---- Helpers ----

    fn active_space(&self) -> Option<&Space> {
        self.spaces.iter().find(|s| s.id == self.active_space_id)
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.active_tab_id
            .as_deref()
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
    }

    fn active_environment(&self) -> Option<&Environment> {
        let env_id = self.active_space()?.active_environment_id.as_deref()?;
        self.environments.iter().find(|e| e.id == env_id)
    }

    fn active_env_vars(&self) -> Vec<EnvVariable> {
        self.active_environment()
            .map(|e| env_variables_from_value(&e.variables))
            .unwrap_or_default()
    }

    fn restore_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    fn sync_var_completion_snapshot(&self) {
        let env_vars = self.active_env_vars();
        let next = VariableCompletionSnapshot::from_active(
            &self.active_request.params,
            &self.active_param_values,
            &env_vars,
        );
        if let Ok(mut guard) = self.var_completion_snapshot.write() {
            *guard = next;
        }
        let next_script = ScriptCompletionSnapshot::from_active(
            &self.active_request,
            &self.active_param_values,
            &env_vars,
            self.active_response
                .as_ref()
                .and_then(|r| r.response.as_ref()),
        );
        if let Ok(mut guard) = self.script_completion_snapshot.write() {
            *guard = next_script;
        }
    }

    pub fn handle_var_token_hover(
        &mut self,
        token_id: String,
        bounds: gpui_kit::Bounds<Pixels>,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        if hovered {
            let (source, name) = decode_var_token_id(&token_id);
            let name = name.to_string();
            let same = self
                .var_hover_tooltip
                .as_ref()
                .is_some_and(|t| t.token_id == token_id && t.bounds == bounds);
            if !same {
                self.var_hover_tooltip = Some(VarHoverTooltipState {
                    token_id,
                    name,
                    source,
                    bounds,
                });
                cx.notify();
            }
        } else if self
            .var_hover_tooltip
            .as_ref()
            .is_some_and(|t| t.token_id == token_id)
        {
            self.var_hover_tooltip = None;
            cx.notify();
        }
    }

    fn current_arc_and_palette_for_highlights(&self, cx: &App) -> (ArcSpaceTheme, StudioPalette) {
        let is_dark = cx.theme().is_dark();
        let space_hex = self
            .active_space()
            .and_then(|s| s.color.as_deref())
            .unwrap_or(DEFAULT_SPACE_COLOR);
        let arc = ArcSpaceTheme::build(space_hex, is_dark, true);
        let palette = StudioPalette::for_mode(if is_dark {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        });
        (arc, palette)
    }

    fn sync_single_input_var_tokens(&self, input: &Entity<InputState>, cx: &mut Context<Self>) {
        let env_vars = self.active_env_vars();
        let ctx = ResolveContext {
            params: &self.active_request.params,
            param_values: &self.active_param_values,
            env: &env_vars,
            locals: None,
        };
        sync_input_var_tokens(input, &ctx, cx);
    }

    fn sync_body_var_decorations(&self, cx: &mut Context<Self>) {
        let env_vars = self.active_env_vars();
        let ctx = ResolveContext {
            params: &self.active_request.params,
            param_values: &self.active_param_values,
            env: &env_vars,
            locals: None,
        };
        let (arc, palette) = self.current_arc_and_palette_for_highlights(cx);
        sync_editor_var_decorations(
            &self.request_editors.body_editor,
            &self.request_editors.body_var_decorations,
            &ctx,
            arc,
            palette,
            cx,
        );
    }

    fn sync_all_var_highlights(&self, cx: &mut Context<Self>) {
        let env_vars = self.active_env_vars();
        let ctx = ResolveContext {
            params: &self.active_request.params,
            param_values: &self.active_param_values,
            env: &env_vars,
            locals: None,
        };
        let (arc, palette) = self.current_arc_and_palette_for_highlights(cx);
        let ed = &self.request_editors;

        sync_input_var_tokens(&ed.url_input, &ctx, cx);
        for row in &ed.query_inputs {
            sync_input_var_tokens(&row.key, &ctx, cx);
            sync_input_var_tokens(&row.value, &ctx, cx);
        }
        for row in &ed.header_inputs {
            sync_input_var_tokens(&row.key, &ctx, cx);
            sync_input_var_tokens(&row.value, &ctx, cx);
        }
        for row in &ed.body_field_inputs {
            sync_input_var_tokens(&row.key, &ctx, cx);
            sync_input_var_tokens(&row.value, &ctx, cx);
        }
        sync_input_var_tokens(&ed.auth_bearer_input, &ctx, cx);
        sync_input_var_tokens(&ed.auth_basic_user_input, &ctx, cx);
        sync_input_var_tokens(&ed.auth_apikey_key_input, &ctx, cx);
        sync_input_var_tokens(&ed.auth_apikey_val_input, &ctx, cx);
        sync_editor_var_decorations(
            &ed.body_editor,
            &ed.body_var_decorations,
            &ctx,
            arc,
            palette,
            cx,
        );
    }

    fn refresh_var_autocomplete(
        &mut self,
        input: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_var_completion_snapshot();
        let snap = self
            .var_completion_snapshot
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let (text, cursor, anchor, flip_above) = {
            let state = input.read(cx);
            let text = state.value().to_string();
            let cursor = state.cursor();
            let input_bounds = state.input_bounds();
            let caret_x = state
                .prepaint_caret_geometry()
                .map(|g| g.cursor_bounds().origin.x)
                .unwrap_or(input_bounds.origin.x);
            let viewport_h = f32::from(window.viewport_size().height);
            let bottom_y = f32::from(input_bounds.bottom());
            let flip_above = bottom_y + 240.0 > viewport_h && f32::from(input_bounds.top()) > 220.0;
            let anchor_y = if flip_above {
                input_bounds.top()
            } else {
                input_bounds.bottom() + px(4.0)
            };
            (text, cursor, Point::new(caret_x, anchor_y), flip_above)
        };

        if let Some(m) = match_variable_completion(&text, cursor, &snap) {
            let prev_selected = self
                .var_autocomplete
                .as_ref()
                .filter(|ac| ac.target_input.entity_id() == input.entity_id())
                .map(|ac| ac.selected)
                .unwrap_or(0);
            let selected = prev_selected.min(m.items.len().saturating_sub(1));
            self.var_autocomplete = Some(VarAutocompleteState {
                target_input: input.clone(),
                anchor,
                flip_above,
                replace_start: m.replace_start,
                replace_end: m.replace_end,
                items: m.items,
                selected,
            });
            cx.notify();
        } else if self
            .var_autocomplete
            .as_ref()
            .is_some_and(|ac| ac.target_input.entity_id() == input.entity_id())
        {
            self.var_autocomplete = None;
            cx.notify();
        }
    }

    fn clear_var_autocomplete_for(&mut self, input: &Entity<InputState>, cx: &mut Context<Self>) {
        if self
            .var_autocomplete
            .as_ref()
            .is_some_and(|ac| ac.target_input.entity_id() == input.entity_id())
        {
            self.var_autocomplete = None;
            cx.notify();
        }
    }

    pub fn accept_var_autocomplete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.var_autocomplete.as_ref().map(|ac| ac.selected) else {
            return;
        };
        self.accept_var_autocomplete_at(selected, window, cx);
    }

    pub fn accept_var_autocomplete_at(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ac) = self.var_autocomplete.take() else {
            return;
        };
        let Some(item) = ac.items.get(idx).or_else(|| ac.items.first()) else {
            cx.notify();
            return;
        };
        let target = ac.target_input;
        let current = target.read(cx).value().to_string();
        let (new_text, new_cursor_byte) =
            apply_variable_completion(&current, ac.replace_start, ac.replace_end, &item.name);
        let utf16_col = new_text[..new_cursor_byte].encode_utf16().count() as u32;
        let updated_text = new_text.clone();
        target.update(cx, |input, cx| {
            input.set_value(new_text, window, cx);
            input.set_cursor_position(Position::new(0, utf16_col), window, cx);
            input.focus(window, cx);
        });
        self.sync_active_request_from_input(&target, &updated_text, window, cx);
        self.sync_single_input_var_tokens(&target, cx);
        cx.notify();
    }

    fn sync_active_request_from_input(
        &mut self,
        target: &Entity<InputState>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tid = target.entity_id();
        if self.request_editors.url_input.entity_id() == tid {
            self.sync_query_from_url_input(value, window, cx);
            return;
        }
        for (idx, row) in self.request_editors.query_inputs.iter().enumerate() {
            if row.key.entity_id() == tid {
                if let Some(r) = self.active_request.query.get_mut(idx) {
                    r.key = value.to_string();
                    self.sync_url_input_from_query(window, cx);
                    self.persist_active_tab();
                }
                return;
            }
            if row.value.entity_id() == tid {
                if let Some(r) = self.active_request.query.get_mut(idx) {
                    r.value = value.to_string();
                    self.sync_url_input_from_query(window, cx);
                    self.persist_active_tab();
                }
                return;
            }
        }
        for (idx, row) in self.request_editors.header_inputs.iter().enumerate() {
            if row.key.entity_id() == tid {
                if let Some(r) = self.active_request.headers.get_mut(idx) {
                    r.key = value.to_string();
                    self.persist_active_tab();
                }
                return;
            }
            if row.value.entity_id() == tid {
                if let Some(r) = self.active_request.headers.get_mut(idx) {
                    r.value = value.to_string();
                    self.persist_active_tab();
                }
                return;
            }
        }
        for (idx, row) in self.request_editors.body_field_inputs.iter().enumerate() {
            if row.key.entity_id() == tid {
                if let Some(f) = self.active_request.body.fields.get_mut(idx) {
                    f.key = value.to_string();
                    self.persist_active_tab();
                }
                return;
            }
            if row.value.entity_id() == tid {
                if let Some(f) = self.active_request.body.fields.get_mut(idx) {
                    f.value = value.to_string();
                    self.persist_active_tab();
                }
                return;
            }
        }
        if self.request_editors.auth_bearer_input.entity_id() == tid {
            if let AuthSpec::Bearer { token } = &mut self.active_request.auth {
                *token = value.to_string();
                self.persist_active_tab();
            }
        } else if self.request_editors.auth_basic_user_input.entity_id() == tid {
            if let AuthSpec::Basic { username, .. } = &mut self.active_request.auth {
                *username = value.to_string();
                self.persist_active_tab();
            }
        } else if self.request_editors.auth_basic_pass_input.entity_id() == tid {
            if let AuthSpec::Basic { password, .. } = &mut self.active_request.auth {
                *password = value.to_string();
                self.persist_active_tab();
            }
        } else if self.request_editors.auth_apikey_key_input.entity_id() == tid {
            if let AuthSpec::ApiKey { key, .. } = &mut self.active_request.auth {
                *key = value.to_string();
                self.persist_active_tab();
            }
        } else if self.request_editors.auth_apikey_val_input.entity_id() == tid
            && let AuthSpec::ApiKey { value: v, .. } = &mut self.active_request.auth
        {
            *v = value.to_string();
            self.persist_active_tab();
        }
    }

    fn is_active_request_dirty(&self, active_tab: Option<&Tab>) -> bool {
        let Some(tpl_id) = active_tab.and_then(|t| t.template_id.as_deref()) else {
            return false;
        };
        let Some(tpl) = self.templates.iter().find(|t| t.id == tpl_id) else {
            return false;
        };
        let mut tpl_spec = RequestSpec::from_value(&tpl.request);
        normalize_url_query(&mut tpl_spec);
        self.active_request != tpl_spec
    }

    pub(crate) fn set_notice(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.status_notice = Some(msg.into());
        cx.notify();
    }

    pub(crate) fn flush_before_update_exit(&mut self) {
        self.persist_active_tab();
    }

    fn reload_active_space_data(&mut self, cx: &mut Context<Self>) {
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.environments = self
            .db
            .list_environments(&self.active_space_id)
            .unwrap_or_default();
        self.templates = self
            .db
            .list_templates(&self.active_space_id)
            .unwrap_or_default();
        self.template_folders = self
            .db
            .list_template_folders(&self.active_space_id)
            .unwrap_or_default();
        self.sync_var_completion_snapshot();
        self.sync_all_var_highlights(cx);
        self.rebuild_template_rows(cx);
    }

    fn rebuild_template_rows(&mut self, cx: &mut Context<Self>) {
        let built = build_template_rows(
            &self.templates,
            &self.template_folders,
            &self.collapsed_folders,
            self.pinned_templates_expanded,
            self.templates_filter_mode,
            &self.templates_filter_query,
        );
        self.template_rows = Arc::new(built.rows);
        self.template_rows_gen = self.template_rows_gen.wrapping_add(1);
        self.templates_total = built.total_templates;
        self.templates_pinned_count = built.pinned_count;
        self.templates_matched = built.matched_templates;
        cx.notify();
    }

    fn persist_active_tab(&mut self) {
        let Some(tab_id) = self.active_tab_id.clone() else {
            return;
        };
        let req_val = self.active_request.to_value();
        let param_val = param_values_to_value(&self.active_param_values);
        if let Ok(updated) = self.db.update_tab(
            &tab_id,
            UpdateTabInput {
                request: Some(req_val),
                param_values: Some(param_val),
                ..Default::default()
            },
        ) && let Some(slot) = self.tabs.iter_mut().find(|t| t.id == tab_id)
        {
            *slot = updated;
        }
    }

    fn sync_editors_to_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_sync = true;
        self.var_autocomplete = None;
        self.var_hover_tooltip = None;
        self.sync_var_completion_snapshot();
        let (editors, subs, query_subs) = build_request_editors(
            &self.active_request,
            &self.active_param_values,
            &self.revealed_secret_params,
            Arc::clone(&self.var_completion_snapshot),
            Arc::clone(&self.script_completion_snapshot),
            window,
            cx,
        );
        self.request_editors = editors;
        self._editor_subs = subs;
        self._query_subs = query_subs;
        self.sync_all_var_highlights(cx);
        self.sync_response_editor(window, cx);
        self.suppress_sync = false;
    }

    /// URL bar -> Query tab (Postman-style): updates `active_request.url` (base URL)
    /// and reconciles `active_request.query` + its inputs without touching `url_input`.
    fn sync_query_from_url_input(
        &mut self,
        raw_url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_request.url = url_without_query(raw_url);
        let next_query = sync_query_from_url(raw_url, &self.active_request.query);
        if next_query != self.active_request.query {
            self.active_request.query = next_query;
            self.sync_query_inputs_only(window, cx);
        }
        self.persist_active_tab();
        cx.notify();
    }

    /// Query tab -> URL bar (Postman-style): rewrites `url_input` to reflect the
    /// current base URL + enabled query rows without rebuilding Query tab inputs.
    fn sync_url_input_from_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let formatted = format_url_with_query(&self.active_request.url, &self.active_request.query);
        let current = self.request_editors.url_input.read(cx).value().to_string();
        if current != formatted {
            self.suppress_sync = true;
            self.request_editors.url_input.update(cx, |input, cx| {
                input.set_value(formatted, window, cx);
            });
            self.sync_single_input_var_tokens(&self.request_editors.url_input, cx);
            self.suppress_sync = false;
        }
    }

    /// Update only the Query tab's `InputState` rows, reusing existing inputs in place
    /// when the row count matches and rebuilding only query rows when the count changes.
    fn sync_query_inputs_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_sync = true;
        if self.request_editors.query_inputs.len() == self.active_request.query.len() {
            for (inputs, row) in self
                .request_editors
                .query_inputs
                .iter()
                .zip(self.active_request.query.iter())
            {
                if inputs.key.read(cx).value().as_ref() != row.key.as_str() {
                    let next = row.key.clone();
                    inputs
                        .key
                        .update(cx, |ed, cx| ed.set_value(next, window, cx));
                }
                if inputs.value.read(cx).value().as_ref() != row.value.as_str() {
                    let next = row.value.clone();
                    inputs
                        .value
                        .update(cx, |ed, cx| ed.set_value(next, window, cx));
                }
            }
        } else {
            let (query_inputs, query_subs) =
                build_query_row_editors(&self.active_request.query, window, cx);
            self.request_editors.query_inputs = query_inputs;
            self._query_subs = query_subs;
        }
        let env_vars = self.active_env_vars();
        let ctx = ResolveContext {
            params: &self.active_request.params,
            param_values: &self.active_param_values,
            env: &env_vars,
            locals: None,
        };
        for row in &self.request_editors.query_inputs {
            sync_input_var_tokens(&row.key, &ctx, cx);
            sync_input_var_tokens(&row.value, &ctx, cx);
        }
        self.suppress_sync = false;
    }

    fn sync_response_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recompute_response_tools(Some(window), cx);
    }

    fn apply_env_mutations(
        &mut self,
        mutations: &BTreeMap<String, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if mutations.is_empty() {
            return;
        }
        let Some(active_env) = self.active_environment().cloned() else {
            return;
        };
        let mut vars = env_variables_from_value(&active_env.variables);
        for (key, maybe_val) in mutations {
            match maybe_val {
                Some(val) => {
                    if let Some(existing) = vars.iter_mut().find(|v| v.key == *key) {
                        existing.value = val.clone();
                        existing.enabled = true;
                    } else {
                        vars.push(EnvVariable {
                            key: key.clone(),
                            value: val.clone(),
                            enabled: true,
                            secret: None,
                        });
                    }
                }
                None => {
                    vars.retain(|v| v.key != *key);
                }
            }
        }
        let new_val = env_variables_to_value(&vars);
        let db = Arc::clone(&self.db);
        let env_id = active_env.id.clone();
        let res = self.sync_manager.exclusive(|| {
            let updated = db.update_environment(
                &env_id,
                UpdateEnvironmentInput {
                    name: None,
                    variables: Some(new_val),
                },
            )?;
            let _ = sync::write_environment(&db, &updated.id);
            Ok::<_, kangpos_core::storage::StorageError>(updated)
        });
        if let Ok(updated) = res
            && let Some(slot) = self.environments.iter_mut().find(|e| e.id == updated.id)
        {
            *slot = updated;
        }
        self.sync_var_completion_snapshot();
        self.sync_all_var_highlights(cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn record_send_history(
        &self,
        space_id: String,
        tab_id: String,
        template_id: Option<String>,
        template_name: Option<String>,
        request: &RequestSpec,
        param_values: &ParamValues,
        stored: &StoredResponse,
    ) {
        let (status, status_text, duration_ms, size_bytes) = match &stored.response {
            Some(r) => (
                Some(r.status),
                r.status_text.clone(),
                r.duration_ms as u64,
                r.size_bytes as u64,
            ),
            None => (None, String::new(), 0, 0),
        };
        let _ = self.db.record_history_entry(CreateHistoryInput {
            space_id,
            tab_id: Some(tab_id),
            template_id,
            template_name,
            method: stored.method.clone(),
            url: stored.url.clone(),
            status,
            status_text,
            duration_ms,
            size_bytes,
            error: stored.error.clone(),
            request: request.to_value(),
            param_values: param_values_to_value(param_values),
            response: Some(stored.to_value()),
            sent_at: stored.sent_at.clone(),
        });
    }

    fn recompute_response_tools(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let raw_body = self
            .active_response
            .as_ref()
            .and_then(|s| s.response.as_ref())
            .and_then(|r| {
                if r.is_pdf() || r.is_image() {
                    None
                } else {
                    r.body.as_deref()
                }
            });

        let Some(body) = raw_body else {
            self.response_parsed_json = None;
            self.response_table = None;
            self.response_json_path_status = None;
            self.response_json_path_error = None;
            self.response_rendered_text.clear();
            self.response_search_match_count = 0;
            self.response_search_index = 0;
            self.response_editor.update(cx, |ed, cx| {
                ed.set_search_query("", true, cx);
                ed.close_search(cx);
            });
            if self.response_body_view_mode == ResponseBodyViewMode::Table {
                self.response_body_view_mode = ResponseBodyViewMode::Code;
            }
            self.recompute_response_diff();
            if let Some(win) = window {
                self.response_editor.update(cx, |ed, cx| {
                    ed.set_value(String::new(), win, cx);
                });
            } else {
                self.pending_response_text_update(String::new(), cx);
            }
            cx.notify();
            return;
        };

        let parsed = serde_json::from_str::<serde_json::Value>(body).ok();
        let mut display_text = if self.response_pretty {
            pretty_format_json(body).unwrap_or_else(|| body.to_string())
        } else {
            body.to_string()
        };

        if let Some(root) = &parsed {
            let expr = self.response_json_path_query.trim();
            if expr.is_empty() {
                self.response_json_path_error = None;
                self.response_json_path_status = None;
                self.response_table = extract_json_table(root);
            } else {
                match evaluate_json_path(root, expr) {
                    Ok(filtered) => {
                        self.response_json_path_error = None;
                        self.response_json_path_status = Some(match &filtered {
                            serde_json::Value::Array(arr) => format!("{} items", arr.len()),
                            serde_json::Value::Object(map) => format!("{} keys", map.len()),
                            serde_json::Value::Null => "null".into(),
                            serde_json::Value::Bool(b) => b.to_string(),
                            serde_json::Value::Number(n) => n.to_string(),
                            serde_json::Value::String(_) => "string".into(),
                        });
                        display_text = if self.response_pretty {
                            serde_json::to_string_pretty(&filtered)
                                .unwrap_or_else(|_| filtered.to_string())
                        } else {
                            serde_json::to_string(&filtered)
                                .unwrap_or_else(|_| filtered.to_string())
                        };
                        self.response_table = extract_json_table(&filtered);
                    }
                    Err(err) => {
                        self.response_json_path_error = Some(err);
                        self.response_json_path_status = None;
                        self.response_table = extract_json_table(root);
                    }
                }
            }
        } else {
            self.response_json_path_error = None;
            self.response_json_path_status = None;
            self.response_table = None;
            if self.response_body_view_mode == ResponseBodyViewMode::Table {
                self.response_body_view_mode = ResponseBodyViewMode::Code;
            }
        }

        self.response_parsed_json = parsed;
        if self.response_table.is_none()
            && self.response_body_view_mode == ResponseBodyViewMode::Table
        {
            self.response_body_view_mode = ResponseBodyViewMode::Code;
        }
        self.response_rendered_text = display_text.clone();
        self.recompute_response_diff();
        if let Some(win) = window {
            self.response_editor.update(cx, |ed, cx| {
                ed.set_value(display_text, win, cx);
            });
        } else {
            self.pending_response_text_update(display_text, cx);
        }
        self.refresh_response_search_matches(false, cx);
    }

    fn refresh_response_search_matches(&mut self, jump: bool, cx: &mut Context<Self>) {
        let query = self.response_search_query.clone();
        let active = self.response_filter_bar_open
            && !query.is_empty()
            && !self.response_rendered_text.is_empty();
        let (count, index) = self.response_editor.update(cx, |ed, cx| {
            if !active {
                ed.set_search_query("", true, cx);
                ed.close_search(cx);
                return (0, 0);
            }
            ed.set_search_query(query, true, cx);
            let matcher = &ed.search_session().matcher;
            let count = matcher.len();
            let index = matcher.current().unwrap_or(0);
            let active_range = matcher
                .current()
                .and_then(|ix| matcher.matched_ranges().get(ix).cloned());
            if jump && let Some(range) = active_range {
                // Scroll the active match into view without stealing focus from
                // the "Find in response" input.
                ed.set_selected_range(range, cx);
            }
            (count, index)
        });
        self.response_search_match_count = count;
        self.response_search_index = index;
        cx.notify();
    }

    pub fn toggle_response_filter_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_filter_bar_open = !self.response_filter_bar_open;
        if self.response_filter_bar_open {
            if self.response_parsed_json.is_some()
                && self.response_body_view_mode == ResponseBodyViewMode::Table
            {
                self.response_json_path_input
                    .update(cx, |inp, cx| inp.focus(window, cx));
            } else {
                self.response_search_input.update(cx, |inp, cx| {
                    inp.focus(window, cx);
                    if !inp.value().is_empty() {
                        inp.select_all(window, cx);
                    }
                });
            }
            self.refresh_response_search_matches(true, cx);
        } else {
            self.refresh_response_search_matches(false, cx);
        }
        cx.notify();
    }

    pub fn open_response_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_response.is_none() || !self.response_pane_visible {
            return;
        }
        self.response_tab = ResponseTab::Body;
        self.response_body_view_mode = ResponseBodyViewMode::Code;
        self.response_filter_bar_open = true;
        self.response_search_input.update(cx, |inp, cx| {
            inp.focus(window, cx);
            if !inp.value().is_empty() {
                inp.select_all(window, cx);
            }
        });
        self.refresh_response_search_matches(true, cx);
        cx.notify();
    }

    pub fn set_response_body_view_mode(
        &mut self,
        mode: ResponseBodyViewMode,
        cx: &mut Context<Self>,
    ) {
        self.response_body_view_mode = mode;
        cx.notify();
    }

    pub fn set_diff_changes_only(&mut self, changes_only: bool, cx: &mut Context<Self>) {
        if self.diff_changes_only != changes_only {
            self.diff_changes_only = changes_only;
            cx.notify();
        }
    }

    pub fn clear_previous_response(&mut self, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.active_tab_id.as_deref() {
            self.previous_responses.remove(tab_id);
        }
        self.response_diff_cache = None;
        if self.response_body_view_mode == ResponseBodyViewMode::Diff {
            self.response_body_view_mode = ResponseBodyViewMode::Code;
        }
        cx.notify();
    }

    fn recompute_response_diff(&mut self) {
        fn text_body(stored: &StoredResponse) -> Option<&str> {
            stored.response.as_ref().and_then(|r| {
                if r.is_pdf() || r.is_image() {
                    None
                } else {
                    r.body.as_deref()
                }
            })
        }
        let next_diff = self
            .active_tab_id
            .as_deref()
            .and_then(|id| self.previous_responses.get(id))
            .and_then(text_body)
            .zip(self.active_response.as_ref().and_then(text_body))
            .map(|(prev_body, curr_body)| {
                let old_norm = normalize_body_for_diff(prev_body, self.response_pretty);
                let new_norm = normalize_body_for_diff(curr_body, self.response_pretty);
                diff_lines(&old_norm, &new_norm)
            });
        self.response_diff_cache = next_diff;
        if self.response_diff_cache.is_none()
            && self.response_body_view_mode == ResponseBodyViewMode::Diff
        {
            self.response_body_view_mode = ResponseBodyViewMode::Code;
        }
    }

    pub fn clear_response_json_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_json_path_query.clear();
        self.response_table_sort_col = None;
        self.response_json_path_input.update(cx, |inp, cx| {
            inp.set_value(String::new(), window, cx);
        });
        self.recompute_response_tools(Some(window), cx);
    }

    pub fn clear_response_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_search_query.clear();
        self.response_search_input.update(cx, |inp, cx| {
            inp.set_value(String::new(), window, cx);
            inp.focus(window, cx);
        });
        self.refresh_response_search_matches(false, cx);
    }

    pub fn step_response_search_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.response_search_match_count == 0 {
            return;
        }
        let (count, index) = self.response_editor.update(cx, |ed, cx| {
            if delta >= 0 {
                let _ = ed.next_search_match(cx);
            } else {
                let _ = ed.previous_search_match(cx);
            }
            let matcher = &ed.search_session().matcher;
            (matcher.len(), matcher.current().unwrap_or(0))
        });
        self.response_search_match_count = count;
        self.response_search_index = index;
        cx.notify();
    }

    pub fn toggle_response_table_sort(&mut self, col_idx: usize, cx: &mut Context<Self>) {
        if self.response_table_sort_col == Some(col_idx) {
            if self.response_table_sort_asc {
                self.response_table_sort_asc = false;
            } else {
                self.response_table_sort_col = None;
                self.response_table_sort_asc = true;
            }
        } else {
            self.response_table_sort_col = Some(col_idx);
            self.response_table_sort_asc = true;
        }
        cx.notify();
    }

    // ---- Space & Tab switching ----

    pub fn switch_space(&mut self, space_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if space_id == self.active_space_id {
            self.workspace_dropdown_open = false;
            cx.notify();
            return;
        }
        self.persist_active_tab();
        let old_idx = self
            .spaces
            .iter()
            .position(|s| s.id == self.active_space_id)
            .unwrap_or(0);
        let new_idx = self
            .spaces
            .iter()
            .position(|s| s.id == space_id)
            .unwrap_or(0);
        self.space_switch_dir = if new_idx >= old_idx { 1.0 } else { -1.0 };
        self.space_switch_gen = self.space_switch_gen.wrapping_add(1);

        self.active_space_id = space_id.clone();
        self.workspace_dropdown_open = false;
        self.env_dropdown_open = false;
        let _ = self.db.set_app_state("last_space_id", &json!(space_id));

        self.environments = self
            .db
            .list_environments(&self.active_space_id)
            .unwrap_or_default();
        self.templates = self
            .db
            .list_templates(&self.active_space_id)
            .unwrap_or_default();
        self.template_folders = self
            .db
            .list_template_folders(&self.active_space_id)
            .unwrap_or_default();
        self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
        if self.tabs.is_empty()
            && let Ok(tab) = self.db.create_tab(CreateTabInput {
                space_id: self.active_space_id.clone(),
                template_id: None,
                template_name: None,
                request: RequestSpec::default().to_value(),
                param_values: json!({}),
            })
        {
            self.tabs.push(tab);
        }
        let next_tab_id = self.tabs.first().map(|t| t.id.clone());
        self.ensure_active_space_in_footer_window();
        self.select_tab_internal(next_tab_id, window, cx);
        self.rebuild_template_rows(cx);
    }

    fn select_tab_internal(
        &mut self,
        tab_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_tab_id = tab_id.clone();
        if let Some(id) = &tab_id {
            let _ = self.db.set_app_state("last_tab_id", &json!(id));
        }
        let (mut req, params, resp) = tab_id
            .as_deref()
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
            .map(|t| {
                (
                    RequestSpec::from_value(&t.request),
                    param_values_from_value(&t.param_values),
                    t.response.as_ref().and_then(StoredResponse::from_value),
                )
            })
            .unwrap_or_else(|| (RequestSpec::default(), ParamValues::new(), None));
        normalize_url_query(&mut req);
        self.active_request = req;
        self.active_param_values = params;
        self.active_response = resp;
        self.response_pane_visible = self.active_response.is_some();
        self.response_tab = ResponseTab::Body;
        self.response_table_sort_col = None;
        self.method_dropdown_open = false;
        self.inputs_panel_mode = InputsPanelMode::Normal;
        self.open_param_dropdown = None;
        self.open_param_type_picker = None;
        self.revealed_secret_params.clear();
        self.sync_editors_to_active_tab(window, cx);
        self.recompute_response_diff();
        self.sync_pdf_viewer(cx);
        self.sync_image_viewer(cx);
        cx.notify();
    }

    pub fn switch_tab(&mut self, tab_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab_id.as_deref() == Some(tab_id.as_str()) {
            return;
        }
        self.persist_active_tab();
        self.tab_switch_gen = self.tab_switch_gen.wrapping_add(1);
        self.select_tab_internal(Some(tab_id), window, cx);
    }

    pub fn open_blank_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.persist_active_tab();
        if let Ok(tab) = self.db.create_tab(CreateTabInput {
            space_id: self.active_space_id.clone(),
            template_id: None,
            template_name: None,
            request: RequestSpec::default().to_value(),
            param_values: json!({}),
        }) {
            let id = tab.id.clone();
            self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
            self.tab_switch_gen = self.tab_switch_gen.wrapping_add(1);
            self.select_tab_internal(Some(id), window, cx);
        }
    }

    pub fn open_template_in_new_tab(
        &mut self,
        template_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tpl) = self.templates.iter().find(|t| t.id == template_id).cloned() else {
            return;
        };
        self.persist_active_tab();
        let spec = RequestSpec::from_value(&tpl.request);
        let defaults = default_param_values(&spec.params);
        if let Ok(tab) = self.db.create_tab(CreateTabInput {
            space_id: self.active_space_id.clone(),
            template_id: Some(tpl.id),
            template_name: Some(tpl.name),
            request: spec.to_value(),
            param_values: param_values_to_value(&defaults),
        }) {
            let id = tab.id.clone();
            self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
            self.tab_switch_gen = self.tab_switch_gen.wrapping_add(1);
            self.select_tab_internal(Some(id), window, cx);
        }
    }

    pub fn close_tab(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = self.active_tab_id.as_deref() == Some(tab_id);
        let old_idx = self.tabs.iter().position(|t| t.id == tab_id).unwrap_or(0);
        self.previous_responses.remove(tab_id);
        let _ = self.db.delete_tab(tab_id);
        self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
        if self.tabs.is_empty() {
            self.open_blank_tab(window, cx);
            return;
        }
        if was_active {
            let next_idx = old_idx.min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].id.clone();
            self.select_tab_internal(Some(next_id), window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn toggle_tab_pin(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
            let next = !tab.is_pinned;
            let _ = self.db.update_tab(
                tab_id,
                UpdateTabInput {
                    is_pinned: Some(next),
                    ..Default::default()
                },
            );
            self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
            cx.notify();
        }
    }

    fn start_tab_rename(&mut self, tab_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| {
                let spec = RequestSpec::from_value(&t.request);
                let pv = param_values_from_value(&t.param_values);
                tab_title(
                    t.custom_title.as_deref(),
                    t.template_name.as_deref(),
                    &spec,
                    &pv,
                )
            })
            .unwrap_or_default();
        self.renaming_tab_id = Some(tab_id);
        self.rename_tab_input.update(cx, |s, cx| {
            s.set_value(current, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn commit_tab_rename(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.renaming_tab_id.take() else {
            return;
        };
        let next = self.rename_tab_input.read(cx).value().trim().to_string();
        let custom = (!next.is_empty()).then_some(next);
        if let Ok(updated) = self.db.update_tab(
            &tab_id,
            UpdateTabInput {
                custom_title: Some(custom),
                ..Default::default()
            },
        ) && let Some(slot) = self.tabs.iter_mut().find(|t| t.id == tab_id)
        {
            *slot = updated;
        }
        cx.notify();
    }

    fn reorder_tab(&mut self, dragged_id: &str, target_id: &str, cx: &mut Context<Self>) {
        if dragged_id == target_id {
            return;
        }
        let mut ids: Vec<String> = self.tabs.iter().map(|t| t.id.clone()).collect();
        let Some(from) = ids.iter().position(|id| id == dragged_id) else {
            return;
        };
        let Some(to) = ids.iter().position(|id| id == target_id) else {
            return;
        };
        let moved = ids.remove(from);
        ids.insert(to, moved);
        let _ = self.db.reorder_tabs(&self.active_space_id, &ids);
        self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
        cx.notify();
    }

    fn visible_spaces(&self) -> Vec<&Space> {
        self.spaces
            .iter()
            .filter(|s| !s.is_hidden || s.id == self.active_space_id)
            .collect()
    }

    fn ensure_active_space_in_footer_window(&mut self) {
        let visible_ids: Vec<&str> = self
            .spaces
            .iter()
            .filter(|s| !s.is_hidden || s.id == self.active_space_id)
            .map(|s| s.id.as_str())
            .collect();
        if let Some(idx) = visible_ids
            .iter()
            .position(|id| *id == self.active_space_id)
        {
            ensure_index_in_footer_window(visible_ids.len(), idx, &mut self.footer_space_offset);
        } else {
            let (start, _) = footer_space_window(visible_ids.len(), self.footer_space_offset);
            self.footer_space_offset = start;
        }
    }

    pub fn reorder_space(&mut self, dragged_id: &str, target_id: &str, cx: &mut Context<Self>) {
        if dragged_id == target_id {
            return;
        }
        let mut ids: Vec<String> = self.spaces.iter().map(|s| s.id.clone()).collect();
        let Some(from) = ids.iter().position(|id| id == dragged_id) else {
            return;
        };
        let Some(to) = ids.iter().position(|id| id == target_id) else {
            return;
        };
        let moved = ids.remove(from);
        ids.insert(to, moved);
        let _ = self.db.reorder_spaces(&ids);
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.ensure_active_space_in_footer_window();
        cx.notify();
    }

    pub fn move_space(&mut self, space_id: String, delta: isize, cx: &mut Context<Self>) {
        let mut ids: Vec<String> = self.spaces.iter().map(|s| s.id.clone()).collect();
        let Some(pos) = ids.iter().position(|id| id == &space_id) else {
            return;
        };
        let target = pos as isize + delta;
        if target < 0 || target >= ids.len() as isize {
            return;
        }
        ids.swap(pos, target as usize);
        let _ = self.db.reorder_spaces(&ids);
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.ensure_active_space_in_footer_window();
        cx.notify();
    }

    pub fn toggle_hide_space(&mut self, space_id: String, cx: &mut Context<Self>) {
        let Some(cur) = self
            .spaces
            .iter()
            .find(|s| s.id == space_id)
            .map(|s| s.is_hidden)
        else {
            return;
        };
        let _ = self.db.update_space(
            &space_id,
            UpdateSpaceInput {
                is_hidden: Some(!cur),
                ..Default::default()
            },
        );
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.ensure_active_space_in_footer_window();
        cx.notify();
    }

    pub fn open_manage_workspaces(&mut self, cx: &mut Context<Self>) {
        self.persist_active_tab();
        self.workspace_dropdown_open = false;
        self.env_dropdown_open = false;
        self.renaming_tab_id = None;
        self.settings_page = None;
        self.history_page = None;
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.workspace_counts = self.db.space_counts().unwrap_or_default();
        self.managing_workspaces = true;
        cx.notify();
    }

    pub fn close_manage_workspaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.managing_workspaces {
            return;
        }
        self.managing_workspaces = false;
        self.restore_focus(window, cx);
        cx.notify();
    }

    // ---- Templates Pane actions (Schema Pane slot) ----

    pub fn toggle_templates_pane(&mut self, cx: &mut Context<Self>) {
        self.templates_pane_open = !self.templates_pane_open;
        let _ = self
            .db
            .set_app_state("templates_pane_open", &json!(self.templates_pane_open));
        cx.notify();
    }

    pub fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        self.rail_open = !self.rail_open;
        if self.rail_open {
            self.rail_toggle_gen = self.rail_toggle_gen.wrapping_add(1);
            self.rail_peek.reset_for_docked();
        } else {
            self.rail_peek.on_rail_hidden(std::time::Instant::now());
        }
        let _ = self.db.set_app_state("rail_open", &json!(self.rail_open));
        cx.notify();
    }

    fn can_peek_rail(&self) -> bool {
        !self.rail_open
            && self.settings_page.is_none()
            && self.history_page.is_none()
            && !self.managing_workspaces
            && !self.palette_open
            && self.env_modal.is_none()
            && self.space_modal.is_none()
            && self.prompt_modal.is_none()
            && self.import_modal.is_none()
    }

    fn is_rail_peek_held(&self) -> bool {
        self.workspace_dropdown_open
            || self.env_dropdown_open
            || self.renaming_tab_id.is_some()
            || self.palette_open
            || self.env_modal.is_some()
            || self.space_modal.is_some()
            || self.prompt_modal.is_some()
            || self.import_modal.is_some()
    }

    fn apply_rail_peek_effect(&mut self, effect: RailPeekEffect, cx: &mut Context<Self>) {
        match effect {
            RailPeekEffect::None => {}
            RailPeekEffect::OpenNow => {
                if self.rail_peek.open() {
                    cx.notify();
                }
            }
            RailPeekEffect::ScheduleOpen(token) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(RAIL_PEEK_OPEN_DELAY_MS))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        let can_peek = this.can_peek_rail();
                        if this.rail_peek.on_open_timer_fired(token, can_peek)
                            && this.rail_peek.open()
                        {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            RailPeekEffect::ScheduleClose(token) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(RAIL_PEEK_CLOSE_DELAY_MS))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        let held = this.is_rail_peek_held();
                        if this.rail_peek.on_close_timer_fired(token, held)
                            && this.rail_peek.dismiss(false)
                        {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
    }

    fn handle_rail_peek_trigger_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let effect = if hovered {
            self.rail_peek.on_trigger_enter(self.can_peek_rail(), now)
        } else {
            self.rail_peek.on_trigger_exit(self.is_rail_peek_held())
        };
        self.apply_rail_peek_effect(effect, cx);
    }

    fn handle_rail_peek_trigger_move(&mut self, cx: &mut Context<Self>) {
        let effect = self
            .rail_peek
            .on_trigger_move(self.can_peek_rail(), std::time::Instant::now());
        self.apply_rail_peek_effect(effect, cx);
    }

    fn handle_rail_peek_surface_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let effect = if hovered {
            self.rail_peek.on_rail_enter(self.can_peek_rail())
        } else {
            self.rail_peek.on_rail_exit(self.is_rail_peek_held())
        };
        self.apply_rail_peek_effect(effect, cx);
    }

    fn handle_rail_peek_surface_move(&mut self, cx: &mut Context<Self>) {
        self.rail_peek.on_rail_move();
        if !self.rail_peek.is_open() && self.can_peek_rail() {
            let effect = self
                .rail_peek
                .on_trigger_move(true, std::time::Instant::now());
            self.apply_rail_peek_effect(effect, cx);
        }
    }

    fn handle_rail_peek_outside_press(&mut self, cx: &mut Context<Self>) {
        if !self.is_rail_peek_held() && self.rail_peek.dismiss(false) {
            cx.notify();
        }
    }

    fn cycle_space(&mut self, dir: isize, window: &mut Window, cx: &mut Context<Self>) {
        let visible_ids: Vec<String> = self
            .visible_spaces()
            .into_iter()
            .map(|s| s.id.clone())
            .collect();
        if visible_ids.len() < 2 {
            return;
        }
        let current = visible_ids
            .iter()
            .position(|id| id == &self.active_space_id)
            .unwrap_or(0);
        let len = visible_ids.len() as isize;
        let next = (current as isize + dir).rem_euclid(len) as usize;
        if next == current {
            return;
        }
        ensure_index_in_footer_window(visible_ids.len(), next, &mut self.footer_space_offset);
        let target_id = visible_ids[next].clone();
        self.switch_space(target_id, window, cx);
    }

    fn handle_space_swipe_scroll(
        &mut self,
        event: &gpui_kit::ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dir) = self
            .space_swipe
            .on_scroll_event(event, std::time::Instant::now())
        {
            self.cycle_space(dir, window, cx);
        }
    }

    pub fn toggle_pinned_templates_group(&mut self, cx: &mut Context<Self>) {
        self.pinned_templates_expanded = !self.pinned_templates_expanded;
        self.rebuild_template_rows(cx);
    }

    pub fn toggle_template_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.collapsed_folders.remove(path) {
            self.collapsed_folders.insert(path.to_string());
        }
        self.rebuild_template_rows(cx);
    }

    pub fn set_template_filter_mode(&mut self, mode: TemplateFilterMode, cx: &mut Context<Self>) {
        self.templates_filter_mode = mode;
        self.rebuild_template_rows(cx);
    }

    pub fn clear_templates_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.templates_filter_query.clear();
        self._templates_filter_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.rebuild_template_rows(cx);
    }

    pub fn toggle_template_pin(&mut self, template_id: &str, cx: &mut Context<Self>) {
        let Some(tpl) = self.templates.iter().find(|t| t.id == template_id) else {
            return;
        };
        let next = !tpl.is_pinned;
        let _ = self.db.update_template(
            template_id,
            UpdateTemplateInput {
                is_pinned: Some(next),
                ..Default::default()
            },
        );
        self.templates = self
            .db
            .list_templates(&self.active_space_id)
            .unwrap_or_default();
        self.rebuild_template_rows(cx);
    }

    pub fn move_template_to_folder(
        &mut self,
        template_id: &str,
        target_folder: &str,
        before_template_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if before_template_id == Some(template_id) {
            return;
        }
        let Some(dragged) = self.templates.iter().find(|t| t.id == template_id).cloned() else {
            return;
        };
        let dest_folder = normalize_folder_path(target_folder);
        let folder_changed = dragged.folder != dest_folder;

        let mut siblings: Vec<&Template> = self
            .templates
            .iter()
            .filter(|t| t.id != template_id && normalize_folder_path(&t.folder) == dest_folder)
            .collect();
        siblings.sort_by(|a, b| {
            a.sort_order.cmp(&b.sort_order).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });

        let mut ordered_ids: Vec<String> = siblings.iter().map(|t| t.id.clone()).collect();
        let insert_idx = before_template_id
            .and_then(|bid| ordered_ids.iter().position(|id| id == bid))
            .unwrap_or(ordered_ids.len());
        ordered_ids.insert(insert_idx, template_id.to_string());

        let items: Vec<TemplateOrderInput> = ordered_ids
            .into_iter()
            .enumerate()
            .map(|(i, id)| TemplateOrderInput {
                id,
                folder: dest_folder.clone(),
                sort_order: i as i64,
            })
            .collect();

        let db = Arc::clone(&self.db);
        let space_id = self.active_space_id.clone();
        let moved_id = template_id.to_string();
        let dest_for_sync = dest_folder.clone();
        let res = self.sync_manager.exclusive(|| {
            db.reorder_templates(&space_id, &items)?;
            if folder_changed {
                if !dest_for_sync.is_empty() {
                    let _ = sync::ensure_folder_dir(&db, &space_id, &dest_for_sync);
                }
                let _ = sync::write_template(&db, &moved_id);
            }
            Ok::<_, kangpos_core::storage::StorageError>(())
        });
        if res.is_ok() {
            if !dest_folder.is_empty() {
                self.collapsed_folders.remove(&dest_folder);
            }
            self.templates = self
                .db
                .list_templates(&self.active_space_id)
                .unwrap_or_default();
            self.template_folders = self
                .db
                .list_template_folders(&self.active_space_id)
                .unwrap_or_default();
            self.rebuild_template_rows(cx);
            if folder_changed {
                let msg = if dest_folder.is_empty() {
                    format!("Moved \"{}\" to root", dragged.name)
                } else {
                    format!("Moved \"{}\" to \"{}\"", dragged.name, dest_folder)
                };
                self.set_notice(msg, cx);
            }
        }
    }

    pub fn pin_and_reorder_template(
        &mut self,
        template_id: &str,
        before_template_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(dragged) = self.templates.iter().find(|t| t.id == template_id).cloned() else {
            return;
        };

        let mut changed = false;
        if !dragged.is_pinned
            && self
                .db
                .update_template(
                    template_id,
                    UpdateTemplateInput {
                        is_pinned: Some(true),
                        ..Default::default()
                    },
                )
                .is_ok()
        {
            changed = true;
        }

        if let Some(bid) = before_template_id
            && bid != template_id
        {
            let mut pinned: Vec<&Template> = self
                .templates
                .iter()
                .filter(|t| t.is_pinned && t.id != template_id)
                .collect();
            pinned.sort_by(|a, b| {
                a.sort_order.cmp(&b.sort_order).then_with(|| {
                    a.name
                        .to_ascii_lowercase()
                        .cmp(&b.name.to_ascii_lowercase())
                })
            });
            let folder_by_id: HashMap<&str, &str> = self
                .templates
                .iter()
                .map(|t| (t.id.as_str(), t.folder.as_str()))
                .collect();
            let mut ordered_ids: Vec<String> = pinned.iter().map(|t| t.id.clone()).collect();
            let insert_idx = ordered_ids
                .iter()
                .position(|id| id == bid)
                .unwrap_or(ordered_ids.len());
            ordered_ids.insert(insert_idx, template_id.to_string());
            let items: Vec<TemplateOrderInput> = ordered_ids
                .into_iter()
                .enumerate()
                .map(|(i, id)| {
                    let folder = folder_by_id.get(id.as_str()).copied().unwrap_or("");
                    TemplateOrderInput {
                        id,
                        folder: folder.to_string(),
                        sort_order: i as i64,
                    }
                })
                .collect();
            if self
                .db
                .reorder_templates(&self.active_space_id, &items)
                .is_ok()
            {
                changed = true;
            }
        }

        if changed {
            self.pinned_templates_expanded = true;
            self.templates = self
                .db
                .list_templates(&self.active_space_id)
                .unwrap_or_default();
            self.rebuild_template_rows(cx);
        }
    }

    pub fn move_or_reorder_folder(
        &mut self,
        dragged_id: &str,
        dragged_path: &str,
        target_id: Option<&str>,
        target_path: &str,
        cx: &mut Context<Self>,
    ) {
        if target_path == dragged_path || target_path.starts_with(&format!("{dragged_path} / ")) {
            return;
        }
        let dragged_parent = folder_parent(dragged_path);
        let target_parent = folder_parent(target_path);

        if dragged_parent == target_parent {
            let Some(tid) = target_id else {
                return;
            };
            if tid == dragged_id {
                return;
            }
            let mut ordered_ids: Vec<String> = self
                .template_folders
                .iter()
                .filter(|f| f.id != dragged_id)
                .map(|f| f.id.clone())
                .collect();
            let Some(insert_idx) = ordered_ids.iter().position(|id| id == tid) else {
                return;
            };
            ordered_ids.insert(insert_idx, dragged_id.to_string());
            if self
                .db
                .reorder_template_folders(&self.active_space_id, &ordered_ids)
                .is_ok()
            {
                self.template_folders = self
                    .db
                    .list_template_folders(&self.active_space_id)
                    .unwrap_or_default();
                self.rebuild_template_rows(cx);
            }
        } else {
            let leaf = folder_name(dragged_path);
            if leaf.is_empty() {
                return;
            }
            let new_path = if target_path.is_empty() {
                leaf.to_string()
            } else {
                format!("{target_path} / {leaf}")
            };
            let db = Arc::clone(&self.db);
            let space_id = self.active_space_id.clone();
            let fid = dragged_id.to_string();
            let new_path_clone = new_path.clone();
            let res = self.sync_manager.exclusive(|| {
                let renamed = db.rename_template_folder(&fid, &new_path_clone)?;
                for tid in &renamed.moved_template_ids {
                    let _ = sync::write_template(&db, tid);
                }
                let _ = sync::ensure_folder_dir(&db, &space_id, &renamed.folder.path);
                let _ = sync::remove_folder_dir(&db, &space_id, &renamed.old_path);
                Ok::<_, kangpos_core::storage::StorageError>(renamed)
            });
            match res {
                Ok(renamed) => {
                    if !target_path.is_empty() {
                        self.collapsed_folders.remove(target_path);
                    }
                    self.templates = self
                        .db
                        .list_templates(&self.active_space_id)
                        .unwrap_or_default();
                    self.template_folders = self
                        .db
                        .list_template_folders(&self.active_space_id)
                        .unwrap_or_default();
                    self.rebuild_template_rows(cx);
                    self.set_notice(format!("Moved folder to \"{}\"", renamed.folder.path), cx);
                }
                Err(err) => {
                    self.set_notice(err.to_string(), cx);
                }
            }
        }
    }

    pub fn delete_template(&mut self, template_id: &str, cx: &mut Context<Self>) {
        let db = Arc::clone(&self.db);
        let id = template_id.to_string();
        self.sync_manager.exclusive(|| {
            let _ = sync::remove_template(&db, &id);
            let _ = db.delete_template(&id);
        });
        self.templates = self
            .db
            .list_templates(&self.active_space_id)
            .unwrap_or_default();
        self.rebuild_template_rows(cx);
        self.set_notice("Template deleted", cx);
    }

    pub fn delete_template_folder(&mut self, folder_id: &str, cx: &mut Context<Self>) {
        let db = Arc::clone(&self.db);
        let id = folder_id.to_string();
        let res = self.sync_manager.exclusive(|| {
            let deleted = db.delete_template_folder(&id)?;
            let _ = sync::remove_folder_dir(&db, &deleted.space_id, &deleted.path);
            Ok::<_, kangpos_core::storage::StorageError>(deleted)
        });
        match res {
            Ok(_) => {
                self.template_folders = self
                    .db
                    .list_template_folders(&self.active_space_id)
                    .unwrap_or_default();
                self.rebuild_template_rows(cx);
                self.set_notice("Folder deleted", cx);
            }
            Err(e) => self.set_notice(e.to_string(), cx),
        }
    }

    pub fn update_linked_template_from_tab(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().cloned() else {
            return;
        };
        let Some(tpl_id) = tab.template_id.clone() else {
            self.set_notice("Tab is not linked to a template; use Save as Template", cx);
            return;
        };
        if !self.is_active_request_dirty(Some(&tab)) {
            self.set_notice("Template is already up to date", cx);
            return;
        }
        self.persist_active_tab();
        let req = self.active_request.to_value();
        let db = Arc::clone(&self.db);
        let res = self.sync_manager.exclusive(|| {
            let updated = db.update_template(
                &tpl_id,
                UpdateTemplateInput {
                    request: Some(req),
                    ..Default::default()
                },
            )?;
            let _ = sync::write_template(&db, &updated.id);
            Ok::<_, kangpos_core::storage::StorageError>(updated)
        });
        match res {
            Ok(tpl) => {
                self.templates = self
                    .db
                    .list_templates(&self.active_space_id)
                    .unwrap_or_default();
                self.rebuild_template_rows(cx);
                self.template_just_updated_tab = Some(tab.id.clone());
                self.template_updated_gen = self.template_updated_gen.wrapping_add(1);
                let gen_id = self.template_updated_gen;
                cx.spawn(async move |weak, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1800))
                        .await;
                    let _ = weak.update(cx, |this, cx| {
                        if this.template_updated_gen == gen_id {
                            this.template_just_updated_tab = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
                self.set_notice(format!("Updated template \"{}\"", tpl.name), cx);
            }
            Err(e) => self.set_notice(format!("Could not update template: {e}"), cx),
        }
    }

    // ---- Prompt modal (Save / New / Rename template & folder) ----

    fn build_prompt_modal_subs(
        primary: &Entity<InputState>,
        folder: Option<&Entity<InputState>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            primary,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.submit_prompt_modal(window, cx),
                _ => {}
            },
        ));
        if let Some(folder_inp) = folder {
            subs.push(cx.subscribe_in(
                folder_inp,
                window,
                |this, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.submit_prompt_modal(window, cx),
                    _ => {}
                },
            ));
        }
        subs
    }

    pub fn apply_folder_suggestion(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(modal) = self.prompt_modal.as_ref() else {
            return;
        };
        let target = modal
            .folder_input
            .as_ref()
            .unwrap_or(&modal.primary_input)
            .clone();
        let utf16_col = folder.encode_utf16().count() as u32;
        target.update(cx, |input, cx| {
            input.set_value(folder, window, cx);
            input.set_cursor_position(Position::new(0, utf16_col), window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub fn open_save_as_template_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_name = self
            .active_tab()
            .and_then(|t| t.custom_title.clone().or_else(|| t.template_name.clone()))
            .unwrap_or_else(|| {
                if self.active_request.url.trim().is_empty() {
                    "New Request".into()
                } else {
                    tab_title(None, None, &self.active_request, &self.active_param_values)
                }
            });
        let default_folder = self
            .active_tab()
            .and_then(|t| t.template_id.as_deref())
            .and_then(|id| self.templates.iter().find(|tpl| tpl.id == id))
            .map(|tpl| tpl.folder.clone())
            .unwrap_or_default();
        let primary = cx.new(|cx| {
            let s = InputState::new(window, cx)
                .placeholder("Template name")
                .default_value(default_name);
            s.focus(window, cx);
            s
        });
        let folder = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Folder (optional)")
                .default_value(default_folder)
        });
        let existing_folders = collect_existing_folders(&self.template_folders, &self.templates);
        let subs = Self::build_prompt_modal_subs(&primary, Some(&folder), window, cx);
        self.prompt_modal = Some(PromptModalState {
            kind: PromptModalKind::SaveTabAsTemplate,
            primary_input: primary,
            folder_input: Some(folder),
            existing_folders,
            is_pinned: false,
            _subs: subs,
        });
        cx.notify();
    }

    pub fn open_new_template_modal(
        &mut self,
        folder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let primary = cx.new(|cx| {
            let s = InputState::new(window, cx).placeholder("e.g. List Contacts");
            s.focus(window, cx);
            s
        });
        let folder_inp = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Folder (optional)")
                .default_value(folder.unwrap_or_default())
        });
        let existing_folders = collect_existing_folders(&self.template_folders, &self.templates);
        let subs = Self::build_prompt_modal_subs(&primary, Some(&folder_inp), window, cx);
        self.prompt_modal = Some(PromptModalState {
            kind: PromptModalKind::NewTemplate,
            primary_input: primary,
            folder_input: Some(folder_inp),
            existing_folders,
            is_pinned: false,
            _subs: subs,
        });
        cx.notify();
    }

    pub fn open_rename_template_modal(
        &mut self,
        template_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tpl) = self.templates.iter().find(|t| t.id == template_id).cloned() else {
            return;
        };
        let primary = cx.new(|cx| {
            let s = InputState::new(window, cx)
                .placeholder("Template name")
                .default_value(tpl.name);
            s.focus(window, cx);
            s
        });
        let folder_inp = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Folder (optional)")
                .default_value(tpl.folder)
        });
        let existing_folders = collect_existing_folders(&self.template_folders, &self.templates);
        let subs = Self::build_prompt_modal_subs(&primary, Some(&folder_inp), window, cx);
        self.prompt_modal = Some(PromptModalState {
            kind: PromptModalKind::RenameTemplate {
                template_id: tpl.id,
            },
            primary_input: primary,
            folder_input: Some(folder_inp),
            existing_folders,
            is_pinned: tpl.is_pinned,
            _subs: subs,
        });
        cx.notify();
    }

    pub fn open_new_folder_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let primary = cx.new(|cx| {
            let s = InputState::new(window, cx).placeholder("Contacts / Admin");
            s.focus(window, cx);
            s
        });
        let existing_folders = collect_existing_folders(&self.template_folders, &self.templates);
        let subs = Self::build_prompt_modal_subs(&primary, None, window, cx);
        self.prompt_modal = Some(PromptModalState {
            kind: PromptModalKind::NewFolder,
            primary_input: primary,
            folder_input: None,
            existing_folders,
            is_pinned: false,
            _subs: subs,
        });
        cx.notify();
    }

    pub fn open_rename_folder_modal(
        &mut self,
        folder_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self
            .template_folders
            .iter()
            .find(|f| f.id == folder_id)
            .cloned()
        else {
            return;
        };
        let primary = cx.new(|cx| {
            let s = InputState::new(window, cx)
                .placeholder("Folder path")
                .default_value(folder.path);
            s.focus(window, cx);
            s
        });
        let existing_folders = collect_existing_folders(&self.template_folders, &self.templates);
        let subs = Self::build_prompt_modal_subs(&primary, None, window, cx);
        self.prompt_modal = Some(PromptModalState {
            kind: PromptModalKind::RenameFolder {
                folder_id: folder.id,
            },
            primary_input: primary,
            folder_input: None,
            existing_folders,
            is_pinned: false,
            _subs: subs,
        });
        cx.notify();
    }

    pub fn close_prompt_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_modal = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn submit_prompt_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.prompt_modal.take() else {
            return;
        };
        let primary = modal.primary_input.read(cx).value().trim().to_string();
        let folder = modal
            .folder_input
            .as_ref()
            .map(|f| normalize_folder_path(f.read(cx).value().as_str()))
            .unwrap_or_default();
        if primary.is_empty() {
            self.set_notice("Name cannot be empty", cx);
            return;
        }
        let db = Arc::clone(&self.db);
        let space_id = self.active_space_id.clone();

        match modal.kind {
            PromptModalKind::SaveTabAsTemplate => {
                self.persist_active_tab();
                let req = self.active_request.to_value();
                let res = self.sync_manager.exclusive(|| {
                    let created = db.create_templates(vec![CreateTemplateInput {
                        space_id: space_id.clone(),
                        name: primary.clone(),
                        folder,
                        request: req,
                        is_pinned: modal.is_pinned,
                    }])?;
                    for t in &created {
                        let _ = sync::write_template(&db, &t.id);
                    }
                    Ok::<_, kangpos_core::storage::StorageError>(created)
                });
                if let Ok(mut list) = res
                    && let Some(tpl) = list.pop()
                {
                    if let Some(tab_id) = self.active_tab_id.clone() {
                        let _ = self.db.update_tab(
                            &tab_id,
                            UpdateTabInput {
                                template_id: Some(Some(tpl.id.clone())),
                                template_name: Some(Some(tpl.name.clone())),
                                ..Default::default()
                            },
                        );
                        self.tabs = self.db.list_tabs(&self.active_space_id).unwrap_or_default();
                    }
                    self.reload_active_space_data(cx);
                    self.set_notice(format!("Saved template \"{}\"", tpl.name), cx);
                }
            }
            PromptModalKind::NewTemplate => {
                let req = default_new_template_request().to_value();
                let res = self.sync_manager.exclusive(|| {
                    let created = db.create_templates(vec![CreateTemplateInput {
                        space_id: space_id.clone(),
                        name: primary.clone(),
                        folder,
                        request: req,
                        is_pinned: modal.is_pinned,
                    }])?;
                    for t in &created {
                        let _ = sync::write_template(&db, &t.id);
                    }
                    Ok::<_, kangpos_core::storage::StorageError>(created)
                });
                if let Ok(mut list) = res
                    && let Some(tpl) = list.pop()
                {
                    self.reload_active_space_data(cx);
                    self.open_template_in_new_tab(&tpl.id, window, cx);
                }
            }
            PromptModalKind::RenameTemplate { template_id } => {
                let res = self.sync_manager.exclusive(|| {
                    let updated = db.update_template(
                        &template_id,
                        UpdateTemplateInput {
                            name: Some(primary.clone()),
                            folder: Some(folder),
                            is_pinned: Some(modal.is_pinned),
                            ..Default::default()
                        },
                    )?;
                    let _ = sync::write_template(&db, &updated.id);
                    Ok::<_, kangpos_core::storage::StorageError>(updated)
                });
                if let Ok(tpl) = res {
                    self.reload_active_space_data(cx);
                    self.set_notice(format!("Updated template \"{}\"", tpl.name), cx);
                }
            }
            PromptModalKind::NewFolder => {
                let res = self.sync_manager.exclusive(|| {
                    let created = db.create_template_folder(&space_id, &primary)?;
                    let _ = sync::ensure_folder_dir(&db, &space_id, &created.path);
                    Ok::<_, kangpos_core::storage::StorageError>(created)
                });
                match res {
                    Ok(f) => {
                        self.reload_active_space_data(cx);
                        self.set_notice(format!("Created folder \"{}\"", f.path), cx);
                    }
                    Err(e) => self.set_notice(e.to_string(), cx),
                }
            }
            PromptModalKind::RenameFolder { folder_id } => {
                let res = self.sync_manager.exclusive(|| {
                    let renamed = db.rename_template_folder(&folder_id, &primary)?;
                    for tid in &renamed.moved_template_ids {
                        let _ = sync::write_template(&db, tid);
                    }
                    let _ = sync::ensure_folder_dir(&db, &space_id, &renamed.folder.path);
                    let _ = sync::remove_folder_dir(&db, &space_id, &renamed.old_path);
                    Ok::<_, kangpos_core::storage::StorageError>(renamed)
                });
                match res {
                    Ok(r) => {
                        self.reload_active_space_data(cx);
                        self.set_notice(format!("Renamed folder to \"{}\"", r.folder.path), cx);
                    }
                    Err(e) => self.set_notice(e.to_string(), cx),
                }
            }
        }
        self.restore_focus(window, cx);
    }

    // ---- Request Editing Mutations ----

    pub fn toggle_method_dropdown(&mut self, cx: &mut Context<Self>) {
        self.method_dropdown_open = !self.method_dropdown_open;
        cx.notify();
    }

    pub fn close_method_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.method_dropdown_open {
            self.method_dropdown_open = false;
            cx.notify();
        }
    }

    pub fn set_request_method(&mut self, method: HttpMethod, cx: &mut Context<Self>) {
        self.active_request.method = method;
        self.method_dropdown_open = false;
        self.persist_active_tab();
        cx.notify();
    }

    pub fn set_request_section(&mut self, section: RequestSection, cx: &mut Context<Self>) {
        self.request_section = section;
        self.open_param_dropdown = None;
        self.open_param_type_picker = None;
        cx.notify();
    }

    pub fn set_script_tab(&mut self, tab: ScriptTab, cx: &mut Context<Self>) {
        self.script_tab = tab;
        cx.notify();
    }

    pub fn toggle_script_enabled(&mut self, tab: ScriptTab, cx: &mut Context<Self>) {
        match tab {
            ScriptTab::Before => {
                self.active_request.scripts.before_enabled =
                    !self.active_request.scripts.before_enabled;
            }
            ScriptTab::After => {
                self.active_request.scripts.after_enabled =
                    !self.active_request.scripts.after_enabled;
            }
        }
        self.persist_active_tab();
        cx.notify();
    }

    pub fn toggle_all_scripts_enabled(&mut self, cx: &mut Context<Self>) {
        let enable = !self.active_request.scripts.any_enabled();
        self.active_request.scripts.before_enabled = enable;
        self.active_request.scripts.after_enabled = enable;
        self.persist_active_tab();
        cx.notify();
    }

    pub fn toggle_inputs_collapsed(&mut self, cx: &mut Context<Self>) {
        self.open_param_dropdown = None;
        self.inputs_panel_mode = match self.inputs_panel_mode {
            InputsPanelMode::Collapsed => InputsPanelMode::Normal,
            InputsPanelMode::Normal | InputsPanelMode::Focused => InputsPanelMode::Collapsed,
        };
        cx.notify();
    }

    pub fn toggle_inputs_focus_mode(&mut self, cx: &mut Context<Self>) {
        self.open_param_dropdown = None;
        self.open_param_type_picker = None;
        self.inputs_panel_mode = match self.inputs_panel_mode {
            InputsPanelMode::Focused => InputsPanelMode::Normal,
            InputsPanelMode::Normal | InputsPanelMode::Collapsed => InputsPanelMode::Focused,
        };
        cx.notify();
    }

    pub fn open_inputs_schema_tab(&mut self, cx: &mut Context<Self>) {
        self.open_param_dropdown = None;
        self.open_param_type_picker = None;
        if self.inputs_panel_mode == InputsPanelMode::Focused {
            self.inputs_panel_mode = InputsPanelMode::Normal;
        }
        self.request_section = RequestSection::Inputs;
        cx.notify();
    }

    pub fn toggle_param_dropdown(&mut self, name: &str, cx: &mut Context<Self>) {
        self.open_param_type_picker = None;
        self.method_dropdown_open = false;
        if self.open_param_dropdown.as_deref() == Some(name) {
            self.open_param_dropdown = None;
        } else {
            self.open_param_dropdown = Some(name.to_string());
        }
        cx.notify();
    }

    pub fn close_param_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.open_param_dropdown.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_param_type_picker(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.open_param_dropdown = None;
        self.method_dropdown_open = false;
        if self.open_param_type_picker == Some(idx) {
            self.open_param_type_picker = None;
        } else {
            self.open_param_type_picker = Some(idx);
        }
        cx.notify();
    }

    pub fn close_param_type_picker(&mut self, cx: &mut Context<Self>) {
        if self.open_param_type_picker.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_secret_param_visibility(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revealed = if self.revealed_secret_params.remove(name) {
            false
        } else {
            self.revealed_secret_params.insert(name.to_string());
            true
        };
        if let Some(input) = self.request_editors.param_value_inputs.get(name) {
            input.update(cx, |s, cx| {
                s.set_masked(!revealed, window, cx);
            });
        }
        cx.notify();
    }

    pub fn set_param_value(
        &mut self,
        name: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_param_values
            .insert(name.to_string(), value.to_string());
        if let Some(input) = self.request_editors.param_value_inputs.get(name) {
            let needs_update = input.read(cx).value().as_ref() != value;
            if needs_update {
                self.suppress_sync = true;
                let v = value.to_string();
                input.update(cx, |s, cx| {
                    s.set_value(v, window, cx);
                });
                self.suppress_sync = false;
            }
        }
        if let Some(ta) = self.request_editors.param_textarea_inputs.get(name) {
            let needs_update = ta.read(cx).value().as_ref() != value;
            if needs_update {
                self.suppress_sync = true;
                let v = value.to_string();
                ta.update(cx, |s, cx| {
                    s.set_value(v, window, cx);
                });
                self.suppress_sync = false;
            }
        }
        self.sync_var_completion_snapshot();
        self.persist_active_tab();
        cx.notify();
    }

    pub fn reset_param_values_to_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_param_dropdown = None;
        for p in &self.active_request.params {
            self.active_param_values.remove(&p.name);
        }
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        self.set_notice("Reset inputs to defaults", cx);
    }

    pub fn promote_unresolved_vars_to_params(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let env_vars = self.active_env_vars();
        let vars: Vec<String> = kangpos_core::request::request_variables(&self.active_request)
            .into_iter()
            .filter(|name| {
                !name.starts_with('$')
                    && !self.active_request.params.iter().any(|p| p.name == *name)
                    && kangpos_core::variables::env_lookup(&env_vars, name).is_none()
            })
            .collect();
        if vars.is_empty() {
            return;
        }
        let count = vars.len();
        for name in vars {
            self.active_request.params.push(TemplateParam {
                name,
                label: None,
                default: String::new(),
                required: false,
                description: None,
                placeholder: None,
                input_type: Some(InputType::Text),
                options: None,
            });
        }
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        self.set_notice(
            format!(
                "Added {count} input{} from {{{{vars}}}}",
                if count == 1 { "" } else { "s" }
            ),
            cx,
        );
    }

    pub fn add_unused_params_as_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let unused = unused_params(&self.active_request);
        if unused.is_empty() {
            return;
        }
        add_params_as_query(&mut self.active_request, &unused);
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        self.set_notice("Added unused inputs as query parameters", cx);
    }

    pub fn toggle_query_row(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.active_request.query.get_mut(idx) {
            row.enabled = !row.enabled;
            self.sync_url_input_from_query(window, cx);
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn add_query_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.query.push(KeyValue::default());
        self.sync_query_inputs_only(window, cx);
        self.sync_url_input_from_query(window, cx);
        self.persist_active_tab();
        cx.notify();
    }

    pub fn remove_query_row(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.active_request.query.len() {
            self.active_request.query.remove(idx);
            self.sync_query_inputs_only(window, cx);
            self.sync_url_input_from_query(window, cx);
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn toggle_header_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.active_request.headers.get_mut(idx) {
            row.enabled = !row.enabled;
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn add_header_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.headers.push(KeyValue::default());
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        cx.notify();
    }

    pub fn remove_header_row(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.active_request.headers.len() {
            self.active_request.headers.remove(idx);
            self.persist_active_tab();
            self.sync_editors_to_active_tab(window, cx);
            cx.notify();
        }
    }

    pub fn set_body_type(&mut self, bt: BodyType, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.body.body_type = bt;
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        cx.notify();
    }

    pub fn format_body_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pretty) = pretty_format_json(&self.active_request.body.raw) {
            self.active_request.body.raw = pretty.clone();
            self.suppress_sync = true;
            self.request_editors.body_editor.update(cx, |ed, cx| {
                ed.set_value(pretty, window, cx);
            });
            self.suppress_sync = false;
            self.persist_active_tab();
            cx.notify();
        } else {
            self.set_notice(
                "Body is not valid JSON (placeholders must be valid JSON tokens)",
                cx,
            );
        }
    }

    pub fn toggle_body_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.active_request.body.fields.get_mut(idx) {
            f.enabled = !f.enabled;
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn toggle_body_field_kind(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.active_request.body.fields.get_mut(idx) {
            f.kind = match f.kind {
                BodyFieldKind::Text => BodyFieldKind::File,
                BodyFieldKind::File => BodyFieldKind::Text,
            };
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn add_body_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.body.fields.push(BodyField::default());
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        cx.notify();
    }

    pub fn remove_body_field(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.active_request.body.fields.len() {
            self.active_request.body.fields.remove(idx);
            self.persist_active_tab();
            self.sync_editors_to_active_tab(window, cx);
            cx.notify();
        }
    }

    pub fn pick_multipart_file(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select file to upload".into()),
        });
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.first()
            {
                let path_str = path.to_string_lossy().into_owned();
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(f) = this.active_request.body.fields.get_mut(idx) {
                            f.value = path_str;
                            this.persist_active_tab();
                            this.sync_editors_to_active_tab(window, cx);
                            cx.notify();
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn set_auth_kind(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.auth = match idx {
            1 => AuthSpec::Bearer {
                token: String::new(),
            },
            2 => AuthSpec::Basic {
                username: String::new(),
                password: String::new(),
            },
            3 => AuthSpec::ApiKey {
                key: "X-API-Key".into(),
                value: String::new(),
                location: ApiKeyLocation::Header,
            },
            _ => AuthSpec::None,
        };
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        cx.notify();
    }

    pub fn set_apikey_location(&mut self, loc: ApiKeyLocation, cx: &mut Context<Self>) {
        if let AuthSpec::ApiKey { location, .. } = &mut self.active_request.auth {
            *location = loc;
            self.persist_active_tab();
            cx.notify();
        }
    }

    pub fn add_param_def(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_request.params.push(TemplateParam {
            name: format!("param{}", self.active_request.params.len() + 1),
            label: None,
            default: String::new(),
            required: false,
            description: None,
            placeholder: None,
            input_type: Some(InputType::Text),
            options: None,
        });
        self.persist_active_tab();
        self.sync_editors_to_active_tab(window, cx);
        cx.notify();
    }

    pub fn remove_param_def(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.active_request.params.len() {
            let removed = self.active_request.params.remove(idx);
            self.active_param_values.remove(&removed.name);
            self.revealed_secret_params.remove(&removed.name);
            if self.open_param_dropdown.as_deref() == Some(removed.name.as_str()) {
                self.open_param_dropdown = None;
            }
            self.open_param_type_picker = None;
            self.persist_active_tab();
            self.sync_editors_to_active_tab(window, cx);
            cx.notify();
        }
    }

    pub fn set_param_def_type(
        &mut self,
        idx: usize,
        ty: InputType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_param_type_picker = None;
        if let Some(p) = self.active_request.params.get_mut(idx) {
            p.input_type = Some(ty);
            if ty == InputType::Boolean {
                let is_bool =
                    |s: &str| s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false");
                if !p.default.is_empty() && !is_bool(&p.default) {
                    p.default = "false".into();
                }
            }
            self.persist_active_tab();
            self.sync_editors_to_active_tab(window, cx);
            cx.notify();
        }
    }

    pub fn toggle_param_def_required(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(p) = self.active_request.params.get_mut(idx) {
            p.required = !p.required;
            self.persist_active_tab();
            cx.notify();
        }
    }

    // ---- Send & Cancel HTTP ----

    pub fn send_active_request(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_tab_id.clone() else {
            return;
        };
        if self.in_flight_request_id.is_some() {
            return;
        }
        let missing =
            missing_required_params(&self.active_request.params, &self.active_param_values);
        if !missing.is_empty() {
            let names: Vec<&str> = missing.iter().map(|p| p.name.as_str()).collect();
            self.set_notice(
                format!(
                    "Fill required input(s) before sending: {}",
                    names.join(", ")
                ),
                cx,
            );
            return;
        }
        if self.active_request.url.trim().is_empty() {
            self.set_notice("Enter a request URL first", cx);
            return;
        }

        self.persist_active_tab();
        let space_id = self.active_space_id.clone();
        let active_tab_meta = self.active_tab();
        let tpl_id = active_tab_meta.and_then(|t| t.template_id.clone());
        let tpl_name = active_tab_meta.and_then(|t| t.template_name.clone());
        let spec_snapshot = self.active_request.clone();
        let params_snapshot = self.active_param_values.clone();
        let env_vars = self.active_env_vars();
        let env_name = self.active_environment().map(|e| e.name.clone());
        let send_options = self.send_options;
        let has_before = spec_snapshot.scripts.should_run_before();
        let has_after = spec_snapshot.scripts.should_run_after();

        // Fast path warning when no before script modifies variables.
        if !has_before {
            let ctx = ResolveContext {
                params: &spec_snapshot.params,
                param_values: &params_snapshot,
                env: &env_vars,
                locals: None,
            };
            let built_preview = build_request(&spec_snapshot, &ctx);
            if !built_preview.unresolved.is_empty() {
                self.set_notice(
                    format!(
                        "Unresolved variable(s): {}",
                        built_preview.unresolved.join(", ")
                    ),
                    cx,
                );
            } else {
                self.status_notice = None;
            }
        } else {
            self.status_notice = None;
        }

        let request_id = uuid::Uuid::new_v4().to_string();
        self.in_flight_tab_id = Some(tab_id.clone());
        self.in_flight_request_id = Some(request_id.clone());
        cx.notify();

        let http_state = Arc::clone(&self.http_state);
        let tokio_rt = Arc::clone(&self.tokio_rt);

        cx.spawn(async move |weak, cx| {
            let mut working_spec = spec_snapshot.clone();
            let mut working_env = env_vars.clone();
            let mut local_vars: BTreeMap<String, String> = BTreeMap::new();
            let mut combined_report = ScriptExecutionReport::default();

            if has_before {
                let script_text = working_spec.scripts.before.clone();
                let req_for_script = working_spec.clone();
                let params_for_script = params_snapshot.clone();
                let env_for_script = working_env.clone();
                let script_opts = ScriptExecOptions {
                    env_name: env_name.clone(),
                    request_name: tpl_name.clone(),
                    send_options,
                    http_state: Some(Arc::clone(&http_state)),
                    request_id: Some(request_id.clone()),
                };
                let (btx, brx) = tokio::sync::oneshot::channel();
                tokio_rt.spawn_blocking(move || {
                    let out = run_before_script_with_options(
                        &script_text,
                        &req_for_script,
                        &req_for_script.params,
                        &params_for_script,
                        &env_for_script,
                        &script_opts,
                    );
                    let _ = btx.send(out);
                });
                let before_out = brx.await;
                let still_in_flight = weak
                    .read_with(cx, |this, _| {
                        this.in_flight_request_id.as_deref() == Some(request_id.as_str())
                    })
                    .unwrap_or(false);
                if !still_in_flight {
                    return;
                }
                if let Ok(before_out) = before_out {
                    let before_mutations = before_out.env_mutations.clone();
                    if !before_mutations.is_empty() {
                        for (k, mv) in &before_mutations {
                            match mv {
                                Some(v) => {
                                    if let Some(ex) = working_env.iter_mut().find(|e| e.key == *k) {
                                        ex.value = v.clone();
                                        ex.enabled = true;
                                    } else {
                                        working_env.push(EnvVariable {
                                            key: k.clone(),
                                            value: v.clone(),
                                            enabled: true,
                                            secret: None,
                                        });
                                    }
                                }
                                None => working_env.retain(|e| e.key != *k),
                            }
                        }
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_env_mutations(&before_mutations, cx);
                        });
                    }
                    combined_report = before_out.report;
                    working_spec = before_out.request;
                    local_vars = before_out.local_vars;

                    if let Some(err_msg) = combined_report.before_error.clone() {
                        let stored = StoredResponse {
                            response: None,
                            error: Some(format!("Before-request script failed: {err_msg}")),
                            sent_at: Utc::now().to_rfc3339(),
                            method: working_spec.method.as_str().to_string(),
                            url: working_spec.url.clone(),
                            truncated: false,
                            script_report: Some(combined_report),
                        };
                        let _ = weak.update(cx, |this, cx| {
                            this.in_flight_tab_id = None;
                            this.in_flight_request_id = None;
                            let prior = if this.active_tab_id.as_deref() == Some(tab_id.as_str()) {
                                this.active_response.clone()
                            } else {
                                None
                            }
                            .or_else(|| {
                                this.tabs
                                    .iter()
                                    .find(|t| t.id == tab_id)
                                    .and_then(|t| t.response.as_ref())
                                    .and_then(StoredResponse::from_value)
                            });
                            if let Some(prev) = prior {
                                this.previous_responses.insert(tab_id.clone(), prev);
                            }
                            let stored_val = stored.to_value();
                            if let Ok(updated) = this.db.update_tab(
                                &tab_id,
                                UpdateTabInput {
                                    response: Some(Some(stored_val)),
                                    ..Default::default()
                                },
                            ) && let Some(slot) = this.tabs.iter_mut().find(|t| t.id == tab_id)
                            {
                                *slot = updated;
                            }
                            this.record_send_history(
                                space_id,
                                tab_id.clone(),
                                tpl_id,
                                tpl_name,
                                &spec_snapshot,
                                &params_snapshot,
                                &stored,
                            );
                            if this.active_tab_id.as_deref() == Some(tab_id.as_str()) {
                                this.active_response = Some(stored);
                                this.response_pane_visible = true;
                                this.response_tab = ResponseTab::Console;
                                this.recompute_response_tools(None, cx);
                                this.sync_pdf_viewer(cx);
                                this.sync_image_viewer(cx);
                            }
                            cx.notify();
                        });
                        return;
                    }
                }
            }

            let locals_ref = (!local_vars.is_empty()).then_some(&local_vars);
            let ctx = ResolveContext {
                params: &working_spec.params,
                param_values: &params_snapshot,
                env: &working_env,
                locals: locals_ref,
            };
            let built = build_request(&working_spec, &ctx);
            if has_before && !built.unresolved.is_empty() {
                let unresolved_msg =
                    format!("Unresolved variable(s): {}", built.unresolved.join(", "));
                let _ = weak.update(cx, |this, cx| {
                    this.set_notice(unresolved_msg, cx);
                });
            }

            let send_input = to_send_input(&built, request_id.clone(), send_options);
            let method_sent = built.method.clone();
            let url_sent = built.url.clone();

            let (tx, rx) = tokio::sync::oneshot::channel();
            let http_for_task = Arc::clone(&http_state);
            tokio_rt.spawn(async move {
                let res = http_send(&http_for_task, send_input).await;
                let _ = tx.send(res);
            });
            let outcome = rx
                .await
                .unwrap_or_else(|_| Err("HTTP worker dropped unexpectedly".into()));

            let mut stored = match outcome {
                Ok(resp) => {
                    if has_after {
                        let after_script = spec_snapshot.scripts.after.clone();
                        let req_for_after = working_spec.clone();
                        let resp_for_after = resp.clone();
                        let params_for_after = params_snapshot.clone();
                        let env_for_after = working_env.clone();
                        let locals_for_after = local_vars.clone();
                        let script_opts = ScriptExecOptions {
                            env_name: env_name.clone(),
                            request_name: tpl_name.clone(),
                            send_options,
                            http_state: Some(Arc::clone(&http_state)),
                            request_id: Some(request_id.clone()),
                        };
                        let (atx, arx) = tokio::sync::oneshot::channel();
                        tokio_rt.spawn_blocking(move || {
                            let out = run_after_script_with_options(
                                &after_script,
                                &req_for_after,
                                &resp_for_after,
                                &req_for_after.params,
                                &params_for_after,
                                &env_for_after,
                                &locals_for_after,
                                &script_opts,
                            );
                            let _ = atx.send(out);
                        });
                        if let Ok(after_out) = arx.await {
                            let after_mutations = after_out.env_mutations;
                            if !after_mutations.is_empty() {
                                let _ = weak.update(cx, |this, cx| {
                                    this.apply_env_mutations(&after_mutations, cx);
                                });
                            }
                            combined_report.merge_after(after_out.report);
                        }
                    }
                    StoredResponse {
                        response: Some(resp),
                        error: None,
                        sent_at: Utc::now().to_rfc3339(),
                        method: method_sent,
                        url: url_sent,
                        truncated: false,
                        script_report: (!combined_report.is_empty()).then_some(combined_report),
                    }
                }
                Err(err) => StoredResponse {
                    response: None,
                    error: Some(err),
                    sent_at: Utc::now().to_rfc3339(),
                    method: method_sent,
                    url: url_sent,
                    truncated: false,
                    script_report: (!combined_report.is_empty()).then_some(combined_report),
                },
            };

            // Normalize stored response report when empty.
            if stored
                .script_report
                .as_ref()
                .is_some_and(ScriptExecutionReport::is_empty)
            {
                stored.script_report = None;
            }

            let _ = weak.update(cx, |this, cx| {
                this.in_flight_tab_id = None;
                this.in_flight_request_id = None;
                let prior = if this.active_tab_id.as_deref() == Some(tab_id.as_str()) {
                    this.active_response.clone()
                } else {
                    None
                }
                .or_else(|| {
                    this.tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|t| t.response.as_ref())
                        .and_then(StoredResponse::from_value)
                });
                if let Some(prev) = prior {
                    this.previous_responses.insert(tab_id.clone(), prev);
                }
                let stored_val = stored.to_value();
                if let Ok(updated) = this.db.update_tab(
                    &tab_id,
                    UpdateTabInput {
                        response: Some(Some(stored_val)),
                        ..Default::default()
                    },
                ) && let Some(slot) = this.tabs.iter_mut().find(|t| t.id == tab_id)
                {
                    *slot = updated;
                }
                this.record_send_history(
                    space_id,
                    tab_id.clone(),
                    tpl_id,
                    tpl_name,
                    &spec_snapshot,
                    &params_snapshot,
                    &stored,
                );
                if this.active_tab_id.as_deref() == Some(tab_id.as_str()) {
                    let has_test_fail = stored
                        .script_report
                        .as_ref()
                        .is_some_and(|r| r.failed_count() > 0);
                    this.active_response = Some(stored);
                    this.sync_var_completion_snapshot();
                    this.response_pane_visible = true;
                    this.response_table_sort_col = None;
                    if this.response_tab == ResponseTab::Tests && !has_test_fail {
                        // Keep Tests tab visible if user was inspecting tests.
                    }
                    this.recompute_response_tools(None, cx);
                    this.sync_pdf_viewer(cx);
                    this.sync_image_viewer(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pending_response_text_update(&mut self, text: String, cx: &mut Context<Self>) {
        // Defer setting editor text using window access on the first active window.
        let editor = self.response_editor.clone();
        if let Some(handle) = cx.windows().into_iter().next() {
            let _ = handle.update(cx, |_, window, cx| {
                editor.update(cx, |ed, cx| {
                    ed.set_value(text, window, cx);
                });
            });
        }
    }

    pub fn cancel_active_request(&mut self, cx: &mut Context<Self>) {
        if let Some(req_id) = self.in_flight_request_id.take() {
            self.http_state.cancel(&req_id);
            self.in_flight_tab_id = None;
            self.set_notice("Request cancelled", cx);
        }
    }

    pub fn copy_active_as_curl(&mut self, cx: &mut Context<Self>) {
        let env_vars = self.active_env_vars();
        let ctx = ResolveContext {
            params: &self.active_request.params,
            param_values: &self.active_param_values,
            env: &env_vars,
            locals: None,
        };
        let built = build_request(&self.active_request, &ctx);
        let curl = to_curl(&built);
        self.copy_text_to_clipboard(&curl, "Copied as cURL", cx);
    }

    pub fn import_curl_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            self.set_notice("Clipboard is empty", cx);
            return;
        };
        let Some(text) = item.text() else {
            self.set_notice("Clipboard does not contain text", cx);
            return;
        };
        if !looks_like_curl(&text) {
            self.set_notice("Clipboard text does not look like a cURL command", cx);
            return;
        }
        let spec = match parse_curl(&text) {
            Ok(s) => s,
            Err(err) => {
                self.set_notice(format!("Could not parse cURL: {err}"), cx);
                return;
            }
        };

        let is_current_blank = self.active_tab().is_some_and(|t| {
            t.template_id.is_none()
                && self.active_request.url.trim().is_empty()
                && self.active_response.is_none()
        });

        if is_current_blank {
            self.active_request = spec;
            self.active_param_values.clear();
            self.sync_editors_to_active_tab(window, cx);
            self.persist_active_tab();
            self.set_notice("Imported cURL command", cx);
        } else if let Ok(created) = self.db.create_tab(CreateTabInput {
            space_id: self.active_space_id.clone(),
            template_id: None,
            template_name: None,
            request: spec.to_value(),
            param_values: json!({}),
        }) {
            let new_id = created.id.clone();
            self.tabs.push(created);
            self.select_tab_internal(Some(new_id), window, cx);
            self.set_notice("Imported cURL into new tab", cx);
        }
    }

    // ---- Response Pane actions ----

    pub fn set_response_tab(&mut self, tab: ResponseTab, cx: &mut Context<Self>) {
        self.response_tab = tab;
        cx.notify();
    }

    pub fn toggle_response_pretty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_pretty = !self.response_pretty;
        self.sync_response_editor(window, cx);
        cx.notify();
    }

    pub fn toggle_response_pane(&mut self, cx: &mut Context<Self>) {
        self.response_pane_visible = !self.response_pane_visible;
        cx.notify();
    }

    // ---- PDF Viewer actions ----

    fn sync_pdf_viewer(&mut self, cx: &mut Context<Self>) {
        self.pdf_render_gen = self.pdf_render_gen.wrapping_add(1);
        let generation = self.pdf_render_gen;

        let Some(stored) = self.active_response.as_ref() else {
            self.pdf_viewer = None;
            return;
        };
        let Some(resp) = stored.response.as_ref() else {
            self.pdf_viewer = None;
            return;
        };
        if !resp.is_pdf() {
            self.pdf_viewer = None;
            return;
        }

        let filename = suggest_pdf_filename(resp);
        let truncated = stored.truncated || resp.truncated;
        let Some(bytes) = resp.body_bytes() else {
            let mut state = PdfViewerState::new(generation, Vec::new(), filename, truncated);
            state.is_loading = false;
            state.error = Some("Could not decode PDF response bytes.".to_string());
            self.pdf_viewer = Some(state);
            return;
        };

        let state = PdfViewerState::new(generation, bytes, filename, truncated);
        let raw_bytes = Arc::clone(&state.raw_bytes);
        self.pdf_viewer = Some(state);

        let tokio_rt = Arc::clone(&self.tokio_rt);
        cx.spawn(async move |weak, cx| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            tokio_rt.spawn_blocking(move || {
                let res = parse_and_render_pdf(raw_bytes, None);
                let _ = tx.send(res);
            });
            let result = rx
                .await
                .unwrap_or_else(|_| Err("PDF renderer task stopped unexpectedly.".to_string()));
            let _ = weak.update(cx, |this, cx| {
                let Some(pdf) = this.pdf_viewer.as_mut() else {
                    return;
                };
                if pdf.generation != generation {
                    return;
                }
                pdf.is_loading = false;
                match result {
                    Ok((page_count, pages)) => {
                        pdf.page_count = page_count;
                        pdf.mode = if page_count <= MAX_CONTINUOUS_PAGES {
                            PdfPageMode::All
                        } else {
                            PdfPageMode::Single
                        };
                        for p in pages {
                            pdf.pages.insert(p.index, p.into_rendered());
                        }
                    }
                    Err(err) => {
                        pdf.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn request_pdf_pages(&mut self, indices: Vec<usize>, cx: &mut Context<Self>) {
        let Some(pdf) = self.pdf_viewer.as_mut() else {
            return;
        };
        let missing: Vec<usize> = indices
            .into_iter()
            .filter(|i| !pdf.pages.contains_key(i) && !pdf.rendering_pages.contains(i))
            .collect();
        if missing.is_empty() {
            return;
        }
        for &i in &missing {
            pdf.rendering_pages.insert(i);
        }
        let generation = pdf.generation;
        let raw_bytes = Arc::clone(&pdf.raw_bytes);
        let tokio_rt = Arc::clone(&self.tokio_rt);
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let requested = missing.clone();
            tokio_rt.spawn_blocking(move || {
                let res = parse_and_render_pdf(raw_bytes, Some(requested));
                let _ = tx.send(res);
            });
            let result = rx
                .await
                .unwrap_or_else(|_| Err("PDF renderer task stopped unexpectedly.".to_string()));
            let _ = weak.update(cx, |this, cx| {
                let Some(pdf) = this.pdf_viewer.as_mut() else {
                    return;
                };
                if pdf.generation != generation {
                    return;
                }
                for i in &missing {
                    pdf.rendering_pages.remove(i);
                }
                match result {
                    Ok((_, pages)) => {
                        for p in pages {
                            pdf.pages.insert(p.index, p.into_rendered());
                        }
                    }
                    Err(err) => {
                        this.set_notice(err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pdf_prev_page(&mut self, cx: &mut Context<Self>) {
        let target = if let Some(pdf) = self.pdf_viewer.as_mut() {
            if pdf.current_page > 0 {
                pdf.current_page -= 1;
                Some(pdf.current_page)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(page) = target {
            self.request_pdf_pages(vec![page], cx);
            cx.notify();
        }
    }

    pub fn pdf_next_page(&mut self, cx: &mut Context<Self>) {
        let target = if let Some(pdf) = self.pdf_viewer.as_mut() {
            if pdf.current_page + 1 < pdf.page_count {
                pdf.current_page += 1;
                Some(pdf.current_page)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(page) = target {
            self.request_pdf_pages(vec![page], cx);
            cx.notify();
        }
    }

    pub fn pdf_set_mode(&mut self, mode: PdfPageMode, cx: &mut Context<Self>) {
        let needed = if let Some(pdf) = self.pdf_viewer.as_mut() {
            pdf.mode = mode;
            pdf.pages_to_display()
        } else {
            Vec::new()
        };
        if !needed.is_empty() {
            self.request_pdf_pages(needed, cx);
        }
        cx.notify();
    }

    pub fn pdf_zoom_in(&mut self, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf_viewer.as_mut() {
            pdf.zoom_in();
            cx.notify();
        }
    }

    pub fn pdf_zoom_out(&mut self, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf_viewer.as_mut() {
            pdf.zoom_out();
            cx.notify();
        }
    }

    pub fn pdf_reset_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf_viewer.as_mut() {
            pdf.reset_zoom();
            cx.notify();
        }
    }

    pub fn pdf_open_externally(&mut self, cx: &mut Context<Self>) {
        let Some(pdf) = self.pdf_viewer.as_ref() else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "kangpos-{}-{}",
            pdf.generation, pdf.suggested_filename
        ));
        match std::fs::write(&path, pdf.raw_bytes.as_slice()) {
            Ok(()) => {
                cx.open_with_system(&path);
                self.set_notice(format!("Opened {}", pdf.suggested_filename), cx);
            }
            Err(e) => self.set_notice(format!("Could not write temp PDF: {e}"), cx),
        }
    }

    pub fn pdf_save_to_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pdf) = self.pdf_viewer.as_ref() else {
            return;
        };
        let bytes = Arc::clone(&pdf.raw_bytes);
        let suggested = pdf.suggested_filename.clone();
        let default_dir = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let write_res = std::fs::write(&path, bytes.as_slice());
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| match write_res {
                        Ok(()) => {
                            this.set_notice(format!("Saved PDF to {}", path.display()), cx);
                        }
                        Err(e) => {
                            this.set_notice(format!("Could not save PDF: {e}"), cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    // ---- Image Viewer actions ----

    fn sync_image_viewer(&mut self, cx: &mut Context<Self>) {
        self.image_render_gen = self.image_render_gen.wrapping_add(1);
        let generation = self.image_render_gen;

        let Some(stored) = self.active_response.as_ref() else {
            self.image_viewer = None;
            return;
        };
        let Some(resp) = stored.response.as_ref() else {
            self.image_viewer = None;
            return;
        };
        if resp.is_pdf() {
            self.image_viewer = None;
            return;
        }
        let Some(kind) = resp.image_kind() else {
            self.image_viewer = None;
            return;
        };

        let content_type = resp
            .content_type
            .as_deref()
            .and_then(|ct| ct.split(';').next())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(kind.label())
            .to_string();
        let filename = suggest_image_filename(resp, kind);
        let truncated = stored.truncated || resp.truncated;
        let Some(bytes) = resp.body_bytes() else {
            let mut state = ImageViewerState::new(
                generation,
                to_preview_image_kind(kind),
                content_type,
                Vec::new(),
                filename,
                truncated,
            );
            state.is_loading = false;
            state.error = Some("Could not decode image response bytes.".to_string());
            self.image_viewer = Some(state);
            return;
        };

        let state = ImageViewerState::new(
            generation,
            to_preview_image_kind(kind),
            content_type.clone(),
            bytes,
            filename,
            truncated,
        );
        let raw_bytes = Arc::clone(&state.raw_bytes);
        self.image_viewer = Some(state);

        let svg_renderer = cx.svg_renderer();
        let tokio_rt = Arc::clone(&self.tokio_rt);
        cx.spawn(async move |weak, cx| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            tokio_rt.spawn_blocking(move || {
                let res = decode_image_bytes(kind, &content_type, raw_bytes, svg_renderer);
                let _ = tx.send(res);
            });
            let result = rx
                .await
                .unwrap_or_else(|_| Err("Image decoder task stopped unexpectedly.".to_string()));
            let _ = weak.update(cx, |this, cx| {
                let Some(viewer) = this.image_viewer.as_mut() else {
                    return;
                };
                if viewer.generation != generation {
                    return;
                }
                viewer.is_loading = false;
                match result {
                    Ok(decoded) => {
                        viewer.decoded = Some(decoded);
                    }
                    Err(err) => {
                        viewer.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn image_set_view_mode(&mut self, mode: ImageViewMode, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.view_mode = mode;
            cx.notify();
        }
    }

    pub fn image_set_backdrop(&mut self, backdrop: ImageBackdrop, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.backdrop = backdrop;
            cx.notify();
        }
    }

    pub fn image_zoom_fit(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.set_fit();
            cx.notify();
        }
    }

    pub fn image_zoom_in(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.zoom_in();
            cx.notify();
        }
    }

    pub fn image_zoom_out(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.zoom_out();
            cx.notify();
        }
    }

    pub fn image_zoom_actual(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = self.image_viewer.as_mut() {
            viewer.set_actual_size();
            cx.notify();
        }
    }

    pub fn image_copy_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.image_viewer.as_ref() else {
            return;
        };
        if viewer.kind.is_svg() {
            let text = String::from_utf8_lossy(viewer.raw_bytes.as_slice()).into_owned();
            self.copy_text_to_clipboard(&text, "Copied SVG markup", cx);
            return;
        }
        let Some(format) = viewer.gpui_format() else {
            self.set_notice("This image format cannot be copied directly", cx);
            return;
        };
        let image = gpui_kit::Image::from_bytes(format, viewer.raw_bytes.as_slice().to_vec());
        cx.write_to_clipboard(ClipboardItem::new_image(&image));
        self.set_notice("Copied image to clipboard", cx);
    }

    pub fn image_open_externally(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.image_viewer.as_ref() else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "kangpos-img-{}-{}",
            viewer.generation, viewer.suggested_filename
        ));
        match std::fs::write(&path, viewer.raw_bytes.as_slice()) {
            Ok(()) => {
                cx.open_with_system(&path);
                self.set_notice(format!("Opened {}", viewer.suggested_filename), cx);
            }
            Err(e) => self.set_notice(format!("Could not write temp image: {e}"), cx),
        }
    }

    pub fn image_save_to_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = self.image_viewer.as_ref() else {
            return;
        };
        let bytes = Arc::clone(&viewer.raw_bytes);
        let suggested = viewer.suggested_filename.clone();
        let default_dir = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let write_res = std::fs::write(&path, bytes.as_slice());
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| match write_res {
                        Ok(()) => {
                            this.set_notice(format!("Saved image to {}", path.display()), cx);
                        }
                        Err(e) => {
                            this.set_notice(format!("Could not save image: {e}"), cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn copy_response_body(&mut self, cx: &mut Context<Self>) {
        let text = self
            .active_response
            .as_ref()
            .and_then(|s| s.response.as_ref())
            .and_then(|r| r.body.as_deref().or(r.body_base64.as_deref()));
        if let Some(t) = text {
            let owned = t.to_string();
            self.copy_text_to_clipboard(&owned, "Copied response body", cx);
        }
    }

    pub fn copy_text_to_clipboard(
        &mut self,
        text: &str,
        notice: &'static str,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        self.set_notice(notice, cx);
    }

    // ---- Environments ----

    pub fn set_active_environment(&mut self, env_id: Option<String>, cx: &mut Context<Self>) {
        if let Ok(updated) = self.db.update_space(
            &self.active_space_id,
            UpdateSpaceInput {
                active_environment_id: Some(env_id),
                ..Default::default()
            },
        ) && let Some(slot) = self.spaces.iter_mut().find(|s| s.id == updated.id)
        {
            *slot = updated;
        }
        self.env_dropdown_open = false;
        self.sync_var_completion_snapshot();
        self.sync_all_var_highlights(cx);
        cx.notify();
    }

    pub fn open_env_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active_env_id = self
            .active_space()
            .and_then(|s| s.active_environment_id.clone());
        self.env_dropdown_open = false;
        self.env_modal = Some(EnvModalState::open(
            &self.environments,
            active_env_id.as_deref(),
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn close_env_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.env_modal = None;
        self.sync_var_completion_snapshot();
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn create_new_environment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let db = Arc::clone(&self.db);
        let space_id = self.active_space_id.clone();
        let name = format!("Env {}", self.environments.len() + 1);
        let res = self.sync_manager.exclusive(|| {
            let env = db.create_environment(&space_id, &name, &json!([]))?;
            let _ = sync::write_environment(&db, &env.id);
            Ok::<_, kangpos_core::storage::StorageError>(env)
        });
        if let Ok(env) = res {
            self.environments = self
                .db
                .list_environments(&self.active_space_id)
                .unwrap_or_default();
            if let Some(m) = self.env_modal.as_mut() {
                m.load_env(&env, window, cx);
            }
            if self
                .active_space()
                .is_some_and(|s| s.active_environment_id.is_none())
            {
                self.set_active_environment(Some(env.id), cx);
            }
            cx.notify();
        }
    }

    pub fn select_env_in_modal(
        &mut self,
        env_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(env) = self.environments.iter().find(|e| e.id == env_id).cloned() else {
            return;
        };
        if let Some(m) = self.env_modal.as_mut() {
            m.load_env(&env, window, cx);
        }
        cx.notify();
    }

    pub fn delete_environment(
        &mut self,
        env_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let db = Arc::clone(&self.db);
        let id = env_id.to_string();
        self.sync_manager.exclusive(|| {
            let _ = sync::remove_environment(&db, &id);
            let _ = db.delete_environment(&id);
        });
        self.spaces = self.db.list_spaces().unwrap_or_default();
        self.environments = self
            .db
            .list_environments(&self.active_space_id)
            .unwrap_or_default();
        if let Some(m) = self.env_modal.as_mut() {
            if let Some(first) = self.environments.first().cloned() {
                m.load_env(&first, window, cx);
            } else {
                m.selected_env_id = None;
                m.rows.clear();
            }
        }
        self.sync_var_completion_snapshot();
        self.sync_all_var_highlights(cx);
        cx.notify();
    }

    pub fn toggle_env_modal_row_enabled(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(m) = self.env_modal.as_mut()
            && let Some(row) = m.rows.get_mut(idx)
        {
            row.enabled = !row.enabled;
            cx.notify();
        }
    }

    pub fn toggle_env_modal_row_secret(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(m) = self.env_modal.as_mut()
            && let Some(row) = m.rows.get_mut(idx)
        {
            row.secret = !row.secret;
            let secret = row.secret;
            row.value.update(cx, |s, cx| {
                s.set_masked(secret, window, cx);
            });
            cx.notify();
        }
    }

    pub fn remove_env_modal_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(m) = self.env_modal.as_mut()
            && idx < m.rows.len()
        {
            m.rows.remove(idx);
            cx.notify();
        }
    }

    pub fn add_env_modal_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = cx.new(|cx| InputState::new(window, cx).placeholder("variableName"));
        let value = cx.new(|cx| InputState::new(window, cx).placeholder("value"));
        if let Some(m) = self.env_modal.as_mut() {
            m.rows.push(EnvVarRowInputs {
                key,
                value,
                enabled: true,
                secret: false,
            });
        }
        cx.notify();
    }

    pub fn save_env_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.env_modal.as_ref() else {
            return;
        };
        let Some(env_id) = modal.selected_env_id.clone() else {
            return;
        };
        let name = modal.name_input.read(cx).value().trim().to_string();
        let vars = modal.collect_vars(cx);
        let vars_val = env_variables_to_value(&vars);
        let db = Arc::clone(&self.db);
        let _ = self.sync_manager.exclusive(|| {
            let updated = db.update_environment(
                &env_id,
                UpdateEnvironmentInput {
                    name: (!name.is_empty()).then_some(name),
                    variables: Some(vars_val),
                },
            )?;
            let _ = sync::write_environment(&db, &updated.id);
            Ok::<_, kangpos_core::storage::StorageError>(updated)
        });
        self.environments = self
            .db
            .list_environments(&self.active_space_id)
            .unwrap_or_default();
        if let Some(m) = self.env_modal.as_ref() {
            m.sync_row_var_tokens(cx);
        }
        self.sync_var_completion_snapshot();
        self.sync_all_var_highlights(cx);
        self.set_notice("Environment saved", cx);
    }

    // ---- Space Modal & Folder Sync ----

    pub fn open_new_space_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let color = SPACE_COLORS[self.spaces.len() % SPACE_COLORS.len()].1;
        self.workspace_dropdown_open = false;
        self.space_modal = Some(SpaceModalState::open(
            None, "", color, None, None, false, window, cx,
        ));
        cx.notify();
    }

    pub fn open_edit_space_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_edit_space_modal_for(self.active_space_id.clone(), window, cx);
    }

    pub fn open_edit_space_modal_for(
        &mut self,
        space_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = self.spaces.iter().find(|s| s.id == space_id).cloned() else {
            return;
        };
        self.workspace_dropdown_open = false;
        let can_delete = self.spaces.len() > 1;
        self.space_modal = Some(SpaceModalState::open(
            Some(space.id),
            &space.name,
            space.color.as_deref().unwrap_or(DEFAULT_SPACE_COLOR),
            space.icon,
            space.sync_dir,
            can_delete,
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn close_space_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.space_modal = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn save_space_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.space_modal.take() else {
            return;
        };
        let raw_name = modal.name_input.read(cx).value().trim().to_string();
        let name = if raw_name.is_empty() {
            "Workspace".to_string()
        } else {
            raw_name
        };

        if let Some(space_id) = modal.space_id {
            let db = Arc::clone(&self.db);
            let _ = self.sync_manager.exclusive(|| {
                let updated = db.update_space(
                    &space_id,
                    UpdateSpaceInput {
                        name: Some(name),
                        color: Some(modal.color),
                        icon: Some(modal.icon),
                        ..Default::default()
                    },
                )?;
                if let Some(dir) = &updated.sync_dir {
                    let _ = sync::write_workspace_file(std::path::Path::new(dir), &updated);
                }
                Ok::<_, kangpos_core::storage::StorageError>(updated)
            });
            self.spaces = self.db.list_spaces().unwrap_or_default();
            if self.managing_workspaces {
                self.workspace_counts = self.db.space_counts().unwrap_or_default();
            }
            self.set_notice("Space updated", cx);
        } else if let Ok(created) = self.db.create_space(&name, Some(&modal.color)) {
            if modal.icon.is_some() {
                let _ = self.db.update_space(
                    &created.id,
                    UpdateSpaceInput {
                        icon: Some(modal.icon),
                        ..Default::default()
                    },
                );
            }
            self.spaces = self.db.list_spaces().unwrap_or_default();
            if self.managing_workspaces {
                self.workspace_counts = self.db.space_counts().unwrap_or_default();
            }
            self.switch_space(created.id, window, cx);
        }
        self.restore_focus(window, cx);
    }

    pub fn confirm_delete_space_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.space_modal.take() else {
            return;
        };
        let Some(space_id) = modal.space_id else {
            return;
        };
        if self.spaces.len() <= 1 {
            return;
        }
        let deleted_was_active = space_id == self.active_space_id;
        self.sync_manager.stop(&space_id);
        let _ = self.db.delete_space(&space_id);
        self.spaces = self.db.list_spaces().unwrap_or_default();
        if self.managing_workspaces {
            self.workspace_counts = self.db.space_counts().unwrap_or_default();
        }
        if deleted_was_active {
            let next = self
                .spaces
                .iter()
                .find(|s| !s.is_hidden)
                .or_else(|| self.spaces.first())
                .cloned();
            if let Some(next) = next {
                self.switch_space(next.id, window, cx);
            }
        } else {
            self.ensure_active_space_in_footer_window();
            cx.notify();
        }
    }

    pub fn pick_link_space_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose folder to sync this space to".into()),
        });
        let space_id = self
            .space_modal
            .as_ref()
            .and_then(|m| m.space_id.clone())
            .unwrap_or_else(|| self.active_space_id.clone());
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.first()
            {
                let dir_str = dir.to_string_lossy().into_owned();
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        let db = Arc::clone(&this.db);
                        let res = this
                            .sync_manager
                            .exclusive(|| sync::link(&db, &space_id, &dir_str));
                        match res {
                            Ok(space) => {
                                let _ = this.sync_manager.start(&space.id);
                                this.spaces = this.db.list_spaces().unwrap_or_default();
                                if let Some(m) = this.space_modal.as_mut() {
                                    m.sync_dir = space.sync_dir;
                                }
                                this.set_notice("Linked space to folder", cx);
                            }
                            Err(e) => this.set_notice(e.to_string(), cx),
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn pick_open_synced_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open folder containing kangpos.yaml".into()),
        });
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.first()
            {
                let dir_str = dir.to_string_lossy().into_owned();
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        let db = Arc::clone(&this.db);
                        let res = this
                            .sync_manager
                            .exclusive(|| sync::open_workspace(&db, &dir_str));
                        match res {
                            Ok((space, _status)) => {
                                let _ = this.sync_manager.start(&space.id);
                                this.spaces = this.db.list_spaces().unwrap_or_default();
                                this.space_modal = None;
                                this.switch_space(space.id, window, cx);
                                this.set_notice("Opened synced workspace folder", cx);
                            }
                            Err(e) => this.set_notice(e.to_string(), cx),
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn unlink_space_folder(&mut self, cx: &mut Context<Self>) {
        let space_id = self
            .space_modal
            .as_ref()
            .and_then(|m| m.space_id.clone())
            .unwrap_or_else(|| self.active_space_id.clone());
        self.sync_manager.stop(&space_id);
        let db = Arc::clone(&self.db);
        if self
            .sync_manager
            .exclusive(|| sync::unlink(&db, &space_id))
            .is_ok()
        {
            self.spaces = self.db.list_spaces().unwrap_or_default();
            if let Some(m) = self.space_modal.as_mut() {
                m.sync_dir = None;
            }
            self.set_notice("Unlinked folder (data kept in SQLite)", cx);
        }
    }

    pub fn reload_space_sync(&mut self, cx: &mut Context<Self>) {
        let space_id = self
            .space_modal
            .as_ref()
            .and_then(|m| m.space_id.clone())
            .unwrap_or_else(|| self.active_space_id.clone());
        match self.sync_manager.start(&space_id) {
            Ok(_) => {
                if space_id == self.active_space_id {
                    self.reload_active_space_data(cx);
                } else {
                    self.spaces = self.db.list_spaces().unwrap_or_default();
                }
                if self.managing_workspaces {
                    self.workspace_counts = self.db.space_counts().unwrap_or_default();
                }
                self.set_notice("Reloaded templates & environments from disk", cx);
            }
            Err(e) => self.set_notice(e.to_string(), cx),
        }
    }

    // ---- Import (Postman / OpenAPI) ----

    pub fn trigger_import_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                "Select Postman Collection, Postman Environment, or OpenAPI/Swagger file".into(),
            ),
        });
        let window_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.first()
            {
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "import".into());
                let read = std::fs::read_to_string(path);
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| match read {
                        Ok(text) => match parse_import_text(&text) {
                            Ok(result) => {
                                this.import_modal = Some(ImportModalState { file_name, result });
                                cx.notify();
                            }
                            Err(err) => this.set_notice(err, cx),
                        },
                        Err(err) => this.set_notice(format!("Could not read file: {err}"), cx),
                    });
                });
            }
        })
        .detach();
    }

    pub fn close_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import_modal = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn confirm_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.import_modal.take() else {
            return;
        };
        let db = Arc::clone(&self.db);
        let space_id = self.active_space_id.clone();
        let res = modal.result;
        let tpl_count = res.templates.len();
        let env_count = res.environments.len();

        self.sync_manager.exclusive(|| {
            if !res.templates.is_empty() {
                let inputs: Vec<CreateTemplateInput> = res
                    .templates
                    .into_iter()
                    .map(|t| CreateTemplateInput {
                        space_id: space_id.clone(),
                        name: t.name,
                        folder: t.folder,
                        request: t.request.to_value(),
                        is_pinned: false,
                    })
                    .collect();
                if let Ok(created) = db.create_templates(inputs) {
                    for t in &created {
                        let _ = sync::write_template(&db, &t.id);
                    }
                }
            }
            for env in res.environments {
                if let Ok(created) = db.create_environment(
                    &space_id,
                    &env.name,
                    &env_variables_to_value(&env.variables),
                ) {
                    let _ = sync::write_environment(&db, &created.id);
                }
            }
        });

        self.templates_pane_open = true;
        self.reload_active_space_data(cx);
        self.restore_focus(window, cx);
        self.set_notice(
            format!("Imported {tpl_count} template(s) and {env_count} environment(s)"),
            cx,
        );
    }

    // ---- Export (Postman Collection / Environment) ----

    pub fn trigger_export_postman_collection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.templates.is_empty() {
            self.set_notice(
                "No saved templates in this space to export (save a request as a template first)",
                cx,
            );
            return;
        }
        let space_name = self
            .active_space()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "KangPos Collection".into());
        let doc = export_postman_collection(
            &space_name,
            &self.templates,
            &self.template_folders,
            &PostmanCollectionExportOptions::default(),
        );
        let json_bytes = match serde_json::to_vec_pretty(&doc) {
            Ok(b) => b,
            Err(e) => {
                self.set_notice(format!("Could not serialize collection: {e}"), cx);
                return;
            }
        };
        let suggested = format!("{}.postman_collection.json", sync::slug(&space_name));
        let default_dir = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let window_handle = window.window_handle();
        let tpl_count = self.templates.len();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let write_res = std::fs::write(&path, &json_bytes);
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| match write_res {
                        Ok(()) => {
                            this.set_notice(
                                format!("Exported {tpl_count} template(s) to {}", path.display()),
                                cx,
                            );
                        }
                        Err(e) => {
                            this.set_notice(format!("Could not save Postman collection: {e}"), cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn trigger_export_postman_environment(
        &mut self,
        env_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let env = match env_id.as_deref() {
            Some(id) => self.environments.iter().find(|e| e.id == id).cloned(),
            None => self.active_environment().cloned(),
        };
        let Some(env) = env else {
            self.set_notice("No active environment to export", cx);
            return;
        };
        let vars = env_variables_from_value(&env.variables);
        let secret_count = vars.iter().filter(|v| v.is_secret()).count();
        let doc = export_postman_environment(&env, false);
        let json_bytes = match serde_json::to_vec_pretty(&doc) {
            Ok(b) => b,
            Err(e) => {
                self.set_notice(format!("Could not serialize environment: {e}"), cx);
                return;
            }
        };
        let suggested = format!("{}.postman_environment.json", sync::slug(&env.name));
        let default_dir = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let window_handle = window.window_handle();
        let env_name = env.name.clone();
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let write_res = std::fs::write(&path, &json_bytes);
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| match write_res {
                        Ok(()) => {
                            let secret_note = if secret_count > 0 {
                                format!(" ({secret_count} secret value(s) left blank)")
                            } else {
                                String::new()
                            };
                            this.set_notice(
                                format!(
                                    "Exported environment \"{env_name}\" to {}{secret_note}",
                                    path.display()
                                ),
                                cx,
                            );
                        }
                        Err(e) => {
                            this.set_notice(format!("Could not save Postman environment: {e}"), cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    // ---- Command Palette / Template Picker ----

    pub fn open_command_palette(
        &mut self,
        mode: PaletteMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_mode = mode;
        self.palette_scope = PaletteScope::All;
        self.palette_open = true;
        self.palette_selected = 0;
        self.workspace_dropdown_open = false;
        self.env_dropdown_open = false;
        self.palette_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub fn set_palette_scope(
        &mut self,
        scope: PaletteScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_scope = scope;
        self.palette_selected = 0;
        let current = self.palette_input.read(cx).value().to_string();
        let stripped = strip_scope_prefix(&current).to_string();
        self.palette_input.update(cx, |s, cx| {
            if stripped != current {
                s.set_value(stripped, window, cx);
            }
            s.focus(window, cx);
        });
        self.palette_scroll.scroll_to_item(0);
        cx.notify();
    }

    pub fn cycle_palette_scope(
        &mut self,
        reverse: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.palette_input.read(cx).value();
        let (effective, _) = parse_query_scope(self.palette_scope, current.as_str());
        let next = if reverse {
            effective.prev()
        } else {
            effective.next()
        };
        self.set_palette_scope(next, window, cx);
    }

    pub fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.palette_open = false;
            self.restore_focus(window, cx);
            cx.notify();
        }
    }

    pub fn step_palette_selection(&mut self, delta: isize, total: usize, cx: &mut Context<Self>) {
        if total == 0 {
            return;
        }
        let next = (self.palette_selected as isize + delta).rem_euclid(total as isize) as usize;
        self.palette_selected = next;
        cx.notify();
    }

    fn current_palette_items(&self, window: &Window, cx: &App) -> Vec<PaletteItem> {
        let is_dark = StudioPalette::resolve_is_dark(self.theme, Some(window));
        let space_color = self
            .active_space()
            .and_then(|s| s.color.as_deref())
            .map(parse_hex_color)
            .unwrap_or_else(|| parse_hex_color(DEFAULT_SPACE_COLOR));
        let active_env_id = self
            .active_space()
            .and_then(|s| s.active_environment_id.as_deref());

        let snapshot = PaletteSnapshot {
            space_color,
            has_active_tab: self.active_tab_id.is_some(),
            active_tab_has_template: self.active_tab().is_some_and(|t| t.template_id.is_some()),
            is_dark,
            templates: self
                .templates
                .iter()
                .map(|t| {
                    let spec = RequestSpec::from_value(&t.request);
                    PaletteTemplateSummary {
                        id: t.id.clone(),
                        name: t.name.clone(),
                        folder: t.folder.clone(),
                        method: spec.method,
                        url: spec.url,
                        is_pinned: t.is_pinned,
                    }
                })
                .collect(),
            tabs: self
                .tabs
                .iter()
                .map(|t| {
                    let spec = RequestSpec::from_value(&t.request);
                    let pv = param_values_from_value(&t.param_values);
                    PaletteTabSummary {
                        id: t.id.clone(),
                        title: tab_title(
                            t.custom_title.as_deref(),
                            t.template_name.as_deref(),
                            &spec,
                            &pv,
                        ),
                        method: spec.method,
                        is_active: self.active_tab_id.as_deref() == Some(t.id.as_str()),
                    }
                })
                .collect(),
            environments: self
                .environments
                .iter()
                .map(|e| PaletteEnvSummary {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    is_active: active_env_id == Some(e.id.as_str()),
                })
                .collect(),
            spaces: self
                .visible_spaces()
                .into_iter()
                .map(|s| PaletteSpaceSummary {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    color: s
                        .color
                        .clone()
                        .unwrap_or_else(|| DEFAULT_SPACE_COLOR.into()),
                    is_active: s.id == self.active_space_id,
                })
                .collect(),
        };
        let query = self.palette_input.read(cx).value();
        build_palette_items(
            self.palette_mode,
            self.palette_scope,
            &snapshot,
            query.as_str(),
        )
    }

    fn confirm_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.current_palette_items(window, cx);
        if let Some(item) = items
            .get(self.palette_selected)
            .or_else(|| items.first())
            .cloned()
        {
            self.execute_palette_action(item.action, window, cx);
        }
    }

    pub fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.restore_focus(window, cx);
        if !matches!(
            action,
            PaletteAction::ManageWorkspaces
                | PaletteAction::OpenHistory
                | PaletteAction::OpenSettings
                | PaletteAction::CheckForUpdates
                | PaletteAction::SetTheme(_)
        ) {
            self.managing_workspaces = false;
        }
        match action {
            PaletteAction::NewBlankTab => self.open_blank_tab(window, cx),
            PaletteAction::NewTabFromTemplate(id) => {
                self.open_template_in_new_tab(&id, window, cx);
            }
            PaletteAction::SwitchTab(id) => self.switch_tab(id, window, cx),
            PaletteAction::SwitchSpace(id) => self.switch_space(id, window, cx),
            PaletteAction::SwitchEnvironment(id) => self.set_active_environment(id, cx),
            PaletteAction::SendRequest => self.send_active_request(cx),
            PaletteAction::UpdateTemplate => self.update_linked_template_from_tab(cx),
            PaletteAction::SaveAsTemplate => self.open_save_as_template_modal(window, cx),
            PaletteAction::CopyAsCurl => self.copy_active_as_curl(cx),
            PaletteAction::ImportCurlFromClipboard => self.import_curl_from_clipboard(window, cx),
            PaletteAction::ToggleRail => self.toggle_rail(cx),
            PaletteAction::ToggleTemplatesPane => self.toggle_templates_pane(cx),
            PaletteAction::ToggleResponsePane => self.toggle_response_pane(cx),
            PaletteAction::ManageEnvironments => self.open_env_modal(window, cx),
            PaletteAction::ImportFile => self.trigger_import_dialog(window, cx),
            PaletteAction::ExportPostmanCollection => {
                self.trigger_export_postman_collection(window, cx)
            }
            PaletteAction::ExportPostmanEnvironment => {
                self.trigger_export_postman_environment(None, window, cx)
            }
            PaletteAction::CreateSpace => self.open_new_space_modal(window, cx),
            PaletteAction::EditSpace => self.open_edit_space_modal(window, cx),
            PaletteAction::ManageWorkspaces => self.open_manage_workspaces(cx),
            PaletteAction::OpenHistory => self.open_history_page(window, cx),
            PaletteAction::OpenSettings => self.open_settings_page(cx),
            PaletteAction::CheckForUpdates => self.check_for_updates_now(cx),
            PaletteAction::SetTheme(pref) => self.set_theme_preference(pref, window, cx),
        }
    }

    // ---- Request History ----

    pub fn open_history_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page = None;
        self.managing_workspaces = false;
        let search_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Filter by URL, method, template…"));
        let _search_sub = cx.subscribe(&search_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let q = entity.read(cx).value().to_string();
                if let Some(page) = this.history_page.as_mut() {
                    page.search_query = q;
                }
                this.refresh_history_entries(cx);
            }
        });
        let entries = self
            .db
            .list_history(
                Some(&self.active_space_id),
                "",
                HistoryStatusFilter::All,
                500,
            )
            .unwrap_or_default();
        let selected_id = entries.first().map(|e| e.id.clone());
        self.history_page = Some(HistoryPageState {
            search_input,
            search_query: String::new(),
            all_spaces: false,
            status_filter: HistoryStatusFilter::All,
            entries,
            selected_id,
            _search_sub,
        });
        cx.notify();
    }

    pub fn close_history_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_page = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    fn refresh_history_entries(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.history_page.as_mut() else {
            return;
        };
        let scope = (!page.all_spaces).then_some(self.active_space_id.as_str());
        let entries = self
            .db
            .list_history(scope, &page.search_query, page.status_filter, 500)
            .unwrap_or_default();
        if !page
            .selected_id
            .as_deref()
            .is_some_and(|id| entries.iter().any(|e| e.id == id))
        {
            page.selected_id = entries.first().map(|e| e.id.clone());
        }
        page.entries = entries;
        cx.notify();
    }

    pub fn set_history_scope(&mut self, all_spaces: bool, cx: &mut Context<Self>) {
        if let Some(page) = self.history_page.as_mut() {
            page.all_spaces = all_spaces;
        }
        self.refresh_history_entries(cx);
    }

    pub fn set_history_filter(&mut self, filter: HistoryStatusFilter, cx: &mut Context<Self>) {
        if let Some(page) = self.history_page.as_mut() {
            page.status_filter = filter;
        }
        self.refresh_history_entries(cx);
    }

    pub fn select_history_entry(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(page) = self.history_page.as_mut() {
            page.selected_id = Some(id);
            cx.notify();
        }
    }

    pub fn delete_history_entry(&mut self, id: String, cx: &mut Context<Self>) {
        let _ = self.db.delete_history_entry(&id);
        self.refresh_history_entries(cx);
    }

    pub fn clear_history_entries(&mut self, cx: &mut Context<Self>) {
        let scope = self
            .history_page
            .as_ref()
            .and_then(|p| (!p.all_spaces).then_some(self.active_space_id.as_str()));
        let _ = self.db.clear_history(scope);
        self.refresh_history_entries(cx);
        self.set_notice("Cleared request history", cx);
    }

    pub fn open_history_entry_in_new_tab(
        &mut self,
        entry: &HistoryEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.persist_active_tab();
        let req_val = entry.request.clone();
        let param_val = entry.param_values.clone();
        let resp_val = entry.response.clone();
        if let Ok(created) = self.db.create_tab(CreateTabInput {
            space_id: self.active_space_id.clone(),
            template_id: entry.template_id.clone(),
            template_name: entry.template_name.clone(),
            request: req_val,
            param_values: param_val,
        }) {
            let new_id = created.id.clone();
            let final_tab = if let Some(resp) = resp_val {
                self.db
                    .update_tab(
                        &new_id,
                        UpdateTabInput {
                            response: Some(Some(resp)),
                            ..Default::default()
                        },
                    )
                    .unwrap_or(created)
            } else {
                created
            };
            self.tabs.push(final_tab);
            self.history_page = None;
            self.select_tab_internal(Some(new_id), window, cx);
            self.set_notice("Opened history entry in new tab", cx);
        }
    }

    // ---- Settings ----

    pub fn open_settings_page(&mut self, cx: &mut Context<Self>) {
        self.history_page = None;
        self.managing_workspaces = false;
        self.settings_page = Some(SettingsPageState::default());
        cx.notify();
    }

    pub fn close_settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn set_theme_preference(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme = pref;
        let _ = self.db.set_app_state("theme", &json!(pref));
        apply_kangpos_theme(pref, Some(window), cx);
        self.sync_all_var_highlights(cx);
        cx.notify();
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        let _ = self.db.set_app_state("animations_enabled", &json!(enabled));
        apply_animation_preference(enabled, cx);
        cx.notify();
    }

    pub fn update_send_options(
        &mut self,
        f: impl FnOnce(&mut SendOptions),
        cx: &mut Context<Self>,
    ) {
        f(&mut self.send_options);
        if let Ok(val) = serde_json::to_value(self.send_options) {
            let _ = self.db.set_app_state("send_options", &val);
        }
        cx.notify();
    }

    // ---- Rendering helpers ----

    #[allow(clippy::too_many_arguments)]
    fn render_left_rail(
        &self,
        overlay: Option<RailPeekRender>,
        active_space: Option<&Space>,
        active_tab: Option<&Tab>,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let space_name = active_space
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Workspace".into());
        let space_initial = workspace_monogram(&space_name);
        let space_icon = workspace_icon_name(active_space.and_then(|s| s.icon.as_deref()));
        let active_env = self.active_environment();
        let env_label = active_env
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "No Environment".to_string());
        let env_dot = if active_env.is_some() {
            palette.success
        } else {
            arc.chrome_text_muted
        };

        let is_macos = cfg!(target_os = "macos");
        let is_linux = cfg!(target_os = "linux");
        let visible_spaces = self.visible_spaces();
        let (footer_start, footer_end) =
            footer_space_window(visible_spaces.len(), self.footer_space_offset);
        let can_page_left = footer_start > 0;
        let can_page_right = footer_end < visible_spaces.len();

        let space_rail_anim = if self.space_switch_gen > 0 {
            let mv = sample_oneshot(
                "space-rail",
                self.space_switch_gen,
                SPACE_SWITCH_MS,
                window,
                cx,
            );
            is_animating(mv.status).then_some((mv.value, self.space_switch_dir))
        } else {
            None
        };

        let pinned_tabs: Vec<&Tab> = self.tabs.iter().filter(|t| t.is_pinned).collect();
        let unpinned_tabs: Vec<&Tab> = self.tabs.iter().filter(|t| !t.is_pinned).collect();

        let entity_scroll = cx.entity().downgrade();
        let entity_hover = cx.entity().downgrade();
        let entity_move = cx.entity().downgrade();
        let entity_out = cx.entity().downgrade();
        let is_overlay = overlay.is_some();

        render_rail_container(
            overlay,
            self.rail_toggle_gen,
            arc,
            window,
            cx,
            move |event, window, cx| {
                let _ = entity_scroll.update(cx, |this, cx| {
                    this.handle_space_swipe_scroll(event, window, cx);
                });
            },
            move |&hovered, _, cx| {
                let _ = entity_hover.update(cx, |this, cx| {
                    this.handle_rail_peek_surface_hover(hovered, cx);
                });
            },
            move |_, _, cx| {
                let _ = entity_move.update(cx, |this, cx| {
                    this.handle_rail_peek_surface_move(cx);
                });
            },
            move |_, _, cx| {
                let _ = entity_out.update(cx, |this, cx| {
                    this.handle_rail_peek_outside_press(cx);
                });
            },
        )
        // Top bar: rail toggle, search/palette, drag spacer
        .child(
            h_flex()
                .h(px(36.0))
                .px(px(10.0))
                .when(is_macos && !is_overlay, |el| el.pl(px(74.0)))
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id("arc-rail-toggle")
                        .size(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(arc.tab_hover_bg))
                        .active(|s| s.bg(arc.dock_active_bg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_rail(cx);
                        }))
                        .child(
                            Icon::new(if is_overlay {
                                IconName::PanelLeftOpen
                            } else {
                                IconName::PanelLeftClose
                            })
                            .size(px(15.0))
                            .text_color(arc.chrome_text_secondary),
                        ),
                )
                .child(
                    div()
                        .id("arc-rail-command-btn")
                        .size(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(arc.tab_hover_bg))
                        .active(|s| s.bg(arc.dock_active_bg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_command_palette(PaletteMode::Commands, window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Search)
                                .size(px(14.0))
                                .text_color(arc.chrome_text_secondary),
                        ),
                )
                .child(
                    div()
                        .id("arc-rail-drag-spacer")
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag)
                        .when(is_macos, |el| {
                            el.on_double_click(|_, window, _| window.titlebar_double_click())
                        })
                        .when(is_linux, |el| {
                            el.on_double_click(|_, window, _| window.zoom_window())
                        }),
                ),
        )
        // Recessed Environment pill + Templates Pane toggle button (Larik's Schema toggle slot!)
        .child(
            div().px(px(10.0)).pb(px(8.0)).pt(px(2.0)).child(
                h_flex()
                    .id("rail-env-selector")
                    .w_full()
                    .h(px(34.0))
                    .pl(px(10.0))
                    .pr(px(6.0))
                    .rounded(px(10.0))
                    .bg(if self.env_dropdown_open {
                        arc.url_bar_hover
                    } else {
                        arc.url_bar_bg
                    })
                    .border_1()
                    .border_color(arc.url_bar_border)
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(arc.url_bar_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.env_dropdown_open = !this.env_dropdown_open;
                        this.workspace_dropdown_open = false;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .size(px(6.5))
                                    .rounded_full()
                                    .bg(env_dot),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(if active_env.is_some() {
                                        arc.chrome_text
                                    } else {
                                        arc.chrome_text_secondary
                                    })
                                    .truncate()
                                    .child(env_label),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .id("rail-templates-toggle")
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .when(self.templates_pane_open, |d| d.bg(arc.dock_active_bg))
                                    .hover(|s| s.bg(arc.tab_hover_bg))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Toggle Templates pane (Ctrl+B)")
                                            .text_xs()
                                            .build(window, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_templates_pane(cx);
                                    }))
                                    .child(Icon::new(IconName::Layers).size(px(13.0)).text_color(
                                        if self.templates_pane_open {
                                            arc.space_accent
                                        } else {
                                            arc.chrome_text_muted
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .w(px(18.0))
                                    .h(px(24.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::ChevronDown)
                                            .size(px(11.5))
                                            .text_color(arc.chrome_text_muted),
                                    ),
                            ),
                    ),
            ),
        )
        // Workspace header row
        .child(
            div().px(px(10.0)).pb(px(4.0)).child(
                h_flex()
                    .id("rail-workspace-switcher")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(8.0))
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .when(self.workspace_dropdown_open, |el| el.bg(arc.tab_hover_bg))
                    .hover(|s| s.bg(arc.tab_hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace_dropdown_open = !this.workspace_dropdown_open;
                        this.env_dropdown_open = false;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                div()
                                    .size(px(18.0))
                                    .flex_shrink_0()
                                    .rounded(px(5.0))
                                    .bg(arc.tab_hover_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(arc.chrome_text_secondary)
                                    .child(match space_icon {
                                        Some(icon) => Icon::new(icon)
                                            .size(px(11.0))
                                            .text_color(arc.chrome_text_secondary)
                                            .into_any_element(),
                                        None => space_initial.into_any_element(),
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(arc.chrome_text_secondary)
                                    .truncate()
                                    .child(space_name),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(4.0))
                            .when(active_space.is_some_and(|s| s.sync_dir.is_some()), |row| {
                                row.child(
                                    Icon::new(IconName::Link)
                                        .size(px(11.0))
                                        .text_color(arc.space_accent),
                                )
                            })
                            .child(
                                Icon::new(IconName::Ellipsis)
                                    .size(px(13.0))
                                    .text_color(arc.chrome_text_muted),
                            ),
                    ),
            ),
        )
        // Pinned open tabs band (if any)
        .when(!pinned_tabs.is_empty(), |col| {
            col.child(
                div()
                    .id("rail-pinned-tabs")
                    .max_h(px(180.0))
                    .overflow_y_scroll()
                    .px(px(10.0))
                    .pb(px(4.0))
                    .child(
                        v_flex()
                            .gap(px(2.0))
                            .children(pinned_tabs.into_iter().map(|tab| {
                                self.render_tab_row(
                                    tab,
                                    active_tab.is_some_and(|a| a.id == tab.id),
                                    arc,
                                    palette,
                                    cx,
                                )
                            })),
                    ),
            )
        })
        // Divider
        .child(
            div()
                .px(px(14.0))
                .py(px(5.0))
                .child(div().w_full().h(px(1.0)).bg(arc.chrome_divider)),
        )
        // New Tab row (Ctrl+T)
        .child(
            h_flex()
                .id("rail-new-tab-row")
                .group("arc-new-tab")
                .h(px(34.0))
                .mx(px(10.0))
                .mb(px(2.0))
                .px(px(10.0))
                .rounded(px(9.0))
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(arc.tab_hover_bg))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_command_palette(PaletteMode::NewTab, window, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Icon::new(IconName::Plus)
                                .size(px(14.0))
                                .text_color(arc.chrome_text_muted),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(arc.chrome_text_secondary)
                                .child("New Tab"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(arc.chrome_text_muted)
                        .opacity(0.0)
                        .group_hover("arc-new-tab", |s| s.opacity(1.0))
                        .child("Ctrl+T"),
                ),
        )
        // Open Tabs list
        .child(
            div()
                .id("rail-tabs-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(10.0))
                .pb(px(8.0))
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .when_some(space_rail_anim, |list, (delta, dir)| {
                            list.left(px(dir * 10.0 * (1.0 - delta)))
                                .opacity(0.3 + 0.7 * delta)
                        })
                        .children(unpinned_tabs.into_iter().map(|tab| {
                            self.render_tab_row(
                                tab,
                                active_tab.is_some_and(|a| a.id == tab.id),
                                arc,
                                palette,
                                cx,
                            )
                        })),
                ),
        )
        // Footer: Settings | Space Chips | History
        .child(
            h_flex()
                .h(px(44.0))
                .px(px(10.0))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("footer-settings-btn")
                        .size(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(arc.tab_hover_bg))
                        .tooltip(|window, cx| {
                            Tooltip::new("Settings (Ctrl+,)")
                                .text_xs()
                                .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings_page(cx);
                        }))
                        .child(
                            Icon::new(IconName::Settings)
                                .size(px(14.0))
                                .text_color(arc.chrome_text_muted),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .gap(px(4.0))
                        .when(can_page_left, |el| {
                            el.child(
                                div()
                                    .id("footer-spaces-prev")
                                    .w(px(18.0))
                                    .h(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(arc.tab_hover_bg))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.footer_space_offset =
                                            this.footer_space_offset.saturating_sub(1);
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(IconName::ChevronLeft)
                                            .size(px(12.0))
                                            .text_color(arc.chrome_text_muted),
                                    ),
                            )
                        })
                        .children(
                            visible_spaces[footer_start..footer_end]
                                .iter()
                                .map(|space| {
                                    let is_active = space.id == self.active_space_id;
                                    let sid = space.id.clone();
                                    let sid_over = space.id.clone();
                                    let sid_drop = space.id.clone();
                                    let dot_color = parse_hex_color(
                                        space.color.as_deref().unwrap_or(DEFAULT_SPACE_COLOR),
                                    );
                                    let initial = workspace_monogram(&space.name);
                                    let custom_icon = workspace_icon_name(space.icon.as_deref());
                                    let fg = if is_active {
                                        arc.chrome_text
                                    } else {
                                        arc.chrome_text_muted
                                    };
                                    let payload = DraggedSpace {
                                        space_id: space.id.clone(),
                                        name: SharedString::from(space.name.clone()),
                                        accent: dot_color,
                                    };

                                    div()
                                        .id(SharedString::from(format!("space-chip-{}", space.id)))
                                        .relative()
                                        .size(px(28.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.5))
                                        .when(is_active, |el| {
                                            el.bg(arc.dock_active_bg)
                                                .border_1()
                                                .border_color(arc.tab_active_border)
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(arc.chrome_text)
                                        })
                                        .when(!is_active, |el| {
                                            el.text_color(arc.chrome_text_muted).hover(|s| {
                                                s.bg(arc.dock_hover_bg).text_color(arc.chrome_text)
                                            })
                                        })
                                        .on_drag(payload, move |dragged, _, _, cx| {
                                            cx.new(|_| DragGhostView {
                                                label: dragged.name.clone(),
                                                accent: dragged.accent,
                                                bg: palette.modal_bg,
                                                border: palette.card_border,
                                                text: palette.text_primary,
                                            })
                                        })
                                        .drag_over::<DraggedSpace>(move |style, dragged, _, _| {
                                            if dragged.space_id != sid_over {
                                                style.border_l_2().border_color(dot_color)
                                            } else {
                                                style
                                            }
                                        })
                                        .on_drop(cx.listener(
                                            move |this, dragged: &DraggedSpace, _, cx| {
                                                this.reorder_space(
                                                    &dragged.space_id,
                                                    &sid_drop,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.switch_space(sid.clone(), window, cx);
                                        }))
                                        .child(match custom_icon {
                                            Some(icon) => Icon::new(icon)
                                                .size(px(13.0))
                                                .text_color(fg)
                                                .into_any_element(),
                                            None => initial.into_any_element(),
                                        })
                                        .child(
                                            div()
                                                .absolute()
                                                .bottom(px(2.0))
                                                .size(px(4.0))
                                                .rounded_full()
                                                .bg(dot_color)
                                                .opacity(if is_active { 1.0 } else { 0.6 }),
                                        )
                                }),
                        )
                        .when(can_page_right, |el| {
                            el.child(
                                div()
                                    .id("footer-spaces-next")
                                    .w(px(18.0))
                                    .h(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(arc.tab_hover_bg))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.footer_space_offset =
                                            this.footer_space_offset.saturating_add(1);
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(IconName::ChevronRight)
                                            .size(px(12.0))
                                            .text_color(arc.chrome_text_muted),
                                    ),
                            )
                        }),
                )
                .child(
                    div()
                        .id("footer-history-btn")
                        .size(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(arc.tab_hover_bg))
                        .tooltip(|window, cx| {
                            Tooltip::new("Request history (Ctrl+H)")
                                .text_xs()
                                .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_history_page(window, cx);
                        }))
                        .child(
                            Icon::new(IconName::Clock)
                                .size(px(14.0))
                                .text_color(arc.chrome_text_muted),
                        ),
                ),
        )
    }

    fn render_tab_row(
        &self,
        tab: &Tab,
        is_active: bool,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mono_font = cx.theme().mono_font_family.clone();
        let spec = if is_active {
            &self.active_request
        } else {
            &RequestSpec::from_value(&tab.request)
        };
        let pv = if is_active {
            self.active_param_values.clone()
        } else {
            param_values_from_value(&tab.param_values)
        };
        let title = tab_title(
            tab.custom_title.as_deref(),
            tab.template_name.as_deref(),
            spec,
            &pv,
        );
        let method = spec.method;
        let m_color = method_color(method, arc.is_dark);
        let is_renaming = self.renaming_tab_id.as_deref() == Some(tab.id.as_str());
        let is_hovered = self.hovered_tab_id.as_deref() == Some(tab.id.as_str());
        let is_sending = self.in_flight_tab_id.as_deref() == Some(tab.id.as_str());

        let tid_click = tab.id.clone();
        let tid_dbl = tab.id.clone();
        let tid_hover = tab.id.clone();
        let tid_close = tab.id.clone();
        let tid_pin = tab.id.clone();
        let tid_over = tab.id.clone();
        let tid_drop = tab.id.clone();
        let space_id_over = self.active_space_id.clone();
        let space_id_drop = self.active_space_id.clone();

        let payload = DraggedTab {
            space_id: self.active_space_id.clone(),
            tab_id: tab.id.clone(),
            label: SharedString::from(title.clone()),
            accent: m_color,
        };

        h_flex()
            .id(SharedString::from(format!("rail-tab-{}", tab.id)))
            .h(px(34.0))
            .px(px(8.0))
            .rounded(px(9.0))
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .cursor_pointer()
            .when(is_active, |el| {
                el.bg(arc.tab_active_bg)
                    .border_1()
                    .border_color(arc.tab_active_border)
            })
            .when(!is_active && is_hovered, |el| el.bg(arc.tab_hover_bg))
            .on_hover(cx.listener(move |this, &hovered, _, cx| {
                let next = if hovered {
                    Some(tid_hover.clone())
                } else if this.hovered_tab_id.as_deref() == Some(tid_hover.as_str()) {
                    None
                } else {
                    return;
                };
                if this.hovered_tab_id != next {
                    this.hovered_tab_id = next;
                    cx.notify();
                }
            }))
            .on_drag(payload, move |dragged, _, _, cx| {
                cx.new(|_| DragGhostView {
                    label: dragged.label.clone(),
                    accent: dragged.accent,
                    bg: palette.modal_bg,
                    border: palette.card_border,
                    text: palette.text_primary,
                })
            })
            .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                if dragged.space_id == space_id_over && dragged.tab_id != tid_over {
                    style.border_t_2().border_color(arc.space_accent)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                if dragged.space_id == space_id_drop {
                    this.reorder_tab(&dragged.tab_id, &tid_drop, cx);
                }
            }))
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        this.start_tab_rename(tid_dbl.clone(), window, cx);
                    } else {
                        this.switch_tab(tid_click.clone(), window, cx);
                    }
                }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.0))
                    .child(if is_sending {
                        Spinner::new().xsmall().into_any_element()
                    } else {
                        div()
                            .w(px(32.0))
                            .flex_shrink_0()
                            .font_family(mono_font)
                            .text_size(px(9.5))
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(m_color)
                            .child(method.short_label())
                            .into_any_element()
                    })
                    .child(if is_renaming {
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                Input::new(&self.rename_tab_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .xsmall(),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(if is_active {
                                gpui_kit::FontWeight::SEMIBOLD
                            } else {
                                gpui_kit::FontWeight::MEDIUM
                            })
                            .text_color(if is_active {
                                arc.chrome_text
                            } else {
                                arc.chrome_text_secondary
                            })
                            .child(title)
                            .into_any_element()
                    }),
            )
            .when(!is_renaming && is_hovered, |row| {
                let is_pinned = tab.is_pinned;
                row.child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("tab-pin-{}", tab.id)))
                                .size(px(20.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(arc.tab_hover_bg))
                                .tooltip(move |window, cx| {
                                    Tooltip::new(if is_pinned { "Unpin tab" } else { "Pin tab" })
                                        .text_xs()
                                        .build(window, cx)
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_tab_pin(&tid_pin, cx);
                                }))
                                .child(
                                    Icon::new(if is_pinned {
                                        IconName::PinOff
                                    } else {
                                        IconName::Pin
                                    })
                                    .size(px(11.0))
                                    .text_color(arc.chrome_text_muted),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("tab-close-{}", tab.id)))
                                .size(px(20.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(arc.tab_hover_bg))
                                .tooltip(|window, cx| {
                                    Tooltip::new("Close tab (Ctrl+W)")
                                        .text_xs()
                                        .build(window, cx)
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(&tid_close, window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(11.0))
                                        .text_color(arc.chrome_text_muted),
                                ),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_templates_drawer(
        &self,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sync = TemplatesPaneSync {
            rows: &self.template_rows,
            rows_gen: self.template_rows_gen,
            total_templates: self.templates_total,
            pinned_count: self.templates_pinned_count,
            matched_templates: self.templates_matched,
            filter_mode: self.templates_filter_mode,
            has_filter: !self.templates_filter_query.trim().is_empty(),
            arc,
            palette,
        };
        if self.templates_pane.read(cx).needs_sync(&sync) {
            self.templates_pane.update(cx, |view, cx| {
                view.sync(sync, cx);
            });
        }
        let cached_style = StyleRefinement::default().size_full();
        animate_drawer_enter(
            div()
                .size_full()
                .child(self.templates_pane.clone().cached(cached_style)),
            "templates-drawer-enter",
            -12.0,
        )
    }

    fn render_main_surface(
        &self,
        active_tab: Option<&Tab>,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = active_tab
            .map(|t| {
                tab_title(
                    t.custom_title.as_deref(),
                    t.template_name.as_deref(),
                    &self.active_request,
                    &self.active_param_values,
                )
            })
            .unwrap_or_else(|| "New request".into());
        let has_template = active_tab.is_some_and(|t| t.template_id.is_some());
        let is_template_dirty = self.is_active_request_dirty(active_tab);
        let just_updated = active_tab
            .is_some_and(|t| self.template_just_updated_tab.as_deref() == Some(t.id.as_str()));
        let template_name = active_tab.and_then(|t| t.template_name.clone());
        let is_sending =
            active_tab.is_some_and(|t| self.in_flight_tab_id.as_deref() == Some(t.id.as_str()));
        let env_vars = self.active_env_vars();
        let has_response = self.active_response.is_some();
        let show_response = has_response && self.response_pane_visible;

        let tab_anim = if self.tab_switch_gen > 0 {
            let mv = sample_oneshot("tab-main", self.tab_switch_gen, TAB_SWITCH_MS, window, cx);
            is_animating(mv.status).then_some(mv.value)
        } else {
            None
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .when_some(tab_anim, |el, delta| {
                el.top(px(3.0 * (1.0 - delta))).opacity(0.65 + 0.35 * delta)
            })
            // Surface toolbar (matches Larik's 42px toolbar)
            .child(
                h_flex()
                    .h(px(42.0))
                    .pl(px(14.0))
                    .pr(px(12.0))
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .truncate()
                                    .child(title),
                            )
                            .when_some(template_name, |row, tname| {
                                row.child(
                                    h_flex()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(arc.space_accent_soft)
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            Icon::new(IconName::Layers)
                                                .size(px(10.5))
                                                .text_color(arc.space_accent),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .text_color(arc.space_accent)
                                                .child(tname),
                                        ),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(6.0))
                            .when(has_template, |row| {
                                if just_updated && !is_template_dirty {
                                    row.child(
                                        h_flex()
                                            .id("toolbar-template-updated")
                                            .h(px(26.0))
                                            .px(px(9.0))
                                            .rounded(px(6.0))
                                            .bg(palette.success.opacity(0.14))
                                            .border_1()
                                            .border_color(palette.success.opacity(0.32))
                                            .items_center()
                                            .gap(px(5.0))
                                            .child(
                                                Icon::new(IconName::CircleCheck)
                                                    .size(px(11.5))
                                                    .text_color(palette.success),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(palette.success)
                                                    .child("Updated"),
                                            ),
                                    )
                                } else if is_template_dirty {
                                    row.child(
                                        h_flex()
                                            .id("toolbar-update-template")
                                            .h(px(26.0))
                                            .px(px(9.0))
                                            .rounded(px(6.0))
                                            .bg(arc.space_accent_soft)
                                            .border_1()
                                            .border_color(arc.space_accent.opacity(0.35))
                                            .hover(|s| s.bg(arc.space_accent.opacity(0.22)))
                                            .items_center()
                                            .gap(px(5.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.update_linked_template_from_tab(cx);
                                            }))
                                            .child(
                                                div()
                                                    .size(px(6.0))
                                                    .rounded_full()
                                                    .bg(arc.space_accent),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(arc.space_accent)
                                                    .child("Update template"),
                                            ),
                                    )
                                } else {
                                    row.child(
                                        h_flex()
                                            .id("toolbar-template-saved")
                                            .h(px(26.0))
                                            .px(px(8.0))
                                            .rounded(px(6.0))
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                Icon::new(IconName::Check)
                                                    .size(px(11.0))
                                                    .text_color(palette.text_muted),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(palette.text_muted)
                                                    .child("Saved"),
                                            ),
                                    )
                                }
                            })
                            .child(
                                h_flex()
                                    .id("toolbar-save-template")
                                    .h(px(26.0))
                                    .px(px(9.0))
                                    .rounded(px(6.0))
                                    .bg(palette.subtle_fill)
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .items_center()
                                    .gap(px(5.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_save_as_template_modal(window, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .size(px(11.5))
                                            .text_color(palette.text_secondary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(palette.text_secondary)
                                            .child("Save as template"),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .id("toolbar-copy-curl")
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .hover(|s| s.bg(palette.subtle_hover))
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_active_as_curl(cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Terminal)
                                            .size(px(12.0))
                                            .text_color(palette.text_secondary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(palette.text_secondary)
                                            .child("cURL"),
                                    ),
                            )
                            .when(has_response, |row| {
                                row.child(
                                    div()
                                        .id("toolbar-toggle-response")
                                        .size(px(26.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .when(show_response, |d| d.bg(arc.space_accent_soft))
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_response_pane(cx);
                                        }))
                                        .child(
                                            Icon::new(if show_response {
                                                IconName::PanelBottomClose
                                            } else {
                                                IconName::PanelBottomOpen
                                            })
                                            .size(px(13.5))
                                            .text_color(if show_response {
                                                arc.space_accent
                                            } else {
                                                palette.text_secondary
                                            }),
                                        ),
                                )
                            }),
                    ),
            )
            // Resizable Request + Response split
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(px(10.0))
                    .child(
                        if let Some(stored) =
                            self.active_response.as_ref().filter(|_| show_response)
                        {
                            v_resizable("request-response-split")
                                .child(resizable_panel().size(px(390.0)).child(
                                    div().size_full().pb(px(5.0)).child(render_request_pane(
                                        &self.active_request,
                                        &self.active_param_values,
                                        &env_vars,
                                        &self.request_editors,
                                        RequestPaneState {
                                            active_section: self.request_section,
                                            active_script_tab: self.script_tab,
                                            method_dropdown_open: self.method_dropdown_open,
                                            inputs_panel_mode: self.inputs_panel_mode,
                                            open_param_dropdown:
                                                self.open_param_dropdown.as_deref(),
                                            open_param_type_picker: self.open_param_type_picker,
                                            revealed_secret_params: &self.revealed_secret_params,
                                            is_sending,
                                        },
                                        arc,
                                        palette,
                                        cx,
                                    )),
                                ))
                                .child(resizable_panel().size(px(320.0)).child(
                                    div().size_full().pt(px(5.0)).child(
                                        render_response_pane(
                                            stored,
                                            &self.response_editor,
                                            self.pdf_viewer.as_ref(),
                                            self.image_viewer.as_ref(),
                                            self.response_tab,
                                            self.response_pretty,
                                            ResponseToolsProps {
                                                body_view_mode: self.response_body_view_mode,
                                                filter_bar_open: self.response_filter_bar_open,
                                                is_json_response:
                                                    self.response_parsed_json.is_some(),
                                                json_path_input: &self.response_json_path_input,
                                                json_path_query: &self.response_json_path_query,
                                                json_path_status:
                                                    self.response_json_path_status.as_deref(),
                                                json_path_error:
                                                    self.response_json_path_error.as_deref(),
                                                search_input: &self.response_search_input,
                                                search_query: &self.response_search_query,
                                                search_match_count:
                                                    self.response_search_match_count,
                                                search_match_index: self.response_search_index,
                                                table: self.response_table.as_ref(),
                                                table_sort_col: self.response_table_sort_col,
                                                table_sort_asc: self.response_table_sort_asc,
                                                previous_response:
                                                    self.active_tab_id.as_deref().and_then(|id| {
                                                        self.previous_responses.get(id)
                                                    }),
                                                diff: self.response_diff_cache.as_ref(),
                                                diff_changes_only: self.diff_changes_only,
                                            },
                                            arc,
                                            palette,
                                            cx,
                                        ),
                                    ),
                                ))
                                .into_any_element()
                        } else {
                            render_request_pane(
                                &self.active_request,
                                &self.active_param_values,
                                &env_vars,
                                &self.request_editors,
                                RequestPaneState {
                                    active_section: self.request_section,
                                    active_script_tab: self.script_tab,
                                    method_dropdown_open: self.method_dropdown_open,
                                    inputs_panel_mode: self.inputs_panel_mode,
                                    open_param_dropdown: self.open_param_dropdown.as_deref(),
                                    open_param_type_picker: self.open_param_type_picker,
                                    revealed_secret_params: &self.revealed_secret_params,
                                    is_sending,
                                },
                                arc,
                                palette,
                                cx,
                            )
                        },
                    ),
            )
    }

    fn render_status_bar(
        &self,
        active_space: Option<&Space>,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let env_name = self
            .active_environment()
            .map(|e| e.name.as_str())
            .unwrap_or("No Environment");
        let space_name = active_space.map(|s| s.name.as_str()).unwrap_or("Workspace");
        let default_left = format!(
            "{space_name} · {env_name} · {} templates",
            self.templates.len()
        );
        let has_hidden_response = self.active_response.is_some() && !self.response_pane_visible;

        h_flex()
            .h(px(28.0))
            .px(px(14.0))
            .bg(transparent_black())
            .border_t_1()
            .border_color(palette.hairline_subtle)
            .items_center()
            .justify_between()
            .gap_3()
            .text_size(px(11.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if self.status_notice.is_some() {
                        palette.text_primary
                    } else {
                        palette.text_secondary
                    })
                    .child(self.status_notice.clone().unwrap_or(default_left)),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_3()
                    .when(has_hidden_response, |row| {
                        row.child(
                            div()
                                .id("status-show-response")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .text_size(px(10.5))
                                .text_color(arc.space_accent)
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.subtle_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_response_pane(cx);
                                }))
                                .child("Show response"),
                        )
                    })
                    .child(
                        h_flex()
                            .id("status-open-command-palette")
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .items_center()
                            .gap(px(4.0))
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(palette.text_muted)
                            .hover(|s| s.bg(palette.subtle_hover).text_color(palette.text_primary))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_command_palette(PaletteMode::Commands, window, cx);
                            }))
                            .child(
                                Icon::new(IconName::Command)
                                    .size(px(10.5))
                                    .text_color(palette.text_muted),
                            )
                            .child("Ctrl+K"),
                    ),
            )
    }

    fn render_workspace_flyout(
        &self,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id("workspace-flyout")
            .absolute()
            .top(px(110.0))
            .left(px(10.0))
            .w(px(236.0))
            .p(px(6.0))
            .rounded(px(12.0))
            .bg(palette.modal_bg)
            .border_1()
            .border_color(palette.card_border)
            .shadow_lg()
            .gap(px(2.0))
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.workspace_dropdown_open = false;
                cx.notify();
            }))
            .children(self.visible_spaces().into_iter().map(|s| {
                let active = s.id == self.active_space_id;
                let sid = s.id.clone();
                let color = parse_hex_color(s.color.as_deref().unwrap_or(DEFAULT_SPACE_COLOR));
                h_flex()
                    .id(SharedString::from(format!("ws-flyout-{}", s.id)))
                    .h(px(32.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .when(active, |d| d.bg(arc.space_accent_soft))
                    .when(!active, |d| d.hover(|st| st.bg(palette.subtle_hover)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_space(sid.clone(), window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().size(px(8.0)).rounded_full().bg(color))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if active {
                                        gpui_kit::FontWeight::SEMIBOLD
                                    } else {
                                        gpui_kit::FontWeight::MEDIUM
                                    })
                                    .text_color(palette.text_primary)
                                    .child(s.name.clone()),
                            ),
                    )
                    .when(active, |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(px(12.0))
                                .text_color(arc.space_accent),
                        )
                    })
            }))
            .child(div().my(px(4.0)).h(px(1.0)).bg(palette.hairline_subtle))
            .child(
                h_flex()
                    .id("ws-flyout-edit")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_edit_space_modal(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Settings)
                            .size(px(12.5))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("Space Settings & Sync…"),
                    ),
            )
            .child(
                h_flex()
                    .id("ws-flyout-manage")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_manage_workspaces(cx);
                    }))
                    .child(
                        Icon::new(IconName::Folder)
                            .size(px(12.5))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("Manage workspaces…"),
                    ),
            )
            .child(
                h_flex()
                    .id("ws-flyout-import")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.workspace_dropdown_open = false;
                        cx.notify();
                        this.trigger_import_dialog(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::FolderOpen)
                            .size(px(12.5))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("Import Postman / OpenAPI…"),
                    ),
            )
            .child(
                h_flex()
                    .id("ws-flyout-export-postman")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.workspace_dropdown_open = false;
                        cx.notify();
                        this.trigger_export_postman_collection(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Download)
                            .size(px(12.5))
                            .text_color(palette.text_secondary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("Export Space to Postman…"),
                    ),
            )
            .child(
                h_flex()
                    .id("ws-flyout-new")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_new_space_modal(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Plus)
                            .size(px(12.5))
                            .text_color(palette.accent),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("New Space…"),
                    ),
            )
            .into_any_element()
    }

    fn render_env_flyout(
        &self,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_env_id = self
            .active_space()
            .and_then(|s| s.active_environment_id.as_deref());

        v_flex()
            .id("env-flyout")
            .absolute()
            .top(px(76.0))
            .left(px(10.0))
            .w(px(236.0))
            .p(px(6.0))
            .rounded(px(12.0))
            .bg(palette.modal_bg)
            .border_1()
            .border_color(palette.card_border)
            .shadow_lg()
            .gap(px(2.0))
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.env_dropdown_open = false;
                cx.notify();
            }))
            .child(
                h_flex()
                    .id("env-flyout-none")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .when(active_env_id.is_none(), |d| d.bg(arc.space_accent_soft))
                    .when(active_env_id.is_some(), |d| {
                        d.hover(|s| s.bg(palette.subtle_hover))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_active_environment(None, cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_secondary)
                            .child("No Environment"),
                    )
                    .when(active_env_id.is_none(), |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(px(12.0))
                                .text_color(arc.space_accent),
                        )
                    }),
            )
            .children(self.environments.iter().map(|env| {
                let active = active_env_id == Some(env.id.as_str());
                let eid = env.id.clone();
                h_flex()
                    .id(SharedString::from(format!("env-flyout-{}", env.id)))
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .when(active, |d| d.bg(arc.space_accent_soft))
                    .when(!active, |d| d.hover(|s| s.bg(palette.subtle_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_active_environment(Some(eid.clone()), cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if active {
                                gpui_kit::FontWeight::SEMIBOLD
                            } else {
                                gpui_kit::FontWeight::MEDIUM
                            })
                            .text_color(palette.text_primary)
                            .truncate()
                            .child(env.name.clone()),
                    )
                    .when(active, |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(px(12.0))
                                .text_color(arc.space_accent),
                        )
                    })
            }))
            .child(div().my(px(4.0)).h(px(1.0)).bg(palette.hairline_subtle))
            .child(
                h_flex()
                    .id("env-flyout-manage")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_env_modal(window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Key)
                            .size(px(12.5))
                            .text_color(palette.accent),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child("Manage Environments…"),
                    ),
            )
            .into_any_element()
    }
}

impl Render for KangPosView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_space = self.active_space().cloned();
        let active_tab = self.active_tab().cloned();
        let space_hex = active_space
            .as_ref()
            .and_then(|s| s.color.as_deref())
            .unwrap_or(DEFAULT_SPACE_COLOR);
        let arc = ArcSpaceTheme::for_window(space_hex, self.theme, window);
        let palette = StudioPalette::for_window(self.theme, window);

        let palette_items = if self.palette_open {
            Some(self.current_palette_items(window, cx))
        } else {
            None
        };

        div()
            .id("kangpos-root")
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.palette_open {
                    match event.keystroke.key.as_str() {
                        "tab" => {
                            this.cycle_palette_scope(event.keystroke.modifiers.shift, window, cx);
                            cx.stop_propagation();
                            return;
                        }
                        "down" | "up" => {
                            let items = this.current_palette_items(window, cx);
                            if !items.is_empty() {
                                let delta = if event.keystroke.key.as_str() == "down" {
                                    1
                                } else {
                                    -1
                                };
                                this.step_palette_selection(delta, items.len(), cx);
                                let child_idx =
                                    child_index_for_palette_item(&items, this.palette_selected);
                                this.palette_scroll.scroll_to_item(child_idx);
                            }
                            cx.stop_propagation();
                            return;
                        }
                        _ => {}
                    }
                }
                if this.var_autocomplete.is_some() {
                    match event.keystroke.key.as_str() {
                        "down" => {
                            if let Some(ac) = this.var_autocomplete.as_mut() {
                                ac.step(1);
                            }
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        "up" => {
                            if let Some(ac) = this.var_autocomplete.as_mut() {
                                ac.step(-1);
                            }
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        "tab" | "enter" => {
                            this.accept_var_autocomplete(window, cx);
                            cx.stop_propagation();
                            return;
                        }
                        "escape" => {
                            this.var_autocomplete = None;
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        _ => {}
                    }
                }
                if event.keystroke.key.as_str() == "tab"
                    && let Some(modal) = this.prompt_modal.as_ref()
                {
                    let target = modal.folder_input.as_ref().unwrap_or(&modal.primary_input);
                    let is_folder_target = modal.folder_input.is_some()
                        || matches!(
                            modal.kind,
                            PromptModalKind::NewFolder | PromptModalKind::RenameFolder { .. }
                        );
                    if is_folder_target && target.read(cx).focus_handle(cx).is_focused(window) {
                        let typed = target.read(cx).value();
                        let matches =
                            filter_folder_suggestions(&modal.existing_folders, typed.as_str());
                        if let Some(first) = matches.into_iter().next() {
                            this.apply_folder_suggestion(first, window, cx);
                            cx.stop_propagation();
                        }
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &OpenNewTabPicker, window, cx| {
                this.open_command_palette(PaletteMode::NewTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.open_command_palette(PaletteMode::Commands, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SendRequestAction, _, cx| {
                if !this.managing_workspaces {
                    this.send_active_request(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SaveOrUpdateTemplate, window, cx| {
                if this.managing_workspaces {
                    return;
                }
                if this.active_tab().is_some_and(|t| t.template_id.is_some()) {
                    this.update_linked_template_from_tab(cx);
                } else {
                    this.open_save_as_template_modal(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, window, cx| {
                if !this.managing_workspaces
                    && let Some(id) = this.active_tab_id.clone()
                {
                    this.close_tab(&id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleTemplatesPane, _, cx| {
                if !this.managing_workspaces {
                    this.toggle_templates_pane(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleLeftRail, _, cx| {
                if !this.managing_workspaces {
                    this.toggle_rail(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettingsAction, _, cx| {
                this.open_settings_page(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenHistoryAction, window, cx| {
                this.open_history_page(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &FocusResponseSearchAction, window, cx| {
                    if !this.managing_workspaces {
                        this.open_response_search_bar(window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &NextTabAction, window, cx| {
                if !this.managing_workspaces
                    && this.tabs.len() > 1
                    && let Some(idx) = this
                        .active_tab_id
                        .as_deref()
                        .and_then(|id| this.tabs.iter().position(|t| t.id == id))
                {
                    let next = this.tabs[(idx + 1) % this.tabs.len()].id.clone();
                    this.switch_tab(next, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrevTabAction, window, cx| {
                if !this.managing_workspaces
                    && this.tabs.len() > 1
                    && let Some(idx) = this
                        .active_tab_id
                        .as_deref()
                        .and_then(|id| this.tabs.iter().position(|t| t.id == id))
                {
                    let prev = this.tabs[(idx + this.tabs.len() - 1) % this.tabs.len()]
                        .id
                        .clone();
                    this.switch_tab(prev, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, window, cx| {
                if this.var_autocomplete.is_some() {
                    this.var_autocomplete = None;
                    cx.notify();
                } else if this.palette_open {
                    this.close_command_palette(window, cx);
                } else if this.import_modal.is_some() {
                    this.close_import_modal(window, cx);
                } else if this.prompt_modal.is_some() {
                    this.close_prompt_modal(window, cx);
                } else if this.space_modal.is_some() {
                    this.close_space_modal(window, cx);
                } else if this.env_modal.is_some() {
                    this.close_env_modal(window, cx);
                } else if this.workspace_dropdown_open || this.env_dropdown_open {
                    this.workspace_dropdown_open = false;
                    this.env_dropdown_open = false;
                    this.restore_focus(window, cx);
                    cx.notify();
                } else if this.open_param_dropdown.is_some() {
                    this.close_param_dropdown(cx);
                } else if this.open_param_type_picker.is_some() {
                    this.close_param_type_picker(cx);
                } else if this.method_dropdown_open {
                    this.close_method_dropdown(cx);
                } else if this.renaming_tab_id.is_some() {
                    this.renaming_tab_id = None;
                    this.restore_focus(window, cx);
                    cx.notify();
                } else if this.managing_workspaces {
                    this.close_manage_workspaces(window, cx);
                } else if this.settings_page.is_some() {
                    this.close_settings_page(window, cx);
                } else if this.history_page.is_some() {
                    this.close_history_page(window, cx);
                } else if this.response_filter_bar_open
                    && (this
                        .response_search_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                        || this
                            .response_json_path_input
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window))
                {
                    this.response_filter_bar_open = false;
                    this.refresh_response_search_matches(false, cx);
                    this.restore_focus(window, cx);
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .bg(arc.frame_bg)
            .text_color(palette.text_primary)
            .flex()
            .flex_row()
            .overflow_hidden()
            .when(self.managing_workspaces, |el| {
                let entity_back = cx.entity().downgrade();
                let content = render_manage_workspaces_page(
                    &self.spaces,
                    &self.active_space_id,
                    &self.workspace_counts,
                    palette,
                    cx,
                )
                .into_any_element();
                el.child(render_subpage_frame(
                    "manage-ws",
                    &self.app_icon,
                    "Workspaces",
                    arc,
                    palette,
                    content,
                    window,
                    cx,
                    move |_, window, cx| {
                        let _ = entity_back.update(cx, |this, cx| {
                            this.close_manage_workspaces(window, cx);
                        });
                    },
                ))
            })
            .when_some(self.settings_page.as_ref(), |el, page| {
                let entity_back = cx.entity().downgrade();
                let content = render_settings_page(
                    page,
                    self.theme,
                    self.animations_enabled,
                    self.check_for_updates,
                    &self.update,
                    self.send_options,
                    self.db.db_path(),
                    arc,
                    palette,
                    window,
                    cx,
                )
                .into_any_element();
                el.child(render_subpage_frame(
                    "settings",
                    &self.app_icon,
                    "Settings",
                    arc,
                    palette,
                    content,
                    window,
                    cx,
                    move |_, window, cx| {
                        let _ = entity_back.update(cx, |this, cx| {
                            this.close_settings_page(window, cx);
                        });
                    },
                ))
            })
            .when_some(self.history_page.as_ref(), |el, page| {
                let space_names: HashMap<String, String> = self
                    .spaces
                    .iter()
                    .map(|s| (s.id.clone(), s.name.clone()))
                    .collect();
                let entity_back = cx.entity().downgrade();
                let content =
                    render_history_page(page, &space_names, arc, palette, cx).into_any_element();
                el.child(render_subpage_frame(
                    "history",
                    &self.app_icon,
                    "Request History",
                    arc,
                    palette,
                    content,
                    window,
                    cx,
                    move |_, window, cx| {
                        let _ = entity_back.update(cx, |this, cx| {
                            this.close_history_page(window, cx);
                        });
                    },
                ))
            })
            .when(
                self.settings_page.is_none()
                    && self.history_page.is_none()
                    && !self.managing_workspaces,
                |el| {
                    let peek_render = if self.can_peek_rail() || self.rail_peek.is_visible() {
                        self.rail_peek
                            .sample_overlay_render(self.rail_open, window, cx)
                    } else {
                        None
                    };
                    let entity_trig_hover = cx.entity().downgrade();
                    let entity_trig_move = cx.entity().downgrade();
                    el.when(self.rail_open, |el| {
                        el.child(self.render_left_rail(
                            None,
                            active_space.as_ref(),
                            active_tab.as_ref(),
                            arc,
                            palette,
                            window,
                            cx,
                        ))
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child({
                                let collapsed_ctx = (!self.rail_open).then(|| {
                                    let name = active_space
                                        .as_ref()
                                        .map(|s| s.name.clone())
                                        .unwrap_or_else(|| "Workspace".into());
                                    let env = self.active_environment().map(|e| e.name.clone());
                                    h_flex()
                                        .id("arc-collapsed-ctx-pill")
                                        .h(px(26.0))
                                        .px(px(10.0))
                                        .ml(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(arc.url_bar_bg)
                                        .border_1()
                                        .border_color(arc.url_bar_border)
                                        .items_center()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(arc.url_bar_hover))
                                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_rail(cx);
                                        }))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .text_color(arc.chrome_text)
                                                .child(name),
                                        )
                                        .when_some(env, |pill, e| {
                                            pill.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(arc.chrome_text_muted)
                                                    .child(format!("/ {e}")),
                                            )
                                        })
                                        .into_any_element()
                                });
                                let entity_toggle_rail = cx.entity().downgrade();
                                let entity_open_palette = cx.entity().downgrade();
                                render_arc_studio_top_chrome(
                                    "KangPos",
                                    self.rail_open,
                                    &self.app_icon,
                                    collapsed_ctx,
                                    arc,
                                    window,
                                    cx,
                                    move |_, _, cx| {
                                        let _ = entity_toggle_rail.update(cx, |this, cx| {
                                            this.toggle_rail(cx);
                                        });
                                    },
                                    move |_, window, cx| {
                                        let _ = entity_open_palette.update(cx, |this, cx| {
                                            this.open_command_palette(
                                                PaletteMode::Commands,
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                            })
                            .child(render_rounded_canvas(
                                self.rail_open,
                                arc,
                                v_flex()
                                    .size_full()
                                    .overflow_hidden()
                                    .child({
                                        let main_surface = self
                                            .render_main_surface(
                                                active_tab.as_ref(),
                                                arc,
                                                palette,
                                                window,
                                                cx,
                                            )
                                            .into_any_element();
                                        let center: AnyElement = if self.templates_pane_open {
                                            let width =
                                                self.templates_pane_width.clamp(240.0, 480.0);
                                            let weak = cx.entity().downgrade();
                                            let drawer = self
                                                .render_templates_drawer(arc, palette, cx)
                                                .into_any_element();
                                            h_resizable("templates-workspace-split")
                                                .on_resize(move |state, _, cx| {
                                                    if let Some(&w) = state.read(cx).sizes().first()
                                                    {
                                                        let next = f32::from(w).clamp(240.0, 480.0);
                                                        let _ = weak.update(cx, |this, _| {
                                                            this.templates_pane_width = next;
                                                            let _ = this.db.set_app_state(
                                                                "templates_pane_width",
                                                                &json!(next),
                                                            );
                                                        });
                                                    }
                                                })
                                                .child(
                                                    resizable_panel()
                                                        .fixed()
                                                        .size(px(width))
                                                        .size_range(px(240.0)..px(480.0))
                                                        .child(drawer),
                                                )
                                                .child(
                                                    resizable_panel()
                                                        .size_range(px(360.0)..Pixels::MAX)
                                                        .child(main_surface),
                                                )
                                                .into_any_element()
                                        } else {
                                            main_surface
                                        };
                                        div()
                                            .flex_1()
                                            .min_h_0()
                                            .w_full()
                                            .overflow_hidden()
                                            .child(center)
                                    })
                                    .child(self.render_status_bar(
                                        active_space.as_ref(),
                                        arc,
                                        palette,
                                        cx,
                                    ))
                                    .into_any_element(),
                            )),
                    )
                    .when(!self.rail_open, |el| {
                        el.child(render_rail_peek_trigger(
                            move |&hovered, _, cx| {
                                let _ = entity_trig_hover.update(cx, |this, cx| {
                                    this.handle_rail_peek_trigger_hover(hovered, cx);
                                });
                            },
                            move |_, _, cx| {
                                let _ = entity_trig_move.update(cx, |this, cx| {
                                    this.handle_rail_peek_trigger_move(cx);
                                });
                            },
                        ))
                    })
                    .when_some(peek_render, |el, peek| {
                        el.child(self.render_left_rail(
                            Some(peek),
                            active_space.as_ref(),
                            active_tab.as_ref(),
                            arc,
                            palette,
                            window,
                            cx,
                        ))
                    })
                    .when(self.workspace_dropdown_open, |el| {
                        el.child(self.render_workspace_flyout(arc, palette, cx))
                    })
                    .when(self.env_dropdown_open, |el| {
                        el.child(self.render_env_flyout(arc, palette, cx))
                    })
                },
            )
            // Root-hoisted overlays & modals
            .when_some(palette_items, |el, items| {
                let sel = self.palette_selected.min(items.len().saturating_sub(1));
                el.child(render_command_palette(
                    self.palette_mode,
                    self.palette_scope,
                    &self.palette_input,
                    &self.palette_scroll,
                    &items,
                    sel,
                    arc,
                    palette,
                    cx,
                ))
            })
            .when_some(self.env_modal.as_ref(), |el, modal| {
                let active_env_id = active_space
                    .as_ref()
                    .and_then(|s| s.active_environment_id.as_deref());
                el.child(render_env_modal(
                    modal,
                    &self.environments,
                    active_env_id,
                    arc,
                    palette,
                    cx,
                ))
            })
            .when_some(self.space_modal.as_ref(), |el, modal| {
                let modal_sync_status = modal
                    .space_id
                    .as_deref()
                    .and_then(|id| self.sync_manager.status(id));
                el.child(render_space_modal(
                    modal,
                    modal_sync_status.as_ref(),
                    arc,
                    palette,
                    cx,
                ))
            })
            .when_some(self.prompt_modal.as_ref(), |el, modal| {
                el.child(render_prompt_modal(modal, arc, palette, cx))
            })
            .when_some(self.import_modal.as_ref(), |el, modal| {
                el.child(render_import_modal(modal, arc, palette, cx))
            })
            .when(self.update.banner_visible(), |el| {
                el.child(render_update_banner(&self.update, palette, cx))
            })
            .when_some(
                self.var_hover_tooltip
                    .as_ref()
                    .filter(|_| self.var_autocomplete.is_none()),
                |el, tooltip| {
                    let env_vars = self.active_env_vars();
                    el.child(render_var_hover_tooltip(
                        tooltip,
                        &self.active_request,
                        &self.active_param_values,
                        &env_vars,
                        window.viewport_size(),
                        arc,
                        palette,
                        cx,
                    ))
                },
            )
            .when_some(self.var_autocomplete.as_ref(), |el, ac| {
                el.child(render_var_autocomplete_popover(
                    ac,
                    window.viewport_size(),
                    arc,
                    palette,
                    cx,
                ))
            })
    }
}

// ---------------------------------------------------------------------------
// Reactive editor construction for the active tab

fn build_query_row_editors(
    query: &[KeyValue],
    window: &mut Window,
    cx: &mut Context<KangPosView>,
) -> (Vec<KvRowInputs>, Vec<Subscription>) {
    let mut query_inputs = Vec::with_capacity(query.len());
    let mut subs = Vec::with_capacity(query.len() * 2);
    for (idx, row) in query.iter().enumerate() {
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("key")
                .default_value(row.key.clone())
        });
        let value = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("value")
                .default_value(row.value.clone())
        });
        subs.push(cx.subscribe_in(
            &key,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(r) = this.active_request.query.get_mut(idx) {
                            r.key = entity.read(cx).value().to_string();
                            this.sync_url_input_from_query(window, cx);
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &value,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(r) = this.active_request.query.get_mut(idx) {
                            r.value = entity.read(cx).value().to_string();
                            this.sync_url_input_from_query(window, cx);
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        query_inputs.push(KvRowInputs { key, value });
    }
    (query_inputs, subs)
}

fn build_request_editors(
    spec: &RequestSpec,
    param_values: &ParamValues,
    revealed_secret_params: &HashSet<String>,
    var_completion_snapshot: Arc<RwLock<VariableCompletionSnapshot>>,
    script_completion_snapshot: Arc<RwLock<ScriptCompletionSnapshot>>,
    window: &mut Window,
    cx: &mut Context<KangPosView>,
) -> (RequestEditors, Vec<Subscription>, Vec<Subscription>) {
    let mut subs = Vec::new();

    let display_url = format_url_with_query(&spec.url, &spec.query);
    let url_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("https://api.example.com/v1/resource or {{baseUrl}}/items/{{id}}")
            .default_value(display_url)
    });
    subs.push(cx.subscribe_in(
        &url_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    let raw = entity.read(cx).value().to_string();
                    if looks_like_curl(&raw)
                        && let Ok(parsed) = parse_curl(&raw)
                    {
                        this.active_request = parsed;
                        this.sync_editors_to_active_tab(window, cx);
                        this.persist_active_tab();
                        this.set_notice("Imported cURL command", cx);
                        return;
                    }
                    this.sync_query_from_url_input(&raw, window, cx);
                    this.sync_single_input_var_tokens(entity, cx);
                    this.refresh_var_autocomplete(entity, window, cx);
                }
                InputEvent::Blur => {
                    this.clear_var_autocomplete_for(entity, cx);
                }
                InputEvent::PressEnter { .. } => {
                    if this.var_autocomplete.is_some() {
                        this.accept_var_autocomplete(window, cx);
                    } else {
                        this.send_active_request(cx);
                    }
                }
                _ => {}
            }
        },
    ));

    let body_lang = match spec.body.body_type {
        BodyType::Json => "json",
        BodyType::Xml => "html",
        _ => "plaintext",
    };
    let body_editor = cx.new(|cx| {
        let mut ed = EditorState::new(window, cx)
            .language(body_lang)
            .placeholder("Request body (supports {{variables}})")
            .default_value(spec.body.raw.clone());
        ed.lsp_mut().completion_provider = Some(Rc::new(KangPosVariableCompletionProvider::new(
            var_completion_snapshot,
        )));
        ed
    });
    let body_var_decorations = body_editor.update(cx, |ed, cx| {
        ed.create_decorations_collection(Vec::new(), cx)
    });
    subs.push(
        cx.subscribe(&body_editor, |this, entity, ev: &InputEvent, cx| {
            if !this.suppress_sync && matches!(ev, InputEvent::Change) {
                this.active_request.body.raw = entity.read(cx).text().to_string();
                this.sync_body_var_decorations(cx);
                this.persist_active_tab();
                cx.notify();
            }
        }),
    );

    let script_before_editor = cx.new(|cx| {
        let mut ed = EditorState::new(window, cx)
            .language("javascript")
            .placeholder("// Before-request script (Postman-compatible pm API)")
            .default_value(spec.scripts.before.clone());
        ed.lsp_mut().completion_provider = Some(Rc::new(KangPosScriptCompletionProvider::new(
            Arc::clone(&script_completion_snapshot),
            ScriptPhase::Before,
        )));
        ed
    });
    subs.push(cx.subscribe(
        &script_before_editor,
        |this, entity, ev: &InputEvent, cx| {
            if !this.suppress_sync && matches!(ev, InputEvent::Change) {
                this.active_request.scripts.before = entity.read(cx).text().to_string();
                this.persist_active_tab();
                cx.notify();
            }
        },
    ));

    let script_after_editor = cx.new(|cx| {
        let mut ed = EditorState::new(window, cx)
            .language("javascript")
            .placeholder("// After-response test script (Postman-compatible pm API)")
            .default_value(spec.scripts.after.clone());
        ed.lsp_mut().completion_provider = Some(Rc::new(KangPosScriptCompletionProvider::new(
            script_completion_snapshot,
            ScriptPhase::After,
        )));
        ed
    });
    subs.push(
        cx.subscribe(&script_after_editor, |this, entity, ev: &InputEvent, cx| {
            if !this.suppress_sync && matches!(ev, InputEvent::Change) {
                this.active_request.scripts.after = entity.read(cx).text().to_string();
                this.persist_active_tab();
                cx.notify();
            }
        }),
    );

    // Query rows (kept in their own subscription list so URL <-> Query sync
    // can rebuild only query rows without touching url_input or other editors)
    let (query_inputs, query_subs) = build_query_row_editors(&spec.query, window, cx);

    // Header rows
    let mut header_inputs = Vec::with_capacity(spec.headers.len());
    for (idx, row) in spec.headers.iter().enumerate() {
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Header-Name")
                .default_value(row.key.clone())
        });
        let value = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("value")
                .default_value(row.value.clone())
        });
        subs.push(cx.subscribe_in(
            &key,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(r) = this.active_request.headers.get_mut(idx) {
                            r.key = entity.read(cx).value().to_string();
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &value,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(r) = this.active_request.headers.get_mut(idx) {
                            r.value = entity.read(cx).value().to_string();
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        header_inputs.push(KvRowInputs { key, value });
    }

    // Form / multipart body fields
    let mut body_field_inputs = Vec::with_capacity(spec.body.fields.len());
    for (idx, field) in spec.body.fields.iter().enumerate() {
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("field")
                .default_value(field.key.clone())
        });
        let value = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(if field.kind == BodyFieldKind::File {
                    "path/to/file"
                } else {
                    "value"
                })
                .default_value(field.value.clone())
        });
        subs.push(cx.subscribe_in(
            &key,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(f) = this.active_request.body.fields.get_mut(idx) {
                            f.key = entity.read(cx).value().to_string();
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &value,
            window,
            move |this, entity, ev: &InputEvent, window, cx| {
                if this.suppress_sync {
                    return;
                }
                match ev {
                    InputEvent::Change => {
                        if let Some(f) = this.active_request.body.fields.get_mut(idx) {
                            f.value = entity.read(cx).value().to_string();
                            this.persist_active_tab();
                        }
                        this.sync_single_input_var_tokens(entity, cx);
                        this.refresh_var_autocomplete(entity, window, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                    _ => {}
                }
            },
        ));
        body_field_inputs.push(KvRowInputs { key, value });
    }

    // Inputs form values
    let mut param_value_inputs = HashMap::new();
    let mut param_textarea_inputs = HashMap::new();
    for p in &spec.params {
        let pname = p.name.clone();
        let eff_type = p.effective_type();
        let current = param_values
            .get(&p.name)
            .cloned()
            .unwrap_or_else(|| p.default.clone());
        let placeholder = p
            .placeholder
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if eff_type == InputType::Date {
                    "YYYY-MM-DD".to_string()
                } else if !p.default.is_empty() {
                    format!("Default: {}", p.default)
                } else if let Some(desc) = p
                    .description
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    desc.to_string()
                } else {
                    format!("Enter {}", p.display_label())
                }
            });

        if eff_type == InputType::Multiline {
            let ta = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .soft_wrap(true)
                    .placeholder(placeholder)
                    .default_value(current)
            });
            let pname_sub = pname.clone();
            subs.push(cx.subscribe(&ta, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync && matches!(ev, InputEvent::Change) {
                    this.active_param_values
                        .insert(pname_sub.clone(), entity.read(cx).value().to_string());
                    this.sync_var_completion_snapshot();
                    this.persist_active_tab();
                    cx.notify();
                }
            }));
            param_textarea_inputs.insert(pname, ta);
        } else {
            let is_masked =
                eff_type == InputType::Secret && !revealed_secret_params.contains(&pname);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(is_masked)
                    .placeholder(placeholder)
                    .default_value(current)
            });
            let pname_sub = pname.clone();
            subs.push(
                cx.subscribe(&input, move |this, entity, ev: &InputEvent, cx| {
                    if !this.suppress_sync && matches!(ev, InputEvent::Change) {
                        this.active_param_values
                            .insert(pname_sub.clone(), entity.read(cx).value().to_string());
                        this.sync_var_completion_snapshot();
                        this.persist_active_tab();
                        cx.notify();
                    }
                }),
            );
            param_value_inputs.insert(pname, input);
        }
    }

    // Param definitions editor
    let mut param_def_inputs = Vec::with_capacity(spec.params.len());
    for (idx, p) in spec.params.iter().enumerate() {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("paramName")
                .default_value(p.name.clone())
        });
        let label = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Friendly label")
                .default_value(p.label.clone().unwrap_or_default())
        });
        let default = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Default value")
                .default_value(p.default.clone())
        });
        let placeholder = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Hint text inside empty input")
                .default_value(p.placeholder.clone().unwrap_or_default())
        });
        let description = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Helper description shown under the label")
                .default_value(p.description.clone().unwrap_or_default())
        });
        let options = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Comma-separated options (e.g. active, pending, archived)")
                .default_value(p.options_slice().join(", "))
        });
        subs.push(
            cx.subscribe(&name, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    let old = param.name.clone();
                    let next = entity.read(cx).value().trim().to_string();
                    param.name = next.clone();
                    if let Some(val) = this.active_param_values.remove(&old) {
                        this.active_param_values.insert(next, val);
                    }
                    this.sync_var_completion_snapshot();
                    this.sync_all_var_highlights(cx);
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&label, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    let trimmed = entity.read(cx).value().trim().to_string();
                    param.label = (!trimmed.is_empty()).then_some(trimmed);
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&default, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    param.default = entity.read(cx).value().to_string();
                    this.sync_var_completion_snapshot();
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&placeholder, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    let trimmed = entity.read(cx).value().trim().to_string();
                    param.placeholder = (!trimmed.is_empty()).then_some(trimmed);
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&description, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    let trimmed = entity.read(cx).value().trim().to_string();
                    param.description = (!trimmed.is_empty()).then_some(trimmed);
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&options, move |this, entity, ev: &InputEvent, cx| {
                if !this.suppress_sync
                    && matches!(ev, InputEvent::Change)
                    && let Some(param) = this.active_request.params.get_mut(idx)
                {
                    param.options = Some(parse_options(entity.read(cx).value().as_str()));
                    this.persist_active_tab();
                    cx.notify();
                }
            }),
        );
        param_def_inputs.push(ParamDefInputs {
            name,
            label,
            default,
            placeholder,
            description,
            options,
        });
    }

    // Auth inputs
    let (bearer, basic_u, basic_p, api_k, api_v) = match &spec.auth {
        AuthSpec::None => (
            String::new(),
            String::new(),
            String::new(),
            "X-API-Key".into(),
            String::new(),
        ),
        AuthSpec::Bearer { token } => (
            token.clone(),
            String::new(),
            String::new(),
            "X-API-Key".into(),
            String::new(),
        ),
        AuthSpec::Basic { username, password } => (
            String::new(),
            username.clone(),
            password.clone(),
            "X-API-Key".into(),
            String::new(),
        ),
        AuthSpec::ApiKey { key, value, .. } => (
            String::new(),
            String::new(),
            String::new(),
            key.clone(),
            value.clone(),
        ),
    };

    let auth_bearer_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("{{token}}")
            .default_value(bearer)
    });
    subs.push(cx.subscribe_in(
        &auth_bearer_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    if let AuthSpec::Bearer { token } = &mut this.active_request.auth {
                        *token = entity.read(cx).value().to_string();
                        this.persist_active_tab();
                    }
                    this.sync_single_input_var_tokens(entity, cx);
                    this.refresh_var_autocomplete(entity, window, cx);
                    cx.notify();
                }
                InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                _ => {}
            }
        },
    ));

    let auth_basic_user_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("{{username}}")
            .default_value(basic_u)
    });
    subs.push(cx.subscribe_in(
        &auth_basic_user_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    if let AuthSpec::Basic { username, .. } = &mut this.active_request.auth {
                        *username = entity.read(cx).value().to_string();
                        this.persist_active_tab();
                    }
                    this.sync_single_input_var_tokens(entity, cx);
                    this.refresh_var_autocomplete(entity, window, cx);
                    cx.notify();
                }
                InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                _ => {}
            }
        },
    ));

    let auth_basic_pass_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("{{password}}")
            .masked(true)
            .default_value(basic_p)
    });
    subs.push(cx.subscribe_in(
        &auth_basic_pass_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    if let AuthSpec::Basic { password, .. } = &mut this.active_request.auth {
                        *password = entity.read(cx).value().to_string();
                        this.persist_active_tab();
                    }
                    this.refresh_var_autocomplete(entity, window, cx);
                    cx.notify();
                }
                InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                _ => {}
            }
        },
    ));

    let auth_apikey_key_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("X-API-Key")
            .default_value(api_k)
    });
    subs.push(cx.subscribe_in(
        &auth_apikey_key_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    if let AuthSpec::ApiKey { key, .. } = &mut this.active_request.auth {
                        *key = entity.read(cx).value().to_string();
                        this.persist_active_tab();
                    }
                    this.sync_single_input_var_tokens(entity, cx);
                    this.refresh_var_autocomplete(entity, window, cx);
                    cx.notify();
                }
                InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                _ => {}
            }
        },
    ));

    let auth_apikey_val_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("{{apiKey}}")
            .default_value(api_v)
    });
    subs.push(cx.subscribe_in(
        &auth_apikey_val_input,
        window,
        |this, entity, ev: &InputEvent, window, cx| {
            if this.suppress_sync {
                return;
            }
            match ev {
                InputEvent::Change => {
                    if let AuthSpec::ApiKey { value, .. } = &mut this.active_request.auth {
                        *value = entity.read(cx).value().to_string();
                        this.persist_active_tab();
                    }
                    this.sync_single_input_var_tokens(entity, cx);
                    this.refresh_var_autocomplete(entity, window, cx);
                    cx.notify();
                }
                InputEvent::Blur => this.clear_var_autocomplete_for(entity, cx),
                _ => {}
            }
        },
    ));

    (
        RequestEditors {
            url_input,
            body_editor,
            body_var_decorations,
            script_before_editor,
            script_after_editor,
            query_inputs,
            header_inputs,
            body_field_inputs,
            param_value_inputs,
            param_textarea_inputs,
            param_def_inputs,
            auth_bearer_input,
            auth_basic_user_input,
            auth_basic_pass_input,
            auth_apikey_key_input,
            auth_apikey_val_input,
        },
        subs,
        query_subs,
    )
}

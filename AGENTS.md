# KangPos — agent guide

Template-first API client built in pure Rust with GPUI (`gpui-kit`), matching the layout,
Arc-style Mica shell, and visual language of Larik SQL Studio (`C:\dev\larik-sql-studio`).

Read `docs/DESIGN.md` first. The rules that matter most:

1. A tab is a **copy** of its template; it never edits the template except through
   "Update template" (`Ctrl+S`) / "Save as template".
2. A tab is a **snapshot**; template edits never reach existing tabs.
3. `{{name}}` is a tab param if declared in `request.params`, otherwise an environment variable
   (or a Postman dynamic variable like `{{$guid}}`).
4. **Pinned & template requests live in the schema pane** (`TemplatesPaneView`), docked as a
   resizable drawer on the left side of the rounded workspace canvas — mirroring Larik's Schema Explorer.

## Layout

- `crates/kangpos-core/src/storage.rs` — SQLite (spaces, environments, templates, template_folders,
  tabs, app_state). Compatible with existing `%APPDATA%\kangpos\KangPos\data\kangpos.db` files.
- `crates/kangpos-core/src/variables.rs`, `request.rs` — `{{var}}` resolution, auth, bodies,
  cURL export, tab titles. Pure and unit-tested.
- `crates/kangpos-core/src/http.rs` — reqwest + rustls (including native OS cert roots), cancel by id.
- `crates/kangpos-core/src/importers/` — Postman collection/environment and OpenAPI 3 / Swagger 2
  (JSON/YAML) importers. Unsupported items are reported in `warnings`, never silently dropped.
- `crates/kangpos-core/src/sync.rs` — optional YAML folder sync + `notify` watcher.
- `crates/kangpos-mcp/` — standalone stdio MCP JSON-RPC 2.0 server binary (`kangpos-mcp`) with zero GPUI dependencies, read-only mode, secret masking/redaction, YAML sync, and request execution.
- `crates/kangpos-ui/src/` — GPUI app (`gpui-kit 0.10.0`):
  - `theme.rs` — `ArcSpaceTheme`, `StudioPalette`, syntax highlight themes, HTTP method colors.
  - `window_title_bar.rs` — Win32 hit-tested Arc top chrome & window controls.
  - `templates_pane.rs` — Schema-pane equivalent holding **Pinned Requests** & nested template folders.
  - `request_pane.rs`, `response_pane.rs` — Request editor (Method/URL, Inputs form, Query/Headers/Body/Auth/Inputs/Scripts) & Response viewer.
  - `command_palette.rs`, `modals.rs`, `settings_page.rs`, `studio.rs` — Command Palette / Template Picker, Environments & Space/Sync modals, Settings page, and main `KangPosView`.

## Checks before committing

```bash
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

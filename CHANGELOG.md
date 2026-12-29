# Changelog

All notable user-facing changes to KangPos are documented in this file.

## [0.4.4] - 2026-12-29

This release adds Postman Collection & Environment export, inline `{{variable}}` and URL syntax highlighting, Larik-style Command Palette scope filters, full environment management in `kangpos-mcp`, and several sidebar and response-viewer polish improvements.

### Added
- **Export to Postman (Collections v2.1 & Environments)** — Export any space's templates and nested folders as a Postman Collection v2.1 JSON file from the Templates pane header, workspace dropdown, or Command Palette (`Ctrl+K` → **Export Space to Postman Collection…**), and export environments as Postman Environment JSON from the Environment modal or `Ctrl+K` with secret values omitted by default.
- **Inline Variable & URL Syntax Highlighting** — `{{variable}}` placeholders now render as color-coded inline pills across the URL bar, Query params, Headers, Form/Multipart body fields, Auth inputs, and non-secret Environment values (space accent for template inputs, blue for environment variables, purple for dynamic variables, red for unresolved names) with hover tooltips displaying resolved values (secrets masked). The Request Body code editor also highlights `{{vars}}` on top of JSON/XML syntax highlighting, and the resolved URL preview bar colors scheme, host, path, query pairs, and unresolved placeholders.
- **Command Palette Scope Filters & Prefix Shortcuts** — Filter `Ctrl+K` / `Ctrl+T` results with clickable scope pills (`All`, `/ Templates`, `@ Environments`, `> Commands`, `# Tabs & Spaces`), leading prefix shortcuts (`/`, `@`, `>`, `#`), or `Tab` / `Shift+Tab` cycling, with live item counts and automatic list scrolling.
- **MCP Environment Lifecycle & Postman Export Tools (`kangpos-mcp`)** — Expanded `kangpos-mcp` from 20 to 25 tools by adding `create_environment`, `update_environment`, `delete_environment`, `set_active_environment`, and read-only `export_postman` (collection or environment JSON with secrets omitted), keeping YAML folder sync updated automatically.

### Changed
- **Hover Tooltips on Icon Buttons** — Added descriptive tooltips across Templates pane header actions, filter clear button, folder/template row actions, tab pin/close controls, and sidebar rail buttons (**Templates**, **Settings**, **Request history**).
- **Full-Width Sidebar Tab Titles** — Tab pin and close buttons in the left sidebar now mount only on hover instead of permanently reserving space, letting tab titles span the full row width when not hovered.

### Fixed
- **Templates Filter Clear & Variable Autocomplete Sync** — Clicking the `×` clear button in the Templates filter bar now immediately resets the filter and refreshes the list without needing another keystroke; accepting a `{{variable}}` autocomplete suggestion also immediately syncs and persists the active request.
- **Response Search Focus & Read-Only Viewer** — Prevented Find in Response (`Ctrl+F`) from unexpectedly stealing focus and ensured the response viewer remains strictly read-only.

**Full Changelog**: https://github.com/dwifuady/kangpos/compare/v0.4.3...v0.4.4

## [0.4.3] - 2026-12-23

This release adds a dedicated **Workspaces** management page matching Larik SQL Studio, making it easy to organize, reorder, and hide or show spaces from one place.

### Added
- **Manage Workspaces Page** — Open **Workspaces** from the workspace dropdown menu (**Manage workspaces…**) or the Command Palette (`Ctrl+K` → **Manage Workspaces**) to view all spaces with their template and environment counts, folder sync path, and `OPEN` / `HIDDEN` status badges; press `Esc` or use the back button to return.
- **Drag-and-Drop & Arrow Reordering** — Reorder spaces by dragging rows or clicking the up/down chevron buttons; the updated order applies immediately across the workspace switcher and sidebar footer while preserving the position of hidden spaces.
- **Show & Hide Spaces** — Toggle visibility per space with **Hide** / **Show** (persisted in SQLite). Hidden spaces stay out of the sidebar footer, workspace dropdown, space-swipe cycling, and Command Palette; hiding the currently open space keeps it open until you switch away.

### Changed
- **Per-Space Settings & Sync Editing** — Clicking **Edit** on any space in **Manage Workspaces** now opens Space Settings, Folder Sync link/unlink/reload, and confirmed deletion for that specific space even when it is not currently active.

**Full Changelog**: https://github.com/dwifuady/kangpos/compare/v0.4.2...v0.4.3

## [0.4.2] - 2026-12-21

This release expands Postman script compatibility with `pm.sendRequest()` and a full `pm.request.url` object API, adds one-click toggles to bypass scripts without deleting them, and introduces context-aware autocomplete inside the script editors.

### Added
- **`pm.sendRequest()` Subrequests** — Execute HTTP calls directly from before-request and after-response scripts (e.g., fetching and caching auth JWTs) using either Postman `(err, res)` callbacks or `await`, supporting `raw`, `urlencoded`, `formdata`, and `graphql` bodies, headers/auth, console logging, cancellation, and a 20-request safety limit (#9).
- **Enable / Disable Script Execution Toggles** — Temporarily skip scripts without removing their code using the **Scripts** / **Scripts off** button next to **Send** or the per-script **Enabled / Disabled** pill inside the **Scripts** toolbar; disabled states persist with tabs, templates, and folder sync and are respected by `kangpos-mcp` (#9).
- **Script Editor Autocomplete** — Context-aware suggestions in both Before Request and After Response editors for the `pm.*` / `console.*` / `postman.*` APIs, active inputs and environment variables (with masked secrets, including local helper aliases like `v('...')` / `save('...')`), request/response headers, query keys, and live JSON response properties and nested paths from the last response (#9).
- **Additional Postman Script Helpers** — Added `pm.environment.name`, `pm.info` (`eventName`, `requestName`, `iteration`, `iterationCount`), `btoa`/`atob`, `pm.request.addHeader()`/`removeHeader()`, `res.reason()`, and `async` `pm.test()` support (#9).

### Fixed
- **Postman `pm.request.url` Compatibility** — Upgraded `pm.request.url` from a plain string to a Postman-compatible `Url` object (`getPath()`, `getPathWithQuery()`, `getHost()`, `getQueryString()`, `getRemote()`, `update()`, `addQueryParams()`, `removeQueryParams()`, `query`, `protocol`, `host`, `port`, `path`, `hash`, `toString()`) for both full URLs and template-prefixed URLs like `{{baseUrl}}/api/v1/auth/token`, resolving `TypeError: not a callable function` errors in imported Postman scripts (#9).

**Full Changelog**: https://github.com/dwifuady/kangpos/compare/v0.4.1...v0.4.2

## [0.4.1] - 2026-12-20

This release brings Postman-compatible request scripting, cURL paste import, response inspection tools, per-space request history, a standalone MCP server (`kangpos-mcp`), and shell parity with Larik SQL Studio.

### Added
- **Before & After Request Scripts** — Embedded pure-Rust `pm` JavaScript engine (`boa_engine`) supporting `pm.test()` assertions, `pm.environment.set()`, loop/recursion safeguards, and dedicated **Tests** and **Console** tabs in the response pane (#6).
- **MCP Server (`kangpos-mcp`)** — Standalone stdio JSON-RPC 2.0 server exposing 20 tools for inspecting, authoring, organizing, importing, and executing requests from AI coding agents, complete with `--read-only` mode, secret redaction, live UI refresh, and one-click JSON config copy in **Settings → MCP Server** (#6).
- **Response Power Tools** — Filter JSON responses with JSONPath expressions (`$.data[*].name`, wildcards, slices, recursive descent), search inside response bodies (`Ctrl+F`), view JSON data in a sortable **JSON → Table** view, and compare consecutive runs with **Response Diff** including status, timing, and size deltas (#6).
- **Request History (`Ctrl+H`)** — Per-space searchable, status-filterable request log with a dedicated History page and one-click reopen/replay (#6).
- **Paste cURL Import** — Paste `curl` commands directly into the URL bar or Command Palette (`Ctrl+K`) to populate a request automatically (#6).
- **Space Swipe & Collapsed-Rail Hover-Peek** — Switch between Spaces with horizontal swipe gestures and peek at the collapsed left sidebar on hover, matching Larik SQL Studio (#7).

### Changed
- **Sidebar Footer & Workspace Menu** — Moved the **History** button to the right side of the sidebar footer (`Settings | Space Chips | History`) and moved **Import Postman / OpenAPI…** from the footer into the workspace dropdown menu between **Space Settings & Sync…** and **New Space…** (#8).

### Packaging & Internals
- **Bundled `kangpos-mcp.exe`** — Both the Windows Inno Setup installer and portable ZIP archive now ship `kangpos-mcp.exe` alongside `kangpos.exe` (#6).
- **Shared `studio-shell` Migration** — Migrated the Arc-style GPUI shell, Win32 Mica title bar, theme/palette system, motion helpers, command palette shell, auto-updater, image/PDF previewers, and MCP stdio framing to `dwifuady/studio-shell` (`v0.1.0`), removing ~4.4k lines of duplicated code (#7).

**Full Changelog**: https://github.com/dwifuady/kangpos/compare/v0.4.0...v0.4.1

## [0.4.0] - 2026-12-19

Rewrote KangPos as a pure Rust desktop application built with GPUI (`gpui-kit`) featuring the Arc-style Windows 11 Mica shell, typed inputs, nested template folders, SQLite compatibility with earlier versions, and auto-updates (#5).

**Full Changelog**: https://github.com/dwifuady/kangpos/compare/v0.3.1...v0.4.0

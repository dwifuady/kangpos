# KangPos

**An opinionated, native, local-first API client** built in pure Rust with GPUI (`gpui-kit`), sharing the Arc-style Windows 11 Mica shell and spatial workflow of **Larik SQL Studio**.

*"Kang Pos"* is Indonesian slang for the postman.

---

## Why KangPos is opinionated

Most API clients try to be an everything-IDE and end up slow, cluttered, and gated behind cloud accounts. KangPos takes a few deliberate stances instead:

1. **Templates are blueprints; tabs are disposable snapshots.**
   Opening a template creates an isolated copy in a tab (`Ctrl+T`). Tweaking URLs, bodies, or inputs in a tab *never* silently mutates your saved collection — templates only change when you explicitly hit **Update template** (`Ctrl+S`) or **Save as template**.
2. **Typed Inputs & Form Focus over raw JSON editing.**
   Declare inputs once (`text`, `number`, `boolean`, `radio`, `select`, `date`, `multiline`, `secret`) and reference them anywhere as `{{name}}`. Toggle **Form focus** to collapse raw headers/body into a clean mini-tool for repetitive endpoints — without losing instant access to the full HTTP editor.
3. **Agent-native via MCP.**
   Ships with a standalone `kangpos-mcp` stdio server so AI coding agents (Claude, Codex, Cursor, T3 Code) can read your codebase, author typed templates, reorganize messy folders, and execute requests with secret masking — while the desktop app refreshes live.
4. **Native, local-first, zero sign-in.**
   Pure Rust + GPUI, SQLite on disk, optional Git-friendly YAML folder sync, and no Electron or cloud lock-in.

---

## Highlights

- **Spaces & Arc Shell** — Organize work into color-tinted Spaces, each with its own templates, environments, history, and open tabs.
- **Templates & Pinned Requests Drawer (`Ctrl+B`)** — Pinned requests at the top and a searchable, filterable, drag-and-drop nested folder tree underneath.
- **Variables, Autocomplete & Resolved URL Preview** — Type `{{` anywhere for live autocomplete across declared inputs, active environment variables, and dynamic generators (`{{$guid}}`, `{{$timestamp}}`, etc.), with color-coded chips and a live masked URL preview.
- **Typed Inputs & Schema Tab** — 8 typed controls (`Text`, `Number`, `Boolean` switch, `Radio` chips, `Select` dropdown, `Date` with Today shortcut, `Multiline`, `Secret` with reveal toggle), collapsible/focused form modes, and one-click promotion of undeclared `{{vars}}` into inputs.
- **Before & After Scripts** — Pure-Rust Postman-compatible `pm` JavaScript engine (`boa_engine`) with `pm.test()`, assertions, `pm.environment.set()`, plus dedicated **Tests** and **Console** response tabs.
- **Response Power Tools** — JSONPath filtering (`$.data[*].name`), in-response search (`Ctrl+F`), sortable **JSON → Table** view, **Response Diff** (previous vs. current with status/timing/size deltas), and built-in **PDF** and **Image** response viewers.
- **Request History (`Ctrl+H`)** — Searchable, status-filterable run log per Space with one-click reopen/replay.
- **Import, Export & Paste cURL** — Paste any `curl` command directly into the URL bar (or via `Ctrl+K`), import Postman Collections (v2.0/v2.1), Postman Environments, and OpenAPI 3.x / Swagger 2.0 (JSON/YAML) with automatic typed-input inference, and export Spaces or Environments to Postman JSON.
- **Folder Sync** — Optionally mirror a Space's templates and environments to clean, Git-friendly YAML files with live file watching.
- **MCP Server (`kangpos-mcp`)** — 25 tools for inspecting, authoring, managing environments, restructuring, importing/exporting, and running requests over stdio, with `--read-only` mode, secret redaction, live UI refresh, and one-click JSON config copy in **Settings → MCP Server**.

---

## MCP Quick Setup

Configure any MCP client (Claude Code, Cursor, Codex, T3 Code) or copy the ready-to-paste snippet directly from **Settings → MCP Server** inside KangPos:

```json
{
  "mcpServers": {
    "kangpos": {
      "command": "kangpos-mcp"
    }
  }
}
```

Pass `"args": ["--read-only"]` to restrict the server to read-only inspection tools.

---

## Development

```bash
# Run the desktop app
cargo run -p kangpos-ui

# Run the MCP stdio server
cargo run -p kangpos-mcp

# Format, lint, and test the workspace
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

---

## Shortcuts

| Keys | Action |
|---|---|
| `Ctrl+T` / `Ctrl+N` | New request (template picker) |
| `Ctrl+K` | Command palette |
| `Ctrl+Enter` | Send request |
| `Ctrl+S` | Update linked template (or save as new template) |
| `Ctrl+W` | Close active tab |
| `Ctrl+B` | Toggle Templates & Pinned Requests pane |
| `Ctrl+H` | Toggle Request History |
| `Ctrl+F` | Search inside response body |
| `Ctrl+\` | Toggle left sidebar |
| `Ctrl+,` | Settings |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Esc` | Dismiss active modal, palette, or menu |

---

## Data

SQLite database stored at `%APPDATA%\kangpos\KangPos\data\kangpos.db` (compatible with earlier Tauri versions of KangPos).

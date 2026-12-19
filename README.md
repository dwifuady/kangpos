# KangPos

A template-first API client built in pure Rust with GPUI (`gpui-kit`), sharing the Arc-style
Windows 11 Mica shell and design language of [Larik SQL Studio](C:/dev/larik-sql-studio).
"Kang Pos" is Indonesian slang for the postman.

- **Spaces** hold your templates, environments, and open request tabs, each with its own Arc tint color and icon.
- **Templates & Pinned Requests pane** (in Larik's Schema Pane slot, toggle with `Ctrl+B`) shows your
  **Pinned Requests** at the top and a searchable, filterable nested folder tree of templates underneath.
- **New tab = pick a template** (`Ctrl+T`). Each tab is an independent snapshot you fill in, so you can
  open many copies of the same template with different inputs.
- **Inputs** (`{{id}}`) declared on a template appear as a form at the top of the tab; any other `{{var}}`
  comes from the active **environment** or dynamic generators (`{{$guid}}`, `{{$timestamp}}`, etc.).
- **Import** Postman collections (v2.0/v2.1), Postman environments, and OpenAPI 3.x / Swagger 2.0 (JSON or YAML).
- **Folder Sync** optionally mirrors a space's templates and environments to git-friendly YAML files with live file watching.

## Run

```bash
cargo run -p kangpos-ui
```

## Test & Lint

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

## Shortcuts

| Keys | Action |
|---|---|
| `Ctrl+T` / `Ctrl+N` | New request (template picker) |
| `Ctrl+K` | Command palette |
| `Ctrl+Enter` | Send request |
| `Ctrl+S` | Update linked template (or save as new template) |
| `Ctrl+W` | Close active tab |
| `Ctrl+B` | Toggle Templates & Pinned Requests pane |
| `Ctrl+\` | Toggle left sidebar |
| `Ctrl+,` | Settings |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Esc` | Dismiss active modal, palette, or menu |

## Data

SQLite at `%APPDATA%\kangpos\KangPos\data\kangpos.db` (compatible with earlier Tauri versions of KangPos).

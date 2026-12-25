# Roadmap & Development Status — Forja ADE

This document tracks the phase-by-phase progress of **Forja ADE** (*Agentic Development Environment*).

## Phase Summary

| Phase | Main Scope | Status |
| :--- | :--- | :--- |
| **Phase 1** | Workspace core, SQLite storage, Tiling Grid, PTY, `mprocs`, and Miller Columns | Completed |
| **Phase 2** | Agents, planner Chat, Code Editor (`tree-sitter`), Markdown, Diff, UX, and i18n | Completed |
| **Phase 3** | MCP server/bridge, REST/HTTP client, Chromium CDP panel, and visual Git client | Completed |
| **Phase 4** | Docker manager, SQLite client, iOS/Android mobile simulators, and Media/PDF viewer | Completed |
| **Phase 5** | Command Palette, Quick Open, file explorer/terminal improvements, packaging, and polish | In Progress |
| **Phase 6** | CI/CD pipelines in `.github/workflows/`, automated builds, and releases | Pending |

---

## Phase 1 — Completed

- 6-crate Cargo workspace (`forja-core`, `forja-storage`, `forja-agents`, `forja-tools`, `forja-mcp`, `forja-ui`), `.forja/workspace.json` + `.forja/workspace.local.json` configuration, dynamic port allocator, and `git worktrees` management (`forja-core`).
- Cross-platform SQLite persistence using `directories` and `sqlx` migrations (`forja-storage`).
- Persistent *Tiling Grid* UI with per-cell tabs and detachable windows (`forja-ui`).
- Native PTY terminal (`portable-pty`) and `mprocs`-style process orchestrator (`forja-tools`).
- Miller Columns file browser with horizontal scrolling, auto-scroll, and Drag & Drop to Terminal, cells, and Chat.

## Phase 2 — Completed

- **Part 2.1:** Permissions/sandboxing engine (`PermissionEvaluator`), `AgentProvider`, `CliAgentAdapter`, `OrchestratorDispatcher`, and persistence for chat sessions/messages.
- **Part 2.2:** Interactive **Agentic Chat & Planner** UI (`PlanFirst`/`Direct`, provider selector, live streaming, permission approval cards, and session branching).
- **Part 2.3:** **Sublime Text-style code editor** (`tree-sitter`, line numbers, interactive minimap, *Go to Line* `Cmd/Ctrl+G`, *Find & Replace* `Cmd/Ctrl+F`, and explicit save `Cmd/Ctrl+S`).
- **Part 2.4:** **StackEdit-style Markdown editor/reader** (formatting toolbar, `Raw` / `Split` / `Preview` modes, *scroll sync*) and **visual diff viewer** (*Inline* and *Side-by-Side*).
- **UX & Internationalization Polish:** native system menus (`Forja ADE` / `Window` with `System`/`Light`/`Dark` appearance selector and automatic OS theme detection / `Tools`), automatic English/Spanish localization (`i18n` with `sys-locale`), intra-grid and cross-window tab reordering and dragging, resizable dividers, and `Cmd/Ctrl+W` / `Cmd/Ctrl+Q` shortcuts.

## Phase 3 — Completed

- **Part 3.1:** Built-in MCP server (`forja-mcp`) with JSON-RPC 2.0 protocol, session-token-authenticated loopback TCP IPC server embedded in `forja-ui`, and `forja-mcp-bridge` binary (`stdio` <-> IPC or standalone mode).
- **Part 3.2:** **Native REST/HTTP Client** (`forja-tools/rest` + `forja-ui/rest`), SQLite persistence for saved requests (`rest_requests`) and appearance preferences (`app_settings`), plus the `http_request` MCP tool.
- **Part 3.3:** **Chromium CDP control / network / console panel** (`forja-tools/cdp` + `forja-ui/cdp`) with browser detection/launch, live CDP WebSocket (`Page`, `Runtime`, `Network`, `Log`), JS evaluator, and MCP tools (`cdp_status`, `cdp_console_logs`, `cdp_network_requests`).
- **Part 3.4:** **3-pane visual Git client with Squash & Merge** (`forja-tools/git` + `forja-ui/git`), staging/unstaging, unified diff, branch checkout, commit, and MCP tools (`git_status`, `git_diff`), plus persisted window position/size/display and automatic pruning of empty detached windows.

## Phase 4 — Completed

- **Part 4.1:** **Docker container and image manager** (`forja-tools/docker` + `forja-ui/docker`) with container/image listing, `start`/`stop`/`restart` actions, log viewer, and MCP tools (`docker_list`, `docker_logs`).
- **Part 4.2:** **SQLite + PostgreSQL database client** (`forja-tools/database` + `forja-ui/database`): connections persisted in `workspace.json` (`databases`) with color and autoconnect, multiple simultaneous connections per tool instance (independent per tab via `instance_id`) sharing pooled connections (`DbPoolManager`), explorer tree (connection → database → table; PostgreSQL lists server databases when the URI has none), persisted per-table result tabs (double-click opens/focuses, `Cmd+W` closes active table tab first, drag-and-drop reordering within and across grids/windows), collapsible Postico 2-style **Filters** and **SQL Query** icon tabs (hidden by default, two-way sync, type-aware operators and inputs, Reset button, `Cmd+R`/`Ctrl+R` execution), scrollable results grid with sortable headers, column header context menu (Copy name, Order ASC/DESC, Add filter, Hide/Unhide columns), inline row insertion (`(+) Add`), double-click row editing with type-aware controls (Boolean checkbox, Numeric steppers, DatePicker, TimePicker, UUID generator), row delete context menu, table context menu (Edit/`ALTER`, Empty/`DELETE`, Truncate, Drop), "Add/Edit table" modal (type/default selects, `+` constraints, schema select), read-only mode by default (opt-in write), and read-only MCP tools (`db_list_tables`, `db_query`).
- **Part 4.3:** **Mobile simulators/emulators panel (iOS & Android)** (`forja-tools/mobile` + `forja-ui/mobile`): detection of `xcrun simctl` simulators and `adb`/`emulator` AVDs/devices, boot/shutdown, screenshot capture, log viewer, and MCP tools (`mobile_list_devices`, `mobile_logs`).
- **Part 4.4:** **Native Media/PDF viewer** (`forja-tools/media` + `forja-ui/media`): image preview (`png`, `jpg`, `webp`, `svg`, `gif`, `bmp`) and paginated PDF rendering (`pdftoppm` / `sips`), zoom controls, and direct opening from Miller Columns.

## Phase 5 — In Progress

- **Part 5.1 (Completed):** **Command Palette (`Cmd/Ctrl+K`) and File Quick Open (`Cmd/Ctrl+P`)** (`forja-tools/files` + `forja-ui/palette`) with relevance-ranked *fuzzy* search, direct execution of tools/themes/layouts, and instant opening in the active grid.
- **TODO Tool (Completed):** Two-panel native **TODO** manager (`ToolTab::Todo`, singleton) persisted in SQLite (`0007_todo_topics_and_tasks.sql` via `forja-storage`), featuring a left topic sidebar with per-topic progress percentages/bars and task previews, and a right task list with circular completion checkboxes, inline topic/task creation, renaming, and deletion.
- **Recent UI, Terminal & Explorer Improvements:** file explorer view modes (`FileManagerViewMode`), per-tab terminal working directory (`cwd`), and styled ANSI terminal view (`StyledTerminalView`).
- **Pending — Parts 5.2–5.3:** Cross-platform packaging/distribution and final polish (MySQL remains a future extension for the database client).

## Phase 6 — Pending

- Implementation of CI/CD pipelines in `.github/workflows/` (under the deferred CI/CD policy during Phases 1 through 5).
- Automated cross-platform builds and release publishing.

# AGENTS.md — Agent Guide for Forja ADE

## Workflow & Branches

- **Active development branch:** `develop`.
- **Deferred CI/CD Policy:** `.github/workflows/` remains empty during Phases 1 through 5; GitHub Actions pipelines are implemented exclusively in Phase 6.
- **Living documentation:** In every commit that closes a milestone or item, update `ROADMAP.md` with the development status, `README.md` with overview/requirements/commands when applicable, and `AGENTS.md` with the current state of crates, modules, and conventions. `README.md`, `ROADMAP.md`, and `AGENTS.md` must always be written in English.

## Crate Structure

- `crates/forja-core`: Domain models with no UI dependencies (`layout`, `i18n`, `config`, `ports`, `worktree`, `permissions`, `error`).
- `crates/forja-storage`: Embedded SQLite (`sqlx`, path resolved via `directories::ProjectDirs`) and migrations in `migrations/`.
- `crates/forja-agents`: `AgentProvider` / `ExecutionMode` / `AgentEvent` contracts (`provider`), `CliAgentAdapter` (`cli_adapter`), and `OrchestratorDispatcher` (`orchestrator`).
- `crates/forja-tools`: Local utilities (`pty`, `process`, `files` Miller Columns, `rest` HTTP client, `cdp` Chromium CDP controller, `git` Git engine with Squash & Merge, `docker` Docker manager, `database` SQLite/PostgreSQL client with shared `DbPoolManager` pools, `CREATE`/`ALTER`/`DELETE`/`TRUNCATE`/`DROP` table builders, row `INSERT`/`UPDATE`/`DELETE` builders, and type-aware Postico 2-style query/filter SQL builder & parser, `mongodb` MongoDB client/URI parser, `$and`/`$or` query/sort/projection builders, Extended JSON & `MongoValue` tree conversion, `mobile` iOS/Android simulators, `media` media/PDF viewer).
- `crates/forja-mcp`: Built-in MCP server (`protocol`, `server`, `ipc`), authenticated loopback TCP IPC, and `forja-mcp-bridge` binary.
- `crates/forja-ui`: GPUI + `gpui-kit 1.0` application (`Forja-ADE` binary) with `tree-sitter` grammars, native system menus, automatic language detection, and light/dark mode (`main.rs`, `launcher.rs`, `icons.rs`, `grid.rs`, `chat.rs`, `editor.rs`, `markdown.rs`, `diff.rs`, `rest.rs`, `cdp.rs`, `git.rs`, `docker.rs`, `database.rs`, `mobile.rs`, `media.rs`, `todo.rs`, `palette.rs`).

## Conventions & Mandatory Verification

- **Edition:** Rust `2024`.
- **Tests:** Always use `cargo nextest run` instead of `cargo test`.
- **Pre-commit verification:**
  1. `cargo check --workspace` (zero errors and zero warnings).
  2. `cargo nextest run --workspace` (all tests must pass).
- **UI with `gpui-kit 1.0`:**
  - Use `cx.theme().clone()` or clone values before `cx.listener(...)` closures to avoid borrow conflicts with `cx`.
  - Large state shared across windows (`SharedAppState`) is synchronized via atomic revision and `Arc<Mutex<...>>`.
  - **Icons:** All UI icons must be SVG files from Pictogrammers Material Design Icons (`https://pictogrammers.com/library/mdi/`), stored in `crates/forja-ui/assets/icons/mdi/` and registered in `crates/forja-ui/src/icons.rs`.
  - **Official language:** The official and default application language is English (`Locale::En`), with full Spanish support (`Locale::Es`) via `forja-core::i18n`.

# Forja ADE (Agentic Development Environment)

**Forja ADE** is an open-source, cross-platform Agentic Development Environment built natively in **Rust** with a GPU-accelerated graphical interface powered by **GPUI** (`gpui-kit 1.0`).

It combines workspace and *git worktree* management, a PTY terminal, AI agent orchestration with permission controls, a built-in MCP server, and visual developer tools (code editor, Markdown, Diff, REST, Chromium CDP, Git, Docker, SQLite, mobile simulators, and a media/PDF viewer) in a single native application.

---

## Key Features

- **Tiling Grid & Multi-Window UI:** resizable columns and cells with reorderable tabs, detachable windows with persisted position/size/display, and an initial workspace picker.
- **Agentic Chat & Orchestrator:** `PlanFirst` / `Direct` modes, live streaming, permission approval cards (`PermissionEvaluator`), session branching, and parallel CLI adapters.
- **MCP Server & Bridge (`forja-mcp`):** built-in JSON-RPC 2.0 server with session-token-authenticated loopback TCP IPC and a `forja-mcp-bridge` binary for `stdio` clients.
- **Code, Markdown & Diff Editors:**
  - Code editor with `tree-sitter` syntax highlighting, interactive minimap, *Go to Line* (`Cmd/Ctrl+G`), *Find & Replace* (`Cmd/Ctrl+F`), and explicit save (`Cmd/Ctrl+S`).
  - Markdown editor/viewer with `Raw`, `Split`, and `Preview` modes with *scroll sync*.
  - Visual diff viewer (*Inline* and *Side-by-Side*).
- **PTY Terminal & Process Runner:** native terminal (`portable-pty`) with styled ANSI support, per-tab `cwd`, and an `mprocs`-style process orchestrator.
- **File Explorer:** Miller Columns view and configurable view modes, with Drag & Drop to Terminal, cells, and Chat.
- **Built-in Developer Tools:**
  - **REST/HTTP Client** with persistent SQLite history.
  - **Chromium CDP Panel** (console, network, JS evaluator, and page control).
  - **3-Pane Visual Git Client** with staging, diff, checkout, commit, and *Squash & Merge*.
  - **Docker Manager** (containers, images, actions, and logs).
  - **SQLite Client** (schema explorer, SQL editor, and results grid, read-only by default).
  - **Mobile Simulators** for iOS (`xcrun simctl`) and Android (`adb`/`emulator`) with screenshot capture and logs.
  - **Native Media/PDF Viewer** with zoom and pagination.
- **Productivity & Internationalization:** Command Palette (`Cmd/Ctrl+K`), Quick Open (`Cmd/Ctrl+P`), automatic English and Spanish localization (`i18n`), and `System` / `Light` / `Dark` appearance.

---

## Workspace Architecture

```text
forja-ade/
├── Cargo.toml
└── crates/
    ├── forja-core/      # Tiling Grid layout, i18n, JSON config, ports, git worktrees, and permissions
    ├── forja-storage/   # SQLite persistence (migrations, workspaces, chat, worktrees, REST, settings)
    ├── forja-agents/    # AgentProvider trait, CliAgentAdapter, and parallel OrchestratorDispatcher
    ├── forja-tools/     # PTY terminal, mprocs, file explorer, REST, CDP, Git, Docker, DB, mobile, and media
    ├── forja-mcp/       # Built-in MCP server (JSON-RPC 2.0), authenticated IPC, and forja-mcp-bridge binary
    └── forja-ui/        # GPUI + gpui-kit desktop application (Forja-ADE binary)
```

---

## Requirements

### Build & Development

- **Rust:** stable toolchain with **edition `2024`** support.
- **Cargo Nextest:** required to run the test suite (`cargo install cargo-nextest`).
- **Native system dependencies:** standard C/C++ build tools and graphics libraries required by GPUI on your platform (Xcode Command Line Tools on macOS; graphics/Wayland/X11 development toolchain on Linux; MSVC Build Tools on Windows).

### Optional Runtime Tools

Some tabs and integrations delegate to system-installed utilities:

- **Git:** `git` in `PATH` for Git operations and *worktree* workflows.
- **Docker:** `docker` daemon and CLI for the container and image manager.
- **Chromium CDP:** Google Chrome or Chromium for debugging via the Chrome DevTools Protocol.
- **Mobile:** `xcrun simctl` (Xcode on macOS) for iOS; `adb` and `emulator` (Android SDK) for Android.
- **PDF:** `pdftoppm` (Poppler) or `sips` (macOS) for paginated PDF rendering.

---

## Building, Testing, and Running

1. **Clone the repository:**
   ```bash
   git clone https://github.com/rimtzg/forja-ade.git
   cd forja-ade
   ```

2. **Check workspace compilation:**
   ```bash
   cargo check --workspace
   ```

3. **Run all tests:**
   ```bash
   cargo nextest run --workspace
   ```

4. **Build all crates (or the release binary):**
   ```bash
   cargo build --workspace
   cargo build --release -p forja-ui
   ```

5. **Run the desktop application (`Forja-ADE`):**
   ```bash
   cargo run -p forja-ui
   ```

6. **Test the MCP `stdio` bridge:**
   ```bash
   printf '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n' | cargo run -p forja-mcp --bin forja-mcp-bridge
   ```

---

## Project Status & Documentation

- **Roadmap and phase progress:** see [`ROADMAP.md`](./ROADMAP.md).
- **Architecture and contributor/agent conventions:** see [`AGENTS.md`](./AGENTS.md).

---

## License

Dual-licensed under **MIT OR Apache-2.0** (see [`Cargo.toml`](./Cargo.toml) and [`LICENSE`](./LICENSE)).

# AGENTS.md — Guía para Agentes en Forja ADE

## Flujo de Trabajo y Ramas

- **Rama activa de desarrollo:** `develop`.
- **Política de CI/CD Diferido:** `.github/workflows/` permanece vacío durante las Fases 1 a 5; los pipelines de GitHub Actions se implementan exclusivamente en la Fase 6.
- **Documentación viva:** En cada commit que cierre un punto o hito, actualizar `ROADMAP.md` con el estado de desarrollo, `README.md` con presentación/requisitos/comandos cuando corresponda y `AGENTS.md` con el estado actual de crates, módulos y convenciones.

## Estructura de Crates

- `crates/forja-core`: Modelos de dominio sin dependencias de UI (`layout`, `i18n`, `config`, `ports`, `worktree`, `permissions`, `error`).
- `crates/forja-storage`: SQLite embebido (`sqlx`, ruta resuelta con `directories::ProjectDirs`) y migraciones en `migrations/`.
- `crates/forja-agents`: Contratos `AgentProvider` / `ExecutionMode` / `AgentEvent` (`provider`), `CliAgentAdapter` (`cli_adapter`) y `OrchestratorDispatcher` (`orchestrator`).
- `crates/forja-tools`: Utilidades locales (`pty`, `process`, `files` Miller Columns, `rest` cliente HTTP, `cdp` controlador Chromium CDP, `git` motor Git con Squash & Merge, `docker` gestor Docker, `database` cliente SQLite, `mobile` simuladores iOS/Android, `media` visor multimedia/PDF).
- `crates/forja-mcp`: Servidor MCP interno (`protocol`, `server`, `ipc`), IPC TCP loopback autenticado y binario `forja-mcp-bridge`.
- `crates/forja-ui`: Aplicación GPUI + `gpui-kit 1.0` (binario `Forja-ADE`) con gramáticas `tree-sitter`, menús nativos del sistema, detección automática de idioma y modo claro/oscuro (`main.rs`, `launcher.rs`, `icons.rs`, `grid.rs`, `chat.rs`, `editor.rs`, `markdown.rs`, `diff.rs`, `rest.rs`, `cdp.rs`, `git.rs`, `docker.rs`, `database.rs`, `mobile.rs`, `media.rs`, `palette.rs`).

## Convenciones y Verificación Obligatoria

- **Edition:** Rust `2024`.
- **Pruebas:** Usar siempre `cargo nextest run` en lugar de `cargo test`.
- **Verificación previa a cada commit:**
  1. `cargo check --workspace` (sin errores ni warnings).
  2. `cargo nextest run --workspace` (todos los tests deben pasar).
- **UI con `gpui-kit 1.0`:**
  - Usar `cx.theme().clone()` o clonar valores antes de closures `cx.listener(...)` para evitar conflictos de préstamo con `cx`.
  - Los estados largos compartidos entre ventanas (`SharedAppState`) se sincronizan mediante revisión atómica y `Arc<Mutex<...>>`.
  - **Iconos:** Todos los iconos de la interfaz deben ser archivos SVG de Pictogrammers Material Design Icons (`https://pictogrammers.com/library/mdi/`), guardados en `crates/forja-ui/assets/icons/mdi/` y registrados en `crates/forja-ui/src/icons.rs`.
  - **Idioma oficial:** El idioma oficial y por defecto de la aplicación es el inglés (`Locale::En`), con soporte completo en español (`Locale::Es`) mediante `forja-core::i18n`.

# Forja ADE (Agentic Development Environment)

Entorno de desarrollo agéntico (*Agentic Development Environment*) de código abierto y multiplataforma, implementado nativamente en **Rust** con interfaz gráfica acelerada por GPU sobre **GPUI** (`gpui-kit 1.0`).

## Arquitectura del Workspace

```text
forja-ade/
├── Cargo.toml
└── crates/
    ├── forja-core/      # Layout Tiling Grid, i18n, configuración JSON, puertos, git worktrees y permisos
    ├── forja-storage/   # Persistencia SQLite (migraciones, workspaces, chat, worktrees)
    ├── forja-agents/    # Trait AgentProvider, CliAgentAdapter y OrchestratorDispatcher paralelo
    ├── forja-tools/     # Terminal PTY, orquestador mprocs, Miller Columns, REST, CDP, Git, Docker, BD, móvil y media
    ├── forja-mcp/       # Servidor MCP interno (JSON-RPC 2.0), IPC autenticado y binario forja-mcp-bridge
    └── forja-ui/        # Aplicación de escritorio GPUI + gpui-kit
```

## Estado del Desarrollo

- **Fase 1 — Completada:**
  - Workspace Cargo de 6 crates, configuración `.forja/workspace.json` + `.forja/workspace.local.json`, asignador dinámico de puertos y gestión de `git worktrees` (`forja-core`).
  - Persistencia SQLite multiplataforma con `directories` y migraciones `sqlx` (`forja-storage`).
  - Interfaz *Tiling Grid* persistente con pestañas por celda y ventanas desacoplables (`forja-ui`).
  - Terminal PTY nativa (`portable-pty`) y orquestador de procesos estilo `mprocs` (`forja-tools`).
  - Navegador de archivos estilo Miller Columns con scroll horizontal, auto-scroll y Drag & Drop hacia Terminal/celdas/Chat.
- **Fase 2 — Completada:**
  - **Parte 2.1:** Motor de permisos/sandboxing (`PermissionEvaluator`), `AgentProvider`, `CliAgentAdapter`, `OrchestratorDispatcher` y persistencia de sesiones/mensajes de chat.
  - **Parte 2.2:** Interfaz interactiva de **Chat Agéntico y Planificador** (`PlanFirst`/`Direct`, selector de proveedor, streaming en vivo, tarjetas de aprobación de permisos y ramificación de sesiones).
  - **Parte 2.3:** **Editor de código estilo Sublime Text** (`tree-sitter`, números de línea, minimapa interactivo, *Go to Line* `Cmd/Ctrl+G`, *Find & Replace* `Cmd/Ctrl+F` y guardado explícito `Cmd/Ctrl+S`).
  - **Parte 2.4:** **Editor/lector Markdown estilo StackEdit** (barra de formato, modos `Raw` / `Split` / `Preview`, *scroll sync*) y **comparador visual de diffs** (*Inline* y *Side-by-Side*).
  - **Pulido de UX e Internacionalización:** menús nativos del sistema (`Forja ADE` / `Ventana` con selector de apariencia `Sistema`/`Claro`/`Oscuro` y detección automática del tema del SO / `Tools`), localización automática en inglés/español (`i18n` con `sys-locale`), reordenamiento y arrastre de pestañas intra-grid y entre ventanas, divisores redimensionables y atajos `Cmd/Ctrl+W` y `Cmd/Ctrl+Q`.
- **Fase 3 — Completada:**
  - **Parte 3.1:** Servidor MCP interno (`forja-mcp`) con protocolo JSON-RPC 2.0, servidor IPC TCP loopback autenticado por token de sesión integrado en `forja-ui` y binario `forja-mcp-bridge` (`stdio` <-> IPC o modo autónomo).
  - **Parte 3.2:** **Cliente REST/HTTP nativo** (`forja-tools/rest` + `forja-ui/rest`), persistencia SQLite de peticiones guardadas (`rest_requests`) y preferencia de apariencia (`app_settings`), más herramienta MCP `http_request`.
  - **Parte 3.3:** **Panel de control / red / consola Chromium CDP** (`forja-tools/cdp` + `forja-ui/cdp`) con detección/lanzamiento de navegador, WebSocket CDP en vivo (`Page`, `Runtime`, `Network`, `Log`), evaluador JS y herramientas MCP (`cdp_status`, `cdp_console_logs`, `cdp_network_requests`).
  - **Parte 3.4:** **Cliente Git visual de 3 paneles con Squash & Merge** (`forja-tools/git` + `forja-ui/git`), staging/unstaging, diff unificado, checkout de ramas, commit y herramientas MCP (`git_status`, `git_diff`), además de persistencia de posición/tamaño/monitor de ventanas y poda automática de ventanas desacopladas vacías.
- **Fase 4 — Completada:**
  - **Parte 4.1:** **Gestor de contenedores e imágenes Docker** (`forja-tools/docker` + `forja-ui/docker`) con listado de contenedores e imágenes, acciones `start`/`stop`/`restart`, visor de logs y herramientas MCP (`docker_list`, `docker_logs`).
  - **Parte 4.2:** **Cliente de base de datos SQLite** (`forja-tools/database` + `forja-ui/database`): explorador de tablas/vistas, editor SQL, cuadrícula de resultados, modo solo lectura por defecto (escritura opt-in) y herramientas MCP de solo lectura (`db_list_tables`, `db_query`).
  - **Parte 4.3:** **Panel de simuladores/emuladores móviles (iOS & Android)** (`forja-tools/mobile` + `forja-ui/mobile`): detección de simuladores `xcrun simctl` y AVDs/dispositivos `adb`/`emulator`, arranque/apagado, captura de pantalla, visor de logs y herramientas MCP (`mobile_list_devices`, `mobile_logs`).
  - **Parte 4.4:** **Visor nativo Media/PDF** (`forja-tools/media` + `forja-ui/media`): previsualización de imágenes (`png`, `jpg`, `webp`, `svg`, `gif`, `bmp`) y renderizado paginado de PDF (`pdftoppm` / `sips`), controles de zoom y apertura directa desde Miller Columns.
- **Siguiente — Fase 5:** Pulido de interfaz, atajos y empaquetado/distribución (PostgreSQL/MySQL quedan como ampliación del cliente de BD).
- **Fase 5 — En progreso:**
  - **Parte 5.1 (Completada):** **Paleta de comandos (`Cmd/Ctrl+K`) y Quick Open de archivos (`Cmd/Ctrl+P`)** (`forja-tools/files` + `forja-ui/palette`) con búsqueda *fuzzy* ordenada por relevancia, ejecución directa de herramientas/temas/layout y apertura inmediata en el grid activo.
  - **Siguiente — Partes 5.2–5.3:** Empaquetado/distribución multiplataforma y pulido final.

## Requisitos y Comandos

- **Rust:** Toolchain estable (edition `2024`) + `cargo-nextest`.
- **Verificar compilación y ejecutar pruebas:**
  ```bash
  cargo check --workspace && cargo nextest run --workspace
  ```
- **Ejecutar la aplicación de escritorio:**
  ```bash
  cargo run -p forja-ui
  ```
- **Probar el puente MCP por `stdio`:**
  ```bash
  printf '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n' | cargo run -p forja-mcp --bin forja-mcp-bridge
  ```

# Forja ADE (Agentic Development Environment)

**Forja ADE** es un entorno de desarrollo agéntico (*Agentic Development Environment*) de código abierto y multiplataforma, implementado nativamente en **Rust** con interfaz gráfica acelerada por GPU sobre **GPUI** (`gpui-kit 1.0`).

Combina en una sola aplicación nativa la gestión de workspaces y *git worktrees*, terminal PTY, orquestación de agentes de IA con control de permisos, servidor MCP integrado y herramientas visuales de desarrollo (editor de código, Markdown, Diff, REST, Chromium CDP, Git, Docker, SQLite, simuladores móviles y visor multimedia/PDF).

---

## Características principales

- **Interfaz *Tiling Grid* y multi-ventana:** columnas y celdas redimensionables con pestañas reordenables, ventanas desacoplables con persistencia de posición/tamaño/monitor y selector de workspace inicial.
- **Chat agéntico y orquestador:** modos `PlanFirst` / `Direct`, streaming en vivo, tarjetas de aprobación de permisos (`PermissionEvaluator`), ramificación de sesiones y adaptadores CLI paralelos.
- **Servidor y puente MCP (`forja-mcp`):** servidor JSON-RPC 2.0 interno con IPC TCP loopback autenticado por token de sesión y binario `forja-mcp-bridge` para clientes `stdio`.
- **Editor de código, Markdown y Diff:**
  - Editor con resaltado `tree-sitter`, minimapa interactivo, *Go to Line* (`Cmd/Ctrl+G`), *Find & Replace* (`Cmd/Ctrl+F`) y guardado (`Cmd/Ctrl+S`).
  - Editor/visor Markdown con modos `Raw`, `Split` y `Preview` con *scroll sync*.
  - Comparador visual de diffs (*Inline* y *Side-by-Side*).
- **Terminal PTY y procesos:** terminal nativa (`portable-pty`) con soporte ANSI estilizado, `cwd` por pestaña y orquestador de procesos estilo `mprocs`.
- **Explorador de archivos:** vista Miller Columns y modos de vista configurables, con Drag & Drop hacia Terminal, celdas y Chat.
- **Herramientas de desarrollo integradas:**
  - **Cliente REST/HTTP** con historial persistente en SQLite.
  - **Panel Chromium CDP** (consola, red, evaluador JS y control de página).
  - **Cliente Git visual de 3 paneles** con staging, diff, checkout, commit y *Squash & Merge*.
  - **Gestor Docker** (contenedores, imágenes, acciones y logs).
  - **Cliente SQLite** (explorador de esquema, editor SQL y cuadrícula de resultados, solo lectura por defecto).
  - **Simuladores móviles** iOS (`xcrun simctl`) y Android (`adb`/`emulator`) con captura de pantalla y logs.
  - **Visor nativo Media/PDF** con zoom y paginación.
- **Productividad e internacionalización:** Paleta de comandos (`Cmd/Ctrl+K`), Quick Open (`Cmd/Ctrl+P`), localización automática en español e inglés (`i18n`) y apariencia `Sistema` / `Claro` / `Oscuro`.

---

## Arquitectura del Workspace

```text
forja-ade/
├── Cargo.toml
└── crates/
    ├── forja-core/      # Layout Tiling Grid, i18n, configuración JSON, puertos, git worktrees y permisos
    ├── forja-storage/   # Persistencia SQLite (migraciones, workspaces, chat, worktrees, REST, ajustes)
    ├── forja-agents/    # Trait AgentProvider, CliAgentAdapter y OrchestratorDispatcher paralelo
    ├── forja-tools/     # Terminal PTY, mprocs, explorador, REST, CDP, Git, Docker, BD, móvil y media
    ├── forja-mcp/       # Servidor MCP interno (JSON-RPC 2.0), IPC autenticado y binario forja-mcp-bridge
    └── forja-ui/        # Aplicación de escritorio GPUI + gpui-kit (binario Forja-ADE)
```

---

## Requisitos

### Compilación y desarrollo

- **Rust:** toolchain estable con soporte para **edition `2024`**.
- **Cargo Nextest:** requerido para ejecutar la suite de pruebas (`cargo install cargo-nextest`).
- **Dependencias nativas del sistema:** herramientas estándar de compilación C/C++ y librerías gráficas requeridas por GPUI en tu plataforma (Xcode Command Line Tools en macOS; toolchain de desarrollo gráfico/Wayland/X11 en Linux; MSVC Build Tools en Windows).

### Herramientas opcionales en tiempo de ejecución

Algunas pestañas e integraciones delegan en utilidades instaladas en el sistema:

- **Git:** `git` en `PATH` para operaciones y flujos con *worktrees*.
- **Docker:** daemon y CLI `docker` para el gestor de contenedores e imágenes.
- **Chromium CDP:** Google Chrome o Chromium para depuración vía Chrome DevTools Protocol.
- **Móvil:** `xcrun simctl` (Xcode en macOS) para iOS; `adb` y `emulator` (Android SDK) para Android.
- **PDF:** `pdftoppm` (Poppler) o `sips` (macOS) para renderizado paginado de archivos PDF.

---

## Cómo compilar, probar y ejecutar

1. **Clonar el repositorio:**
   ```bash
   git clone https://github.com/rimtzg/forja-ade.git
   cd forja-ade
   ```

2. **Verificar compilación del workspace:**
   ```bash
   cargo check --workspace
   ```

3. **Ejecutar todas las pruebas:**
   ```bash
   cargo nextest run --workspace
   ```

4. **Compilar todos los crates (o el binario en modo release):**
   ```bash
   cargo build --workspace
   cargo build --release -p forja-ui
   ```

5. **Ejecutar la aplicación de escritorio (`Forja-ADE`):**
   ```bash
   cargo run -p forja-ui
   ```

6. **Probar el puente MCP por `stdio`:**
   ```bash
   printf '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n' | cargo run -p forja-mcp --bin forja-mcp-bridge
   ```

---

## Estado del proyecto y documentación

- **Hoja de ruta y progreso por fases:** consulta [`ROADMAP.md`](./ROADMAP.md).
- **Guía de arquitectura y convenciones para contribuidores/agentes:** consulta [`AGENTS.md`](./AGENTS.md).

---

## Licencia

Distribuido bajo licencia dual **MIT OR Apache-2.0** (ver [`Cargo.toml`](./Cargo.toml) y [`LICENSE`](./LICENSE)).

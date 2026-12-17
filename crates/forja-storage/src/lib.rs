//! Capa de persistencia SQLite embebida y resolución multiplataforma de rutas para Forja ADE.

use forja_core::WorkspaceLayout;
use sqlx::Row;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Resuelve la ruta multiplataforma por usuario para `state.db` usando `directories`.
pub fn default_db_path() -> anyhow::Result<PathBuf> {
    let dirs = directories::ProjectDirs::from("dev", "forja", "forja-ade")
        .ok_or_else(|| anyhow::anyhow!("No se pudo determinar el directorio de datos del usuario"))?;
    Ok(dirs.data_local_dir().join("state.db"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceRecord {
    pub id: String,
    pub name: String,
    pub config_path: String,
    pub last_active_at: String,
    pub layout: WorkspaceLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSessionRecord {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub parent_session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessageRecord {
    pub id: String,
    pub session_id: String,
    pub sender: String,
    pub role: String,
    pub content: String,
    pub tool_calls_json: Option<String>,
    pub tool_results_json: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionWorktreeRecord {
    pub id: String,
    pub session_id: String,
    pub repository_id: String,
    pub worktree_path: String,
    pub branch_name: String,
    pub assigned_port: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRestRequestRecord {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub headers_json: String,
    pub body: String,
}

/// Repositorio principal de persistencia SQLite para Forja ADE.
#[derive(Clone)]
pub struct Storage {
    pool: SqlitePool,
}

impl Storage {
    /// Abre o crea la base de datos SQLite en `db_path` y ejecuta las migraciones pendientes.
    pub async fn open(db_path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    /// Abre una base de datos SQLite en memoria (útil para tests unitarios y de integración).
    pub async fn open_in_memory() -> anyhow::Result<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Inserta o actualiza un workspace y su layout serializado.
    pub async fn upsert_workspace(
        &self,
        id: &str,
        name: &str,
        config_path: &str,
        layout: &WorkspaceLayout,
    ) -> anyhow::Result<()> {
        let layout_json = serde_json::to_string(layout)?;
        sqlx::query(
            "INSERT INTO workspaces (id, name, config_path, layout_json, last_active_at)
             VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               config_path = excluded.config_path,
               layout_json = excluded.layout_json,
               last_active_at = CURRENT_TIMESTAMP",
        )
        .bind(id)
        .bind(name)
        .bind(config_path)
        .bind(layout_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Obtiene un workspace por ID.
    pub async fn get_workspace(&self, id: &str) -> anyhow::Result<Option<WorkspaceRecord>> {
        let row = sqlx::query(
            "SELECT id, name, config_path, CAST(last_active_at AS TEXT) AS last_active_at, layout_json
             FROM workspaces WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        row.map(row_to_workspace).transpose()
    }

    /// Lista todos los workspaces ordenados por actividad reciente.
    pub async fn list_workspaces(&self) -> anyhow::Result<Vec<WorkspaceRecord>> {
        let rows = sqlx::query(
            "SELECT id, name, config_path, CAST(last_active_at AS TEXT) AS last_active_at, layout_json
             FROM workspaces ORDER BY last_active_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_workspace).collect()
    }

    /// Actualiza únicamente el layout del workspace indicado.
    pub async fn save_workspace_layout(
        &self,
        id: &str,
        layout: &WorkspaceLayout,
    ) -> anyhow::Result<()> {
        let layout_json = serde_json::to_string(layout)?;
        sqlx::query(
            "UPDATE workspaces SET layout_json = ?, last_active_at = CURRENT_TIMESTAMP WHERE id = ?",
        )
        .bind(layout_json)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Elimina un workspace y en cascada sus sesiones y worktrees asociados.
    pub async fn delete_workspace(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM workspaces WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Obtiene el valor guardado de una preferencia global de la aplicación.
    pub async fn get_setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        let row = sqlx::query("SELECT value FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get::<String, _>("value")))
    }

    /// Guarda o actualiza una preferencia global de la aplicación.
    pub async fn set_setting(&self, key: &str, value: &str) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO app_settings (key, value, updated_at)
             VALUES (?, ?, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET
               value = excluded.value,
               updated_at = CURRENT_TIMESTAMP",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Inserta o actualiza una petición REST guardada para un workspace.
    pub async fn upsert_rest_request(&self, rec: &SavedRestRequestRecord) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO rest_requests (id, workspace_id, name, method, url, headers_json, body, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET
               workspace_id = excluded.workspace_id,
               name = excluded.name,
               method = excluded.method,
               url = excluded.url,
               headers_json = excluded.headers_json,
               body = excluded.body,
               updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&rec.id)
        .bind(&rec.workspace_id)
        .bind(&rec.name)
        .bind(&rec.method)
        .bind(&rec.url)
        .bind(&rec.headers_json)
        .bind(&rec.body)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lista las peticiones REST guardadas para `workspace_id`.
    pub async fn list_rest_requests(
        &self,
        workspace_id: &str,
    ) -> anyhow::Result<Vec<SavedRestRequestRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspace_id, name, method, url, headers_json, body
             FROM rest_requests
             WHERE workspace_id = ?
             ORDER BY updated_at DESC, name ASC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SavedRestRequestRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                name: r.get("name"),
                method: r.get("method"),
                url: r.get("url"),
                headers_json: r.get("headers_json"),
                body: r.get("body"),
            })
            .collect())
    }

    /// Elimina una petición REST guardada por su identificador.
    pub async fn delete_rest_request(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rest_requests WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Crea una sesión de chat asociada a un workspace.
    pub async fn create_chat_session(
        &self,
        id: &str,
        workspace_id: &str,
        title: &str,
        parent_session_id: Option<&str>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO chat_sessions (id, workspace_id, title, parent_session_id)
             VALUES (?, ?, ?, ?)",
        )
        .bind(id)
        .bind(workspace_id)
        .bind(title)
        .bind(parent_session_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lista las sesiones de chat de un workspace ordenadas por actualización reciente.
    pub async fn list_chat_sessions(
        &self,
        workspace_id: &str,
    ) -> anyhow::Result<Vec<ChatSessionRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspace_id, title, parent_session_id
             FROM chat_sessions WHERE workspace_id = ? ORDER BY updated_at DESC, rowid DESC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| ChatSessionRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                title: r.get("title"),
                parent_session_id: r.get("parent_session_id"),
            })
            .collect())
    }

    /// Inserta un mensaje en una sesión de chat y actualiza `updated_at` de la sesión.
    pub async fn append_chat_message(&self, msg: &ChatMessageRecord) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO chat_messages (id, session_id, sender, role, content, tool_calls_json, tool_results_json)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&msg.id)
        .bind(&msg.session_id)
        .bind(&msg.sender)
        .bind(&msg.role)
        .bind(&msg.content)
        .bind(&msg.tool_calls_json)
        .bind(&msg.tool_results_json)
        .execute(&self.pool)
        .await?;

        sqlx::query("UPDATE chat_sessions SET updated_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(&msg.session_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Lista todos los mensajes de una sesión de chat en orden cronológico de inserción.
    pub async fn list_chat_messages(
        &self,
        session_id: &str,
    ) -> anyhow::Result<Vec<ChatMessageRecord>> {
        let rows = sqlx::query(
            "SELECT id, session_id, sender, role, content, tool_calls_json, tool_results_json, CAST(created_at AS TEXT) AS created_at
             FROM chat_messages WHERE session_id = ? ORDER BY rowid ASC",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| ChatMessageRecord {
                id: r.get("id"),
                session_id: r.get("session_id"),
                sender: r.get("sender"),
                role: r.get("role"),
                content: r.get("content"),
                tool_calls_json: r.get("tool_calls_json"),
                tool_results_json: r.get("tool_results_json"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    /// Registra un worktree asociado a una sesión de chat.
    pub async fn record_session_worktree(
        &self,
        id: &str,
        session_id: &str,
        repository_id: &str,
        worktree_path: &str,
        branch_name: &str,
        assigned_port: Option<i64>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO session_worktrees (id, session_id, repository_id, worktree_path, branch_name, assigned_port)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(session_id)
        .bind(repository_id)
        .bind(worktree_path)
        .bind(branch_name)
        .bind(assigned_port)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lista los worktrees asociados a una sesión.
    pub async fn list_session_worktrees(
        &self,
        session_id: &str,
    ) -> anyhow::Result<Vec<SessionWorktreeRecord>> {
        let rows = sqlx::query(
            "SELECT id, session_id, repository_id, worktree_path, branch_name, assigned_port
             FROM session_worktrees WHERE session_id = ? ORDER BY created_at ASC",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SessionWorktreeRecord {
                id: r.get("id"),
                session_id: r.get("session_id"),
                repository_id: r.get("repository_id"),
                worktree_path: r.get("worktree_path"),
                branch_name: r.get("branch_name"),
                assigned_port: r.get("assigned_port"),
            })
            .collect())
    }
}

fn row_to_workspace(row: sqlx::sqlite::SqliteRow) -> anyhow::Result<WorkspaceRecord> {
    let layout_json: String = row.get("layout_json");
    let layout: WorkspaceLayout = serde_json::from_str(&layout_json)?;
    Ok(WorkspaceRecord {
        id: row.get("id"),
        name: row.get("name"),
        config_path: row.get("config_path"),
        last_active_at: row.get("last_active_at"),
        layout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::ToolTab;
    use tempfile::TempDir;
    use uuid::Uuid;

    #[tokio::test]
    async fn disk_migration_and_workspace_roundtrip() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("nested").join("state.db");
        let storage = Storage::open(&db_path).await.unwrap();
        assert!(db_path.exists());

        let mut layout = WorkspaceLayout::default_for_workspace("Forja Demo", "/tmp/demo");
        storage
            .upsert_workspace("ws-1", "Forja Demo", "/tmp/demo/.forja/workspace.json", &layout)
            .await
            .unwrap();

        let loaded = storage.get_workspace("ws-1").await.unwrap().unwrap();
        assert_eq!(loaded.name, "Forja Demo");
        assert_eq!(loaded.layout, layout);

        let col_id = layout.main_window.columns[0].id;
        layout
            .split_column(
                col_id,
                ToolTab::Terminal {
                    pty_id: Uuid::new_v4(),
                    title: "zsh".into(),
                    cwd: None,
                },
            )
            .unwrap();
        storage.save_workspace_layout("ws-1", &layout).await.unwrap();

        let updated = storage.get_workspace("ws-1").await.unwrap().unwrap();
        assert_eq!(updated.layout.main_window.columns.len(), 2);
    }

    #[tokio::test]
    async fn session_worktrees_and_cascade_delete() {
        let storage = Storage::open_in_memory().await.unwrap();
        let layout = WorkspaceLayout::default_for_workspace("WS", "/tmp/ws");
        storage
            .upsert_workspace("ws-1", "WS", "/tmp/ws/.forja/workspace.json", &layout)
            .await
            .unwrap();

        storage
            .create_chat_session("sess-1", "ws-1", "Implementar API", None)
            .await
            .unwrap();
        storage
            .record_session_worktree(
                "wt-1",
                "sess-1",
                "backend",
                "/tmp/ws/.worktrees/sess-1",
                "agent/sess-1",
                Some(18001),
            )
            .await
            .unwrap();

        let wts = storage.list_session_worktrees("sess-1").await.unwrap();
        assert_eq!(wts.len(), 1);
        assert_eq!(wts[0].assigned_port, Some(18001));

        storage.delete_workspace("ws-1").await.unwrap();
        assert!(storage.list_workspaces().await.unwrap().is_empty());
        assert!(storage.list_session_worktrees("sess-1").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn chat_sessions_branching_and_message_history() {
        let storage = Storage::open_in_memory().await.unwrap();
        let layout = WorkspaceLayout::default_for_workspace("WS", "/tmp/ws");
        storage
            .upsert_workspace("ws-1", "WS", "/tmp/ws/.forja/workspace.json", &layout)
            .await
            .unwrap();

        storage
            .create_chat_session("sess-root", "ws-1", "Sesión principal", None)
            .await
            .unwrap();
        storage
            .create_chat_session("sess-branch", "ws-1", "Rama refactor", Some("sess-root"))
            .await
            .unwrap();

        storage
            .append_chat_message(&ChatMessageRecord {
                id: "m1".into(),
                session_id: "sess-root".into(),
                sender: "user".into(),
                role: "user".into(),
                content: "Analiza el proyecto".into(),
                tool_calls_json: None,
                tool_results_json: None,
                created_at: String::new(),
            })
            .await
            .unwrap();
        storage
            .append_chat_message(&ChatMessageRecord {
                id: "m2".into(),
                session_id: "sess-root".into(),
                sender: "claude".into(),
                role: "assistant".into(),
                content: "Plan listo".into(),
                tool_calls_json: Some("[]".into()),
                tool_results_json: None,
                created_at: String::new(),
            })
            .await
            .unwrap();

        let sessions = storage.list_chat_sessions("ws-1").await.unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| s.parent_session_id.as_deref() == Some("sess-root")));

        let msgs = storage.list_chat_messages("sess-root").await.unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].content, "Analiza el proyecto");
        assert_eq!(msgs[1].role, "assistant");
    }

    #[tokio::test]
    async fn app_settings_roundtrip_and_overwrite() {
        let storage = Storage::open_in_memory().await.unwrap();
        assert_eq!(storage.get_setting("appearance").await.unwrap(), None);

        storage.set_setting("appearance", "dark").await.unwrap();
        assert_eq!(
            storage.get_setting("appearance").await.unwrap().as_deref(),
            Some("dark")
        );

        storage.set_setting("appearance", "light").await.unwrap();
        assert_eq!(
            storage.get_setting("appearance").await.unwrap().as_deref(),
            Some("light")
        );
    }

    #[tokio::test]
    async fn rest_requests_crud_roundtrip() {
        let storage = Storage::open_in_memory().await.unwrap();
        let rec = SavedRestRequestRecord {
            id: "rest-1".into(),
            workspace_id: "default".into(),
            name: "Health".into(),
            method: "GET".into(),
            url: "http://127.0.0.1:8080/health".into(),
            headers_json: r#"[["Accept","application/json"]]"#.into(),
            body: String::new(),
        };
        storage.upsert_rest_request(&rec).await.unwrap();
        let list = storage.list_rest_requests("default").await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0], rec);

        storage.delete_rest_request("rest-1").await.unwrap();
        assert!(storage.list_rest_requests("default").await.unwrap().is_empty());
    }
}

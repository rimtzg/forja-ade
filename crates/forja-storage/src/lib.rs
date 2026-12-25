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

/// Registro del historial de ejecuciones REST (persistido únicamente en SQLite).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestHistoryRecord {
    pub id: String,
    pub workspace_id: String,
    pub request_json: String,
    pub response_json: Option<String>,
    pub error_text: Option<String>,
    pub status_code: Option<i64>,
    pub elapsed_ms: Option<i64>,
    pub executed_at: String,
}

/// Almacén de variables REST asociado a un workspace específico (persistido únicamente en SQLite).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestVariableStoreRecord {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub is_active: bool,
}

/// Variable clave/valor perteneciente a un almacén de variables REST.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestVariableRecord {
    pub id: String,
    pub store_id: String,
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

/// Tema/lista dentro de la herramienta TODO (persistido por workspace en SQLite).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoTopicRecord {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Tarea perteneciente a un tema TODO (puede tener subtareas mediante `parent_task_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoTaskRecord {
    pub id: String,
    pub topic_id: String,
    pub parent_task_id: Option<String>,
    pub title: String,
    pub completed: bool,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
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

    /// Inserta un nuevo registro en el historial de consultas REST.
    pub async fn insert_rest_history(&self, rec: &RestHistoryRecord) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO rest_history (id, workspace_id, request_json, response_json, error_text, status_code, elapsed_ms, executed_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, COALESCE(NULLIF(?, ''), CURRENT_TIMESTAMP))",
        )
        .bind(&rec.id)
        .bind(&rec.workspace_id)
        .bind(&rec.request_json)
        .bind(&rec.response_json)
        .bind(&rec.error_text)
        .bind(rec.status_code)
        .bind(rec.elapsed_ms)
        .bind(&rec.executed_at)
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "DELETE FROM rest_history
             WHERE workspace_id = ?
               AND id NOT IN (
                   SELECT id FROM rest_history
                   WHERE workspace_id = ?
                   ORDER BY executed_at DESC, rowid DESC
                   LIMIT 200
               )",
        )
        .bind(&rec.workspace_id)
        .bind(&rec.workspace_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lista el historial de consultas REST de un workspace ordenado de más reciente a más antiguo.
    pub async fn list_rest_history(
        &self,
        workspace_id: &str,
        limit: i64,
    ) -> anyhow::Result<Vec<RestHistoryRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspace_id, request_json, response_json, error_text, status_code, elapsed_ms,
                    CAST(executed_at AS TEXT) AS executed_at
             FROM rest_history
             WHERE workspace_id = ?
             ORDER BY executed_at DESC, rowid DESC
             LIMIT ?",
        )
        .bind(workspace_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| RestHistoryRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                request_json: r.get("request_json"),
                response_json: r.get("response_json"),
                error_text: r.get("error_text"),
                status_code: r.get("status_code"),
                elapsed_ms: r.get("elapsed_ms"),
                executed_at: r.get("executed_at"),
            })
            .collect())
    }

    /// Elimina un registro individual del historial REST.
    pub async fn delete_rest_history_item(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rest_history WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Limpia todo el historial REST de un workspace.
    pub async fn clear_rest_history(&self, workspace_id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rest_history WHERE workspace_id = ?")
            .bind(workspace_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Inserta o actualiza un almacén de variables REST para un workspace.
    pub async fn upsert_rest_variable_store(
        &self,
        rec: &RestVariableStoreRecord,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO rest_variable_stores (id, workspace_id, name, is_active, updated_at)
             VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET
               workspace_id = excluded.workspace_id,
               name = excluded.name,
               is_active = excluded.is_active,
               updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&rec.id)
        .bind(&rec.workspace_id)
        .bind(&rec.name)
        .bind(if rec.is_active { 1i64 } else { 0i64 })
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lista los almacenes de variables REST correspondientes únicamente a `workspace_id`.
    pub async fn list_rest_variable_stores(
        &self,
        workspace_id: &str,
    ) -> anyhow::Result<Vec<RestVariableStoreRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspace_id, name, is_active
             FROM rest_variable_stores
             WHERE workspace_id = ?
             ORDER BY name ASC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| RestVariableStoreRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                name: r.get("name"),
                is_active: r.get::<i64, _>("is_active") != 0,
            })
            .collect())
    }

    /// Elimina un almacén de variables REST y sus variables asociadas (en cascada).
    pub async fn delete_rest_variable_store(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rest_variable_stores WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Lista las variables clave/valor de un almacén.
    pub async fn list_rest_variables(
        &self,
        store_id: &str,
    ) -> anyhow::Result<Vec<RestVariableRecord>> {
        let rows = sqlx::query(
            "SELECT id, store_id, key, value, enabled
             FROM rest_variables
             WHERE store_id = ?
             ORDER BY rowid ASC",
        )
        .bind(store_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| RestVariableRecord {
                id: r.get("id"),
                store_id: r.get("store_id"),
                key: r.get("key"),
                value: r.get("value"),
                enabled: r.get::<i64, _>("enabled") != 0,
            })
            .collect())
    }

    /// Reemplaza todas las variables de un almacén de forma atómica.
    pub async fn replace_rest_store_variables(
        &self,
        store_id: &str,
        vars: &[RestVariableRecord],
    ) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM rest_variables WHERE store_id = ?")
            .bind(store_id)
            .execute(&mut *tx)
            .await?;
        for var in vars {
            sqlx::query(
                "INSERT INTO rest_variables (id, store_id, key, value, enabled, updated_at)
                 VALUES (?, ?, ?, ?, ?, CURRENT_TIMESTAMP)",
            )
            .bind(&var.id)
            .bind(store_id)
            .bind(&var.key)
            .bind(&var.value)
            .bind(if var.enabled { 1i64 } else { 0i64 })
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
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

    /// Lista los temas TODO de un workspace ordenados por posición y creación.
    pub async fn list_todo_topics(
        &self,
        workspace_id: &str,
    ) -> anyhow::Result<Vec<TodoTopicRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspace_id, title, position,
                    CAST(created_at AS TEXT) AS created_at,
                    CAST(updated_at AS TEXT) AS updated_at
             FROM todo_topics
             WHERE workspace_id = ?
             ORDER BY position ASC, created_at ASC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| TodoTopicRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                title: r.get("title"),
                position: r.get("position"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    /// Crea o actualiza un tema TODO.
    pub async fn upsert_todo_topic(&self, topic: &TodoTopicRecord) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO todo_topics (id, workspace_id, title, position, created_at, updated_at)
             VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title,
               position = excluded.position,
               updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&topic.id)
        .bind(&topic.workspace_id)
        .bind(&topic.title)
        .bind(topic.position)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Elimina un tema TODO y en cascada todas sus tareas.
    pub async fn delete_todo_topic(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM todo_topics WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Lista todas las tareas TODO pertenecientes a los temas de un workspace.
    pub async fn list_todo_tasks_for_workspace(
        &self,
        workspace_id: &str,
    ) -> anyhow::Result<Vec<TodoTaskRecord>> {
        let rows = sqlx::query(
            "SELECT t.id, t.topic_id, t.parent_task_id, t.title, t.completed, t.position,
                    CAST(t.created_at AS TEXT) AS created_at,
                    CAST(t.updated_at AS TEXT) AS updated_at
             FROM todo_tasks t
             INNER JOIN todo_topics p ON p.id = t.topic_id
             WHERE p.workspace_id = ?
             ORDER BY t.position ASC, t.created_at ASC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| TodoTaskRecord {
                id: r.get("id"),
                topic_id: r.get("topic_id"),
                parent_task_id: r.get("parent_task_id"),
                title: r.get("title"),
                completed: r.get::<i64, _>("completed") != 0,
                position: r.get("position"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    /// Crea o actualiza una tarea TODO.
    pub async fn upsert_todo_task(&self, task: &TodoTaskRecord) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO todo_tasks (id, topic_id, parent_task_id, title, completed, position, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET
               topic_id = excluded.topic_id,
               parent_task_id = excluded.parent_task_id,
               title = excluded.title,
               completed = excluded.completed,
               position = excluded.position,
               updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&task.id)
        .bind(&task.topic_id)
        .bind(&task.parent_task_id)
        .bind(&task.title)
        .bind(if task.completed { 1_i64 } else { 0_i64 })
        .bind(task.position)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Actualiza únicamente el estado completado de una tarea TODO.
    pub async fn set_todo_task_completed(&self, id: &str, completed: bool) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE todo_tasks SET completed = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
        )
        .bind(if completed { 1_i64 } else { 0_i64 })
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Elimina una tarea TODO por su ID.
    pub async fn delete_todo_task(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM todo_tasks WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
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
    async fn rest_history_crud_and_order() {
        let storage = Storage::open_in_memory().await.unwrap();
        let older = RestHistoryRecord {
            id: "h-1".into(),
            workspace_id: "ws-a".into(),
            request_json: r#"{"id":"r1"}"#.into(),
            response_json: Some(r#"{"status":200}"#.into()),
            error_text: None,
            status_code: Some(200),
            elapsed_ms: Some(12),
            executed_at: "2026-12-18 10:00:00".into(),
        };
        let newer = RestHistoryRecord {
            id: "h-2".into(),
            workspace_id: "ws-a".into(),
            request_json: r#"{"id":"r2"}"#.into(),
            response_json: None,
            error_text: Some("timeout".into()),
            status_code: None,
            elapsed_ms: None,
            executed_at: "2026-12-18 10:05:00".into(),
        };
        storage.insert_rest_history(&older).await.unwrap();
        storage.insert_rest_history(&newer).await.unwrap();

        let list = storage.list_rest_history("ws-a", 50).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "h-2");
        assert_eq!(list[1].id, "h-1");
        assert!(storage.list_rest_history("ws-b", 50).await.unwrap().is_empty());

        storage.delete_rest_history_item("h-2").await.unwrap();
        assert_eq!(storage.list_rest_history("ws-a", 50).await.unwrap().len(), 1);
        storage.clear_rest_history("ws-a").await.unwrap();
        assert!(storage.list_rest_history("ws-a", 50).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn rest_history_prunes_beyond_200_per_workspace() {
        let storage = Storage::open_in_memory().await.unwrap();
        for i in 0..205 {
            storage
                .insert_rest_history(&RestHistoryRecord {
                    id: format!("h-{i}"),
                    workspace_id: "ws-cap".into(),
                    request_json: r#"{"id":"r"}"#.into(),
                    response_json: None,
                    error_text: None,
                    status_code: Some(200),
                    elapsed_ms: Some(1),
                    executed_at: format!("2026-12-18 10:{:02}:{:02}", i / 60, i % 60),
                })
                .await
                .unwrap();
        }
        let rows = storage.list_rest_history("ws-cap", 500).await.unwrap();
        assert_eq!(rows.len(), 200);
        assert_eq!(rows[0].id, "h-204");
        assert_eq!(rows[199].id, "h-5");
    }

    #[tokio::test]
    async fn rest_variable_stores_scoped_by_workspace_and_cascade() {
        let storage = Storage::open_in_memory().await.unwrap();
        let store_a = RestVariableStoreRecord {
            id: "st-a".into(),
            workspace_id: "ws-a".into(),
            name: "Local".into(),
            is_active: true,
        };
        let store_b = RestVariableStoreRecord {
            id: "st-b".into(),
            workspace_id: "ws-b".into(),
            name: "Prod".into(),
            is_active: false,
        };
        storage.upsert_rest_variable_store(&store_a).await.unwrap();
        storage.upsert_rest_variable_store(&store_b).await.unwrap();

        assert_eq!(
            storage.list_rest_variable_stores("ws-a").await.unwrap(),
            vec![store_a]
        );
        assert_eq!(
            storage.list_rest_variable_stores("ws-b").await.unwrap(),
            vec![store_b]
        );

        let vars = vec![RestVariableRecord {
            id: "v-1".into(),
            store_id: "st-a".into(),
            key: "access_token".into(),
            value: "secret-123".into(),
            enabled: true,
        }];
        storage
            .replace_rest_store_variables("st-a", &vars)
            .await
            .unwrap();
        assert_eq!(storage.list_rest_variables("st-a").await.unwrap(), vars);

        storage.delete_rest_variable_store("st-a").await.unwrap();
        assert!(storage.list_rest_variable_stores("ws-a").await.unwrap().is_empty());
        assert!(storage.list_rest_variables("st-a").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn todo_topics_and_tasks_crud_and_cascade_delete() {
        let storage = Storage::open_in_memory().await.unwrap();

        let topic_a = TodoTopicRecord {
            id: "topic-a".into(),
            workspace_id: "ws-1".into(),
            title: "Forja-ADE".into(),
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let topic_b = TodoTopicRecord {
            id: "topic-b".into(),
            workspace_id: "ws-1".into(),
            title: "Personal".into(),
            position: 1,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let topic_other_ws = TodoTopicRecord {
            id: "topic-other".into(),
            workspace_id: "ws-2".into(),
            title: "Other".into(),
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };

        storage.upsert_todo_topic(&topic_b).await.unwrap();
        storage.upsert_todo_topic(&topic_a).await.unwrap();
        storage.upsert_todo_topic(&topic_other_ws).await.unwrap();

        let topics = storage.list_todo_topics("ws-1").await.unwrap();
        assert_eq!(topics.len(), 2);
        assert_eq!(topics[0].id, "topic-a");
        assert_eq!(topics[1].id, "topic-b");

        let task_1 = TodoTaskRecord {
            id: "task-1".into(),
            topic_id: "topic-a".into(),
            parent_task_id: None,
            title: "First".into(),
            completed: false,
            position: 1,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let task_0 = TodoTaskRecord {
            id: "task-0".into(),
            topic_id: "topic-a".into(),
            parent_task_id: None,
            title: "Zeroth".into(),
            completed: true,
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let subtask_1a = TodoTaskRecord {
            id: "sub-1a".into(),
            topic_id: "topic-a".into(),
            parent_task_id: Some("task-1".into()),
            title: "Subtask 1A".into(),
            completed: false,
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let task_b = TodoTaskRecord {
            id: "task-b".into(),
            topic_id: "topic-b".into(),
            parent_task_id: None,
            title: "In topic B".into(),
            completed: false,
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };

        storage.upsert_todo_task(&task_1).await.unwrap();
        storage.upsert_todo_task(&task_0).await.unwrap();
        storage.upsert_todo_task(&subtask_1a).await.unwrap();
        storage.upsert_todo_task(&task_b).await.unwrap();

        let tasks = storage.list_todo_tasks_for_workspace("ws-1").await.unwrap();
        assert_eq!(tasks.len(), 4);
        let topic_a_top: Vec<&TodoTaskRecord> = tasks
            .iter()
            .filter(|t| t.topic_id == "topic-a" && t.parent_task_id.is_none())
            .collect();
        assert_eq!(topic_a_top.len(), 2);
        assert_eq!(topic_a_top[0].id, "task-0");
        assert!(topic_a_top[0].completed);
        assert_eq!(topic_a_top[1].id, "task-1");
        assert!(!topic_a_top[1].completed);
        let loaded_sub = tasks.iter().find(|t| t.id == "sub-1a").unwrap();
        assert_eq!(loaded_sub.parent_task_id.as_deref(), Some("task-1"));

        storage.set_todo_task_completed("sub-1a", true).await.unwrap();
        let tasks = storage.list_todo_tasks_for_workspace("ws-1").await.unwrap();
        assert!(tasks.iter().find(|t| t.id == "sub-1a").unwrap().completed);

        // Deleting a parent task cascades to its subtasks
        storage.delete_todo_task("task-1").await.unwrap();
        let tasks = storage.list_todo_tasks_for_workspace("ws-1").await.unwrap();
        assert!(tasks.iter().all(|t| t.id != "task-1" && t.id != "sub-1a"));
        assert_eq!(tasks.len(), 2);

        // Deleting topic-a cascades to remaining tasks in topic-a, leaving topic-b and task-b intact
        storage.delete_todo_topic("topic-a").await.unwrap();
        let topics = storage.list_todo_topics("ws-1").await.unwrap();
        assert_eq!(topics.len(), 1);
        assert_eq!(topics[0].id, "topic-b");

        let tasks = storage.list_todo_tasks_for_workspace("ws-1").await.unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, "task-b");
    }
}

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteRow};
use sqlx::{Column, ConnectOptions, Row, TypeInfo, ValueRef};
use std::path::Path;
use std::time::Instant;

/// Tabla o vista de una base de datos SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DbTable {
    pub name: String,
    pub kind: String,
}

/// Resultado de ejecutar una sentencia SQL.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DbQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub rows_affected: Option<u64>,
    pub elapsed_ms: u64,
    pub truncated: bool,
}

/// Quita espacios y comentarios SQL iniciales (`-- ...` y `/* ... */`).
fn strip_leading_sql_noise(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed.strip_prefix("--") {
            rest = after.split_once('\n').map(|(_, r)| r).unwrap_or("");
        } else if let Some(after) = trimmed.strip_prefix("/*") {
            rest = after.split_once("*/").map(|(_, r)| r).unwrap_or("");
        } else {
            return trimmed;
        }
    }
}

fn first_keyword(sql: &str) -> String {
    strip_leading_sql_noise(sql)
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// Indica si la sentencia solo consulta datos (`SELECT`, `WITH`, `PRAGMA`, `EXPLAIN`).
pub fn is_read_only_sql(sql: &str) -> bool {
    matches!(
        first_keyword(sql).as_str(),
        "SELECT" | "WITH" | "PRAGMA" | "EXPLAIN"
    )
}

fn returns_rows(sql: &str) -> bool {
    is_read_only_sql(sql)
}

fn cell_to_string(row: &SqliteRow, idx: usize) -> String {
    let raw = match row.try_get_raw(idx) {
        Ok(raw) => raw,
        Err(_) => return "?".into(),
    };
    if raw.is_null() {
        return "NULL".into();
    }
    let type_name = raw.type_info().name().to_ascii_uppercase();
    match type_name.as_str() {
        "INTEGER" | "BOOLEAN" => row
            .try_get::<i64, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "REAL" => row
            .try_get::<f64, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "BLOB" => row
            .try_get::<Vec<u8>, _>(idx)
            .map(|v| format!("<blob {} bytes>", v.len()))
            .unwrap_or_else(|_| "<blob>".into()),
        _ => row
            .try_get::<String, _>(idx)
            .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<f64, _>(idx).map(|v| v.to_string()))
            .unwrap_or_else(|_| "?".into()),
    }
}

async fn connect(path: &Path, read_only: bool) -> anyhow::Result<sqlx::SqliteConnection> {
    SqliteConnectOptions::new()
        .filename(path)
        .read_only(read_only)
        .create_if_missing(false)
        .connect()
        .await
        .with_context(|| format!("no se pudo abrir la base de datos {}", path.display()))
}

/// Lista las tablas y vistas del archivo SQLite `path` (apertura de solo lectura).
pub async fn list_tables(path: &Path) -> anyhow::Result<Vec<DbTable>> {
    let mut conn = connect(path, true).await?;
    let rows = sqlx::query(
        "SELECT name, type FROM sqlite_master \
         WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' \
         ORDER BY type, name",
    )
    .fetch_all(&mut conn)
    .await?;
    Ok(rows
        .iter()
        .map(|r| DbTable {
            name: r.get::<String, _>("name"),
            kind: r.get::<String, _>("type"),
        })
        .collect())
}

/// Ejecuta `sql` sobre el archivo SQLite `path`.
///
/// Con `read_only = true` solo se aceptan consultas de lectura y la conexión se abre en modo solo lectura.
pub async fn run_query(
    path: &Path,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> anyhow::Result<DbQueryResult> {
    let sql = sql.trim();
    if sql.is_empty() {
        anyhow::bail!("La sentencia SQL no puede estar vacía");
    }
    if read_only && !is_read_only_sql(sql) {
        anyhow::bail!("Modo solo lectura: solo se permiten SELECT, WITH, PRAGMA y EXPLAIN");
    }

    let mut conn = connect(path, read_only).await?;
    let started = Instant::now();

    if returns_rows(sql) {
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_all(&mut conn)
            .await?;
        let columns: Vec<String> = rows
            .first()
            .map(|r| r.columns().iter().map(|c| c.name().to_string()).collect())
            .unwrap_or_default();
        let truncated = rows.len() > max_rows;
        let data: Vec<Vec<String>> = rows
            .iter()
            .take(max_rows)
            .map(|row| (0..row.columns().len()).map(|i| cell_to_string(row, i)).collect())
            .collect();
        Ok(DbQueryResult {
            columns,
            rows: data,
            rows_affected: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated,
        })
    } else {
        let done = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut conn)
            .await?;
        Ok(DbQueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: Some(done.rows_affected()),
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqliteConnectOptions;
    use tempfile::tempdir;

    #[test]
    fn is_read_only_sql_detects_statements() {
        assert!(is_read_only_sql("SELECT 1"));
        assert!(is_read_only_sql("  -- nota\n  select * from t"));
        assert!(is_read_only_sql("/* c */ WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(is_read_only_sql("PRAGMA table_info(t)"));
        assert!(!is_read_only_sql("INSERT INTO t VALUES (1)"));
        assert!(!is_read_only_sql("drop table t"));
        assert!(!is_read_only_sql(""));
    }

    #[tokio::test]
    async fn sqlite_client_lists_tables_queries_and_blocks_writes_in_read_only() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("demo.db");

        // Crea el archivo con una conexión escribible.
        let mut conn = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::query("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, score REAL)")
            .execute(&mut conn)
            .await
            .unwrap();
        drop(conn);

        let insert = run_query(
            &db_path,
            "INSERT INTO users (name, score) VALUES ('ana', 1.5), ('luis', NULL)",
            false,
            100,
        )
        .await
        .unwrap();
        assert_eq!(insert.rows_affected, Some(2));

        let tables = list_tables(&db_path).await.unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].name, "users");
        assert_eq!(tables[0].kind, "table");

        let res = run_query(&db_path, "SELECT id, name, score FROM users ORDER BY id", true, 100)
            .await
            .unwrap();
        assert_eq!(res.columns, vec!["id", "name", "score"]);
        assert_eq!(res.rows.len(), 2);
        assert_eq!(res.rows[0], vec!["1", "ana", "1.5"]);
        assert_eq!(res.rows[1][2], "NULL");
        assert!(!res.truncated);

        let limited = run_query(&db_path, "SELECT * FROM users", true, 1).await.unwrap();
        assert_eq!(limited.rows.len(), 1);
        assert!(limited.truncated);

        let blocked = run_query(&db_path, "DELETE FROM users", true, 100).await;
        assert!(blocked.is_err());
    }
}

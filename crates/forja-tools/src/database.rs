use crate::mongodb::{
    MongoFindSpec, MongoQueryResult, build_mongo_filter_doc, build_mongo_projection_doc,
    build_mongo_sort_doc, collect_field_paths, document_to_item, format_mongo_id_display,
    parse_extjson_bson, parse_extjson_document,
};
use anyhow::Context;
use forja_core::config::DatabaseConnectionKind;
use futures_util::StreamExt;
use mongodb::bson::{Bson, Document, doc};
use mongodb::options::ClientOptions;
use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgRow};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow};
use sqlx::{Column, ConnectOptions, Executor, Row, SqlSafeStr, TypeInfo, ValueRef};
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    #[serde(default)]
    pub column_types: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub rows_affected: Option<u64>,
    pub elapsed_ms: u64,
    pub truncated: bool,
    #[serde(default)]
    pub total_count: Option<u64>,
    #[serde(default)]
    pub offset: u64,
}

/// Modo de valor por defecto / generación de una columna en `CREATE TABLE`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ColumnDefaultSpec {
    #[default]
    None,
    Constant(String),
    Expression(String),
    GeneratedStored(String),
    IdentityAlways,
    IdentityByDefault,
    SqliteAutoincrement,
}

/// Especificación de una columna para generar `CREATE TABLE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTableColumnSpec {
    pub name: String,
    pub data_type: String,
    pub default_spec: ColumnDefaultSpec,
    pub primary_key: bool,
    pub not_null: bool,
    pub unique: bool,
}

/// Especificación de una nueva tabla para generar `CREATE TABLE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTableSpec {
    pub schema: Option<String>,
    pub name: String,
    pub columns: Vec<CreateTableColumnSpec>,
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.trim().replace('"', "\"\""))
}

/// Acción destructiva desde el menú contextual de una tabla o vista en el árbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableDestructiveAction {
    Empty,
    Truncate,
    Drop,
}

fn quote_qualified_table(table_name: &str) -> String {
    let trimmed = table_name.trim();
    if let Some((schema, tn)) = trimmed.split_once('.') {
        format!("{}.{}", quote_ident(schema), quote_ident(tn))
    } else {
        quote_ident(trimmed)
    }
}

/// Construye la sentencia SQL para vaciar (`DELETE`), truncar (`TRUNCATE`) o eliminar (`DROP`) una tabla/vista.
pub fn build_table_action_sql(
    kind: DatabaseConnectionKind,
    table_name: &str,
    table_kind: &str,
    action: TableDestructiveAction,
) -> anyhow::Result<String> {
    if table_name.trim().is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    let quoted = quote_qualified_table(table_name);
    let sql = match action {
        TableDestructiveAction::Empty => format!("DELETE FROM {quoted};"),
        TableDestructiveAction::Truncate => match kind {
            DatabaseConnectionKind::Postgres => format!("TRUNCATE TABLE {quoted};"),
            DatabaseConnectionKind::SqliteFile => format!("DELETE FROM {quoted};"),
            DatabaseConnectionKind::MongoDb => {
                anyhow::bail!("MongoDB no usa sentencias SQL")
            }
        },
        TableDestructiveAction::Drop => {
            if table_kind.eq_ignore_ascii_case("view") {
                format!("DROP VIEW {quoted};")
            } else {
                format!("DROP TABLE {quoted};")
            }
        }
    };
    Ok(sql)
}

fn format_sql_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("null") {
        return "NULL".to_string();
    }
    if trimmed.eq_ignore_ascii_case("default") {
        return "DEFAULT".to_string();
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return "TRUE".to_string();
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return "FALSE".to_string();
    }
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let has_bad_leading_zero = unsigned.len() > 1
        && unsigned.starts_with('0')
        && unsigned
            .as_bytes()
            .get(1)
            .is_some_and(|b| b.is_ascii_digit());
    if !has_bad_leading_zero
        && (i64::from_str(trimmed).is_ok()
            || f64::from_str(trimmed).is_ok_and(|f| f.is_finite()))
    {
        return trimmed.to_string();
    }
    format!("'{}'", raw.replace('\'', "''"))
}

/// Construye una sentencia `INSERT INTO` omitiendo columnas con valor vacío para usar sus defaults.
pub fn build_insert_row_sql(
    table_name: &str,
    values: &[(String, String)],
) -> anyhow::Result<String> {
    if table_name.trim().is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    let quoted = quote_qualified_table(table_name);
    let non_empty: Vec<(&str, &str)> = values
        .iter()
        .filter(|(_, val)| !val.trim().is_empty())
        .map(|(col, val)| (col.as_str(), val.as_str()))
        .collect();
    if non_empty.is_empty() {
        return Ok(format!("INSERT INTO {quoted} DEFAULT VALUES;"));
    }
    let cols = non_empty
        .iter()
        .map(|(col, _)| quote_ident(col))
        .collect::<Vec<_>>()
        .join(", ");
    let vals = non_empty
        .iter()
        .map(|(_, val)| format_sql_value(val))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!("INSERT INTO {quoted} ({cols}) VALUES ({vals});"))
}

/// Columna objetivo de un filtro de tabla (estilo Postico 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableFilterColumn {
    AnyColumn,
    Column(String),
    CustomSql,
}

/// Categoría de columna usada para determinar los operadores de filtro disponibles (estilo Postico 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableColumnFilterCategory {
    Any,
    Text,
    Numeric,
    Temporal,
    Boolean,
    Uuid,
}

impl TableColumnFilterCategory {
    pub fn from_sql_type(sql_type: &str) -> Self {
        let upper = sql_type.trim().to_ascii_uppercase();
        if upper.is_empty() {
            return Self::Text;
        }
        if upper.contains("BOOL") {
            return Self::Boolean;
        }
        if upper.contains("UUID") {
            return Self::Uuid;
        }
        if upper.contains("DATE") || upper.contains("TIME") || upper.contains("INTERVAL") {
            return Self::Temporal;
        }
        if upper.contains("INT")
            || upper.contains("SERIAL")
            || upper.contains("REAL")
            || upper.contains("FLOAT")
            || upper.contains("DOUBLE")
            || upper.contains("NUMERIC")
            || upper.contains("DECIMAL")
            || upper.contains("MONEY")
            || upper.contains("NUMBER")
        {
            return Self::Numeric;
        }
        Self::Text
    }
}

/// Operador de un filtro de tabla (estilo Postico 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableFilterOperator {
    Contains,
    IsExactly,
    BeginsWith,
    EndsWith,
    Like,
    IsInList,
    IsNotInList,
    Equals,
    NotEquals,
    IsDistinctFrom,
    LessThan,
    GreaterThan,
    LessOrEqual,
    GreaterOrEqual,
    IsNull,
    IsNotNull,
}

impl TableFilterOperator {
    pub const ALL: &'static [Self] = &[
        Self::Contains,
        Self::IsExactly,
        Self::BeginsWith,
        Self::EndsWith,
        Self::Like,
        Self::IsInList,
        Self::IsNotInList,
        Self::Equals,
        Self::NotEquals,
        Self::IsDistinctFrom,
        Self::LessThan,
        Self::GreaterThan,
        Self::LessOrEqual,
        Self::GreaterOrEqual,
        Self::IsNull,
        Self::IsNotNull,
    ];

    pub fn options_for(category: TableColumnFilterCategory) -> &'static [Self] {
        match category {
            TableColumnFilterCategory::Any => &[
                Self::Contains,
                Self::IsExactly,
                Self::BeginsWith,
                Self::EndsWith,
                Self::Like,
                Self::IsNull,
                Self::IsNotNull,
            ],
            TableColumnFilterCategory::Text => &[
                Self::Contains,
                Self::IsExactly,
                Self::BeginsWith,
                Self::EndsWith,
                Self::Like,
                Self::IsInList,
                Self::IsNotInList,
                Self::NotEquals,
                Self::IsDistinctFrom,
                Self::IsNull,
                Self::IsNotNull,
            ],
            TableColumnFilterCategory::Numeric | TableColumnFilterCategory::Temporal => &[
                Self::IsInList,
                Self::IsNotInList,
                Self::Equals,
                Self::NotEquals,
                Self::IsDistinctFrom,
                Self::LessThan,
                Self::GreaterThan,
                Self::LessOrEqual,
                Self::GreaterOrEqual,
                Self::IsNull,
                Self::IsNotNull,
            ],
            TableColumnFilterCategory::Boolean => &[
                Self::Equals,
                Self::NotEquals,
                Self::IsDistinctFrom,
                Self::IsNull,
                Self::IsNotNull,
            ],
            TableColumnFilterCategory::Uuid => &[
                Self::Equals,
                Self::NotEquals,
                Self::IsInList,
                Self::IsNotInList,
                Self::IsDistinctFrom,
                Self::IsNull,
                Self::IsNotNull,
            ],
        }
    }

    pub fn default_for(category: TableColumnFilterCategory) -> Self {
        match category {
            TableColumnFilterCategory::Any | TableColumnFilterCategory::Text => Self::Contains,
            TableColumnFilterCategory::Numeric
            | TableColumnFilterCategory::Temporal
            | TableColumnFilterCategory::Boolean
            | TableColumnFilterCategory::Uuid => Self::Equals,
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(self, Self::IsNull | Self::IsNotNull)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::IsExactly => "is exactly",
            Self::BeginsWith => "begins with",
            Self::EndsWith => "ends with",
            Self::Like => "like",
            Self::IsInList => "is in list",
            Self::IsNotInList => "is not in list",
            Self::Equals => "=",
            Self::NotEquals => "≠",
            Self::IsDistinctFrom => "is distinct from",
            Self::LessThan => "<",
            Self::GreaterThan => ">",
            Self::LessOrEqual => "≤",
            Self::GreaterOrEqual => "≥",
            Self::IsNull => "is NULL",
            Self::IsNotNull => "is not NULL",
        }
    }
}

/// Definición de un filtro individual por columna.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFilterSpec {
    pub column: TableFilterColumn,
    pub operator: TableFilterOperator,
    pub value: String,
}

fn format_single_filter_predicate(
    kind: DatabaseConnectionKind,
    col: &str,
    operator: TableFilterOperator,
    value: &str,
) -> Option<String> {
    let col_q = quote_ident(col);
    let like_kw = if kind == DatabaseConnectionKind::Postgres {
        "ILIKE"
    } else {
        "LIKE"
    };
    let esc = |s: &str| s.replace('\'', "''");
    match operator {
        TableFilterOperator::Contains => {
            Some(format!("CAST({col_q} AS TEXT) {like_kw} '%{}%'", esc(value)))
        }
        TableFilterOperator::BeginsWith => {
            Some(format!("CAST({col_q} AS TEXT) {like_kw} '{}%'", esc(value)))
        }
        TableFilterOperator::EndsWith => {
            Some(format!("CAST({col_q} AS TEXT) {like_kw} '%{}'", esc(value)))
        }
        TableFilterOperator::Like => {
            Some(format!("CAST({col_q} AS TEXT) {like_kw} '{}'", esc(value)))
        }
        TableFilterOperator::IsExactly | TableFilterOperator::Equals => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} = {rhs}"))
        }
        TableFilterOperator::NotEquals => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} <> {rhs}"))
        }
        TableFilterOperator::IsDistinctFrom => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} IS DISTINCT FROM {rhs}"))
        }
        TableFilterOperator::LessThan => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} < {rhs}"))
        }
        TableFilterOperator::GreaterThan => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} > {rhs}"))
        }
        TableFilterOperator::LessOrEqual => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} <= {rhs}"))
        }
        TableFilterOperator::GreaterOrEqual => {
            let rhs = if kind == DatabaseConnectionKind::Postgres {
                format!("'{}'", esc(value))
            } else {
                format_sql_value(value)
            };
            Some(format!("{col_q} >= {rhs}"))
        }
        TableFilterOperator::IsInList | TableFilterOperator::IsNotInList => {
            let items: Vec<String> = value
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| {
                    if kind == DatabaseConnectionKind::Postgres {
                        format!("'{}'", esc(s))
                    } else {
                        format_sql_value(s)
                    }
                })
                .collect();
            if items.is_empty() {
                None
            } else {
                let kw = if operator == TableFilterOperator::IsNotInList {
                    "NOT IN"
                } else {
                    "IN"
                };
                Some(format!("{col_q} {kw} ({})", items.join(", ")))
            }
        }
        TableFilterOperator::IsNull => Some(format!("{col_q} IS NULL")),
        TableFilterOperator::IsNotNull => Some(format!("{col_q} IS NOT NULL")),
    }
}

/// Construye `SELECT <cols|*> FROM <table> [WHERE ...] [ORDER BY ...] LIMIT <limit>;`.
#[allow(clippy::too_many_arguments)]
pub fn build_table_query_sql(
    kind: DatabaseConnectionKind,
    table_name: &str,
    visible_columns: Option<&[String]>,
    all_columns: &[String],
    filters: &[TableFilterSpec],
    sort: Option<(&str, TableSortDirection)>,
    limit: usize,
) -> String {
    let quoted = quote_qualified_table(table_name);
    let projection = match visible_columns {
        Some(cols) if !cols.is_empty() => cols
            .iter()
            .map(|c| quote_ident(c))
            .collect::<Vec<_>>()
            .join(", "),
        _ => "*".to_string(),
    };
    let mut clauses = Vec::new();
    for f in filters {
        let trimmed = f.value.trim();
        match &f.column {
            TableFilterColumn::CustomSql => {
                if !trimmed.is_empty() {
                    clauses.push(format!("({trimmed})"));
                }
            }
            TableFilterColumn::Column(col) => {
                if f.operator.needs_value() && trimmed.is_empty() {
                    continue;
                }
                if let Some(p) = format_single_filter_predicate(kind, col, f.operator, &f.value) {
                    clauses.push(p);
                }
            }
            TableFilterColumn::AnyColumn => {
                if f.operator.needs_value() && trimmed.is_empty() {
                    continue;
                }
                if all_columns.is_empty() {
                    continue;
                }
                let parts: Vec<String> = all_columns
                    .iter()
                    .filter_map(|col| {
                        format_single_filter_predicate(kind, col, f.operator, &f.value)
                    })
                    .collect();
                if parts.len() == 1 {
                    clauses.push(parts[0].clone());
                } else if !parts.is_empty() {
                    clauses.push(format!("({})", parts.join(" OR ")));
                }
            }
        }
    }
    let mut sql = format!("SELECT {projection} FROM {quoted}");
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    if let Some((col, dir)) = sort {
        let dir_kw = match dir {
            TableSortDirection::Asc => "ASC",
            TableSortDirection::Desc => "DESC",
        };
        sql.push_str(&format!(" ORDER BY {} {dir_kw}", quote_ident(col)));
    }
    sql.push_str(&format!(" LIMIT {limit};"));
    sql
}

/// Construye `SELECT * FROM <table> [WHERE ...] [ORDER BY ...] LIMIT <limit>;` a partir de filtros activos.
pub fn build_filtered_table_select_sql(
    kind: DatabaseConnectionKind,
    table_name: &str,
    all_columns: &[String],
    filters: &[TableFilterSpec],
    sort: Option<(&str, TableSortDirection)>,
    limit: usize,
) -> String {
    build_table_query_sql(kind, table_name, None, all_columns, filters, sort, limit)
}

fn strip_outer_parens(s: &str) -> &str {
    let t = s.trim();
    if !(t.starts_with('(') && t.ends_with(')')) {
        return t;
    }
    let mut depth = 0i32;
    let mut in_single = false;
    let mut in_double = false;
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if in_double {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    i += 2;
                    continue;
                }
                in_double = false;
            }
        } else {
            match b {
                b'\'' => in_single = true,
                b'"' => in_double = true,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < bytes.len() {
                        return t;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    if depth == 0 {
        t[1..t.len() - 1].trim()
    } else {
        t
    }
}

fn split_top_level_keyword<'a>(input: &'a str, kw: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let bytes = input.as_bytes();
    let kw_bytes = kw.as_bytes();
    let mut depth = 0i32;
    let mut in_single = false;
    let mut in_double = false;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    i += 2;
                    continue;
                }
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            _ if depth == 0 && i + kw_bytes.len() <= bytes.len() => {
                if input[i..i + kw_bytes.len()].eq_ignore_ascii_case(kw) {
                    let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b')';
                    let next_ok = i + kw_bytes.len() == bytes.len()
                        || bytes[i + kw_bytes.len()].is_ascii_whitespace()
                        || bytes[i + kw_bytes.len()] == b'(';
                    if prev_ok && next_ok {
                        parts.push(input[start..i].trim());
                        i += kw_bytes.len();
                        start = i;
                        continue;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn find_top_level_keyword(input: &str, kw: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let kw_bytes = kw.as_bytes();
    let mut depth = 0i32;
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    i += 2;
                    continue;
                }
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            _ if depth == 0 && i + kw_bytes.len() <= bytes.len() => {
                if input[i..i + kw_bytes.len()].eq_ignore_ascii_case(kw) {
                    let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b')';
                    let next_ok = i + kw_bytes.len() == bytes.len()
                        || bytes[i + kw_bytes.len()].is_ascii_whitespace()
                        || bytes[i + kw_bytes.len()] == b'(';
                    if prev_ok && next_ok {
                        return Some(i);
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn unquote_sql_single(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        t[1..t.len() - 1].replace("''", "'")
    } else {
        t.to_string()
    }
}

fn unquote_sql_ident(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].replace("\"\"", "\"")
    } else {
        t.to_string()
    }
}

fn parse_single_filter_predicate(pred: &str) -> Option<(String, TableFilterOperator, String)> {
    let p = pred.trim();
    // Extraer columna desde CAST("col" AS TEXT) ... o "col" ...
    let (col_name, after_col) = if p.len() > 5 && p[..5].eq_ignore_ascii_case("cast(") {
        let rest = &p[5..];
        let as_idx = rest.to_ascii_lowercase().find(" as ")?;
        let col_part = rest[..as_idx].trim();
        let close_idx = rest[as_idx..].find(')')?;
        let after = rest[as_idx + close_idx + 1..].trim();
        (unquote_sql_ident(col_part), after)
    } else if p.starts_with('"') {
        let bytes = p.as_bytes();
        let mut i = 1;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    i += 2;
                    continue;
                }
                break;
            }
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        (unquote_sql_ident(&p[..=i]), p[i + 1..].trim())
    } else {
        if p.starts_with('(') {
            return None;
        }
        let end = p.find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '<' || c == '>')?;
        let raw_col = &p[..end];
        if raw_col.contains('(') || raw_col.contains(')') {
            return None;
        }
        (raw_col.to_string(), p[end..].trim())
    };
    let lower_after = after_col.to_ascii_lowercase();
    if lower_after == "is null" {
        return Some((col_name, TableFilterOperator::IsNull, String::new()));
    }
    if lower_after == "is not null" {
        return Some((col_name, TableFilterOperator::IsNotNull, String::new()));
    }
    if let Some(rest) = after_col
        .strip_prefix("ILIKE ")
        .or_else(|| after_col.strip_prefix("ilike "))
        .or_else(|| after_col.strip_prefix("LIKE "))
        .or_else(|| after_col.strip_prefix("like "))
    {
        let pat = unquote_sql_single(rest);
        if let Some(inner) = pat.strip_prefix('%').and_then(|s| s.strip_suffix('%'))
            && !inner.contains('%')
        {
            return Some((col_name, TableFilterOperator::Contains, inner.to_string()));
        }
        if let Some(inner) = pat.strip_suffix('%')
            && !inner.contains('%')
        {
            return Some((col_name, TableFilterOperator::BeginsWith, inner.to_string()));
        }
        if let Some(inner) = pat.strip_prefix('%')
            && !inner.contains('%')
        {
            return Some((col_name, TableFilterOperator::EndsWith, inner.to_string()));
        }
        return Some((col_name, TableFilterOperator::Like, pat));
    }
    if lower_after.starts_with("is distinct from ") {
        let rest = after_col["is distinct from ".len()..].trim();
        return Some((
            col_name,
            TableFilterOperator::IsDistinctFrom,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col.strip_prefix("<=") {
        return Some((
            col_name,
            TableFilterOperator::LessOrEqual,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col.strip_prefix(">=") {
        return Some((
            col_name,
            TableFilterOperator::GreaterOrEqual,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col
        .strip_prefix("<>")
        .or_else(|| after_col.strip_prefix("!="))
    {
        return Some((
            col_name,
            TableFilterOperator::NotEquals,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col.strip_prefix('<') {
        return Some((
            col_name,
            TableFilterOperator::LessThan,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col.strip_prefix('>') {
        return Some((
            col_name,
            TableFilterOperator::GreaterThan,
            unquote_sql_single(rest),
        ));
    }
    if let Some(rest) = after_col.strip_prefix('=') {
        return Some((
            col_name,
            TableFilterOperator::IsExactly,
            unquote_sql_single(rest),
        ));
    }
    if lower_after.starts_with("not in ") || lower_after.starts_with("not in(") {
        let inner = after_col[6..].trim();
        let inner = strip_outer_parens(inner);
        let mut items = Vec::new();
        let mut cur = String::new();
        let mut in_single = false;
        let bytes = inner.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if in_single {
                if b == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        cur.push('\'');
                        cur.push('\'');
                        i += 2;
                        continue;
                    }
                    in_single = false;
                }
                cur.push(b as char);
            } else if b == b'\'' {
                in_single = true;
                cur.push('\'');
            } else if b == b',' {
                let item = unquote_sql_single(&cur);
                if !item.is_empty() {
                    items.push(item);
                }
                cur.clear();
            } else {
                cur.push(b as char);
            }
            i += 1;
        }
        let item = unquote_sql_single(&cur);
        if !item.is_empty() {
            items.push(item);
        }
        return Some((col_name, TableFilterOperator::IsNotInList, items.join(", ")));
    }
    if lower_after.starts_with("in ") || lower_after.starts_with("in(") {
        let inner = after_col[2..].trim();
        let inner = strip_outer_parens(inner);
        let mut items = Vec::new();
        let mut cur = String::new();
        let mut in_single = false;
        let bytes = inner.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if in_single {
                if b == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        cur.push('\'');
                        cur.push('\'');
                        i += 2;
                        continue;
                    }
                    in_single = false;
                }
                cur.push(b as char);
            } else if b == b'\'' {
                in_single = true;
                cur.push('\'');
            } else if b == b',' {
                let item = unquote_sql_single(&cur);
                if !item.is_empty() {
                    items.push(item);
                }
                cur.clear();
            } else {
                cur.push(b as char);
            }
            i += 1;
        }
        let item = unquote_sql_single(&cur);
        if !item.is_empty() {
            items.push(item);
        }
        return Some((col_name, TableFilterOperator::IsInList, items.join(", ")));
    }
    None
}

/// Parsea los filtros `WHERE` de un `SELECT * FROM <table> ...` en filtros estructurados estilo Postico 2.
/// Devuelve `None` si la consulta no es un `SELECT * FROM <table>` simple compatible.
fn strip_select_from_table_prefix<'a>(sql: &'a str, table_name: &str) -> Option<&'a str> {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.len() <= 7 || !trimmed[..7].eq_ignore_ascii_case("select ") {
        return None;
    }
    let after_select = trimmed[7..].trim_start();
    let from_idx = find_top_level_keyword(after_select, "from")?;
    let projection = after_select[..from_idx].trim();
    if projection.is_empty()
        || projection.contains('(')
        || projection.contains(')')
        || (projection.len() >= 9 && projection[..9].eq_ignore_ascii_case("distinct "))
    {
        return None;
    }
    let after_from = after_select[from_idx + 4..].trim_start();
    let quoted_tbl = quote_qualified_table(table_name);
    let raw_tbl = table_name.trim();
    let lower_after = after_from.to_ascii_lowercase();
    let rest = if lower_after.starts_with(&quoted_tbl.to_ascii_lowercase()) {
        &after_from[quoted_tbl.len()..]
    } else if lower_after.starts_with(&raw_tbl.to_ascii_lowercase()) {
        &after_from[raw_tbl.len()..]
    } else {
        return None;
    };
    if !rest.is_empty() && !rest.as_bytes()[0].is_ascii_whitespace() {
        return None;
    }
    Some(rest.trim())
}

pub fn parse_table_select_filters(
    sql: &str,
    table_name: &str,
    all_columns: &[String],
) -> Option<Vec<TableFilterSpec>> {
    let mut rest = strip_select_from_table_prefix(sql, table_name)?;
    if let Some(limit_idx) = find_top_level_keyword(rest, "limit") {
        rest = rest[..limit_idx].trim();
    }
    if let Some(order_idx) = find_top_level_keyword(rest, "order by") {
        rest = rest[..order_idx].trim();
    }
    for forbidden in ["join", "group by", "having", "union", "intersect", "except"] {
        if find_top_level_keyword(rest, forbidden).is_some() {
            return None;
        }
    }
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let where_body = if rest.len() > 6 && rest[..6].eq_ignore_ascii_case("where ") {
        rest[6..].trim()
    } else {
        return None;
    };
    if where_body.is_empty() {
        return Some(Vec::new());
    }
    let and_parts = split_top_level_keyword(where_body, "AND");
    let mut result = Vec::new();
    for part in and_parts {
        let inner = strip_outer_parens(part);
        let or_parts = split_top_level_keyword(inner, "OR");
        if or_parts.len() > 1 {
            let parsed_or: Option<Vec<_>> = or_parts
                .iter()
                .map(|op| parse_single_filter_predicate(op))
                .collect();
            if let Some(list) = parsed_or
                && let Some((_, first_op, first_val)) = list.first()
                && list.iter().all(|(_, op, val)| op == first_op && val == first_val)
                && (all_columns.is_empty() || list.len() == all_columns.len())
            {
                result.push(TableFilterSpec {
                    column: TableFilterColumn::AnyColumn,
                    operator: *first_op,
                    value: first_val.clone(),
                });
                continue;
            }
        }
        if let Some((col, op, val)) = parse_single_filter_predicate(part) {
            result.push(TableFilterSpec {
                column: TableFilterColumn::Column(col),
                operator: op,
                value: val,
            });
        } else {
            result.push(TableFilterSpec {
                column: TableFilterColumn::CustomSql,
                operator: TableFilterOperator::Contains,
                value: strip_outer_parens(part).to_string(),
            });
        }
    }
    Some(result)
}

/// Dirección de ordenamiento para encabezados de tabla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableSortDirection {
    Asc,
    Desc,
}

/// Construye una consulta `SELECT * FROM <table> [ORDER BY <col> ASC|DESC] LIMIT <limit>;`.
pub fn build_table_select_sql(
    table_name: &str,
    sort: Option<(&str, TableSortDirection)>,
    limit: usize,
) -> String {
    let quoted = quote_qualified_table(table_name);
    match sort {
        Some((col, dir)) => {
            let dir_kw = match dir {
                TableSortDirection::Asc => "ASC",
                TableSortDirection::Desc => "DESC",
            };
            format!(
                "SELECT * FROM {quoted} ORDER BY {} {dir_kw} LIMIT {limit};",
                quote_ident(col)
            )
        }
        None => format!("SELECT * FROM {quoted} LIMIT {limit};"),
    }
}

/// Detecta si `sql` es una consulta estándar `SELECT * FROM <table> [ORDER BY ...] [LIMIT <n>]`.
/// Devuelve `Some(limit)` (100 por defecto si se omite `LIMIT`) o `None` si es una consulta personalizada.
pub fn is_default_table_select_sql(sql: &str, table_name: &str) -> Option<usize> {
    let normalized = sql
        .trim()
        .trim_end_matches(';')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let lower = normalized.to_ascii_lowercase();
    let quoted_prefix = format!("select * from {}", quote_qualified_table(table_name).to_ascii_lowercase());
    let raw_prefix = format!("select * from {}", table_name.trim().to_ascii_lowercase());
    let rest = if let Some(r) = lower.strip_prefix(&quoted_prefix) {
        r.trim()
    } else if let Some(r) = lower.strip_prefix(&raw_prefix) {
        r.trim()
    } else {
        return None;
    };
    if rest.is_empty() {
        return Some(100);
    }
    for forbidden in ["where ", "join ", "group by ", "having ", "union ", "intersect ", "except "]
    {
        if rest.starts_with(forbidden) || rest.contains(&format!(" {forbidden}")) {
            return None;
        }
    }
    let after_order = if let Some(r) = rest.strip_prefix("order by ") {
        if let Some(idx) = r.rfind(" limit ") {
            r[idx + 1..].trim()
        } else {
            return Some(100);
        }
    } else {
        rest
    };
    if let Some(limit_str) = after_order.strip_prefix("limit ") {
        let limit_str = limit_str.trim();
        let limit = limit_str.parse::<usize>().ok()?;
        Some(limit.max(1))
    } else {
        None
    }
}

/// Construye una sentencia `DELETE FROM <table> WHERE ...;` usando los valores de la fila para identificarla.
pub fn build_delete_row_sql(
    kind: DatabaseConnectionKind,
    table_name: &str,
    columns: &[String],
    row_values: &[String],
) -> anyhow::Result<String> {
    if table_name.trim().is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    if columns.is_empty() || columns.len() != row_values.len() {
        anyhow::bail!("Las columnas y valores de la fila no coinciden");
    }
    let quoted = quote_qualified_table(table_name);
    let where_clauses: Vec<String> = columns
        .iter()
        .zip(row_values.iter())
        .map(|(col, val)| {
            let col_q = quote_ident(col);
            if val == "NULL" {
                format!("{col_q} IS NULL")
            } else if kind == DatabaseConnectionKind::Postgres {
                format!("{col_q} = '{}'", val.replace('\'', "''"))
            } else {
                format!("{col_q} = {}", format_sql_value(val))
            }
        })
        .collect();
    Ok(format!(
        "DELETE FROM {quoted} WHERE {};",
        where_clauses.join(" AND ")
    ))
}

/// Construye una sentencia `UPDATE` usando los valores originales en `WHERE` para identificar la fila.
/// Devuelve `Ok(None)` si no hubo cambios respecto a los valores originales.
pub fn build_update_row_sql(
    kind: DatabaseConnectionKind,
    table_name: &str,
    columns: &[String],
    original_values: &[String],
    new_values: &[String],
) -> anyhow::Result<Option<String>> {
    if table_name.trim().is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    if columns.is_empty()
        || columns.len() != original_values.len()
        || columns.len() != new_values.len()
    {
        anyhow::bail!("Las columnas y valores de la fila no coinciden");
    }
    let quoted = quote_qualified_table(table_name);
    let mut set_clauses = Vec::new();
    for ((col, orig_val), new_val) in columns
        .iter()
        .zip(original_values.iter())
        .zip(new_values.iter())
    {
        if new_val == orig_val {
            continue;
        }
        let col_q = quote_ident(col);
        let rhs = if new_val.trim().eq_ignore_ascii_case("null") {
            "NULL".to_string()
        } else if new_val.trim().eq_ignore_ascii_case("default") {
            "DEFAULT".to_string()
        } else if kind == DatabaseConnectionKind::Postgres {
            format!("'{}'", new_val.replace('\'', "''"))
        } else {
            format_sql_value(new_val)
        };
        set_clauses.push(format!("{col_q} = {rhs}"));
    }
    if set_clauses.is_empty() {
        return Ok(None);
    }
    let where_clauses: Vec<String> = columns
        .iter()
        .zip(original_values.iter())
        .map(|(col, orig_val)| {
            let col_q = quote_ident(col);
            if orig_val == "NULL" {
                format!("{col_q} IS NULL")
            } else if kind == DatabaseConnectionKind::Postgres {
                format!("{col_q} = '{}'", orig_val.replace('\'', "''"))
            } else {
                format!("{col_q} = {}", format_sql_value(orig_val))
            }
        })
        .collect();
    Ok(Some(format!(
        "UPDATE {quoted} SET {} WHERE {};",
        set_clauses.join(", "),
        where_clauses.join(" AND ")
    )))
}

/// Columna leída de una tabla existente (SQLite o PostgreSQL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingTableColumn {
    pub name: String,
    pub data_type: String,
    pub default_spec: ColumnDefaultSpec,
    pub primary_key: bool,
    pub not_null: bool,
    pub unique: bool,
}

/// Columna editada para generar sentencias `ALTER TABLE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlterTableColumnSpec {
    pub original_name: Option<String>,
    pub column: CreateTableColumnSpec,
}

fn normalize_pg_type(udt_name: &str) -> String {
    match udt_name.to_ascii_lowercase().as_str() {
        "int2" => "smallint".into(),
        "int4" => "integer".into(),
        "int8" => "bigint".into(),
        "bool" => "boolean".into(),
        "float4" => "real".into(),
        "float8" => "double precision".into(),
        "bpchar" | "varchar" => "varchar".into(),
        "timestamptz" => "timestamptz".into(),
        "timestamp" => "timestamp".into(),
        other => other.to_string(),
    }
}

fn format_column_def_fragment(
    kind: DatabaseConnectionKind,
    col: &CreateTableColumnSpec,
) -> String {
    let mut parts = vec![quote_ident(col.name.trim()), col.data_type.trim().to_string()];
    match &col.default_spec {
        ColumnDefaultSpec::None | ColumnDefaultSpec::SqliteAutoincrement => {}
        ColumnDefaultSpec::Constant(val) => {
            let v = val.trim();
            if !v.is_empty() {
                parts.push(format!("DEFAULT {v}"));
            }
        }
        ColumnDefaultSpec::Expression(expr) => {
            let e = expr.trim();
            if !e.is_empty() {
                if kind == DatabaseConnectionKind::SqliteFile
                    && !(e.starts_with('(') && e.ends_with(')'))
                {
                    parts.push(format!("DEFAULT ({e})"));
                } else {
                    parts.push(format!("DEFAULT {e}"));
                }
            }
        }
        ColumnDefaultSpec::GeneratedStored(expr) => {
            let e = expr.trim();
            if !e.is_empty() && kind == DatabaseConnectionKind::Postgres {
                parts.push(format!("GENERATED ALWAYS AS ({e}) STORED"));
            }
        }
        ColumnDefaultSpec::IdentityAlways => {
            if kind == DatabaseConnectionKind::Postgres {
                parts.push("GENERATED ALWAYS AS IDENTITY".to_string());
            }
        }
        ColumnDefaultSpec::IdentityByDefault => {
            if kind == DatabaseConnectionKind::Postgres {
                parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string());
            }
        }
    }
    if col.not_null {
        parts.push("NOT NULL".to_string());
    }
    if col.unique {
        parts.push("UNIQUE".to_string());
    }
    if col.primary_key {
        parts.push("PRIMARY KEY".to_string());
    }
    parts.join(" ")
}

/// Construye la lista de sentencias `ALTER TABLE` necesarias para aplicar cambios a una tabla existente.
pub fn build_alter_table_sql(
    kind: DatabaseConnectionKind,
    original_schema: Option<&str>,
    original_name: &str,
    original_columns: &[ExistingTableColumn],
    new_name: &str,
    updated_columns: &[AlterTableColumnSpec],
) -> anyhow::Result<Vec<String>> {
    let orig_name = original_name.trim();
    let target_name = new_name.trim();
    if orig_name.is_empty() || target_name.is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    if updated_columns.is_empty() {
        anyhow::bail!("La tabla debe tener al menos una columna");
    }

    let qualified_for = |tbl: &str| match (kind, original_schema.map(str::trim)) {
        (DatabaseConnectionKind::Postgres, Some(schema)) if !schema.is_empty() => {
            format!("{}.{}", quote_ident(schema), quote_ident(tbl))
        }
        _ => quote_ident(tbl),
    };

    let mut stmts: Vec<String> = Vec::new();
    let mut current_table_name = orig_name;

    if target_name != orig_name {
        stmts.push(format!(
            "ALTER TABLE {} RENAME TO {};",
            qualified_for(orig_name),
            quote_ident(target_name)
        ));
        current_table_name = target_name;
    }

    let table_ref = qualified_for(current_table_name);

    // 1. DROP columns that were removed.
    let kept_originals: std::collections::HashSet<&str> = updated_columns
        .iter()
        .filter_map(|c| c.original_name.as_deref())
        .collect();
    for orig_col in original_columns {
        if !kept_originals.contains(orig_col.name.as_str()) {
            stmts.push(format!(
                "ALTER TABLE {table_ref} DROP COLUMN {};",
                quote_ident(&orig_col.name)
            ));
        }
    }

    // 2. Rename and alter existing columns.
    for upd in updated_columns {
        let col_name = upd.column.name.trim();
        let col_type = upd.column.data_type.trim();
        if col_name.is_empty() {
            anyhow::bail!("Todas las columnas deben tener un nombre");
        }
        if col_type.is_empty() {
            anyhow::bail!("La columna '{col_name}' debe tener un tipo de dato");
        }

        if let Some(orig_col_name) = upd.original_name.as_deref() {
            let mut active_col_name = orig_col_name;
            if col_name != orig_col_name {
                stmts.push(format!(
                    "ALTER TABLE {table_ref} RENAME COLUMN {} TO {};",
                    quote_ident(orig_col_name),
                    quote_ident(col_name)
                ));
                active_col_name = col_name;
            }
            if kind == DatabaseConnectionKind::Postgres
                && let Some(orig_col) = original_columns.iter().find(|c| c.name == orig_col_name)
            {
                let qcol = quote_ident(active_col_name);
                if !col_type.eq_ignore_ascii_case(orig_col.data_type.trim()) {
                    stmts.push(format!(
                        "ALTER TABLE {table_ref} ALTER COLUMN {qcol} TYPE {col_type};"
                    ));
                }
                if upd.column.not_null != orig_col.not_null {
                    if upd.column.not_null {
                        stmts.push(format!(
                            "ALTER TABLE {table_ref} ALTER COLUMN {qcol} SET NOT NULL;"
                        ));
                    } else {
                        stmts.push(format!(
                            "ALTER TABLE {table_ref} ALTER COLUMN {qcol} DROP NOT NULL;"
                        ));
                    }
                }
                if upd.column.default_spec != orig_col.default_spec {
                    match &upd.column.default_spec {
                        ColumnDefaultSpec::None
                        | ColumnDefaultSpec::SqliteAutoincrement
                        | ColumnDefaultSpec::IdentityAlways
                        | ColumnDefaultSpec::IdentityByDefault
                        | ColumnDefaultSpec::GeneratedStored(_) => {
                            if matches!(
                                orig_col.default_spec,
                                ColumnDefaultSpec::Constant(_) | ColumnDefaultSpec::Expression(_)
                            ) {
                                stmts.push(format!(
                                    "ALTER TABLE {table_ref} ALTER COLUMN {qcol} DROP DEFAULT;"
                                ));
                            }
                        }
                        ColumnDefaultSpec::Constant(val) => {
                            let v = val.trim();
                            if !v.is_empty() {
                                stmts.push(format!(
                                    "ALTER TABLE {table_ref} ALTER COLUMN {qcol} SET DEFAULT {v};"
                                ));
                            }
                        }
                        ColumnDefaultSpec::Expression(expr) => {
                            let e = expr.trim();
                            if !e.is_empty() {
                                stmts.push(format!(
                                    "ALTER TABLE {table_ref} ALTER COLUMN {qcol} SET DEFAULT {e};"
                                ));
                            }
                        }
                    }
                }
            }
        } else {
            stmts.push(format!(
                "ALTER TABLE {table_ref} ADD COLUMN {};",
                format_column_def_fragment(kind, &upd.column)
            ));
        }
    }

    Ok(stmts)
}

/// Construye la sentencia `CREATE TABLE` para SQLite o PostgreSQL a partir de `spec`.
pub fn build_create_table_sql(
    kind: DatabaseConnectionKind,
    spec: &CreateTableSpec,
) -> anyhow::Result<String> {
    let table_name = spec.name.trim();
    if table_name.is_empty() {
        anyhow::bail!("El nombre de la tabla no puede estar vacío");
    }
    if spec.columns.is_empty() {
        anyhow::bail!("La tabla debe tener al menos una columna");
    }

    let pk_cols: Vec<&str> = spec
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.trim())
        .collect();
    let single_pk = pk_cols.len() == 1;

    let mut defs: Vec<String> = Vec::with_capacity(spec.columns.len() + 1);
    for col in &spec.columns {
        let name = col.name.trim();
        let data_type = col.data_type.trim();
        if name.is_empty() {
            anyhow::bail!("Todas las columnas deben tener un nombre");
        }
        if data_type.is_empty() {
            anyhow::bail!("La columna '{name}' debe tener un tipo de dato");
        }

        let mut parts = vec![quote_ident(name)];
        let is_sqlite_autoinc = kind == DatabaseConnectionKind::SqliteFile
            && col.default_spec == ColumnDefaultSpec::SqliteAutoincrement
            && single_pk
            && col.primary_key;

        if is_sqlite_autoinc {
            parts.push("INTEGER PRIMARY KEY AUTOINCREMENT".to_string());
        } else {
            parts.push(data_type.to_string());
            match &col.default_spec {
                ColumnDefaultSpec::None | ColumnDefaultSpec::SqliteAutoincrement => {}
                ColumnDefaultSpec::Constant(val) => {
                    let v = val.trim();
                    if !v.is_empty() {
                        parts.push(format!("DEFAULT {v}"));
                    }
                }
                ColumnDefaultSpec::Expression(expr) => {
                    let e = expr.trim();
                    if !e.is_empty() {
                        if kind == DatabaseConnectionKind::SqliteFile
                            && !(e.starts_with('(') && e.ends_with(')'))
                        {
                            parts.push(format!("DEFAULT ({e})"));
                        } else {
                            parts.push(format!("DEFAULT {e}"));
                        }
                    }
                }
                ColumnDefaultSpec::GeneratedStored(expr) => {
                    let e = expr.trim();
                    if !e.is_empty() && kind == DatabaseConnectionKind::Postgres {
                        parts.push(format!("GENERATED ALWAYS AS ({e}) STORED"));
                    }
                }
                ColumnDefaultSpec::IdentityAlways => {
                    if kind == DatabaseConnectionKind::Postgres {
                        parts.push("GENERATED ALWAYS AS IDENTITY".to_string());
                    }
                }
                ColumnDefaultSpec::IdentityByDefault => {
                    if kind == DatabaseConnectionKind::Postgres {
                        parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string());
                    }
                }
            }
            if col.not_null
                && !(single_pk && col.primary_key && kind == DatabaseConnectionKind::SqliteFile)
            {
                parts.push("NOT NULL".to_string());
            }
            if col.unique {
                parts.push("UNIQUE".to_string());
            }
            if single_pk && col.primary_key {
                parts.push("PRIMARY KEY".to_string());
            }
        }

        defs.push(parts.join(" "));
    }

    if pk_cols.len() > 1 {
        let quoted_pks: Vec<String> = pk_cols.iter().map(|c| quote_ident(c)).collect();
        defs.push(format!("PRIMARY KEY ({})", quoted_pks.join(", ")));
    }

    let qualified_table = match (kind, spec.schema.as_deref().map(str::trim)) {
        (DatabaseConnectionKind::Postgres, Some(schema)) if !schema.is_empty() => {
            format!("{}.{}", quote_ident(schema), quote_ident(table_name))
        }
        _ => quote_ident(table_name),
    };

    Ok(format!(
        "CREATE TABLE {} (\n  {}\n);",
        qualified_table,
        defs.join(",\n  ")
    ))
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

/// Indica si la sentencia solo consulta datos (`SELECT`, `WITH`, `PRAGMA`, `EXPLAIN`, `SHOW`, `VALUES`).
pub fn is_read_only_sql(sql: &str) -> bool {
    matches!(
        first_keyword(sql).as_str(),
        "SELECT" | "WITH" | "PRAGMA" | "EXPLAIN" | "SHOW" | "VALUES"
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
        let (columns, column_types): (Vec<String>, Vec<String>) = rows
            .first()
            .map(|r| {
                (
                    r.columns().iter().map(|c| c.name().to_string()).collect(),
                    r.columns()
                        .iter()
                        .map(|c| c.type_info().name().to_string())
                        .collect(),
                )
            })
            .unwrap_or_default();
        let truncated = rows.len() > max_rows;
        let data: Vec<Vec<String>> = rows
            .iter()
            .take(max_rows)
            .map(|row| (0..row.columns().len()).map(|i| cell_to_string(row, i)).collect())
            .collect();
        Ok(DbQueryResult {
            columns,
            column_types,
            rows: data,
            rows_affected: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated,
            total_count: None,
            offset: 0,
        })
    } else {
        let done = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut conn)
            .await?;
        Ok(DbQueryResult {
            columns: Vec::new(),
            column_types: Vec::new(),
            rows: Vec::new(),
            rows_affected: Some(done.rows_affected()),
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated: false,
            total_count: None,
            offset: 0,
        })
    }
}

fn pg_cell_to_string(row: &PgRow, idx: usize) -> String {
    let raw = match row.try_get_raw(idx) {
        Ok(raw) => raw,
        Err(_) => return "?".into(),
    };
    if raw.is_null() {
        return "NULL".into();
    }
    let type_name = raw.type_info().name().to_ascii_uppercase();
    match type_name.as_str() {
        "BOOL" => row
            .try_get::<bool, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "INT2" => row
            .try_get::<i16, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "INT4" => row
            .try_get::<i32, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "INT8" => row
            .try_get::<i64, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "FLOAT4" => row
            .try_get::<f32, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "FLOAT8" => row
            .try_get::<f64, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "UUID" => row
            .try_get::<uuid::Uuid, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "JSON" | "JSONB" => row
            .try_get::<serde_json::Value, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "TIMESTAMPTZ" => row
            .try_get::<chrono::DateTime<chrono::Utc>, _>(idx)
            .map(|v| v.to_rfc3339())
            .unwrap_or_else(|_| "?".into()),
        "TIMESTAMP" => row
            .try_get::<chrono::NaiveDateTime, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "DATE" => row
            .try_get::<chrono::NaiveDate, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "TIME" => row
            .try_get::<chrono::NaiveTime, _>(idx)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "?".into()),
        "BYTEA" => row
            .try_get::<Vec<u8>, _>(idx)
            .map(|v| format!("<bytea {} bytes>", v.len()))
            .unwrap_or_else(|_| "<bytea>".into()),
        _ => row
            .try_get::<String, _>(idx)
            .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<i32, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<f64, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<bool, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<uuid::Uuid, _>(idx).map(|v| v.to_string()))
            .or_else(|_| row.try_get::<serde_json::Value, _>(idx).map(|v| v.to_string()))
            .unwrap_or_else(|_| "?".into()),
    }
}

/// Extrae el nombre de base de datos explícito de una URI de PostgreSQL, si existe.
pub fn postgres_uri_database_name(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(url) = reqwest::Url::parse(trimmed) {
        let path_db = url.path().trim_matches('/');
        if !path_db.is_empty() {
            return Some(path_db.to_string());
        }
        return url
            .query_pairs()
            .find(|(k, v)| k == "dbname" && !v.trim().is_empty())
            .map(|(_, v)| v.trim().to_string());
    }
    trimmed.split_whitespace().find_map(|part| {
        part.strip_prefix("dbname=")
            .map(|v| v.trim_matches('\'').trim_matches('"').trim())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    })
}

/// Indica si una URI de PostgreSQL incluye explícitamente un nombre de base de datos.
pub fn postgres_uri_has_database(uri: &str) -> bool {
    postgres_uri_database_name(uri).is_some()
}

async fn connect_postgres_with_db(
    uri: &str,
    database: Option<&str>,
) -> anyhow::Result<sqlx::PgConnection> {
    let uri = uri.trim();
    if uri.is_empty() {
        anyhow::bail!("La URI de PostgreSQL no puede estar vacía");
    }
    let mut opts = PgConnectOptions::from_str(uri).with_context(|| "URI de PostgreSQL inválida")?;
    if let Some(db) = database.map(str::trim).filter(|d| !d.is_empty()) {
        opts = opts.database(db);
    } else if !postgres_uri_has_database(uri) {
        opts = opts.database("postgres");
    }
    tokio::time::timeout(std::time::Duration::from_secs(10), opts.connect())
        .await
        .map_err(|_| {
            anyhow::anyhow!("tiempo de espera agotado al conectar con PostgreSQL (10s)")
        })?
        .with_context(|| "no se pudo conectar al servidor PostgreSQL")
}

/// Lista las bases de datos no-template de un servidor PostgreSQL usando `uri`.
pub async fn list_postgres_databases(uri: &str) -> anyhow::Result<Vec<String>> {
    let mut conn = connect_postgres_with_db(uri, None).await?;
    let rows = sqlx::query(
        "SELECT datname FROM pg_database \
         WHERE datistemplate = false \
         ORDER BY datname",
    )
    .fetch_all(&mut conn)
    .await?;
    Ok(rows
        .iter()
        .map(|r| r.get::<String, _>("datname"))
        .collect())
}

/// Lista los schemas de usuario de una base de datos PostgreSQL (`public` primero).
pub async fn list_postgres_schemas(
    uri: &str,
    database: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    let mut conn = connect_postgres_with_db(uri, database).await?;
    let rows = sqlx::query(
        "SELECT schema_name FROM information_schema.schemata \
         WHERE schema_name NOT IN ('pg_catalog', 'information_schema') \
           AND schema_name NOT LIKE 'pg_toast%' \
           AND schema_name NOT LIKE 'pg_temp_%' \
         ORDER BY (schema_name <> 'public'), schema_name",
    )
    .fetch_all(&mut conn)
    .await?;
    Ok(rows
        .iter()
        .map(|r| r.get::<String, _>("schema_name"))
        .collect())
}

/// Lista las tablas y vistas de una base de datos específica en un servidor PostgreSQL.
pub async fn list_postgres_tables_in_db(
    uri: &str,
    database: Option<&str>,
) -> anyhow::Result<Vec<DbTable>> {
    let mut conn = connect_postgres_with_db(uri, database).await?;
    let rows = sqlx::query(
        "SELECT table_schema, table_name, table_type \
         FROM information_schema.tables \
         WHERE table_schema NOT IN ('pg_catalog', 'information_schema') \
         ORDER BY table_schema, table_type, table_name",
    )
    .fetch_all(&mut conn)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let schema = r.get::<String, _>("table_schema");
            let name = r.get::<String, _>("table_name");
            let table_type = r.get::<String, _>("table_type");
            let display_name = if schema == "public" {
                name
            } else {
                format!("{schema}.{name}")
            };
            let kind = if table_type.to_ascii_uppercase().contains("VIEW") {
                "view"
            } else {
                "table"
            };
            DbTable {
                name: display_name,
                kind: kind.into(),
            }
        })
        .collect())
}

/// Lista las tablas y vistas de un servidor PostgreSQL usando `uri`.
pub async fn list_postgres_tables(uri: &str) -> anyhow::Result<Vec<DbTable>> {
    list_postgres_tables_in_db(uri, None).await
}

/// Ejecuta `sql` sobre una base de datos específica de PostgreSQL identificada por `uri`.
pub async fn run_postgres_query_in_db(
    uri: &str,
    database: Option<&str>,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> anyhow::Result<DbQueryResult> {
    let sql = sql.trim();
    if sql.is_empty() {
        anyhow::bail!("La sentencia SQL no puede estar vacía");
    }
    if read_only && !is_read_only_sql(sql) {
        anyhow::bail!(
            "Modo solo lectura: solo se permiten SELECT, WITH, PRAGMA, EXPLAIN, SHOW y VALUES"
        );
    }

    let mut conn = connect_postgres_with_db(uri, database).await?;
    let started = Instant::now();

    if returns_rows(sql) {
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_all(&mut conn)
            .await?;
        let (columns, column_types): (Vec<String>, Vec<String>) = rows
            .first()
            .map(|r| {
                (
                    r.columns().iter().map(|c| c.name().to_string()).collect(),
                    r.columns()
                        .iter()
                        .map(|c| c.type_info().name().to_string())
                        .collect(),
                )
            })
            .unwrap_or_default();
        let truncated = rows.len() > max_rows;
        let data: Vec<Vec<String>> = rows
            .iter()
            .take(max_rows)
            .map(|row| {
                (0..row.columns().len())
                    .map(|i| pg_cell_to_string(row, i))
                    .collect()
            })
            .collect();
        Ok(DbQueryResult {
            columns,
            column_types,
            rows: data,
            rows_affected: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated,
            total_count: None,
            offset: 0,
        })
    } else {
        let done = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut conn)
            .await?;
        Ok(DbQueryResult {
            columns: Vec::new(),
            column_types: Vec::new(),
            rows: Vec::new(),
            rows_affected: Some(done.rows_affected()),
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated: false,
            total_count: None,
            offset: 0,
        })
    }
}

/// Ejecuta `sql` sobre una conexión PostgreSQL identificada por `uri`.
pub async fn run_postgres_query(
    uri: &str,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> anyhow::Result<DbQueryResult> {
    run_postgres_query_in_db(uri, None, sql, read_only, max_rows).await
}

/// Lista tablas y vistas según el tipo de conexión (`SqliteFile` o `Postgres`).
pub async fn list_connection_tables(
    kind: DatabaseConnectionKind,
    target: &str,
) -> anyhow::Result<Vec<DbTable>> {
    match kind {
        DatabaseConnectionKind::SqliteFile => list_tables(Path::new(target)).await,
        DatabaseConnectionKind::Postgres => list_postgres_tables(target).await,
        DatabaseConnectionKind::MongoDb => {
            anyhow::bail!("Use DbPoolManager::list_tables con el nombre de base de datos para MongoDB")
        }
    }
}

/// Ejecuta una consulta SQL según el tipo de conexión y base de datos opcional (`SqliteFile` o `Postgres`).
pub async fn run_connection_query_in_db(
    kind: DatabaseConnectionKind,
    target: &str,
    database: Option<&str>,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> anyhow::Result<DbQueryResult> {
    match kind {
        DatabaseConnectionKind::SqliteFile => {
            run_query(Path::new(target), sql, read_only, max_rows).await
        }
        DatabaseConnectionKind::Postgres => {
            run_postgres_query_in_db(target, database, sql, read_only, max_rows).await
        }
        DatabaseConnectionKind::MongoDb => {
            anyhow::bail!("MongoDB no soporta consultas SQL")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PoolKey {
    kind: DatabaseConnectionKind,
    target: String,
    database: Option<String>,
    read_only: bool,
}

#[derive(Clone)]
enum PoolEntry {
    Sqlite(sqlx::SqlitePool),
    Postgres(sqlx::PgPool),
    Mongo(mongodb::Client),
}

/// Gestor compartido de pools de conexión (SQLite y PostgreSQL) reutilizable entre grids y ventanas.
#[derive(Clone, Default)]
pub struct DbPoolManager {
    pools: Arc<tokio::sync::RwLock<HashMap<PoolKey, PoolEntry>>>,
}

impl DbPoolManager {
    pub fn new() -> Self {
        Self::default()
    }

    async fn sqlite_pool(&self, path: &Path, read_only: bool) -> anyhow::Result<sqlx::SqlitePool> {
        let key = PoolKey {
            kind: DatabaseConnectionKind::SqliteFile,
            target: path.to_string_lossy().into_owned(),
            database: None,
            read_only,
        };
        if let Some(PoolEntry::Sqlite(pool)) = self.pools.read().await.get(&key).cloned()
            && !pool.is_closed()
        {
            return Ok(pool);
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .read_only(read_only)
            .create_if_missing(false);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(opts)
            .await
            .with_context(|| format!("no se pudo abrir la base de datos {}", path.display()))?;
        self.pools
            .write()
            .await
            .insert(key, PoolEntry::Sqlite(pool.clone()));
        Ok(pool)
    }

    async fn postgres_pool(
        &self,
        uri: &str,
        database: Option<&str>,
    ) -> anyhow::Result<sqlx::PgPool> {
        let trimmed_uri = uri.trim();
        if trimmed_uri.is_empty() {
            anyhow::bail!("La URI de PostgreSQL no puede estar vacía");
        }
        let resolved_db = database
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string)
            .or_else(|| postgres_uri_database_name(trimmed_uri))
            .or_else(|| Some("postgres".to_string()));
        let key = PoolKey {
            kind: DatabaseConnectionKind::Postgres,
            target: trimmed_uri.to_string(),
            database: resolved_db.clone(),
            read_only: false,
        };
        if let Some(PoolEntry::Postgres(pool)) = self.pools.read().await.get(&key).cloned()
            && !pool.is_closed()
        {
            return Ok(pool);
        }
        let mut opts =
            PgConnectOptions::from_str(trimmed_uri).with_context(|| "URI de PostgreSQL inválida")?;
        if let Some(db) = resolved_db.as_deref() {
            opts = opts.database(db);
        }
        let pool = tokio::time::timeout(
            Duration::from_secs(10),
            PgPoolOptions::new()
                .max_connections(5)
                .acquire_timeout(Duration::from_secs(10))
                .connect_with(opts),
        )
        .await
        .map_err(|_| {
            anyhow::anyhow!("tiempo de espera agotado al conectar con PostgreSQL (10s)")
        })?
        .with_context(|| "no se pudo conectar al servidor PostgreSQL")?;
        self.pools
            .write()
            .await
            .insert(key, PoolEntry::Postgres(pool.clone()));
        Ok(pool)
    }

    async fn mongo_client(&self, uri: &str) -> anyhow::Result<mongodb::Client> {
        let trimmed_uri = uri.trim();
        if trimmed_uri.is_empty() {
            anyhow::bail!("La URI de MongoDB no puede estar vacía");
        }
        let key = PoolKey {
            kind: DatabaseConnectionKind::MongoDb,
            target: trimmed_uri.to_string(),
            database: None,
            read_only: false,
        };
        if let Some(PoolEntry::Mongo(client)) = self.pools.read().await.get(&key).cloned() {
            return Ok(client);
        }
        let mut opts = ClientOptions::parse(trimmed_uri)
            .await
            .with_context(|| "URI de MongoDB inválida")?;
        opts.server_selection_timeout = Some(Duration::from_secs(10));
        let client = mongodb::Client::with_options(opts)
            .with_context(|| "no se pudo crear el cliente de MongoDB")?;
        self.pools
            .write()
            .await
            .insert(key, PoolEntry::Mongo(client.clone()));
        Ok(client)
    }

    /// Lista las bases de datos de un servidor MongoDB reutilizando el cliente en caché.
    pub async fn list_mongo_databases(&self, uri: &str) -> anyhow::Result<Vec<String>> {
        let client = self.mongo_client(uri).await?;
        let mut names = tokio::time::timeout(Duration::from_secs(10), client.list_database_names())
            .await
            .map_err(|_| anyhow::anyhow!("tiempo de espera agotado al conectar con MongoDB (10s)"))?
            .with_context(|| "no se pudieron listar las bases de datos de MongoDB")?;
        names.sort();
        Ok(names)
    }

    /// Ejecuta una consulta `find` sobre una colección MongoDB.
    pub async fn find_mongo_documents(
        &self,
        uri: &str,
        database: &str,
        collection: &str,
        spec: &MongoFindSpec,
    ) -> anyhow::Result<MongoQueryResult> {
        let started = Instant::now();
        let client = self.mongo_client(uri).await?;
        let db = client.database(database.trim());
        let coll = db.collection::<Document>(collection.trim());

        let filter = build_mongo_filter_doc(spec.combinator, &spec.filters)?;
        let filter_preview =
            serde_json::to_string(&Bson::Document(filter.clone()).into_relaxed_extjson())
                .unwrap_or_else(|_| "{}".to_string());
        let sort_doc = build_mongo_sort_doc(&spec.sort);
        let proj_doc = build_mongo_projection_doc(&spec.hidden_fields);
        let limit = spec.limit.max(1);
        let skip = spec.skip;

        let total_count = if filter.is_empty() {
            tokio::time::timeout(Duration::from_secs(15), coll.estimated_document_count())
                .await
                .map_err(|_| {
                    anyhow::anyhow!("tiempo de espera agotado al contar documentos en MongoDB (15s)")
                })?
                .with_context(|| "error al contar documentos en MongoDB")?
        } else {
            tokio::time::timeout(Duration::from_secs(15), coll.count_documents(filter.clone()))
                .await
                .map_err(|_| {
                    anyhow::anyhow!("tiempo de espera agotado al contar documentos en MongoDB (15s)")
                })?
                .with_context(|| "error al contar documentos en MongoDB")?
        };

        let mut find_action = coll.find(filter).skip(skip).limit(limit);
        if !sort_doc.is_empty() {
            find_action = find_action.sort(sort_doc);
        }
        if let Some(proj) = proj_doc {
            find_action = find_action.projection(proj);
        }

        let mut cursor = tokio::time::timeout(Duration::from_secs(15), find_action.into_future())
            .await
            .map_err(|_| anyhow::anyhow!("tiempo de espera agotado al consultar MongoDB (15s)"))?
            .with_context(|| "error al ejecutar find en MongoDB")?;

        let mut raw_docs: Vec<Document> = Vec::new();
        while let Some(res) = cursor.next().await {
            let doc = res.with_context(|| "error al leer documento de MongoDB")?;
            raw_docs.push(doc);
            if raw_docs.len() >= limit as usize {
                break;
            }
        }

        let mut field_set = std::collections::BTreeSet::new();
        let mut documents = Vec::with_capacity(raw_docs.len());
        for doc in &raw_docs {
            collect_field_paths(doc, "", 0, &mut field_set);
            documents.push(document_to_item(doc));
        }
        let truncated = skip.saturating_add(documents.len() as u64) < total_count;

        Ok(MongoQueryResult {
            documents,
            known_fields: field_set.into_iter().collect(),
            filter_preview,
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated,
            total_count,
            skip,
        })
    }

    /// Inserta un nuevo documento en una colección MongoDB y devuelve su `_id` formateado.
    pub async fn insert_mongo_document(
        &self,
        uri: &str,
        database: &str,
        collection: &str,
        doc_json: &str,
    ) -> anyhow::Result<String> {
        let doc = parse_extjson_document(doc_json)?;
        let client = self.mongo_client(uri).await?;
        let coll = client
            .database(database.trim())
            .collection::<Document>(collection.trim());
        let res = coll
            .insert_one(doc)
            .await
            .with_context(|| "error al insertar documento en MongoDB")?;
        Ok(format_mongo_id_display(&res.inserted_id))
    }

    /// Reemplaza un documento existente por su `_id` en Extended JSON.
    pub async fn replace_mongo_document(
        &self,
        uri: &str,
        database: &str,
        collection: &str,
        id_extjson: &str,
        doc_json: &str,
    ) -> anyhow::Result<()> {
        let id_bson = parse_extjson_bson(id_extjson)?;
        let mut doc = parse_extjson_document(doc_json)?;
        doc.insert("_id", id_bson.clone());
        let client = self.mongo_client(uri).await?;
        let coll = client
            .database(database.trim())
            .collection::<Document>(collection.trim());
        coll.replace_one(doc! { "_id": id_bson }, doc)
            .await
            .with_context(|| "error al actualizar documento en MongoDB")?;
        Ok(())
    }

    /// Elimina un documento por su `_id` en Extended JSON.
    pub async fn delete_mongo_document(
        &self,
        uri: &str,
        database: &str,
        collection: &str,
        id_extjson: &str,
    ) -> anyhow::Result<()> {
        let id_bson = parse_extjson_bson(id_extjson)?;
        let client = self.mongo_client(uri).await?;
        let coll = client
            .database(database.trim())
            .collection::<Document>(collection.trim());
        coll.delete_one(doc! { "_id": id_bson })
            .await
            .with_context(|| "error al eliminar documento en MongoDB")?;
        Ok(())
    }

    /// Ejecuta una acción destructiva sobre una colección MongoDB (vaciar o eliminar).
    pub async fn mongo_collection_action(
        &self,
        uri: &str,
        database: &str,
        collection: &str,
        action: TableDestructiveAction,
    ) -> anyhow::Result<()> {
        let client = self.mongo_client(uri).await?;
        let coll = client
            .database(database.trim())
            .collection::<Document>(collection.trim());
        match action {
            TableDestructiveAction::Empty | TableDestructiveAction::Truncate => {
                coll.delete_many(doc! {})
                    .await
                    .with_context(|| "error al vaciar la colección en MongoDB")?;
            }
            TableDestructiveAction::Drop => {
                coll.drop()
                    .await
                    .with_context(|| "error al eliminar la colección en MongoDB")?;
            }
        }
        Ok(())
    }

    /// Cierra y elimina todos los pools asociados a `(kind, target)`.
    pub async fn close_target(&self, kind: DatabaseConnectionKind, target: &str) {
        let trimmed = target.trim();
        let to_close: Vec<PoolEntry> = {
            let mut guard = self.pools.write().await;
            let keys: Vec<PoolKey> = guard
                .keys()
                .filter(|k| k.kind == kind && k.target == trimmed)
                .cloned()
                .collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for entry in to_close {
            match entry {
                PoolEntry::Sqlite(pool) => pool.close().await,
                PoolEntry::Postgres(pool) => pool.close().await,
                PoolEntry::Mongo(client) => client.shutdown().await,
            }
        }
    }

    /// Número de pools activos actualmente en caché.
    pub async fn active_pool_count(&self) -> usize {
        self.pools.read().await.len()
    }

    /// Lista las bases de datos no-template de un servidor PostgreSQL reutilizando el pool.
    pub async fn list_postgres_databases(&self, uri: &str) -> anyhow::Result<Vec<String>> {
        let pool = self.postgres_pool(uri, None).await?;
        let rows = sqlx::query(
            "SELECT datname FROM pg_database \
             WHERE datistemplate = false \
             ORDER BY datname",
        )
        .fetch_all(&pool)
        .await?;
        Ok(rows.iter().map(|r| r.get::<String, _>("datname")).collect())
    }

    /// Lista los schemas de usuario de una base de datos PostgreSQL (`public` primero).
    pub async fn list_postgres_schemas(
        &self,
        uri: &str,
        database: Option<&str>,
    ) -> anyhow::Result<Vec<String>> {
        let pool = self.postgres_pool(uri, database).await?;
        let rows = sqlx::query(
            "SELECT schema_name FROM information_schema.schemata \
             WHERE schema_name NOT IN ('pg_catalog', 'information_schema') \
               AND schema_name NOT LIKE 'pg_toast%' \
               AND schema_name NOT LIKE 'pg_temp_%' \
             ORDER BY (schema_name <> 'public'), schema_name",
        )
        .fetch_all(&pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| r.get::<String, _>("schema_name"))
            .collect())
    }

    /// Lista tablas y vistas reutilizando el pool compartido.
    pub async fn list_tables(
        &self,
        kind: DatabaseConnectionKind,
        target: &str,
        database: Option<&str>,
    ) -> anyhow::Result<Vec<DbTable>> {
        match kind {
            DatabaseConnectionKind::SqliteFile => {
                let pool = self.sqlite_pool(Path::new(target), true).await?;
                let rows = sqlx::query(
                    "SELECT name, type FROM sqlite_master \
                     WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' \
                     ORDER BY type, name",
                )
                .fetch_all(&pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| DbTable {
                        name: r.get::<String, _>("name"),
                        kind: r.get::<String, _>("type"),
                    })
                    .collect())
            }
            DatabaseConnectionKind::Postgres => {
                let pool = self.postgres_pool(target, database).await?;
                let rows = sqlx::query(
                    "SELECT table_schema, table_name, table_type \
                     FROM information_schema.tables \
                     WHERE table_schema NOT IN ('pg_catalog', 'information_schema') \
                     ORDER BY table_schema, table_type, table_name",
                )
                .fetch_all(&pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| {
                        let schema = r.get::<String, _>("table_schema");
                        let name = r.get::<String, _>("table_name");
                        let table_type = r.get::<String, _>("table_type");
                        let display_name = if schema == "public" {
                            name
                        } else {
                            format!("{schema}.{name}")
                        };
                        let kind = if table_type.to_ascii_uppercase().contains("VIEW") {
                            "view"
                        } else {
                            "table"
                        };
                        DbTable {
                            name: display_name,
                            kind: kind.into(),
                        }
                    })
                    .collect())
            }
            DatabaseConnectionKind::MongoDb => {
                let db_name = database
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| anyhow::anyhow!("Se requiere el nombre de la base de datos MongoDB"))?;
                let client = self.mongo_client(target).await?;
                let mut names = tokio::time::timeout(
                    Duration::from_secs(10),
                    client.database(db_name).list_collection_names(),
                )
                .await
                .map_err(|_| anyhow::anyhow!("tiempo de espera agotado al listar colecciones de MongoDB (10s)"))?
                .with_context(|| format!("no se pudieron listar las colecciones de '{db_name}'"))?;
                names.sort();
                Ok(names
                    .into_iter()
                    .map(|name| DbTable {
                        name,
                        kind: "collection".into(),
                    })
                    .collect())
            }
        }
    }

    /// Lista las columnas y restricciones básicas de una tabla existente (SQLite o PostgreSQL).
    pub async fn describe_table(
        &self,
        kind: DatabaseConnectionKind,
        target: &str,
        database: Option<&str>,
        table_name: &str,
    ) -> anyhow::Result<Vec<ExistingTableColumn>> {
        match kind {
            DatabaseConnectionKind::SqliteFile => {
                let pool = self.sqlite_pool(Path::new(target), true).await?;
                let pragma = format!("PRAGMA table_info({});", quote_ident(table_name));
                let rows = sqlx::query(sqlx::AssertSqlSafe(pragma))
                    .fetch_all(&pool)
                    .await?;
                Ok(rows
                    .iter()
                    .map(|r| {
                        let name: String = r.get("name");
                        let raw_type: String = r.get("type");
                        let not_null: i64 = r.get("notnull");
                        let pk: i64 = r.get("pk");
                        let dflt: Option<String> = r.try_get("dflt_value").ok().flatten();
                        let default_spec = match dflt {
                            Some(v) if !v.trim().is_empty() => {
                                if v.contains('(') {
                                    ColumnDefaultSpec::Expression(v)
                                } else {
                                    ColumnDefaultSpec::Constant(v)
                                }
                            }
                            _ => ColumnDefaultSpec::None,
                        };
                        ExistingTableColumn {
                            name,
                            data_type: if raw_type.trim().is_empty() {
                                "TEXT".into()
                            } else {
                                raw_type.to_ascii_uppercase()
                            },
                            default_spec,
                            primary_key: pk > 0,
                            not_null: not_null != 0,
                            unique: false,
                        }
                    })
                    .collect())
            }
            DatabaseConnectionKind::Postgres => {
                let pool = self.postgres_pool(target, database).await?;
                let (schema, bare_name) = match table_name.trim().split_once('.') {
                    Some((s, n)) => (s.trim().to_string(), n.trim().to_string()),
                    None => ("public".to_string(), table_name.trim().to_string()),
                };
                let constraint_rows = sqlx::query(
                    "SELECT kcu.column_name, tc.constraint_type \
                     FROM information_schema.table_constraints tc \
                     JOIN information_schema.key_column_usage kcu \
                       ON tc.constraint_name = kcu.constraint_name \
                      AND tc.table_schema = kcu.table_schema \
                      AND tc.table_name = kcu.table_name \
                     WHERE tc.table_schema = $1 AND tc.table_name = $2 \
                       AND tc.constraint_type IN ('PRIMARY KEY', 'UNIQUE')",
                )
                .bind(&schema)
                .bind(&bare_name)
                .fetch_all(&pool)
                .await?;
                let mut pk_cols = std::collections::HashSet::new();
                let mut uq_cols = std::collections::HashSet::new();
                for r in constraint_rows {
                    let col: String = r.get("column_name");
                    let ctype: String = r.get("constraint_type");
                    if ctype == "PRIMARY KEY" {
                        pk_cols.insert(col);
                    } else if ctype == "UNIQUE" {
                        uq_cols.insert(col);
                    }
                }
                let col_rows = sqlx::query(
                    "SELECT column_name, udt_name, is_nullable, column_default, \
                            is_identity, identity_generation, is_generated, generation_expression \
                     FROM information_schema.columns \
                     WHERE table_schema = $1 AND table_name = $2 \
                     ORDER BY ordinal_position",
                )
                .bind(&schema)
                .bind(&bare_name)
                .fetch_all(&pool)
                .await?;
                Ok(col_rows
                    .iter()
                    .map(|r| {
                        let name: String = r.get("column_name");
                        let udt_name: String = r.get("udt_name");
                        let is_nullable: String = r.get("is_nullable");
                        let col_default: Option<String> = r.try_get("column_default").ok().flatten();
                        let is_identity: String = r.get("is_identity");
                        let id_gen: Option<String> =
                            r.try_get("identity_generation").ok().flatten();
                        let is_generated: String = r.get("is_generated");
                        let gen_expr: Option<String> =
                            r.try_get("generation_expression").ok().flatten();

                        let default_spec = if is_identity.eq_ignore_ascii_case("YES") {
                            if id_gen
                                .as_deref()
                                .is_some_and(|g| g.eq_ignore_ascii_case("BY DEFAULT"))
                            {
                                ColumnDefaultSpec::IdentityByDefault
                            } else {
                                ColumnDefaultSpec::IdentityAlways
                            }
                        } else if is_generated.eq_ignore_ascii_case("ALWAYS")
                            && let Some(expr) = gen_expr
                        {
                            ColumnDefaultSpec::GeneratedStored(expr)
                        } else if let Some(def) = col_default {
                            if def.contains('(') || def.contains("::") {
                                ColumnDefaultSpec::Expression(def)
                            } else {
                                ColumnDefaultSpec::Constant(def)
                            }
                        } else {
                            ColumnDefaultSpec::None
                        };

                        ExistingTableColumn {
                            primary_key: pk_cols.contains(&name),
                            unique: uq_cols.contains(&name),
                            not_null: is_nullable.eq_ignore_ascii_case("NO"),
                            name,
                            data_type: normalize_pg_type(&udt_name),
                            default_spec,
                        }
                    })
                    .collect())
            }
            DatabaseConnectionKind::MongoDb => {
                anyhow::bail!("MongoDB no tiene esquema de columnas SQL fijo")
            }
        }
    }

    /// Ejecuta una consulta SQL reutilizando el pool compartido.
    pub async fn run_query(
        &self,
        kind: DatabaseConnectionKind,
        target: &str,
        database: Option<&str>,
        sql: &str,
        read_only: bool,
        max_rows: usize,
    ) -> anyhow::Result<DbQueryResult> {
        let sql = sql.trim();
        if sql.is_empty() {
            anyhow::bail!("La sentencia SQL no puede estar vacía");
        }
        if read_only && !is_read_only_sql(sql) {
            anyhow::bail!(
                "Modo solo lectura: solo se permiten SELECT, WITH, PRAGMA, EXPLAIN, SHOW y VALUES"
            );
        }
        let started = Instant::now();
        match kind {
            DatabaseConnectionKind::SqliteFile => {
                let pool = self.sqlite_pool(Path::new(target), read_only).await?;
                if returns_rows(sql) {
                    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
                        .fetch_all(&pool)
                        .await?;
                    let (columns, column_types): (Vec<String>, Vec<String>) = match rows.first() {
                        Some(r) => (
                            r.columns().iter().map(|c| c.name().to_string()).collect(),
                            r.columns()
                                .iter()
                                .map(|c| c.type_info().name().to_string())
                                .collect(),
                        ),
                        None => pool
                            .describe(sqlx::AssertSqlSafe(sql.to_owned()).into_sql_str())
                            .await
                            .ok()
                            .map(|d| {
                                (
                                    d.columns().iter().map(|c| c.name().to_string()).collect(),
                                    d.columns()
                                        .iter()
                                        .map(|c| c.type_info().name().to_string())
                                        .collect(),
                                )
                            })
                            .unwrap_or_default(),
                    };
                    let truncated = rows.len() > max_rows;
                    let data: Vec<Vec<String>> = rows
                        .iter()
                        .take(max_rows)
                        .map(|row| {
                            (0..row.columns().len())
                                .map(|i| cell_to_string(row, i))
                                .collect()
                        })
                        .collect();
                    Ok(DbQueryResult {
                        columns,
                        column_types,
                        rows: data,
                        rows_affected: None,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        truncated,
                        total_count: None,
                        offset: 0,
                    })
                } else {
                    let done = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
                        .execute(&pool)
                        .await?;
                    Ok(DbQueryResult {
                        columns: Vec::new(),
                        column_types: Vec::new(),
                        rows: Vec::new(),
                        rows_affected: Some(done.rows_affected()),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        truncated: false,
                        total_count: None,
                        offset: 0,
                    })
                }
            }
            DatabaseConnectionKind::Postgres => {
                let pool = self.postgres_pool(target, database).await?;
                if returns_rows(sql) {
                    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
                        .fetch_all(&pool)
                        .await?;
                    let (columns, column_types): (Vec<String>, Vec<String>) = match rows.first() {
                        Some(r) => (
                            r.columns().iter().map(|c| c.name().to_string()).collect(),
                            r.columns()
                                .iter()
                                .map(|c| c.type_info().name().to_string())
                                .collect(),
                        ),
                        None => pool
                            .describe(sqlx::AssertSqlSafe(sql.to_owned()).into_sql_str())
                            .await
                            .ok()
                            .map(|d| {
                                (
                                    d.columns().iter().map(|c| c.name().to_string()).collect(),
                                    d.columns()
                                        .iter()
                                        .map(|c| c.type_info().name().to_string())
                                        .collect(),
                                )
                            })
                            .unwrap_or_default(),
                    };
                    let truncated = rows.len() > max_rows;
                    let data: Vec<Vec<String>> = rows
                        .iter()
                        .take(max_rows)
                        .map(|row| {
                            (0..row.columns().len())
                                .map(|i| pg_cell_to_string(row, i))
                                .collect()
                        })
                        .collect();
                    Ok(DbQueryResult {
                        columns,
                        column_types,
                        rows: data,
                        rows_affected: None,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        truncated,
                        total_count: None,
                        offset: 0,
                    })
                } else {
                    let done = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
                        .execute(&pool)
                        .await?;
                    Ok(DbQueryResult {
                        columns: Vec::new(),
                        column_types: Vec::new(),
                        rows: Vec::new(),
                        rows_affected: Some(done.rows_affected()),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        truncated: false,
                        total_count: None,
                        offset: 0,
                    })
                }
            }
            DatabaseConnectionKind::MongoDb => {
                anyhow::bail!("MongoDB no soporta consultas SQL; usa DbPoolManager::find_mongo_documents")
            }
        }
    }

    /// Ejecuta una consulta SQL paginada (`LIMIT`/`OFFSET` y `SELECT COUNT(*)` para `SELECT`/`WITH`).
    #[allow(clippy::too_many_arguments)]
    pub async fn run_paginated_query(
        &self,
        kind: DatabaseConnectionKind,
        target: &str,
        database: Option<&str>,
        sql: &str,
        read_only: bool,
        limit: usize,
        offset: usize,
    ) -> anyhow::Result<DbQueryResult> {
        let Some(count_sql) = build_sql_count_query(sql) else {
            return self
                .run_query(kind, target, database, sql, read_only, limit)
                .await;
        };
        let total_count: Option<u64> = match kind {
            DatabaseConnectionKind::SqliteFile => {
                let pool = self.sqlite_pool(Path::new(target), true).await?;
                sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql))
                    .fetch_one(&pool)
                    .await
                    .ok()
                    .and_then(|n| u64::try_from(n).ok())
            }
            DatabaseConnectionKind::Postgres => {
                let pool = self.postgres_pool(target, database).await?;
                sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql))
                    .fetch_one(&pool)
                    .await
                    .ok()
                    .and_then(|n| u64::try_from(n).ok())
            }
            DatabaseConnectionKind::MongoDb => {
                anyhow::bail!("MongoDB no soporta consultas SQL; usa DbPoolManager::find_mongo_documents")
            }
        };
        let paged_sql = apply_sql_pagination(sql, limit, offset);
        let mut res = self
            .run_query(kind, target, database, &paged_sql, read_only, limit)
            .await?;
        res.total_count = total_count;
        res.offset = offset as u64;
        res.truncated = total_count
            .is_some_and(|t| (offset as u64).saturating_add(res.rows.len() as u64) < t);
        Ok(res)
    }
}

/// Elimina el `;` final y una cláusula `LIMIT <n> [OFFSET <m>]` de nivel superior al final de `sql`.
pub fn strip_trailing_limit_offset(sql: &str) -> &str {
    let mut s = sql.trim().trim_end_matches(';').trim_end();
    if let Some(lim_pos) = find_top_level_keyword(s, "LIMIT") {
        let after = s[lim_pos + 5..].trim();
        let mut tokens = after.split_whitespace();
        let first_ok = tokens
            .next()
            .is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()) || t.eq_ignore_ascii_case("all"));
        let rest_ok = match (tokens.next(), tokens.next(), tokens.next()) {
            (None, None, None) => true,
            (Some(kw), Some(num), None) => {
                kw.eq_ignore_ascii_case("OFFSET") && num.bytes().all(|b| b.is_ascii_digit())
            }
            _ => false,
        };
        if first_ok && rest_ok {
            s = s[..lim_pos].trim_end();
        }
    }
    s
}

/// Aplica `LIMIT <limit>` (y `OFFSET <offset>` si es mayor a 0) reemplazando cualquier `LIMIT`/`OFFSET` final.
pub fn apply_sql_pagination(sql: &str, limit: usize, offset: usize) -> String {
    let base = strip_trailing_limit_offset(sql);
    if offset > 0 {
        format!("{base} LIMIT {limit} OFFSET {offset};")
    } else {
        format!("{base} LIMIT {limit};")
    }
}

/// Construye `SELECT COUNT(*) FROM (<base>) AS _forja_cnt;` para consultas `SELECT`/`WITH`.
pub fn build_sql_count_query(sql: &str) -> Option<String> {
    let cleaned = strip_leading_sql_noise(sql);
    let upper_prefix = cleaned
        .split_whitespace()
        .next()
        .map(str::to_ascii_uppercase)?;
    if upper_prefix != "SELECT" && upper_prefix != "WITH" {
        return None;
    }
    let base = strip_trailing_limit_offset(sql);
    if base.is_empty() || base.contains(';') {
        return None;
    }
    Some(format!("SELECT COUNT(*) FROM ({base}) AS _forja_cnt;"))
}

/// Ejecuta una consulta SQL según el tipo de conexión (`SqliteFile` o `Postgres`).
pub async fn run_connection_query(
    kind: DatabaseConnectionKind,
    target: &str,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> anyhow::Result<DbQueryResult> {
    run_connection_query_in_db(kind, target, None, sql, read_only, max_rows).await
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
        assert!(is_read_only_sql("SHOW search_path"));
        assert!(is_read_only_sql("VALUES (1, 2)"));
        assert!(!is_read_only_sql("INSERT INTO t VALUES (1)"));
        assert!(!is_read_only_sql("drop table t"));
        assert!(!is_read_only_sql(""));
    }

    #[test]
    fn build_alter_table_sql_supports_rename_add_drop_and_pg_alter() {
        let orig = vec![
            ExistingTableColumn {
                name: "id".into(),
                data_type: "integer".into(),
                default_spec: ColumnDefaultSpec::IdentityAlways,
                primary_key: true,
                not_null: true,
                unique: false,
            },
            ExistingTableColumn {
                name: "old_name".into(),
                data_type: "varchar".into(),
                default_spec: ColumnDefaultSpec::None,
                primary_key: false,
                not_null: false,
                unique: false,
            },
            ExistingTableColumn {
                name: "obsolete".into(),
                data_type: "text".into(),
                default_spec: ColumnDefaultSpec::None,
                primary_key: false,
                not_null: false,
                unique: false,
            },
        ];
        let updated = vec![
            AlterTableColumnSpec {
                original_name: Some("id".into()),
                column: CreateTableColumnSpec {
                    name: "id".into(),
                    data_type: "integer".into(),
                    default_spec: ColumnDefaultSpec::IdentityAlways,
                    primary_key: true,
                    not_null: true,
                    unique: false,
                },
            },
            AlterTableColumnSpec {
                original_name: Some("old_name".into()),
                column: CreateTableColumnSpec {
                    name: "name".into(),
                    data_type: "text".into(),
                    default_spec: ColumnDefaultSpec::Constant("'n/a'".into()),
                    primary_key: false,
                    not_null: true,
                    unique: false,
                },
            },
            AlterTableColumnSpec {
                original_name: None,
                column: CreateTableColumnSpec {
                    name: "active".into(),
                    data_type: "boolean".into(),
                    default_spec: ColumnDefaultSpec::Constant("true".into()),
                    primary_key: false,
                    not_null: true,
                    unique: false,
                },
            },
        ];
        let stmts = build_alter_table_sql(
            DatabaseConnectionKind::Postgres,
            Some("public"),
            "users",
            &orig,
            "accounts",
            &updated,
        )
        .unwrap();
        assert_eq!(
            stmts,
            vec![
                "ALTER TABLE \"public\".\"users\" RENAME TO \"accounts\";",
                "ALTER TABLE \"public\".\"accounts\" DROP COLUMN \"obsolete\";",
                "ALTER TABLE \"public\".\"accounts\" RENAME COLUMN \"old_name\" TO \"name\";",
                "ALTER TABLE \"public\".\"accounts\" ALTER COLUMN \"name\" TYPE text;",
                "ALTER TABLE \"public\".\"accounts\" ALTER COLUMN \"name\" SET NOT NULL;",
                "ALTER TABLE \"public\".\"accounts\" ALTER COLUMN \"name\" SET DEFAULT 'n/a';",
                "ALTER TABLE \"public\".\"accounts\" ADD COLUMN \"active\" boolean DEFAULT true NOT NULL;",
            ]
        );
    }

    #[test]
    fn build_table_action_sql_supports_postgres_and_sqlite() {
        assert_eq!(
            build_table_action_sql(
                DatabaseConnectionKind::Postgres,
                "public.users",
                "table",
                TableDestructiveAction::Empty
            )
            .unwrap(),
            "DELETE FROM \"public\".\"users\";"
        );
        assert_eq!(
            build_table_action_sql(
                DatabaseConnectionKind::Postgres,
                "users",
                "table",
                TableDestructiveAction::Truncate
            )
            .unwrap(),
            "TRUNCATE TABLE \"users\";"
        );
        assert_eq!(
            build_table_action_sql(
                DatabaseConnectionKind::SqliteFile,
                "users",
                "table",
                TableDestructiveAction::Truncate
            )
            .unwrap(),
            "DELETE FROM \"users\";"
        );
        assert_eq!(
            build_table_action_sql(
                DatabaseConnectionKind::Postgres,
                "analytics.active_users",
                "view",
                TableDestructiveAction::Drop
            )
            .unwrap(),
            "DROP VIEW \"analytics\".\"active_users\";"
        );
        assert_eq!(
            build_table_action_sql(
                DatabaseConnectionKind::SqliteFile,
                "items",
                "table",
                TableDestructiveAction::Drop
            )
            .unwrap(),
            "DROP TABLE \"items\";"
        );
        assert!(
            build_table_action_sql(
                DatabaseConnectionKind::Postgres,
                "  ",
                "table",
                TableDestructiveAction::Drop
            )
            .is_err()
        );
    }

    #[test]
    fn build_create_table_sql_supports_postgres_and_sqlite() {
        let pg_spec = CreateTableSpec {
            schema: Some("public".into()),
            name: "test_table".into(),
            columns: vec![
                CreateTableColumnSpec {
                    name: "id".into(),
                    data_type: "integer".into(),
                    default_spec: ColumnDefaultSpec::IdentityAlways,
                    primary_key: true,
                    not_null: false,
                    unique: false,
                },
                CreateTableColumnSpec {
                    name: "name".into(),
                    data_type: "text".into(),
                    default_spec: ColumnDefaultSpec::Constant("'anon'".into()),
                    primary_key: false,
                    not_null: true,
                    unique: true,
                },
                CreateTableColumnSpec {
                    name: "created_at".into(),
                    data_type: "timestamptz".into(),
                    default_spec: ColumnDefaultSpec::Expression("now()".into()),
                    primary_key: false,
                    not_null: true,
                    unique: false,
                },
                CreateTableColumnSpec {
                    name: "full_label".into(),
                    data_type: "text".into(),
                    default_spec: ColumnDefaultSpec::GeneratedStored("upper(name)".into()),
                    primary_key: false,
                    not_null: false,
                    unique: false,
                },
            ],
        };
        let pg_sql = build_create_table_sql(DatabaseConnectionKind::Postgres, &pg_spec).unwrap();
        assert_eq!(
            pg_sql,
            "CREATE TABLE \"public\".\"test_table\" (\n  \"id\" integer GENERATED ALWAYS AS IDENTITY PRIMARY KEY,\n  \"name\" text DEFAULT 'anon' NOT NULL UNIQUE,\n  \"created_at\" timestamptz DEFAULT now() NOT NULL,\n  \"full_label\" text GENERATED ALWAYS AS (upper(name)) STORED\n);"
        );

        let by_default_spec = CreateTableSpec {
            schema: None,
            name: "items".into(),
            columns: vec![CreateTableColumnSpec {
                name: "id".into(),
                data_type: "bigint".into(),
                default_spec: ColumnDefaultSpec::IdentityByDefault,
                primary_key: true,
                not_null: false,
                unique: false,
            }],
        };
        let by_default_sql =
            build_create_table_sql(DatabaseConnectionKind::Postgres, &by_default_spec).unwrap();
        assert!(by_default_sql.contains("GENERATED BY DEFAULT AS IDENTITY"));

        let sqlite_spec = CreateTableSpec {
            schema: None,
            name: "local_items".into(),
            columns: vec![
                CreateTableColumnSpec {
                    name: "id".into(),
                    data_type: "INTEGER".into(),
                    default_spec: ColumnDefaultSpec::SqliteAutoincrement,
                    primary_key: true,
                    not_null: false,
                    unique: false,
                },
                CreateTableColumnSpec {
                    name: "created_at".into(),
                    data_type: "TEXT".into(),
                    default_spec: ColumnDefaultSpec::Expression("datetime('now')".into()),
                    primary_key: false,
                    not_null: false,
                    unique: false,
                },
            ],
        };
        let sqlite_sql =
            build_create_table_sql(DatabaseConnectionKind::SqliteFile, &sqlite_spec).unwrap();
        assert!(sqlite_sql.contains("\"id\" INTEGER PRIMARY KEY AUTOINCREMENT"));
        assert!(sqlite_sql.contains("DEFAULT (datetime('now'))"));
        assert!(!sqlite_sql.contains("\"public\"."));

        let composite_spec = CreateTableSpec {
            schema: None,
            name: "memberships".into(),
            columns: vec![
                CreateTableColumnSpec {
                    name: "user_id".into(),
                    data_type: "integer".into(),
                    default_spec: ColumnDefaultSpec::None,
                    primary_key: true,
                    not_null: true,
                    unique: false,
                },
                CreateTableColumnSpec {
                    name: "org_id".into(),
                    data_type: "integer".into(),
                    default_spec: ColumnDefaultSpec::None,
                    primary_key: true,
                    not_null: true,
                    unique: false,
                },
            ],
        };
        let composite_sql =
            build_create_table_sql(DatabaseConnectionKind::Postgres, &composite_spec).unwrap();
        assert!(composite_sql.contains("PRIMARY KEY (\"user_id\", \"org_id\")"));

        let empty_name = CreateTableSpec {
            schema: None,
            name: "  ".into(),
            columns: pg_spec.columns.clone(),
        };
        assert!(build_create_table_sql(DatabaseConnectionKind::Postgres, &empty_name).is_err());

        let no_cols = CreateTableSpec {
            schema: None,
            name: "empty".into(),
            columns: Vec::new(),
        };
        assert!(build_create_table_sql(DatabaseConnectionKind::SqliteFile, &no_cols).is_err());
    }

    #[test]
    fn postgres_uri_has_database_detects_db_name() {
        assert!(!postgres_uri_has_database("postgresql://postgres:secret@localhost:5432"));
        assert!(!postgres_uri_has_database("postgresql://postgres:secret@localhost:5432/"));
        assert!(!postgres_uri_has_database("postgresql://postgres:secret@localhost:5432?sslmode=disable"));
        assert!(postgres_uri_has_database("postgresql://postgres:secret@localhost:5432/mydb"));
        assert!(postgres_uri_has_database("postgres://postgres:secret@localhost:5432/mydb?sslmode=disable"));
        assert!(postgres_uri_has_database("postgresql://postgres:secret@localhost:5432/?dbname=mydb"));
        assert!(!postgres_uri_has_database(""));
        assert_eq!(
            postgres_uri_database_name("postgresql://postgres:secret@localhost:5432/mydb").as_deref(),
            Some("mydb")
        );
        assert_eq!(
            postgres_uri_database_name("postgresql://postgres:secret@localhost:5432/?dbname=alt_db").as_deref(),
            Some("alt_db")
        );
        assert_eq!(
            postgres_uri_database_name("postgresql://postgres:secret@localhost:5432"),
            None
        );
    }

    #[tokio::test]
    async fn pool_manager_reuses_and_closes_sqlite_pool() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("pooled.db");
        let target = db_path.to_string_lossy().into_owned();

        let mut conn = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::query("CREATE TABLE items (id INTEGER PRIMARY KEY, title TEXT)")
            .execute(&mut conn)
            .await
            .unwrap();
        drop(conn);

        let manager = DbPoolManager::new();
        assert_eq!(manager.active_pool_count().await, 0);

        let t1 = manager
            .list_tables(DatabaseConnectionKind::SqliteFile, &target, None)
            .await
            .unwrap();
        assert_eq!(t1.len(), 1);
        assert_eq!(manager.active_pool_count().await, 1);

        let t2 = manager
            .list_tables(DatabaseConnectionKind::SqliteFile, &target, None)
            .await
            .unwrap();
        assert_eq!(t2.len(), 1);
        assert_eq!(manager.active_pool_count().await, 1);

        manager
            .close_target(DatabaseConnectionKind::SqliteFile, &target)
            .await;
        assert_eq!(manager.active_pool_count().await, 0);
    }

    #[tokio::test]
    async fn postgres_rejects_empty_and_invalid_uris() {
        assert!(list_postgres_tables("").await.is_err());
        assert!(list_postgres_tables("not-a-valid-uri://").await.is_err());
        assert!(
            run_postgres_query("postgres://localhost/db", "", true, 10)
                .await
                .is_err()
        );
        assert!(
            run_postgres_query("postgres://localhost/db", "DELETE FROM users", true, 10)
                .await
                .is_err()
        );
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

    #[test]
    fn build_insert_row_sql_handles_defaults_types_and_escaping() {
        let empty = build_insert_row_sql(
            "t",
            &[("id".into(), "".into()), ("name".into(), "   ".into())],
        )
        .unwrap();
        assert_eq!(empty, r#"INSERT INTO "t" DEFAULT VALUES;"#);

        let sql = build_insert_row_sql(
            "public.users",
            &[
                ("id".into(), "".into()),
                ("age".into(), "42".into()),
                ("score".into(), "3.5".into()),
                ("active".into(), "true".into()),
                ("deleted_at".into(), "null".into()),
                ("zip".into(), "0123".into()),
                ("name".into(), "O'Brien".into()),
            ],
        )
        .unwrap();
        assert_eq!(
            sql,
            r#"INSERT INTO "public"."users" ("age", "score", "active", "deleted_at", "zip", "name") VALUES (42, 3.5, TRUE, NULL, '0123', 'O''Brien');"#
        );
    }

    #[test]
    fn build_update_row_sql_handles_noop_nulls_postgres_and_sqlite() {
        let cols = vec!["id".into(), "name".into(), "note".into()];
        let orig = vec!["1".into(), "Ana".into(), "NULL".into()];

        let noop = build_update_row_sql(
            DatabaseConnectionKind::SqliteFile,
            "users",
            &cols,
            &orig,
            &orig,
        )
        .unwrap();
        assert_eq!(noop, None);

        let sqlite_sql = build_update_row_sql(
            DatabaseConnectionKind::SqliteFile,
            "users",
            &cols,
            &orig,
            &["1".into(), "O'Brien".into(), "null".into()],
        )
        .unwrap();
        assert_eq!(
            sqlite_sql.as_deref(),
            Some(
                r#"UPDATE "users" SET "name" = 'O''Brien', "note" = NULL WHERE "id" = 1 AND "name" = 'Ana' AND "note" IS NULL;"#
            )
        );

        let pg_sql = build_update_row_sql(
            DatabaseConnectionKind::Postgres,
            "public.users",
            &cols,
            &orig,
            &["1".into(), "Ana Maria".into(), "hi".into()],
        )
        .unwrap();
        assert_eq!(
            pg_sql.as_deref(),
            Some(
                r#"UPDATE "public"."users" SET "name" = 'Ana Maria', "note" = 'hi' WHERE "id" = '1' AND "name" = 'Ana' AND "note" IS NULL;"#
            )
        );
    }

    #[test]
    fn build_and_detect_table_select_sort_sql() {
        assert_eq!(
            build_table_select_sql("users", None, 100),
            r#"SELECT * FROM "users" LIMIT 100;"#
        );
        assert_eq!(
            build_table_select_sql("public.users", Some(("name", TableSortDirection::Asc)), 50),
            r#"SELECT * FROM "public"."users" ORDER BY "name" ASC LIMIT 50;"#
        );
        assert_eq!(
            build_table_select_sql("users", Some(("age", TableSortDirection::Desc)), 100),
            r#"SELECT * FROM "users" ORDER BY "age" DESC LIMIT 100;"#
        );

        assert_eq!(
            is_default_table_select_sql(r#"SELECT * FROM "users" LIMIT 50;"#, "users"),
            Some(50)
        );
        assert_eq!(
            is_default_table_select_sql(
                r#"SELECT * FROM "users" ORDER BY "name" ASC LIMIT 100;"#,
                "users"
            ),
            Some(100)
        );
        assert_eq!(
            is_default_table_select_sql(
                r#"SELECT * FROM "users" WHERE "active" = 1 LIMIT 100;"#,
                "users"
            ),
            None
        );
    }

    #[test]
    fn build_delete_row_sql_handles_nulls_postgres_and_sqlite() {
        let cols = vec!["id".into(), "name".into(), "note".into()];
        let row = vec!["1".into(), "O'Brien".into(), "NULL".into()];

        assert_eq!(
            build_delete_row_sql(DatabaseConnectionKind::SqliteFile, "users", &cols, &row).unwrap(),
            r#"DELETE FROM "users" WHERE "id" = 1 AND "name" = 'O''Brien' AND "note" IS NULL;"#
        );
        assert_eq!(
            build_delete_row_sql(DatabaseConnectionKind::Postgres, "public.users", &cols, &row)
                .unwrap(),
            r#"DELETE FROM "public"."users" WHERE "id" = '1' AND "name" = 'O''Brien' AND "note" IS NULL;"#
        );
    }

    #[test]
    fn build_and_parse_table_filters_roundtrip() {
        let cols = vec!["id".into(), "name".into(), "email".into()];
        let filters = vec![
            TableFilterSpec {
                column: TableFilterColumn::AnyColumn,
                operator: TableFilterOperator::Contains,
                value: "ana".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("name".into()),
                operator: TableFilterOperator::IsInList,
                value: "alice, bob".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("email".into()),
                operator: TableFilterOperator::IsNotNull,
                value: String::new(),
            },
            TableFilterSpec {
                column: TableFilterColumn::CustomSql,
                operator: TableFilterOperator::Contains,
                value: "id > 10".into(),
            },
        ];

        for kind in [
            DatabaseConnectionKind::Postgres,
            DatabaseConnectionKind::SqliteFile,
        ] {
            let sql = build_filtered_table_select_sql(
                kind,
                "users",
                &cols,
                &filters,
                Some(("id", TableSortDirection::Asc)),
                100,
            );
            let parsed = parse_table_select_filters(&sql, "users", &cols).unwrap();
            assert_eq!(parsed, filters);
        }

        let extra_ops = vec![
            TableFilterSpec {
                column: TableFilterColumn::Column("name".into()),
                operator: TableFilterOperator::IsExactly,
                value: "O'Brien".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("name".into()),
                operator: TableFilterOperator::BeginsWith,
                value: "O".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("name".into()),
                operator: TableFilterOperator::EndsWith,
                value: "en".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("name".into()),
                operator: TableFilterOperator::Like,
                value: "O%en".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("email".into()),
                operator: TableFilterOperator::IsNull,
                value: String::new(),
            },
        ];
        let sql_extra = build_filtered_table_select_sql(
            DatabaseConnectionKind::Postgres,
            "users",
            &cols,
            &extra_ops,
            None,
            50,
        );
        assert_eq!(
            parse_table_select_filters(&sql_extra, "users", &cols).unwrap(),
            extra_ops
        );
    }

    #[test]
    fn column_filter_category_and_operators_match_types() {
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("INTEGER"),
            TableColumnFilterCategory::Numeric
        );
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("int4"),
            TableColumnFilterCategory::Numeric
        );
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("timestamptz"),
            TableColumnFilterCategory::Temporal
        );
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("boolean"),
            TableColumnFilterCategory::Boolean
        );
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("uuid"),
            TableColumnFilterCategory::Uuid
        );
        assert_eq!(
            TableColumnFilterCategory::from_sql_type("varchar"),
            TableColumnFilterCategory::Text
        );
        assert!(
            TableFilterOperator::options_for(TableColumnFilterCategory::Numeric)
                .contains(&TableFilterOperator::IsDistinctFrom)
        );
        assert!(
            !TableFilterOperator::options_for(TableColumnFilterCategory::Numeric)
                .contains(&TableFilterOperator::Contains)
        );

        let cols = vec!["id".into(), "score".into()];
        let num_filters = vec![
            TableFilterSpec {
                column: TableFilterColumn::Column("id".into()),
                operator: TableFilterOperator::IsNotInList,
                value: "1, 2".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("score".into()),
                operator: TableFilterOperator::GreaterOrEqual,
                value: "10".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("score".into()),
                operator: TableFilterOperator::LessThan,
                value: "99".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("id".into()),
                operator: TableFilterOperator::NotEquals,
                value: "5".into(),
            },
            TableFilterSpec {
                column: TableFilterColumn::Column("id".into()),
                operator: TableFilterOperator::IsDistinctFrom,
                value: "7".into(),
            },
        ];
        let sql = build_filtered_table_select_sql(
            DatabaseConnectionKind::Postgres,
            "items",
            &cols,
            &num_filters,
            None,
            100,
        );
        assert_eq!(
            parse_table_select_filters(&sql, "items", &cols).unwrap(),
            num_filters
        );
    }

    #[test]
    fn build_table_query_sql_supports_hidden_columns_and_filter_parsing() {
        let all_cols = vec!["id".into(), "name".into(), "email".into()];
        let visible = vec!["id".into(), "name".into()];
        let filters = vec![TableFilterSpec {
            column: TableFilterColumn::Column("name".into()),
            operator: TableFilterOperator::Contains,
            value: "ana".into(),
        }];
        let sql = build_table_query_sql(
            DatabaseConnectionKind::Postgres,
            "users",
            Some(&visible),
            &all_cols,
            &filters,
            Some(("id", TableSortDirection::Asc)),
            100,
        );
        assert_eq!(
            sql,
            r#"SELECT "id", "name" FROM "users" WHERE CAST("name" AS TEXT) ILIKE '%ana%' ORDER BY "id" ASC LIMIT 100;"#
        );
        assert_eq!(
            parse_table_select_filters(&sql, "users", &all_cols).unwrap(),
            filters
        );
    }

    #[test]
    fn sql_pagination_helpers_strip_and_apply_limit_offset() {
        assert_eq!(
            apply_sql_pagination(r#"SELECT * FROM "users" LIMIT 50;"#, 100, 0),
            r#"SELECT * FROM "users" LIMIT 100;"#
        );
        assert_eq!(
            apply_sql_pagination(
                r#"SELECT * FROM "users" ORDER BY "id" ASC LIMIT 100 OFFSET 200;"#,
                20,
                40
            ),
            r#"SELECT * FROM "users" ORDER BY "id" ASC LIMIT 20 OFFSET 40;"#
        );
        assert_eq!(
            build_sql_count_query(r#"SELECT * FROM "users" LIMIT 100;"#).as_deref(),
            Some(r#"SELECT COUNT(*) FROM (SELECT * FROM "users") AS _forja_cnt;"#)
        );
        assert_eq!(build_sql_count_query("DELETE FROM users;"), None);
    }
}

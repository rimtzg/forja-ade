use anyhow::{Context, Result};
use mongodb::bson::{self, Bson, Document, oid::ObjectId};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::BTreeSet;
use std::str::FromStr;

/// Extrae el nombre de la base de datos por defecto desde una URI de MongoDB (`mongodb://` o `mongodb+srv://`).
pub fn mongo_uri_database_name(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    let rest = trimmed
        .strip_prefix("mongodb+srv://")
        .or_else(|| trimmed.strip_prefix("mongodb://"))?;
    let without_query = rest.split(['?', '#']).next()?;
    let slash_idx = without_query.find('/')?;
    let db = without_query[slash_idx + 1..].trim();
    if db.is_empty() {
        None
    } else {
        Some(db.to_string())
    }
}

/// Combinador lógico de nivel superior para filtros de MongoDB.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MongoLogicalCombinator {
    #[default]
    And,
    Or,
}

impl MongoLogicalCombinator {
    pub fn label(self) -> &'static str {
        match self {
            Self::And => "$and",
            Self::Or => "$or",
        }
    }
}

/// Operadores soportados en el constructor visual de filtros `Query` de MongoDB.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MongoFilterOperator {
    #[default]
    Equals,
    NotEquals,
    GreaterThan,
    GreaterOrEqual,
    LessThan,
    LessOrEqual,
    In,
    NotIn,
    Contains,
    BeginsWith,
    EndsWith,
    Regex,
    Exists,
    NotExists,
    IsNull,
    IsNotNull,
    All,
    Size,
    RawJson,
}

impl MongoFilterOperator {
    pub const ALL: &'static [Self] = &[
        Self::Equals,
        Self::NotEquals,
        Self::GreaterThan,
        Self::GreaterOrEqual,
        Self::LessThan,
        Self::LessOrEqual,
        Self::In,
        Self::NotIn,
        Self::Contains,
        Self::BeginsWith,
        Self::EndsWith,
        Self::Regex,
        Self::Exists,
        Self::NotExists,
        Self::IsNull,
        Self::IsNotNull,
        Self::All,
        Self::Size,
        Self::RawJson,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Equals => "=",
            Self::NotEquals => "≠ ($ne)",
            Self::GreaterThan => "> ($gt)",
            Self::GreaterOrEqual => "≥ ($gte)",
            Self::LessThan => "< ($lt)",
            Self::LessOrEqual => "≤ ($lte)",
            Self::In => "$in",
            Self::NotIn => "$nin",
            Self::Contains => "contains",
            Self::BeginsWith => "begins with",
            Self::EndsWith => "ends with",
            Self::Regex => "$regex",
            Self::Exists => "$exists: true",
            Self::NotExists => "$exists: false",
            Self::IsNull => "is null",
            Self::IsNotNull => "is not null",
            Self::All => "$all",
            Self::Size => "$size",
            Self::RawJson => "Raw JSON",
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(
            self,
            Self::Exists | Self::NotExists | Self::IsNull | Self::IsNotNull
        )
    }
}

/// Condición individual de filtrado para `find` en MongoDB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MongoFilterCondition {
    pub field: String,
    pub operator: MongoFilterOperator,
    pub value: String,
}

/// Dirección de ordenamiento de un campo en MongoDB (`1` / `-1`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MongoSortDirection {
    #[default]
    Asc,
    Desc,
}

impl MongoSortDirection {
    pub fn as_i32(self) -> i32 {
        match self {
            Self::Asc => 1,
            Self::Desc => -1,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// Regla individual de ordenamiento para MongoDB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MongoSortSpec {
    pub field: String,
    pub direction: MongoSortDirection,
}

/// Especificación completa de una consulta `find` de MongoDB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MongoFindSpec {
    pub combinator: MongoLogicalCombinator,
    pub filters: Vec<MongoFilterCondition>,
    pub sort: Vec<MongoSortSpec>,
    pub hidden_fields: Vec<String>,
    pub skip: u64,
    pub limit: i64,
}

impl Default for MongoFindSpec {
    fn default() -> Self {
        Self {
            combinator: MongoLogicalCombinator::And,
            filters: Vec::new(),
            sort: Vec::new(),
            hidden_fields: Vec::new(),
            skip: 0,
            limit: 100,
        }
    }
}

/// Valor BSON serializable y amigable para la UI (evita exponer `bson` en `forja-ui`).
#[derive(Debug, Clone, PartialEq)]
pub enum MongoValue {
    ObjectId(String),
    String(String),
    Int32(i32),
    Int64(i64),
    Double(f64),
    Decimal128(String),
    Boolean(bool),
    DateTime(String),
    Null,
    Array(Vec<MongoValue>),
    Document(Vec<(String, MongoValue)>),
    Other(String),
}

/// Documento individual devuelto por una consulta MongoDB.
#[derive(Debug, Clone, PartialEq)]
pub struct MongoDocumentItem {
    pub id_extjson: Option<String>,
    pub id_display: String,
    pub fields: Vec<(String, MongoValue)>,
    pub pretty_json: String,
    pub pretty_json_without_id: String,
}

/// Resultado de ejecutar un `find` en MongoDB.
#[derive(Debug, Clone, PartialEq)]
pub struct MongoQueryResult {
    pub documents: Vec<MongoDocumentItem>,
    pub known_fields: Vec<String>,
    pub filter_preview: String,
    pub elapsed_ms: u64,
    pub truncated: bool,
    pub total_count: u64,
    pub skip: u64,
}

fn escape_regex(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '.' | '+' | '*' | '?' | '^' | '$' | '(' | ')' | '[' | ']' | '{' | '}' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn is_hex_24(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn unquote_pair(s: &str) -> Option<&str> {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        Some(&s[1..s.len() - 1])
    } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

/// Convierte un texto ingresado por el usuario a un valor `Bson` tipado.
pub fn parse_mongo_scalar_value(field: &str, raw: &str) -> Bson {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        return Bson::String(trimmed[1..trimmed.len() - 1].to_string());
    }
    if let Some(inner) = trimmed
        .strip_prefix("ObjectId(")
        .and_then(|s| s.strip_suffix(')'))
        .map(str::trim)
        .and_then(unquote_pair)
        && let Ok(oid) = ObjectId::from_str(inner)
    {
        return Bson::ObjectId(oid);
    }
    if (field == "_id" || field.ends_with("_id"))
        && is_hex_24(trimmed)
        && let Ok(oid) = ObjectId::from_str(trimmed)
    {
        return Bson::ObjectId(oid);
    }
    if let Some(inner) = trimmed
        .strip_prefix("ISODate(")
        .and_then(|s| s.strip_suffix(')'))
        .map(str::trim)
        .and_then(unquote_pair)
        && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(inner)
    {
        return Bson::DateTime(bson::DateTime::from_millis(dt.timestamp_millis()));
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Bson::DateTime(bson::DateTime::from_millis(dt.timestamp_millis()));
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return Bson::Boolean(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Bson::Boolean(false);
    }
    if trimmed.eq_ignore_ascii_case("null") {
        return Bson::Null;
    }
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let has_bad_leading_zero = unsigned.len() > 1
        && unsigned.starts_with('0')
        && unsigned
            .as_bytes()
            .get(1)
            .is_some_and(|b| b.is_ascii_digit());
    if !has_bad_leading_zero {
        if let Ok(i) = i64::from_str(trimmed) {
            return Bson::Int64(i);
        }
        if let Ok(f) = f64::from_str(trimmed)
            && f.is_finite()
        {
            return Bson::Double(f);
        }
    }
    Bson::String(raw.to_string())
}

fn parse_mongo_list(field: &str, raw: &str) -> Vec<Bson> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|item| parse_mongo_scalar_value(field, item))
        .collect()
}

/// Construye el documento de filtro `BSON` a partir del combinador lógico y las condiciones activas.
pub fn build_mongo_filter_doc(
    combinator: MongoLogicalCombinator,
    filters: &[MongoFilterCondition],
) -> Result<Document> {
    let mut clauses: Vec<Document> = Vec::new();
    for cond in filters {
        let field = cond.field.trim();
        let val = cond.value.trim();
        if cond.operator == MongoFilterOperator::RawJson {
            if val.is_empty() {
                continue;
            }
            let doc = parse_extjson_document(val)
                .with_context(|| "La condición Raw JSON no es un objeto JSON válido")?;
            clauses.push(doc);
            continue;
        }
        if field.is_empty() {
            continue;
        }
        if cond.operator.needs_value() && val.is_empty() {
            continue;
        }
        let mut clause = Document::new();
        match cond.operator {
            MongoFilterOperator::Equals => {
                clause.insert(field.to_string(), parse_mongo_scalar_value(field, &cond.value));
            }
            MongoFilterOperator::NotEquals => {
                let mut inner = Document::new();
                inner.insert("$ne", parse_mongo_scalar_value(field, &cond.value));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::GreaterThan => {
                let mut inner = Document::new();
                inner.insert("$gt", parse_mongo_scalar_value(field, &cond.value));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::GreaterOrEqual => {
                let mut inner = Document::new();
                inner.insert("$gte", parse_mongo_scalar_value(field, &cond.value));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::LessThan => {
                let mut inner = Document::new();
                inner.insert("$lt", parse_mongo_scalar_value(field, &cond.value));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::LessOrEqual => {
                let mut inner = Document::new();
                inner.insert("$lte", parse_mongo_scalar_value(field, &cond.value));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::In => {
                let items = parse_mongo_list(field, &cond.value);
                if items.is_empty() {
                    continue;
                }
                let mut inner = Document::new();
                inner.insert("$in", Bson::Array(items));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::NotIn => {
                let items = parse_mongo_list(field, &cond.value);
                if items.is_empty() {
                    continue;
                }
                let mut inner = Document::new();
                inner.insert("$nin", Bson::Array(items));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::Contains => {
                let mut inner = Document::new();
                inner.insert("$regex", escape_regex(&cond.value));
                inner.insert("$options", "i");
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::BeginsWith => {
                let mut inner = Document::new();
                inner.insert("$regex", format!("^{}", escape_regex(&cond.value)));
                inner.insert("$options", "i");
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::EndsWith => {
                let mut inner = Document::new();
                inner.insert("$regex", format!("{}$", escape_regex(&cond.value)));
                inner.insert("$options", "i");
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::Regex => {
                let mut inner = Document::new();
                inner.insert("$regex", cond.value.clone());
                inner.insert("$options", "i");
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::Exists => {
                let mut inner = Document::new();
                inner.insert("$exists", true);
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::NotExists => {
                let mut inner = Document::new();
                inner.insert("$exists", false);
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::IsNull => {
                clause.insert(field.to_string(), Bson::Null);
            }
            MongoFilterOperator::IsNotNull => {
                let mut inner = Document::new();
                inner.insert("$ne", Bson::Null);
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::All => {
                let items = parse_mongo_list(field, &cond.value);
                if items.is_empty() {
                    continue;
                }
                let mut inner = Document::new();
                inner.insert("$all", Bson::Array(items));
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::Size => {
                let n = i64::from_str(val)
                    .with_context(|| format!("El operador $size requiere un entero válido: '{val}'"))?;
                let mut inner = Document::new();
                inner.insert("$size", n);
                clause.insert(field.to_string(), Bson::Document(inner));
            }
            MongoFilterOperator::RawJson => unreachable!(),
        }
        clauses.push(clause);
    }

    if clauses.is_empty() {
        return Ok(Document::new());
    }
    if clauses.len() == 1 && combinator == MongoLogicalCombinator::And {
        return Ok(clauses.remove(0));
    }
    let mut root = Document::new();
    root.insert(
        combinator.label(),
        Bson::Array(clauses.into_iter().map(Bson::Document).collect()),
    );
    Ok(root)
}

/// Construye el documento de ordenamiento `BSON` preservando el orden de los campos.
pub fn build_mongo_sort_doc(sort: &[MongoSortSpec]) -> Document {
    let mut doc = Document::new();
    for spec in sort {
        let field = spec.field.trim();
        if !field.is_empty() {
            doc.insert(field.to_string(), spec.direction.as_i32());
        }
    }
    doc
}

/// Construye el documento de proyección de exclusión (`{ campo: 0, ... }`). Devuelve `None` si no hay campos ocultos.
pub fn build_mongo_projection_doc(hidden_fields: &[String]) -> Option<Document> {
    let mut doc = Document::new();
    for field in hidden_fields {
        let trimmed = field.trim();
        if !trimmed.is_empty() {
            doc.insert(trimmed.to_string(), 0i32);
        }
    }
    if doc.is_empty() { None } else { Some(doc) }
}

/// Parsea una cadena JSON / Extended JSON a un `bson::Bson`.
pub fn parse_extjson_bson(raw: &str) -> Result<Bson> {
    let val: JsonValue =
        serde_json::from_str(raw.trim()).with_context(|| "JSON inválido")?;
    Bson::try_from(val).with_context(|| "No se pudo convertir JSON a BSON")
}

/// Parsea una cadena JSON / Extended JSON a un `bson::Document`.
pub fn parse_extjson_document(raw: &str) -> Result<Document> {
    let val: JsonValue =
        serde_json::from_str(raw.trim()).with_context(|| "JSON inválido")?;
    let obj = match val {
        JsonValue::Object(map) => JsonValue::Object(map),
        _ => anyhow::bail!("El documento debe ser un objeto JSON ({{ ... }})"),
    };
    let bson_val = Bson::try_from(obj).with_context(|| "No se pudo convertir JSON a BSON")?;
    match bson_val {
        Bson::Document(doc) => Ok(doc),
        _ => anyhow::bail!("El documento debe ser un objeto JSON ({{ ... }})"),
    }
}

/// Formatea un `bson::DateTime` en formato ISO-8601 UTC legible (`YYYY-MM-DDTHH:MM:SS.mmm+00:00`).
pub fn format_mongo_datetime(dt: bson::DateTime) -> String {
    if let Some(chrono_dt) = chrono::DateTime::from_timestamp_millis(dt.timestamp_millis()) {
        chrono_dt.format("%Y-%m-%dT%H:%M:%S%.3f+00:00").to_string()
    } else {
        dt.try_to_rfc3339_string().unwrap_or_else(|_| dt.to_string())
    }
}

/// Formatea un `Bson` para mostrar `_id` de forma legible en diálogos de confirmación.
pub fn format_mongo_id_display(id: &Bson) -> String {
    match id {
        Bson::ObjectId(oid) => format!("ObjectId('{}')", oid.to_hex()),
        Bson::String(s) => format!("\"{s}\""),
        Bson::Int32(n) => n.to_string(),
        Bson::Int64(n) => n.to_string(),
        Bson::Double(f) => f.to_string(),
        Bson::DateTime(dt) => format_mongo_datetime(*dt),
        other => other.to_string(),
    }
}

/// Convierte recursivamente un `Bson` al árbol `MongoValue` para la UI.
pub fn bson_to_mongo_value(value: &Bson) -> MongoValue {
    match value {
        Bson::ObjectId(oid) => MongoValue::ObjectId(oid.to_hex()),
        Bson::String(s) => MongoValue::String(s.clone()),
        Bson::Int32(n) => MongoValue::Int32(*n),
        Bson::Int64(n) => MongoValue::Int64(*n),
        Bson::Double(f) => MongoValue::Double(*f),
        Bson::Decimal128(d) => MongoValue::Decimal128(d.to_string()),
        Bson::Boolean(b) => MongoValue::Boolean(*b),
        Bson::DateTime(dt) => MongoValue::DateTime(format_mongo_datetime(*dt)),
        Bson::Null | Bson::Undefined => MongoValue::Null,
        Bson::Array(items) => MongoValue::Array(items.iter().map(bson_to_mongo_value).collect()),
        Bson::Document(doc) => MongoValue::Document(
            doc.iter()
                .map(|(k, v)| (k.clone(), bson_to_mongo_value(v)))
                .collect(),
        ),
        other => MongoValue::Other(other.to_string()),
    }
}

/// Convierte un `bson::Document` en un `MongoDocumentItem` listo para renderizar, copiar, clonar y editar.
pub fn document_to_item(doc: &Document) -> MongoDocumentItem {
    let (id_extjson, id_display) = match doc.get("_id") {
        Some(id_bson) => {
            let ext = serde_json::to_string(&id_bson.clone().into_relaxed_extjson()).ok();
            let disp = format_mongo_id_display(id_bson);
            (ext, disp)
        }
        None => (None, "(sin _id)".to_string()),
    };
    let fields = doc
        .iter()
        .map(|(k, v)| (k.clone(), bson_to_mongo_value(v)))
        .collect();
    let pretty_json = serde_json::to_string_pretty(&Bson::Document(doc.clone()).into_relaxed_extjson())
        .unwrap_or_else(|_| "{}".to_string());
    let mut cloned = doc.clone();
    cloned.remove("_id");
    let pretty_json_without_id =
        serde_json::to_string_pretty(&Bson::Document(cloned).into_relaxed_extjson())
            .unwrap_or_else(|_| "{}".to_string());
    MongoDocumentItem {
        id_extjson,
        id_display,
        fields,
        pretty_json,
        pretty_json_without_id,
    }
}

/// Tipo BSON editable en el editor in situ de documentos MongoDB.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MongoFieldType {
    ObjectId,
    String,
    Int32,
    Int64,
    Double,
    Decimal128,
    Boolean,
    Date,
    Null,
    Object,
    Array,
}

impl MongoFieldType {
    pub const ALL: &'static [Self] = &[
        Self::String,
        Self::Int32,
        Self::Int64,
        Self::Double,
        Self::Decimal128,
        Self::Boolean,
        Self::Date,
        Self::ObjectId,
        Self::Null,
        Self::Object,
        Self::Array,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ObjectId => "ObjectId",
            Self::String => "String",
            Self::Int32 => "Int32",
            Self::Int64 => "Int64",
            Self::Double => "Double",
            Self::Decimal128 => "Decimal128",
            Self::Boolean => "Boolean",
            Self::Date => "Date",
            Self::Null => "Null",
            Self::Object => "Object",
            Self::Array => "Array",
        }
    }

    /// Extrae el tipo editable y el texto crudo de un `MongoValue`.
    pub fn from_mongo_value(value: &MongoValue) -> (Self, String) {
        match value {
            MongoValue::ObjectId(hex) => (Self::ObjectId, hex.clone()),
            MongoValue::String(s) => (Self::String, s.clone()),
            MongoValue::Int32(n) => (Self::Int32, n.to_string()),
            MongoValue::Int64(n) => (Self::Int64, n.to_string()),
            MongoValue::Double(f) => (Self::Double, f.to_string()),
            MongoValue::Decimal128(d) => (Self::Decimal128, d.clone()),
            MongoValue::Boolean(b) => (Self::Boolean, b.to_string()),
            MongoValue::DateTime(dt) => (Self::Date, dt.clone()),
            MongoValue::Null => (Self::Null, String::new()),
            MongoValue::Document(_) => (
                Self::Object,
                serde_json::to_string(&mongo_value_to_extjson(value))
                    .unwrap_or_else(|_| "{}".to_string()),
            ),
            MongoValue::Array(_) => (
                Self::Array,
                serde_json::to_string(&mongo_value_to_extjson(value))
                    .unwrap_or_else(|_| "[]".to_string()),
            ),
            MongoValue::Other(s) => (Self::String, s.clone()),
        }
    }
}

/// Convierte un `MongoValue` a `serde_json::Value` en formato Relaxed Extended JSON.
pub fn mongo_value_to_extjson(value: &MongoValue) -> JsonValue {
    match value {
        MongoValue::ObjectId(hex) => {
            let mut m = serde_json::Map::new();
            m.insert("$oid".into(), JsonValue::String(hex.clone()));
            JsonValue::Object(m)
        }
        MongoValue::String(s) => JsonValue::String(s.clone()),
        MongoValue::Int32(n) => JsonValue::Number((*n).into()),
        MongoValue::Int64(n) => JsonValue::Number((*n).into()),
        MongoValue::Double(f) => serde_json::Number::from_f64(*f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        MongoValue::Decimal128(d) => {
            let mut m = serde_json::Map::new();
            m.insert("$numberDecimal".into(), JsonValue::String(d.clone()));
            JsonValue::Object(m)
        }
        MongoValue::Boolean(b) => JsonValue::Bool(*b),
        MongoValue::DateTime(dt) => {
            let mut m = serde_json::Map::new();
            m.insert("$date".into(), JsonValue::String(dt.clone()));
            JsonValue::Object(m)
        }
        MongoValue::Null => JsonValue::Null,
        MongoValue::Array(items) => {
            JsonValue::Array(items.iter().map(mongo_value_to_extjson).collect())
        }
        MongoValue::Document(entries) => {
            let mut m = serde_json::Map::new();
            for (k, v) in entries {
                m.insert(k.clone(), mongo_value_to_extjson(v));
            }
            JsonValue::Object(m)
        }
        MongoValue::Other(s) => JsonValue::String(s.clone()),
    }
}

/// Serializa una lista de campos editados `(clave, tipo, texto)` a Relaxed Extended JSON válido para MongoDB.
pub fn build_extjson_from_fields(fields: &[(String, MongoFieldType, String)]) -> Result<String> {
    let mut map = serde_json::Map::new();
    for (raw_key, field_type, raw_val) in fields {
        let key = raw_key.trim();
        if key.is_empty() {
            anyhow::bail!("El nombre del campo no puede estar vacío");
        }
        let trimmed = raw_val.trim();
        let json_val = match field_type {
            MongoFieldType::String => JsonValue::String(raw_val.clone()),
            MongoFieldType::ObjectId => {
                if !is_hex_24(trimmed) {
                    anyhow::bail!("'{key}': ObjectId inválido (deben ser 24 caracteres hex)");
                }
                let mut m = serde_json::Map::new();
                m.insert("$oid".into(), JsonValue::String(trimmed.to_string()));
                JsonValue::Object(m)
            }
            MongoFieldType::Int32 => {
                let n = i32::from_str(trimmed)
                    .with_context(|| format!("'{key}': Int32 inválido ('{trimmed}')"))?;
                JsonValue::Number(n.into())
            }
            MongoFieldType::Int64 => {
                let n = i64::from_str(trimmed)
                    .with_context(|| format!("'{key}': Int64 inválido ('{trimmed}')"))?;
                JsonValue::Number(n.into())
            }
            MongoFieldType::Double => {
                let f = f64::from_str(trimmed)
                    .with_context(|| format!("'{key}': Double inválido ('{trimmed}')"))?;
                let num = serde_json::Number::from_f64(f)
                    .ok_or_else(|| anyhow::anyhow!("'{key}': el número debe ser finito"))?;
                JsonValue::Number(num)
            }
            MongoFieldType::Decimal128 => {
                if trimmed.is_empty() {
                    anyhow::bail!("'{key}': Decimal128 no puede estar vacío");
                }
                let mut m = serde_json::Map::new();
                m.insert("$numberDecimal".into(), JsonValue::String(trimmed.to_string()));
                JsonValue::Object(m)
            }
            MongoFieldType::Boolean => {
                if trimmed.eq_ignore_ascii_case("true") {
                    JsonValue::Bool(true)
                } else if trimmed.eq_ignore_ascii_case("false") {
                    JsonValue::Bool(false)
                } else {
                    anyhow::bail!("'{key}': Boolean debe ser 'true' o 'false'");
                }
            }
            MongoFieldType::Date => {
                let dt = chrono::DateTime::parse_from_rfc3339(trimmed)
                    .with_context(|| format!("'{key}': fecha ISO-8601 inválida ('{trimmed}')"))?;
                let mut m = serde_json::Map::new();
                m.insert("$date".into(), JsonValue::String(dt.to_rfc3339()));
                JsonValue::Object(m)
            }
            MongoFieldType::Null => JsonValue::Null,
            MongoFieldType::Object => {
                let val: JsonValue = serde_json::from_str(trimmed)
                    .with_context(|| format!("'{key}': JSON Object inválido"))?;
                if !val.is_object() {
                    anyhow::bail!("'{key}': el valor debe ser un objeto JSON ({{ ... }})");
                }
                val
            }
            MongoFieldType::Array => {
                let val: JsonValue = serde_json::from_str(trimmed)
                    .with_context(|| format!("'{key}': JSON Array inválido"))?;
                if !val.is_array() {
                    anyhow::bail!("'{key}': el valor debe ser un arreglo JSON ([ ... ])");
                }
                val
            }
        };
        map.insert(key.to_string(), json_val);
    }
    serde_json::to_string(&JsonValue::Object(map))
        .with_context(|| "No se pudo serializar el documento a JSON")
}

/// Especificación recursiva de un campo editable (incluye `Object` y `Array` anidados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MongoEditFieldSpec {
    pub key: String,
    pub field_type: MongoFieldType,
    pub value: String,
    pub children: Vec<MongoEditFieldSpec>,
}

fn mongo_field_spec_to_json(spec: &MongoEditFieldSpec, label: &str) -> Result<JsonValue> {
    let trimmed = spec.value.trim();
    match spec.field_type {
        MongoFieldType::String => Ok(JsonValue::String(spec.value.clone())),
        MongoFieldType::ObjectId => {
            if !is_hex_24(trimmed) {
                anyhow::bail!("'{label}': ObjectId inválido (deben ser 24 caracteres hex)");
            }
            let mut m = serde_json::Map::new();
            m.insert("$oid".into(), JsonValue::String(trimmed.to_string()));
            Ok(JsonValue::Object(m))
        }
        MongoFieldType::Int32 => {
            let n = i32::from_str(trimmed)
                .with_context(|| format!("'{label}': Int32 inválido ('{trimmed}')"))?;
            Ok(JsonValue::Number(n.into()))
        }
        MongoFieldType::Int64 => {
            let n = i64::from_str(trimmed)
                .with_context(|| format!("'{label}': Int64 inválido ('{trimmed}')"))?;
            Ok(JsonValue::Number(n.into()))
        }
        MongoFieldType::Double => {
            let f = f64::from_str(trimmed)
                .with_context(|| format!("'{label}': Double inválido ('{trimmed}')"))?;
            let num = serde_json::Number::from_f64(f)
                .ok_or_else(|| anyhow::anyhow!("'{label}': el número debe ser finito"))?;
            Ok(JsonValue::Number(num))
        }
        MongoFieldType::Decimal128 => {
            if trimmed.is_empty() {
                anyhow::bail!("'{label}': Decimal128 no puede estar vacío");
            }
            let mut m = serde_json::Map::new();
            m.insert("$numberDecimal".into(), JsonValue::String(trimmed.to_string()));
            Ok(JsonValue::Object(m))
        }
        MongoFieldType::Boolean => {
            if trimmed.eq_ignore_ascii_case("true") {
                Ok(JsonValue::Bool(true))
            } else if trimmed.eq_ignore_ascii_case("false") {
                Ok(JsonValue::Bool(false))
            } else {
                anyhow::bail!("'{label}': Boolean debe ser 'true' o 'false'");
            }
        }
        MongoFieldType::Date => {
            let dt = chrono::DateTime::parse_from_rfc3339(trimmed)
                .with_context(|| format!("'{label}': fecha ISO-8601 inválida ('{trimmed}')"))?;
            let mut m = serde_json::Map::new();
            m.insert("$date".into(), JsonValue::String(dt.to_rfc3339()));
            Ok(JsonValue::Object(m))
        }
        MongoFieldType::Null => Ok(JsonValue::Null),
        MongoFieldType::Object => {
            let mut map = serde_json::Map::new();
            for child in &spec.children {
                let k = child.key.trim();
                if k.is_empty() {
                    anyhow::bail!("El nombre del campo no puede estar vacío");
                }
                let child_label = if label.is_empty() {
                    k.to_string()
                } else {
                    format!("{label}.{k}")
                };
                map.insert(k.to_string(), mongo_field_spec_to_json(child, &child_label)?);
            }
            Ok(JsonValue::Object(map))
        }
        MongoFieldType::Array => {
            let mut arr = Vec::with_capacity(spec.children.len());
            for (idx, child) in spec.children.iter().enumerate() {
                let child_label = format!("{label}[{idx}]");
                arr.push(mongo_field_spec_to_json(child, &child_label)?);
            }
            Ok(JsonValue::Array(arr))
        }
    }
}

/// Serializa un árbol recursivo de campos editados a Relaxed Extended JSON válido para MongoDB.
pub fn build_extjson_from_field_tree(fields: &[MongoEditFieldSpec]) -> Result<String> {
    let mut map = serde_json::Map::new();
    for spec in fields {
        let k = spec.key.trim();
        if k.is_empty() {
            anyhow::bail!("El nombre del campo no puede estar vacío");
        }
        map.insert(k.to_string(), mongo_field_spec_to_json(spec, k)?);
    }
    serde_json::to_string(&JsonValue::Object(map))
        .with_context(|| "No se pudo serializar el documento a JSON")
}

/// Recolecta rutas de campos (incluyendo subdocumentos con notación de punto hasta profundidad 3).
pub fn collect_field_paths(
    doc: &Document,
    prefix: &str,
    depth: usize,
    out: &mut BTreeSet<String>,
) {
    if depth > 3 {
        return;
    }
    for (k, v) in doc {
        let path = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        out.insert(path.clone());
        if let Bson::Document(sub) = v {
            collect_field_paths(sub, &path, depth + 1, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mongodb::bson::doc;

    #[test]
    fn mongo_uri_database_name_parses_standard_and_srv_uris() {
        assert_eq!(mongo_uri_database_name("mongodb://localhost:27017"), None);
        assert_eq!(mongo_uri_database_name("mongodb://localhost:27017/"), None);
        assert_eq!(
            mongo_uri_database_name("mongodb://user:pass@localhost:27017/mydb?authSource=admin"),
            Some("mydb".to_string())
        );
        assert_eq!(
            mongo_uri_database_name("mongodb+srv://cluster.example.net/production?retryWrites=true"),
            Some("production".to_string())
        );
        assert_eq!(
            mongo_uri_database_name("mongodb+srv://cluster.example.net/?retryWrites=true"),
            None
        );
    }

    #[test]
    fn parse_mongo_scalar_value_handles_common_types() {
        assert_eq!(
            parse_mongo_scalar_value("name", "\"alice\""),
            Bson::String("alice".into())
        );
        assert_eq!(
            parse_mongo_scalar_value("name", "alice"),
            Bson::String("alice".into())
        );
        assert_eq!(
            parse_mongo_scalar_value("active", "true"),
            Bson::Boolean(true)
        );
        assert_eq!(
            parse_mongo_scalar_value("active", "FALSE"),
            Bson::Boolean(false)
        );
        assert_eq!(parse_mongo_scalar_value("note", "null"), Bson::Null);
        assert_eq!(parse_mongo_scalar_value("age", "42"), Bson::Int64(42));
        assert_eq!(parse_mongo_scalar_value("price", "19.5"), Bson::Double(19.5));
        assert_eq!(
            parse_mongo_scalar_value("zip", "01234"),
            Bson::String("01234".into())
        );
        let oid = ObjectId::from_str("61c520466e22440afbbaa794").unwrap();
        assert_eq!(
            parse_mongo_scalar_value("_id", "61c520466e22440afbbaa794"),
            Bson::ObjectId(oid)
        );
        assert_eq!(
            parse_mongo_scalar_value("ref", "ObjectId('61c520466e22440afbbaa794')"),
            Bson::ObjectId(oid)
        );
        assert!(matches!(
            parse_mongo_scalar_value("created", "2022-04-11T16:52:31.439+00:00"),
            Bson::DateTime(_)
        ));
    }

    #[test]
    fn build_mongo_filter_doc_supports_and_or_and_operators() {
        let empty = build_mongo_filter_doc(MongoLogicalCombinator::And, &[]).unwrap();
        assert!(empty.is_empty());

        let single = build_mongo_filter_doc(
            MongoLogicalCombinator::And,
            &[MongoFilterCondition {
                field: "active".into(),
                operator: MongoFilterOperator::Equals,
                value: "true".into(),
            }],
        )
        .unwrap();
        assert_eq!(single, doc! { "active": true });

        let or_doc = build_mongo_filter_doc(
            MongoLogicalCombinator::Or,
            &[
                MongoFilterCondition {
                    field: "age".into(),
                    operator: MongoFilterOperator::GreaterOrEqual,
                    value: "18".into(),
                },
                MongoFilterCondition {
                    field: "role".into(),
                    operator: MongoFilterOperator::In,
                    value: "admin, editor".into(),
                },
            ],
        )
        .unwrap();
        assert_eq!(
            or_doc,
            doc! {
                "$or": [
                    { "age": { "$gte": 18i64 } },
                    { "role": { "$in": ["admin", "editor"] } }
                ]
            }
        );

        let extra = build_mongo_filter_doc(
            MongoLogicalCombinator::And,
            &[
                MongoFilterCondition {
                    field: "name".into(),
                    operator: MongoFilterOperator::Contains,
                    value: "a.b".into(),
                },
                MongoFilterCondition {
                    field: "tags".into(),
                    operator: MongoFilterOperator::Size,
                    value: "3".into(),
                },
                MongoFilterCondition {
                    field: "deleted".into(),
                    operator: MongoFilterOperator::NotExists,
                    value: String::new(),
                },
                MongoFilterCondition {
                    field: "".into(),
                    operator: MongoFilterOperator::RawJson,
                    value: r#"{"score": {"$lte": 10}}"#.into(),
                },
            ],
        )
        .unwrap();
        let and_arr = extra.get_array("$and").unwrap();
        assert_eq!(and_arr.len(), 4);
        assert_eq!(
            and_arr[0].as_document().unwrap(),
            &doc! { "name": { "$regex": "a\\.b", "$options": "i" } }
        );
        assert_eq!(
            and_arr[1].as_document().unwrap(),
            &doc! { "tags": { "$size": 3i64 } }
        );
        assert_eq!(
            and_arr[2].as_document().unwrap(),
            &doc! { "deleted": { "$exists": false } }
        );
        assert_eq!(
            and_arr[3].as_document().unwrap(),
            &doc! { "score": { "$lte": 10 } }
        );
    }

    #[test]
    fn build_mongo_sort_and_projection_docs_preserve_fields() {
        let sort = build_mongo_sort_doc(&[
            MongoSortSpec {
                field: "created".into(),
                direction: MongoSortDirection::Desc,
            },
            MongoSortSpec {
                field: "name".into(),
                direction: MongoSortDirection::Asc,
            },
        ]);
        let keys: Vec<(&str, i32)> = sort
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_i32().unwrap()))
            .collect();
        assert_eq!(keys, vec![("created", -1), ("name", 1)]);

        assert_eq!(build_mongo_projection_doc(&[]), None);
        let proj = build_mongo_projection_doc(&["password".into(), "tokens".into()]).unwrap();
        assert_eq!(proj, doc! { "password": 0, "tokens": 0 });
    }

    #[test]
    fn parse_extjson_document_and_convert_item_roundtrip() {
        let raw = r#"{
            "_id": { "$oid": "61c520466e22440afbbaa794" },
            "name": "administrador",
            "active": true,
            "created": { "$date": "2022-04-11T16:52:31.439Z" },
            "meta": { "level": 5 },
            "tags": ["a", "b"]
        }"#;
        let doc = parse_extjson_document(raw).unwrap();
        let item = document_to_item(&doc);
        assert_eq!(
            item.id_display,
            "ObjectId('61c520466e22440afbbaa794')"
        );
        assert!(item.id_extjson.is_some());
        assert!(item.pretty_json.contains("\"_id\""));
        assert!(!item.pretty_json_without_id.contains("\"_id\""));
        assert!(matches!(item.fields[0].1, MongoValue::ObjectId(_)));
        assert!(matches!(item.fields[3].1, MongoValue::DateTime(_)));
        assert!(matches!(item.fields[4].1, MongoValue::Document(_)));
        assert!(matches!(item.fields[5].1, MongoValue::Array(_)));
        let id_bson = parse_extjson_bson(item.id_extjson.as_deref().unwrap()).unwrap();
        assert_eq!(id_bson, doc.get("_id").unwrap().clone());
    }

    #[test]
    fn build_extjson_from_fields_roundtrips_typed_values() {
        let fields = vec![
            ("email".into(), MongoFieldType::String, "user@example.com".into()),
            ("age".into(), MongoFieldType::Int32, "36".into()),
            ("active".into(), MongoFieldType::Boolean, "true".into()),
            ("photo_url".into(), MongoFieldType::Null, String::new()),
            (
                "ref_id".into(),
                MongoFieldType::ObjectId,
                "61c520466e22440afbbaa794".into(),
            ),
            (
                "createdAt".into(),
                MongoFieldType::Date,
                "2026-04-17T04:41:27.865+00:00".into(),
            ),
            ("meta".into(), MongoFieldType::Object, r#"{"role":"admin"}"#.into()),
            ("tags".into(), MongoFieldType::Array, r#"["a","b"]"#.into()),
        ];
        let json = build_extjson_from_fields(&fields).unwrap();
        let doc = parse_extjson_document(&json).unwrap();
        assert_eq!(doc.get_str("email").unwrap(), "user@example.com");
        assert_eq!(doc.get_i32("age").unwrap(), 36);
        assert!(doc.get_bool("active").unwrap());
        assert_eq!(doc.get("photo_url").unwrap(), &Bson::Null);
        assert!(matches!(doc.get("ref_id").unwrap(), Bson::ObjectId(_)));
        assert!(matches!(doc.get("createdAt").unwrap(), Bson::DateTime(_)));
        assert!(doc.get_document("meta").is_ok());
        assert_eq!(doc.get_array("tags").unwrap().len(), 2);

        let err = build_extjson_from_fields(&[(
            "bad".into(),
            MongoFieldType::ObjectId,
            "not-hex".into(),
        )])
        .unwrap_err();
        assert!(err.to_string().contains("ObjectId"));
    }

    #[test]
    fn build_extjson_from_field_tree_handles_nested_arrays_and_objects() {
        let tree = vec![
            MongoEditFieldSpec {
                key: "products".into(),
                field_type: MongoFieldType::Array,
                value: String::new(),
                children: vec![MongoEditFieldSpec {
                    key: "0".into(),
                    field_type: MongoFieldType::Object,
                    value: String::new(),
                    children: vec![
                        MongoEditFieldSpec {
                            key: "_id".into(),
                            field_type: MongoFieldType::ObjectId,
                            value: "53ec4c25b648ca0c1e8d5e0e".into(),
                            children: Vec::new(),
                        },
                        MongoEditFieldSpec {
                            key: "name".into(),
                            field_type: MongoFieldType::String,
                            value: "coca cola".into(),
                            children: Vec::new(),
                        },
                        MongoEditFieldSpec {
                            key: "price".into(),
                            field_type: MongoFieldType::Double,
                            value: "28.5".into(),
                            children: Vec::new(),
                        },
                    ],
                }],
            },
            MongoEditFieldSpec {
                key: "tags".into(),
                field_type: MongoFieldType::Array,
                value: String::new(),
                children: vec![
                    MongoEditFieldSpec {
                        key: "0".into(),
                        field_type: MongoFieldType::String,
                        value: "drink".into(),
                        children: Vec::new(),
                    },
                    MongoEditFieldSpec {
                        key: "1".into(),
                        field_type: MongoFieldType::Int32,
                        value: "2".into(),
                        children: Vec::new(),
                    },
                ],
            },
        ];
        let json = build_extjson_from_field_tree(&tree).unwrap();
        let doc = parse_extjson_document(&json).unwrap();
        let products = doc.get_array("products").unwrap();
        assert_eq!(products.len(), 1);
        let p0 = products[0].as_document().unwrap();
        assert!(matches!(p0.get("_id").unwrap(), Bson::ObjectId(_)));
        assert_eq!(p0.get_str("name").unwrap(), "coca cola");
        assert_eq!(p0.get_f64("price").unwrap(), 28.5);
        let tags = doc.get_array("tags").unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].as_str().unwrap(), "drink");
        assert_eq!(tags[1].as_i32().unwrap(), 2);
    }
}

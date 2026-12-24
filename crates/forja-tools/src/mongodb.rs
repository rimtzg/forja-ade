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
    pub limit: i64,
}

impl Default for MongoFindSpec {
    fn default() -> Self {
        Self {
            combinator: MongoLogicalCombinator::And,
            filters: Vec::new(),
            sort: Vec::new(),
            hidden_fields: Vec::new(),
            limit: 50,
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
}

use std::path::PathBuf;
use thiserror::Error;

/// Errores de dominio del núcleo de Forja ADE.
#[derive(Debug, Error)]
pub enum ForjaError {
    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),

    #[error("error de serialización JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("error de Git: {0}")]
    Git(#[from] git2::Error),

    #[error("configuración no encontrada en {0}")]
    ConfigNotFound(PathBuf),

    #[error("configuración inválida: {0}")]
    InvalidConfig(String),

    #[error("ciclo de dependencias detectado en servicios/procesos: {0}")]
    DependencyCycle(String),

    #[error("no hay puertos disponibles en el rango {start}..={end}")]
    NoPortsAvailable { start: u16, end: u16 },

    #[error("rama base '{0}' no encontrada en el repositorio")]
    BaseBranchNotFound(String),

    #[error("nodo de layout '{0}' no encontrado")]
    LayoutNodeNotFound(uuid::Uuid),
}

pub type Result<T> = std::result::Result<T, ForjaError>;

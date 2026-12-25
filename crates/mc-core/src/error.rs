use thiserror::Error;

#[derive(Debug, Error)]
pub enum McError {
    #[error("Error de base de datos: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("No encontrado: {0}")]
    NotFound(String),

    #[error("Entrada inválida: {0}")]
    Validation(String),

    #[error("No autorizado: {0}")]
    Unauthorized(String),

    #[error("Conflicto: {0}")]
    Conflict(String),

    #[error("Error de red: {0}")]
    Network(String),

    #[error("Error de proveedor ({provider}): {message}")]
    Provider { provider: String, message: String },

    #[error("URL bloqueada por seguridad: {0}")]
    SsrfBlocked(String),

    #[error("Error de E/S: {0}")]
    Io(#[from] std::io::Error),

    #[error("Error de serialización JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Error de configuración TOML: {0}")]
    Toml(String),

    #[error("Error de importación/exportación: {0}")]
    ImportExport(String),

    #[error("Error interno: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, McError>;

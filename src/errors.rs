use thiserror::Error;

#[derive(Error, Debug)]
pub enum AppError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    InvalidCommand(String),
    #[error("syllabus error: {0}")]
    Syllabus(String),
    #[error("could not determine a data directory for the app")]
    NoDataDir,
}

pub type Result<T> = std::result::Result<T, AppError>;

/// Shorthand for a user-facing command error.
pub fn bad(msg: impl Into<String>) -> AppError {
    AppError::InvalidCommand(msg.into())
}

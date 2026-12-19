use serde::{Serialize, Serializer};

/// Every error that can cross the Tauri boundary.
///
/// It serializes as `{ "kind": "...", "message": "..." }` so the frontend can
/// show a useful message and branch on the failure category.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),

    #[error("missing dependency: {0}")]
    MissingDependency(String),

    #[error("unsupported input: {0}")]
    Unsupported(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("could not parse {what}: {detail}")]
    Parse { what: String, detail: String },

    #[error("command failed: {0}")]
    Command(String),
}

impl AppError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message(_) => "message",
            Self::MissingDependency(_) => "missing_dependency",
            Self::Unsupported(_) => "unsupported",
            Self::Io(_) => "io",
            Self::Parse { .. } => "parse",
            Self::Command(_) => "command",
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let mut state = serializer.serialize_struct("AppError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;

//! Errors in the shape the Penpot frontend understands: an HTTP status and a map with `:type`, `:code`, `:hint`.
use uuid::Uuid;

use super::transit::Transit;
use crate::error::StudioError;

#[derive(Debug, Clone)]
pub struct Fault {
    pub status: u16,
    /// Penpot error type: `validation`, `not-found`, `restriction`, `internal`.
    pub kind: &'static str,
    pub code: String,
    pub hint: String,
    pub extra: Vec<(&'static str, Transit)>,
}

pub type Outcome<T> = std::result::Result<T, Fault>;

impl Fault {
    pub fn new(status: u16, kind: &'static str, code: impl Into<String>, hint: impl Into<String>) -> Self {
        Self { status, kind, code: code.into(), hint: hint.into(), extra: Vec::new() }
    }

    pub fn validation(code: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(400, "validation", code, hint)
    }

    pub fn not_found(what: &str, id: Uuid) -> Self {
        let mut fault = Self::new(404, "not-found", "object-not-found", format!("{what} {id} was not found"));
        fault.extra.push(("id", Transit::Uuid(id)));
        fault
    }

    pub fn internal(hint: impl Into<String>) -> Self {
        Self::new(500, "internal", "unexpected", hint)
    }

    /// The method exists in Penpot but this server has no local equivalent.
    pub fn unsupported(method: &str) -> Self {
        let hint = format!("'{method}' is not available in Local Offline Studio");
        Self::new(501, "restriction", "method-not-supported-offline", hint)
    }

    pub fn with(mut self, key: &'static str, value: impl Into<Transit>) -> Self {
        self.extra.push((key, value.into()));
        self
    }

    pub fn body(&self) -> Transit {
        let mut body = Transit::map([
            ("type", Transit::kw(self.kind)),
            ("code", Transit::kw(self.code.as_str())),
            ("hint", Transit::str(self.hint.as_str())),
        ]);
        for (key, value) in &self.extra {
            body.set(key, value.clone());
        }
        body
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.hint, self.code)
    }
}

impl From<StudioError> for Fault {
    fn from(error: StudioError) -> Self {
        match error {
            StudioError::InvalidInput(text) => Self::validation("invalid-input", text),
            StudioError::Offline(text) => Self::validation("invalid-data", text),
            other => Self::internal(other.to_string()),
        }
    }
}

impl From<rusqlite::Error> for Fault {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(format!("local database error: {error}"))
    }
}

impl From<std::io::Error> for Fault {
    fn from(error: std::io::Error) -> Self {
        Self::internal(format!("local storage error: {error}"))
    }
}

impl From<Fault> for StudioError {
    fn from(fault: Fault) -> Self {
        Self::Offline(fault.to_string())
    }
}

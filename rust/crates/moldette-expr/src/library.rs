use moldette_core::SpecError;

/// A function on a text that the caller runs, with its literal arguments.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TextFunction {
    Trim,
    Lowercase,
    Uppercase,
    EmptyAsNone,
    Split {
        separator: char,
        index: usize,
    },
    Extract {
        pattern: String,
    },
    Replace {
        pattern: String,
        with: String,
    },
    /// Gives a [`Value::Bool`](moldette_core::Value::Bool).
    Matches {
        pattern: String,
    },
    /// Gives a [`Value::Timestamp`](moldette_core::Value::Timestamp).
    Timestamp {
        formats: Vec<String>,
        year: Option<i32>,
        offset: Option<String>,
        time_zone: Option<String>,
    },
}

/// Compiles the functions on texts of an expression.
pub trait Library {
    /// A function that [`Environment::call`](crate::Environment::call) runs.
    type Function;

    fn compile(&self, function: TextFunction) -> Result<Self::Function, SpecError>;
}

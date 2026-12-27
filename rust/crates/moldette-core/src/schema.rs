use std::fmt;

use crate::{SpecError, validate_field_names};

/// Types an output field can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Type {
    String,
    Int,
    Float,
    Bool,
    Timestamp,
    Ip,
}

/// The name of the type in a configuration, such as `string`.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::String => "string",
            Self::Int => "int",
            Self::Float => "float",
            Self::Bool => "bool",
            Self::Timestamp => "timestamp",
            Self::Ip => "ip",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    name: String,
    ty: Type,
    required: bool,
    deprecated: bool,
    list: bool,
    max_items: Option<usize>,
}

impl Field {
    /// The number of items a list field holds at most, unless set with
    /// [`Field::max_items`] (#150).
    pub const DEFAULT_MAX_ITEMS: usize = 1024;

    pub fn new(name: impl Into<String>, ty: Type) -> Self {
        Self {
            name: name.into(),
            ty,
            required: false,
            deprecated: false,
            list: false,
            max_items: None,
        }
    }

    /// Makes the field a list of values of its type. A list never holds
    /// lists.
    pub fn list(mut self) -> Self {
        self.list = true;
        self
    }

    /// The number of items a list field holds at most. The schema build fails
    /// for zero or a field that is not a list.
    pub fn max_items(mut self, max_items: usize) -> Self {
        self.max_items = Some(max_items);
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn deprecated(mut self) -> Self {
        self.deprecated = true;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn ty(&self) -> Type {
        self.ty
    }

    pub fn is_required(&self) -> bool {
        self.required
    }

    pub fn is_deprecated(&self) -> bool {
        self.deprecated
    }

    pub fn is_list(&self) -> bool {
        self.list
    }

    /// The number of items a list field holds at most, or `None` for a field
    /// that is not a list.
    pub fn item_limit(&self) -> Option<usize> {
        self.list
            .then(|| self.max_items.unwrap_or(Self::DEFAULT_MAX_ITEMS))
    }
}

/// A named, versioned set of output fields. Immutable once built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSchema {
    name: String,
    version: u32,
    fields: Vec<Field>,
}

impl OutputSchema {
    pub fn builder(name: impl Into<String>, version: u32) -> OutputSchemaBuilder {
        OutputSchemaBuilder {
            schema: Self {
                name: name.into(),
                version,
                fields: Vec::new(),
            },
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }
}

pub struct OutputSchemaBuilder {
    schema: OutputSchema,
}

impl OutputSchemaBuilder {
    pub fn field(mut self, field: Field) -> Self {
        self.schema.fields.push(field);
        self
    }

    /// Fails on an empty or repeated name, a name with `[` or `]`, which mark
    /// list items in reports (#150), and an invalid `max_items`.
    pub fn build(self) -> Result<OutputSchema, SpecError> {
        validate_field_names(self.schema.fields.iter().map(Field::name))?;
        for field in &self.schema.fields {
            if field.name.contains(['[', ']']) {
                return Err(SpecError::InvalidFieldName(field.name.clone()));
            }
            if let Some(max_items) = field.max_items
                && (max_items == 0 || !field.list)
            {
                return Err(SpecError::InvalidArgument {
                    name: "max_items".to_owned(),
                    value: max_items.to_string(),
                });
            }
        }
        Ok(self.schema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_fields_in_declared_order() {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("order_id", Type::String).required())
            .field(Field::new("amount", Type::Float))
            .build()
            .expect("valid schema");
        let names: Vec<_> = schema.fields().iter().map(Field::name).collect();
        assert_eq!(names, ["order_id", "amount"]);
        assert!(schema.field("order_id").is_some_and(Field::is_required));
    }

    #[test]
    fn rejects_duplicate_and_empty_names() {
        let duplicate = OutputSchema::builder("order", 1)
            .field(Field::new("id", Type::String))
            .field(Field::new("id", Type::Int))
            .build();
        assert_eq!(duplicate, Err(SpecError::DuplicateField("id".into())));

        let empty = OutputSchema::builder("order", 1)
            .field(Field::new("", Type::String))
            .build();
        assert_eq!(empty, Err(SpecError::EmptyFieldName));
    }

    #[test]
    fn list_fields_take_a_default_item_limit() {
        let schema = OutputSchema::builder("host", 1)
            .field(Field::new("addresses", Type::Ip).list())
            .field(Field::new("tags", Type::String).list().max_items(8))
            .field(Field::new("name", Type::String))
            .build()
            .expect("valid schema");
        let limits: Vec<_> = schema.fields().iter().map(Field::item_limit).collect();
        assert_eq!(limits, [Some(Field::DEFAULT_MAX_ITEMS), Some(8), None]);
    }

    #[test]
    fn rejects_item_marks_in_names_and_invalid_item_limits() {
        let build = |field: Field| OutputSchema::builder("host", 1).field(field).build();
        assert_eq!(
            build(Field::new("tags[0]", Type::String)),
            Err(SpecError::InvalidFieldName("tags[0]".into()))
        );
        for field in [
            Field::new("tags", Type::String).list().max_items(0),
            Field::new("tags", Type::String).max_items(8),
        ] {
            assert!(matches!(
                build(field),
                Err(SpecError::InvalidArgument { name, .. }) if name == "max_items"
            ));
        }
    }
}

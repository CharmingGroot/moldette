//! The code that connects rows to the mapper and resp layers. It holds no
//! decision about the files: those are in `main.rs`.

use std::error::Error;

use moldette::config::{Config, Registry, Severity};
use moldette::mapper::MapperSpec;
use moldette::resp::RespSpec;
use moldette::{FieldRecord, Response};

/// The mapper and resp of one configuration, checked and built once.
pub struct Mapping {
    mapper: MapperSpec,
    resp: RespSpec,
    reads: Vec<String>,
}

impl Mapping {
    /// Fails for a configuration with an error or without a `mapper` and a
    /// `resp` section, before any input is read.
    pub fn new(yaml: &str) -> Result<Self, Box<dyn Error>> {
        let config = Config::from_yaml(yaml)?;
        let report = config.check();
        let errors = report.diagnostics().iter();
        if let Some(error) = { errors }.find(|found| found.severity() == Severity::Error) {
            return Err(error.to_string().into());
        }
        let specs = config.build(&Registry::new())?;
        let (Some(mapper), Some(resp)) = (specs.mapper(), specs.resp()) else {
            return Err("the configuration needs a mapper and a resp section".into());
        };
        let mut reads: Vec<String> = Vec::new();
        for field in specs
            .lineage()
            .map(|lineage| lineage.fields())
            .unwrap_or_default()
        {
            for read in field.reads() {
                if !reads.iter().any(|name| name == read.field()) {
                    reads.push(read.field().to_owned());
                }
            }
        }
        Ok(Self {
            mapper: mapper.clone(),
            resp: resp.clone(),
            reads,
        })
    }

    /// The names of the source fields the rules read.
    pub fn reads(&self) -> &[String] {
        &self.reads
    }

    /// Ties the mapping to one input: `column` gives the position of the
    /// column that holds a source field in that input, if it has one.
    pub fn bind(&self, column: impl Fn(&str) -> Option<usize>) -> Binding<'_> {
        let (mut columns, mut missing) = (Vec::new(), Vec::new());
        for name in &self.reads {
            match column(name) {
                Some(position) => columns.push((name.as_str(), position)),
                None => missing.push(name.as_str()),
            }
        }
        Binding {
            mapping: self,
            columns,
            missing,
        }
    }
}

/// A mapping and where its source fields are in one input.
pub struct Binding<'m> {
    mapping: &'m Mapping,
    columns: Vec<(&'m str, usize)>,
    missing: Vec<&'m str>,
}

impl Binding<'_> {
    /// The source fields the rules read that the input has no column for.
    pub fn missing(&self) -> &[&str] {
        &self.missing
    }

    /// The response to one row. The record borrows the cells that `present`
    /// keeps; a cell it leaves out, or one the row is too short for, is a
    /// field without a value.
    pub fn respond<'a>(
        &'a self,
        row: &'a [String],
        present: impl Fn(&str) -> bool,
    ) -> Response<'a> {
        let mut record = FieldRecord::with_capacity(self.columns.len());
        for &(name, position) in &self.columns {
            if let Some(cell) = row.get(position).filter(|cell| present(cell)) {
                record.insert(name, cell.as_str());
            }
        }
        let Mapping { mapper, resp, .. } = self.mapping;
        resp.respond(mapper.map(&record))
    }
}

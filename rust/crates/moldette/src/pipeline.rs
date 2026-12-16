#[cfg(feature = "config")]
use std::fmt;

#[cfg(feature = "config")]
use moldette_config::Specs;
use moldette_core::{Context, Explain, FieldRecord, Malformed, Mapped, Response, StatusCounts};
use moldette_mapper::{MapScratch, MapperSpec};
use moldette_parser::{ParseScratch, ParserSpec};
use moldette_resp::RespSpec;

/// A parser, mapper and resp spec run in turn on each raw record. Immutable
/// once built; callers share it behind an `Arc` and replace that `Arc` to
/// apply new specs (#8).
#[derive(Debug, Clone)]
pub struct Pipeline {
    parser: ParserSpec,
    mapper: MapperSpec,
    resp: RespSpec,
}

impl Pipeline {
    /// Runs the given specs in turn. Cross-layer checks, such as the mapper
    /// and resp sharing one schema, belong to `moldette-config` and are not
    /// repeated here (#3).
    pub fn new(parser: ParserSpec, mapper: MapperSpec, resp: RespSpec) -> Self {
        Self {
            parser,
            mapper,
            resp,
        }
    }

    /// Copies the parser, mapper and resp specs of `specs`, which have passed
    /// the cross-layer checks of `Config::build`. Fails with every section of
    /// the three that is missing (#66).
    #[cfg(feature = "config")]
    pub fn from_specs(specs: &Specs) -> Result<Self, MissingSectionError> {
        match (specs.parser(), specs.mapper(), specs.resp()) {
            (Some(parser), Some(mapper), Some(resp)) => {
                Ok(Self::new(parser.clone(), mapper.clone(), resp.clone()))
            }
            (parser, mapper, resp) => Err(MissingSectionError {
                sections: [
                    ("parser", parser.is_none()),
                    ("mapper", mapper.is_none()),
                    ("resp", resp.is_none()),
                ]
                .into_iter()
                .filter_map(|(section, missing)| missing.then_some(section))
                .collect(),
            }),
        }
    }

    /// Parses, maps and responds to one raw record with an empty [`Context`].
    /// A record the parser cannot read gives [`Response::Malformed`].
    pub fn process<'a>(&'a self, raw: &'a str) -> Response<'a> {
        self.process_with(raw, &Context::default())
    }

    /// Processes one raw record like [`process`](Self::process) with what
    /// `context` tells about it.
    pub fn process_with<'a>(&'a self, raw: &'a str, context: &Context) -> Response<'a> {
        match self.parser.parse(raw) {
            Ok(record) => self.resp.respond(self.mapper.map_with(&record, context)),
            Err(malformed) => Response::Malformed(malformed),
        }
    }

    /// Processes each raw record in input order, as
    /// [`process_with`](Self::process_with) does, reusing one set of buffers
    /// for all of them (#223). The buffers are dropped with the iterator, also
    /// when processing a record panics.
    pub fn process_iter<'a, I>(
        &'a self,
        raws: I,
        context: &'a Context,
    ) -> impl Iterator<Item = Response<'a>> + 'a
    where
        I: IntoIterator<Item = &'a str>,
        I::IntoIter: 'a,
    {
        let mut workspace = self.workspace();
        raws.into_iter().map(
            move |raw| match self.parse_map(raw, context, &mut workspace) {
                Ok(mapped) => self.resp.respond(mapped),
                Err(malformed) => Response::Malformed(malformed),
            },
        )
    }

    /// Processes each raw record in input order, as [`process`](Self::process)
    /// does, and counts the responses per status, malformed records included.
    pub fn process_batch<'a, I>(&'a self, raws: I) -> (Vec<Response<'a>>, StatusCounts)
    where
        I: IntoIterator<Item = &'a str>,
    {
        self.process_batch_with(raws, &Context::default())
    }

    /// Processes a batch like [`process_batch`](Self::process_batch) with one
    /// `context` for every record.
    pub fn process_batch_with<'a, I>(
        &'a self,
        raws: I,
        context: &Context,
    ) -> (Vec<Response<'a>>, StatusCounts)
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut malformed: Vec<(usize, Malformed)> = Vec::new();
        let mut workspace = self.workspace();
        let mapped = raws.into_iter().enumerate().filter_map(|(index, raw)| {
            match self.parse_map(raw, context, &mut workspace) {
                Ok(mapped) => Some(mapped),
                Err(reason) => {
                    malformed.push((index, reason));
                    None
                }
            }
        });
        let (responded, _) = self.resp.respond_batch(mapped);
        let mut responses = Vec::with_capacity(responded.len() + malformed.len());
        let mut responded = responded.into_iter();
        for (index, reason) in malformed {
            responses.extend(responded.by_ref().take(index - responses.len()));
            responses.push(Response::Malformed(reason));
        }
        responses.extend(responded);
        let counts = responses.iter().collect();
        (responses, counts)
    }

    /// Processes one raw record as [`process`](Self::process) does and
    /// records how the mapper filled each field (#39). The record is `None`
    /// for a malformed record, which never reaches the mapper.
    pub fn explain<'a>(&'a self, raw: &'a str) -> (Response<'a>, Option<Explain<'a>>) {
        self.explain_with(raw, &Context::default())
    }

    /// Explains one raw record like [`explain`](Self::explain) with what
    /// `context` tells about it.
    pub fn explain_with<'a>(
        &'a self,
        raw: &'a str,
        context: &Context,
    ) -> (Response<'a>, Option<Explain<'a>>) {
        match self.parser.parse(raw) {
            Ok(record) => {
                let (mapped, explain) = self.mapper.explain_with(&record, context);
                (self.resp.respond(mapped), Some(explain))
            }
            Err(malformed) => (Response::Malformed(malformed), None),
        }
    }

    /// The fields of one raw record that the configuration neither reads nor
    /// ignores, as [`ParserSpec::unknown_fields`] gives them (#252).
    pub fn unknown_fields(&self, raw: &str) -> Vec<String> {
        self.parser.unknown_fields(raw)
    }

    /// Whether the first record of an input is a header, which goes to
    /// [`check_header`](Self::check_header) instead of a processing method
    /// (#125).
    pub fn has_header(&self) -> bool {
        self.parser.has_header()
    }

    /// Checks a header as [`ParserSpec::check_header`] does.
    pub fn check_header(&self, raw: &str) -> Result<Vec<String>, Malformed> {
        self.parser.check_header(raw)
    }

    fn workspace<'a>(&self) -> Workspace<'a> {
        Workspace {
            record: FieldRecord::new(),
            parse: self.parser.scratch(),
            map: self.mapper.scratch(),
        }
    }

    fn parse_map<'a>(
        &'a self,
        raw: &'a str,
        context: &Context,
        workspace: &mut Workspace<'a>,
    ) -> Result<Mapped<'a>, Malformed> {
        self.parser
            .parse_into(raw, &mut workspace.record, &mut workspace.parse)?;
        Ok(self
            .mapper
            .map_with_scratch(&workspace.record, context, &mut workspace.map))
    }
}

/// The buffers one run of records reuses (#223).
struct Workspace<'a> {
    record: FieldRecord<'a>,
    parse: ParseScratch,
    map: MapScratch,
}

/// The configuration sections that [`Pipeline::from_specs`] needs and the
/// specs lack, named by their configuration keys.
#[cfg(feature = "config")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingSectionError {
    sections: Vec<&'static str>,
}

#[cfg(feature = "config")]
impl MissingSectionError {
    pub fn sections(&self) -> &[&'static str] {
        &self.sections
    }
}

#[cfg(feature = "config")]
impl fmt::Display for MissingSectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "configuration has no {} section",
            self.sections.join(", ")
        )
    }
}

#[cfg(feature = "config")]
impl std::error::Error for MissingSectionError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_types_are_send_and_sync() {
        assert_send_sync::<Pipeline>();
        #[cfg(feature = "config")]
        assert_send_sync::<MissingSectionError>();
    }
}

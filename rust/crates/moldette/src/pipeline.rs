#[cfg(feature = "config")]
use std::fmt;

#[cfg(feature = "config")]
use moldette_config::Specs;
use moldette_core::{Context, Explain, FieldRecord, Malformed, Response, StatusCounts};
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

    /// Buffers that [`process_in`](Self::process_in) reuses from one record to
    /// the next, one per thread. A workspace belongs to the pipeline that made
    /// it; one left by a panic is dropped, not reused (#223).
    pub fn workspace(&self) -> Workspace {
        Workspace {
            record: FieldRecord::new(),
            parse: self.parser.scratch(),
            map: self.mapper.scratch(),
        }
    }

    /// Processes one raw record like [`process_with`](Self::process_with),
    /// reusing the buffers of `workspace` (#223).
    pub fn process_in<'a>(
        &'a self,
        raw: &'a str,
        context: &Context,
        workspace: &mut Workspace,
    ) -> Response<'a> {
        let mut record = std::mem::take(&mut workspace.record).recycle();
        let response = match self
            .parser
            .parse_into(raw, &mut record, &mut workspace.parse)
        {
            Ok(()) => self.resp.respond(self.mapper.map_scratch(
                &record,
                context,
                &mut workspace.map,
            )),
            Err(malformed) => Response::Malformed(malformed),
        };
        workspace.record = record.recycle();
        response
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
        let mut record = FieldRecord::new();
        let mut parse = self.parser.scratch();
        let mut map = self.mapper.scratch();
        let mapped = raws.into_iter().enumerate().filter_map(|(index, raw)| {
            match self.parser.parse_into(raw, &mut record, &mut parse) {
                Ok(()) => Some(self.mapper.map_scratch(&record, context, &mut map)),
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

/// Buffers reused by [`Pipeline::process_in`]; see [`Pipeline::workspace`].
#[derive(Debug, Clone, Default)]
pub struct Workspace {
    record: FieldRecord<'static>,
    parse: ParseScratch,
    map: MapScratch,
}

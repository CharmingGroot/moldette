use crate::op::DeclaredOp;

/// The methods that add an op, for a type with a method `push` that takes a
/// declared op.
macro_rules! op_methods {
    () => {
        /// Removes leading and trailing whitespace.
        pub fn trim(self) -> Self {
            self.push($crate::op::DeclaredOp::Trim)
        }

        /// Splits the text on `separator` and keeps the part at the zero-based
        /// `index`.
        pub fn split(self, separator: char, index: usize) -> Self {
            self.push($crate::op::DeclaredOp::Split { separator, index })
        }

        /// Splits the text on `separator` into the items of a list field; the ops
        /// after it run on each item (#150). The build fails for a field that is
        /// not a list and for a rule with a second `split_all`.
        pub fn split_all(self, separator: char) -> Self {
            self.push($crate::op::DeclaredOp::SplitAll(separator))
        }

        /// Keeps the text matched by the capture group of `pattern`. The build
        /// fails unless `pattern` is a valid regular expression with exactly one
        /// capture group.
        pub fn extract(self, pattern: impl Into<String>) -> Self {
            self.push($crate::op::DeclaredOp::Extract(pattern.into()))
        }

        /// Replaces each match of `pattern`, from the left and without overlap,
        /// with `with`, where `${1}` or `${name}` is the text of a capture group
        /// (empty when the group took no part in the match) and `$$` is `$`. A
        /// text without a match is kept. The build fails on an invalid pattern,
        /// on a pattern that can match the empty text, and on any other `$` in
        /// `with` or a reference to a group the pattern does not have (#209).
        pub fn replace(self, pattern: impl Into<String>, with: impl Into<String>) -> Self {
            self.push($crate::op::DeclaredOp::Replace {
                pattern: pattern.into(),
                with: with.into(),
            })
        }

        /// Writes the text in lowercase with the full case mappings of Unicode
        /// 16.0.0, such as `ẞ` to `ß`, without language-specific mappings; a
        /// capital sigma at the end of a word becomes `ς` (#209).
        pub fn lowercase(self) -> Self {
            self.push($crate::op::DeclaredOp::Lowercase)
        }

        /// Writes the text in uppercase with the full case mappings of Unicode
        /// 16.0.0, such as `ß` to `SS`, without language-specific mappings
        /// (#209).
        pub fn uppercase(self) -> Self {
            self.push($crate::op::DeclaredOp::Uppercase)
        }

        /// Replaces the text with its value in `table`. The first entry wins when
        /// a key repeats. A text not in the table yields no value.
        pub fn lookup(
            self,
            table: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
        ) -> Self {
            self.lookup_with(table, $crate::Unmatched::Absent)
        }

        /// Like [`lookup`](Self::lookup), writing `unmatched` for a text not in
        /// the table.
        pub fn lookup_with(
            self,
            table: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
            unmatched: $crate::Unmatched,
        ) -> Self {
            let table = table
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
            self.push($crate::op::DeclaredOp::Lookup { table, unmatched })
        }

        /// Replaces the text with the value of the first `(pattern, value)` rule
        /// whose pattern matches anywhere in it. A text no pattern matches yields
        /// no value. The build fails when `rules` is empty or a pattern is not
        /// valid.
        pub fn classify(
            self,
            rules: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
        ) -> Self {
            self.push($crate::op_methods::classify(rules, None))
        }

        /// Like [`classify`](Self::classify), writing `default` for a text no
        /// pattern matches (#151).
        pub fn classify_with(
            self,
            rules: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
            default: impl Into<String>,
        ) -> Self {
            self.push($crate::op_methods::classify(rules, Some(default.into())))
        }

        /// Reads the text with the first of `formats` that matches it and writes
        /// it as RFC 3339. Formats use the version 2 format description syntax of
        /// the `time` crate; a format without an offset reads the text as UTC, and
        /// one without a time of day reads the start of the day. The build fails
        /// when `formats` is empty or a format is not valid.
        pub fn timestamp(self, formats: impl IntoIterator<Item = impl Into<String>>) -> Self {
            self.timestamp_with(formats, $crate::TimestampDefaults::new())
        }

        /// Like [`timestamp`](Self::timestamp), taking the year and the offset
        /// or time zone a format does not read from `defaults` (#95, #208).
        pub fn timestamp_with(
            self,
            formats: impl IntoIterator<Item = impl Into<String>>,
            defaults: $crate::TimestampDefaults,
        ) -> Self {
            let formats = formats.into_iter().map(Into::into).collect();
            self.push($crate::op::DeclaredOp::Timestamp { formats, defaults })
        }

        /// Treats an empty text as absent.
        pub fn empty_as_none(self) -> Self {
            self.push($crate::op::DeclaredOp::EmptyAsNone)
        }

        /// Applies a caller-defined op, which may be an `Arc<dyn Op>`. Each call
        /// wraps `op` in a new `Arc`, so rules with custom ops are equal only when
        /// one is a clone of the other.
        pub fn via(self, op: impl $crate::Op + 'static) -> Self {
            self.push($crate::op::DeclaredOp::Custom($crate::op::CustomOp::new(
                op,
            )))
        }
    };
}

pub(crate) fn classify(
    rules: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    default: Option<String>,
) -> DeclaredOp {
    DeclaredOp::Classify {
        rules: rules
            .into_iter()
            .map(|(pattern, value)| (pattern.into(), value.into()))
            .collect(),
        default,
    }
}

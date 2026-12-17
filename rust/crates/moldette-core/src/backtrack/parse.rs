use regex_syntax::ParserBuilder;
use regex_syntax::ast::{Ast, RepetitionKind, RepetitionRange, parse::Parser as AstParser};
use regex_syntax::hir::{Class, HirKind, Look};

use crate::PatternErrorKind;

const MAX_DEPTH: usize = 251;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Node {
    Empty,
    Set(Vec<(char, char)>),
    Look(Look),
    Concat(Vec<Node>),
    Alternation(Vec<Node>),
    Group(usize, Box<Node>),
    Atomic(Box<Node>),
    Repeat(Repeat),
    Around {
        is_behind: bool,
        is_negative: bool,
        node: Box<Node>,
    },
    Backreference {
        group: usize,
        ignores_case: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Repeat {
    pub(super) min: u32,
    pub(super) max: Option<u32>,
    pub(super) is_greedy: bool,
    pub(super) node: Box<Node>,
}

#[derive(Debug)]
pub(super) struct Parsed {
    pub(super) node: Node,
    pub(super) names: Vec<Option<String>>,
}

#[derive(Clone, Copy)]
struct Flags {
    ignores_case: bool,
    is_multi_line: bool,
    matches_new_line: bool,
    swaps_greed: bool,
    is_unicode: bool,
    ignores_whitespace: bool,
    is_crlf: bool,
}

enum Reference {
    Number(usize),
    Name(String),
}

struct Parser<'p> {
    pattern: &'p str,
    at: usize,
    flags: Flags,
    names: Vec<Option<String>>,
    references: Vec<Reference>,
    depth: usize,
}

type Result<T> = std::result::Result<T, PatternErrorKind>;

const SYNTAX: PatternErrorKind = PatternErrorKind::Syntax;

/// Parses the syntax of the `regex` crate with look-around, backreferences,
/// atomic groups and possessive repetitions added to it. Sets, escapes and
/// assertions are read by `regex-syntax`, so they mean the same in both.
pub(super) fn parse(pattern: &str) -> Result<Parsed> {
    let mut parser = Parser {
        pattern,
        at: 0,
        flags: Flags {
            ignores_case: false,
            is_multi_line: false,
            matches_new_line: false,
            swaps_greed: false,
            is_unicode: true,
            ignores_whitespace: false,
            is_crlf: false,
        },
        names: vec![None],
        references: Vec::new(),
        depth: 0,
    };
    let mut node = parser.alternation()?;
    if parser.at < pattern.len() {
        return Err(SYNTAX);
    }
    let groups = parser
        .references
        .iter()
        .map(|reference| match reference {
            Reference::Number(group) => {
                Some(*group).filter(|group| (1..parser.names.len()).contains(group))
            }
            Reference::Name(name) => parser
                .names
                .iter()
                .position(|group| group.as_deref() == Some(name)),
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(SYNTAX)?;
    resolve(&mut node, &groups);
    Ok(Parsed {
        node,
        names: parser.names,
    })
}

/// Replaces the number of each reference by the number of its group.
fn resolve(node: &mut Node, groups: &[usize]) {
    match node {
        Node::Backreference { group, .. } => *group = groups.get(*group).copied().unwrap_or(0),
        Node::Concat(nodes) | Node::Alternation(nodes) => {
            nodes.iter_mut().for_each(|node| resolve(node, groups));
        }
        Node::Group(_, node)
        | Node::Atomic(node)
        | Node::Repeat(Repeat { node, .. })
        | Node::Around { node, .. } => resolve(node, groups),
        Node::Empty | Node::Set(_) | Node::Look(_) => {}
    }
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        self.pattern.get(self.at..).unwrap_or("")
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat(&mut self, prefix: &str) -> bool {
        let found = self.rest().starts_with(prefix);
        if found {
            self.at += prefix.len();
        }
        found
    }

    fn skip_whitespace(&mut self) {
        if !self.flags.ignores_whitespace {
            return;
        }
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.at += c.len_utf8();
            } else if c == '#' {
                self.at += self.rest().find('\n').unwrap_or(self.rest().len());
            } else {
                break;
            }
        }
    }

    fn alternation(&mut self) -> Result<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(SYNTAX);
        }
        let flags = self.flags;
        let mut branches = vec![self.concat()?];
        while self.eat("|") {
            branches.push(self.concat()?);
        }
        self.flags = flags;
        self.depth -= 1;
        Ok(match branches.len() {
            1 => branches.remove(0),
            _ => Node::Alternation(branches),
        })
    }

    fn concat(&mut self) -> Result<Node> {
        let mut nodes = Vec::new();
        loop {
            self.skip_whitespace();
            match self.peek() {
                None | Some('|' | ')') => break,
                Some('*' | '+' | '?' | '{') => return Err(SYNTAX),
                Some('(') if self.set_flags()? => continue,
                Some(_) => {}
            }
            let atom = self.atom()?;
            nodes.push(self.repeated(atom)?);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.remove(0),
            _ => Node::Concat(nodes),
        })
    }

    fn repeated(&mut self, node: Node) -> Result<Node> {
        self.skip_whitespace();
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => self.counts()?,
            _ => return Ok(node),
        };
        if self.peek() != Some('}') {
            self.at += 1;
        } else {
            self.eat("}");
        }
        let is_lazy = self.eat("?");
        let is_possessive = !is_lazy && self.eat("+");
        let node = Node::Repeat(Repeat {
            min,
            max,
            is_greedy: is_possessive || is_lazy == self.flags.swaps_greed,
            node: Box::new(node),
        });
        self.skip_whitespace();
        if let Some('*' | '+' | '?' | '{') = self.peek() {
            return Err(PatternErrorKind::NestedRepetition);
        }
        Ok(if is_possessive {
            Node::Atomic(Box::new(node))
        } else {
            node
        })
    }

    /// Reads `{n}`, `{n,}` or `{n,m}` up to its closing brace.
    fn counts(&mut self) -> Result<(u32, Option<u32>)> {
        let close = self.rest().find('}').ok_or(SYNTAX)?;
        let counts = format!("a{}", self.rest().get(..=close).ok_or(SYNTAX)?);
        let Ok(Ast::Repetition(ref repetition)) = AstParser::new().parse(&counts) else {
            return Err(SYNTAX);
        };
        self.at += close;
        match &repetition.op.kind {
            RepetitionKind::Range(RepetitionRange::Exactly(n)) => Ok((*n, Some(*n))),
            RepetitionKind::Range(RepetitionRange::AtLeast(n)) => Ok((*n, None)),
            RepetitionKind::Range(RepetitionRange::Bounded(n, m)) => Ok((*n, Some(*m))),
            _ => Err(SYNTAX),
        }
    }

    /// Reads a group that only sets flags, such as `(?i)`.
    fn set_flags(&mut self) -> Result<bool> {
        let Some(flags) = self.rest().strip_prefix("(?") else {
            return Ok(false);
        };
        let Some(end) = flags.find([')', ':', '<', '=', '!', '>', 'P']) else {
            return Err(SYNTAX);
        };
        if !flags.get(end..).is_some_and(|rest| rest.starts_with(')')) {
            return Ok(false);
        }
        let flags = flags.get(..end).ok_or(SYNTAX)?.to_owned();
        self.flags = self.changed_flags(&flags)?;
        self.at += flags.len() + 3;
        Ok(true)
    }

    fn changed_flags(&self, text: &str) -> Result<Flags> {
        AstParser::new()
            .parse(&format!("(?{text})"))
            .map_err(|_| SYNTAX)?;
        let mut flags = self.flags;
        let mut value = true;
        for c in text.chars() {
            match c {
                '-' => value = false,
                'i' => flags.ignores_case = value,
                'm' => flags.is_multi_line = value,
                's' => flags.matches_new_line = value,
                'U' => flags.swaps_greed = value,
                'u' => flags.is_unicode = value,
                'x' => flags.ignores_whitespace = value,
                'R' => flags.is_crlf = value,
                _ => return Err(SYNTAX),
            }
        }
        Ok(flags)
    }

    fn atom(&mut self) -> Result<Node> {
        match self.peek() {
            Some('(') => self.group(),
            Some('[') => {
                let end = self.class_end()?;
                self.parsed_atom(end)
            }
            Some('\\') => self.escape(),
            Some(c) => self.parsed_atom(self.at + c.len_utf8()),
            None => Err(SYNTAX),
        }
    }

    fn group(&mut self) -> Result<Node> {
        let flags = self.flags;
        self.eat("(");
        let around = |is_behind, is_negative| {
            move |node| Node::Around {
                is_behind,
                is_negative,
                node,
            }
        };
        let node = if self.eat("?=") {
            self.group_body(around(false, false))
        } else if self.eat("?!") {
            self.group_body(around(false, true))
        } else if self.eat("?<=") {
            self.group_body(around(true, false))
        } else if self.eat("?<!") {
            self.group_body(around(true, true))
        } else if self.eat("?>") {
            self.group_body(Node::Atomic)
        } else if self.eat("?P<") || self.eat("?<") {
            let end = self.rest().find('>').ok_or(SYNTAX)?;
            let name = self.rest().get(..end).ok_or(SYNTAX)?.to_owned();
            AstParser::new()
                .parse(&format!("(?P<{name}>)"))
                .map_err(|_| SYNTAX)?;
            if self.names.contains(&Some(name.clone())) {
                return Err(SYNTAX);
            }
            self.at += end + 1;
            self.capture(Some(name))
        } else if self.eat("?") {
            let end = self.rest().find(':').ok_or(SYNTAX)?;
            if end > 0 {
                let text = self.rest().get(..end).ok_or(SYNTAX)?.to_owned();
                self.flags = self.changed_flags(&text)?;
            }
            self.at += end + 1;
            self.group_body(|node| *node)
        } else {
            self.capture(None)
        };
        self.flags = flags;
        node
    }

    fn capture(&mut self, name: Option<String>) -> Result<Node> {
        let group = self.names.len();
        self.names.push(name);
        self.group_body(|node| Node::Group(group, node))
    }

    fn group_body(&mut self, wrap: impl FnOnce(Box<Node>) -> Node) -> Result<Node> {
        let node = self.alternation()?;
        if !self.eat(")") {
            return Err(SYNTAX);
        }
        Ok(wrap(Box::new(node)))
    }

    fn escape(&mut self) -> Result<Node> {
        let escaped = self.rest().get(1..).ok_or(SYNTAX)?;
        let c = escaped.chars().next().ok_or(SYNTAX)?;
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let after = escaped.get(c.len_utf8()..).unwrap_or("");
        let (reference, length) = match c {
            '1'..='9' => {
                let length = digits(escaped);
                (Reference::Number(number(escaped, length)?), 1 + length)
            }
            'g' if digits(after) > 0 => {
                let length = digits(after);
                (Reference::Number(number(after, length)?), 2 + length)
            }
            'k' => {
                let close = match after.chars().next() {
                    Some('<') => '>',
                    Some('\'') => '\'',
                    Some('{') => '}',
                    _ => return Err(SYNTAX),
                };
                let name = after.get(1..).and_then(|name| name.split_once(close));
                let (name, _) = name.ok_or(SYNTAX)?;
                (Reference::Name(name.to_owned()), name.len() + 4)
            }
            _ => {
                let length = match (c, after.strip_prefix('{')) {
                    ('p' | 'P' | 'x' | 'u' | 'U', Some(braced)) => braced.find('}').map(|i| i + 2),
                    ('b', Some(braced)) => ["start}", "end}", "start-half}", "end-half}"]
                        .iter()
                        .find(|name| braced.starts_with(**name))
                        .map(|name| name.len() + 1),
                    ('p' | 'P', None) => after.chars().next().map(char::len_utf8),
                    ('x', None) => Some(2),
                    ('u', None) => Some(4),
                    ('U', None) => Some(8),
                    _ => Some(0),
                };
                let length = length.unwrap_or(0);
                return self.parsed_atom(self.at + 1 + c.len_utf8() + length);
            }
        };
        self.at += length;
        self.references.push(reference);
        Ok(Node::Backreference {
            group: self.references.len() - 1,
            ignores_case: self.flags.ignores_case,
        })
    }

    /// The end of the bracketed class at the current position, which may nest
    /// other classes.
    fn class_end(&self) -> Result<usize> {
        let mut depth = 0;
        let mut chars = self.rest().char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            match c {
                '[' => {
                    depth += 1;
                    chars.next_if(|(_, c)| *c == '^');
                    let mut dashes = 0;
                    while chars.next_if(|(_, c)| *c == '-').is_some() {
                        dashes += 1;
                    }
                    if dashes == 0 {
                        chars.next_if(|(_, c)| *c == ']');
                    }
                }
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(self.at + i + 1);
                    }
                }
                '-' if chars.next_if(|(_, c)| *c == '-').is_some() => {}
                '#' if self.flags.ignores_whitespace => {
                    while chars.next_if(|(_, c)| *c != '\n').is_some() {}
                }
                _ => {
                    if c == '\\' {
                        chars.next();
                    }
                    let mut range = chars.clone();
                    if range.next_if(|(_, c)| *c == '-').is_some()
                        && let Some((_, end)) = range.next_if(|(_, c)| !matches!(c, ']' | '-'))
                    {
                        if end == '\\' {
                            range.next();
                        }
                        chars = range;
                    }
                }
            }
        }
        Err(SYNTAX)
    }

    /// Reads the pattern up to `end`, one set, literal or assertion, with
    /// `regex-syntax`.
    fn parsed_atom(&mut self, end: usize) -> Result<Node> {
        let atom = self.pattern.get(self.at..end).ok_or(SYNTAX)?;
        let Flags {
            ignores_case,
            is_multi_line,
            matches_new_line,
            swaps_greed: _,
            is_unicode,
            ignores_whitespace,
            is_crlf,
        } = self.flags;
        let hir = ParserBuilder::new()
            .case_insensitive(ignores_case)
            .multi_line(is_multi_line)
            .dot_matches_new_line(matches_new_line)
            .unicode(is_unicode)
            .ignore_whitespace(ignores_whitespace)
            .crlf(is_crlf)
            .build()
            .parse(atom)
            .map_err(|_| SYNTAX)?;
        self.at = end;
        Ok(match hir.kind() {
            HirKind::Literal(literal) => {
                let text = std::str::from_utf8(&literal.0).map_err(|_| SYNTAX)?;
                Node::Set(text.chars().map(|c| (c, c)).collect())
            }
            HirKind::Class(Class::Unicode(class)) => {
                Node::Set(class.iter().map(|r| (r.start(), r.end())).collect())
            }
            HirKind::Class(Class::Bytes(class)) => Node::Set(
                class
                    .iter()
                    .map(|r| (char::from(r.start()), char::from(r.end())))
                    .collect(),
            ),
            HirKind::Look(look) => Node::Look(*look),
            _ => return Err(SYNTAX),
        })
    }
}

fn number(text: &str, length: usize) -> Result<usize> {
    text.get(..length)
        .and_then(|digits| digits.parse().ok())
        .ok_or(SYNTAX)
}

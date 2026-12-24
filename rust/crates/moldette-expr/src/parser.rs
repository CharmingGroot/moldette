use moldette_core::{ExpressionError, ExpressionErrorKind};

use crate::lexer::{Token, syntax, tokens};

const MAX_BYTES: usize = 65_536;
const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 1_000;

const RESERVED: [&str; 13] = [
    "and", "between", "case", "false", "if", "in", "is", "let", "like", "not", "null", "or", "true",
];

/// A part of an expression with its place in the text and its depth.
#[derive(Debug)]
pub(crate) struct Syntax {
    pub(crate) kind: SyntaxKind,
    pub(crate) offset: usize,
    depth: usize,
}

#[derive(Debug)]
pub(crate) enum SyntaxKind {
    Literal(Literal),
    Field(String),
    Not(Box<Syntax>),
    Negate(Box<Syntax>),
    Binary {
        operator: Operator,
        left: Box<Syntax>,
        right: Box<Syntax>,
    },
    /// Conditions joined by `&&`, or by `||`, with the place of the operator
    /// before each but the first.
    Chain {
        operator: Operator,
        first: Box<Syntax>,
        rest: Vec<(usize, Syntax)>,
    },
    In(Box<Syntax>, Vec<(usize, Literal)>),
    Call {
        name: String,
        arguments: Vec<Syntax>,
        named: Vec<Named>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Literal {
    Text(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

#[derive(Debug)]
pub(crate) struct Named {
    pub(crate) name: String,
    pub(crate) value: NamedValue,
    pub(crate) offset: usize,
}

#[derive(Debug)]
pub(crate) enum NamedValue {
    Literal(Literal),
    List(Vec<Literal>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Operator {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Coalesce,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

/// The precedence of the comparisons and `in`, which do not chain.
const RELATION: u8 = 3;

impl Operator {
    fn of(symbol: &str) -> Option<Self> {
        Some(match symbol {
            "||" => Self::Or,
            "&&" => Self::And,
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            "<=" => Self::LessOrEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterOrEqual,
            "??" => Self::Coalesce,
            "+" => Self::Add,
            "-" => Self::Subtract,
            "*" => Self::Multiply,
            "/" => Self::Divide,
            "%" => Self::Remainder,
            _ => return None,
        })
    }

    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Or => "||",
            Self::And => "&&",
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
            Self::Coalesce => "??",
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Remainder => "%",
        }
    }

    fn precedence(self) -> u8 {
        match self {
            Self::Or => 1,
            Self::And => 2,
            Self::Equal
            | Self::NotEqual
            | Self::Less
            | Self::LessOrEqual
            | Self::Greater
            | Self::GreaterOrEqual => RELATION,
            Self::Coalesce => 4,
            Self::Add | Self::Subtract => 5,
            Self::Multiply | Self::Divide | Self::Remainder => 6,
        }
    }
}

/// An operator between two operands.
#[derive(Clone, Copy)]
enum Infix {
    Operator(Operator),
    In,
}

impl Infix {
    fn precedence(self) -> u8 {
        match self {
            Self::Operator(operator) => operator.precedence(),
            Self::In => RELATION,
        }
    }
}

pub(crate) fn parse(text: &str) -> Result<Syntax, ExpressionError> {
    if text.len() > MAX_BYTES {
        return Err(limit("the expression is longer than 65,536 bytes", 0));
    }
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        end: text.len(),
        open: 0,
        nodes: 0,
    };
    let root = parser.binary(1)?;
    if parser.at < parser.tokens.len() {
        return Err(parser.unexpected("expected an operator"));
    }
    Ok(root)
}

fn limit(message: &str, offset: usize) -> ExpressionError {
    ExpressionError::new(ExpressionErrorKind::Limit, message, offset)
}

fn too_deep(offset: usize) -> ExpressionError {
    limit("the expression is deeper than 64 levels", offset)
}

struct Parser {
    tokens: Vec<(usize, Token)>,
    at: usize,
    end: usize,
    /// The parentheses, calls and prefix operators around the current token,
    /// which bound the recursion.
    open: usize,
    nodes: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|(_, token)| token)
    }

    fn offset(&self) -> usize {
        self.tokens.get(self.at).map_or(self.end, |(at, _)| *at)
    }

    fn is(&self, symbol: &str) -> bool {
        matches!(self.peek(), Some(Token::Symbol(found)) if *found == symbol)
    }

    fn take(&mut self, symbol: &str) -> bool {
        let is = self.is(symbol);
        self.at += usize::from(is);
        is
    }

    fn require(&mut self, symbol: &str) -> Result<(), ExpressionError> {
        if self.take(symbol) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("expected `{symbol}`")))
        }
    }

    fn unexpected(&self, expected: &str) -> ExpressionError {
        let hint = match self.peek() {
            Some(Token::Symbol("=")) => "; write `==` to compare",
            Some(Token::Symbol("&" | "|")) => "; write `&&` for and, and `||` for or",
            Some(Token::Name(name)) => match name.as_str() {
                "and" => "; write `&&`",
                "or" => "; write `||`",
                _ => "",
            },
            _ => "",
        };
        syntax(format!("{expected}{hint}"), self.offset())
    }

    fn count(&mut self, offset: usize) -> Result<(), ExpressionError> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(limit("the expression has more than 1,000 nodes", offset));
        }
        Ok(())
    }

    fn node(
        &mut self,
        kind: SyntaxKind,
        offset: usize,
        below: usize,
    ) -> Result<Syntax, ExpressionError> {
        self.count(offset)?;
        let depth = below + 1;
        if depth > MAX_DEPTH {
            return Err(too_deep(offset));
        }
        Ok(Syntax {
            kind,
            offset,
            depth,
        })
    }

    /// Runs `parse` inside a parenthesis, a call or a prefix operator.
    fn within<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, ExpressionError>,
    ) -> Result<T, ExpressionError> {
        self.open += 1;
        if self.open > MAX_DEPTH {
            return Err(too_deep(self.offset()));
        }
        let parsed = parse(self)?;
        self.open -= 1;
        Ok(parsed)
    }

    fn infix(&self) -> Option<Infix> {
        match self.peek()? {
            Token::Symbol(symbol) => Operator::of(symbol).map(Infix::Operator),
            Token::Name(name) if name == "in" => Some(Infix::In),
            _ => None,
        }
    }

    /// An expression of operators that bind as `lowest` or tighter.
    fn binary(&mut self, lowest: u8) -> Result<Syntax, ExpressionError> {
        let mut left = self.unary()?;
        let mut chain = None;
        while let Some(infix) = self.infix().filter(|infix| infix.precedence() >= lowest) {
            let offset = self.offset();
            self.at += 1;
            left = match infix {
                Infix::Operator(operator) => {
                    let right = self.binary(operator.precedence() + 1)?;
                    let continues = chain == Some(operator);
                    chain = matches!(operator, Operator::And | Operator::Or).then_some(operator);
                    self.join(operator, offset, left, right, chain.is_some(), continues)?
                }
                Infix::In => {
                    let list = self.list()?;
                    let below = left.depth;
                    self.node(SyntaxKind::In(Box::new(left), list), offset, below)?
                }
            };
            let next = self.infix().map(Infix::precedence);
            if infix.precedence() == RELATION && next >= Some(RELATION) {
                let message = if next == Some(RELATION) {
                    "comparisons do not chain; join them with `&&`"
                } else {
                    "a comparison needs parentheses here"
                };
                return Err(syntax(message, self.offset()));
            }
        }
        Ok(left)
    }

    /// The operator at `offset` between `left` and `right`. With `continues`,
    /// `left` is a chain of the operator, which `right` makes longer.
    fn join(
        &mut self,
        operator: Operator,
        offset: usize,
        left: Syntax,
        right: Syntax,
        chains: bool,
        continues: bool,
    ) -> Result<Syntax, ExpressionError> {
        let (kind, below) = match left.kind {
            SyntaxKind::Chain {
                first, mut rest, ..
            } if continues => {
                let below = right.depth.max(left.depth - 1);
                rest.push((offset, right));
                let kind = SyntaxKind::Chain {
                    operator,
                    first,
                    rest,
                };
                (kind, below)
            }
            _ => {
                let below = left.depth.max(right.depth);
                let left = Box::new(left);
                let kind = if chains {
                    SyntaxKind::Chain {
                        operator,
                        first: left,
                        rest: vec![(offset, right)],
                    }
                } else {
                    SyntaxKind::Binary {
                        operator,
                        left,
                        right: Box::new(right),
                    }
                };
                (kind, below)
            }
        };
        self.node(kind, offset, below)
    }

    fn list(&mut self) -> Result<Vec<(usize, Literal)>, ExpressionError> {
        self.require("[")?;
        let mut items = Vec::new();
        loop {
            let offset = self.offset();
            let Some(item) = self.literal()? else {
                return Err(self.unexpected("a list holds one or more literals"));
            };
            self.count(offset)?;
            items.push((offset, item));
            if !self.take(",") {
                break;
            }
        }
        self.require("]")?;
        Ok(items)
    }

    /// A literal with the `-` of a number, when there is one here.
    fn literal(&mut self) -> Result<Option<Literal>, ExpressionError> {
        let offset = self.offset();
        let is_negative = self.is("-")
            && matches!(self.tokens.get(self.at + 1), Some((_, token)) if token.is_number());
        let token = self.tokens.get(self.at + usize::from(is_negative));
        let literal = match token.map(|(_, token)| token) {
            Some(Token::Text(text)) => Literal::Text(text.clone()),
            Some(Token::Name(name)) if name == "true" => Literal::Bool(true),
            Some(Token::Name(name)) if name == "false" => Literal::Bool(false),
            Some(Token::Decimal(value)) if is_negative => Literal::Float(-value),
            Some(Token::Decimal(value)) => Literal::Float(*value),
            Some(Token::Integer(value)) => {
                let value = if is_negative {
                    0_i64.checked_sub_unsigned(*value)
                } else {
                    i64::try_from(*value).ok()
                };
                Literal::Int(value.ok_or_else(|| syntax("the integer is out of range", offset))?)
            }
            _ => return Ok(None),
        };
        self.at += 1 + usize::from(is_negative);
        Ok(Some(literal))
    }

    fn unary(&mut self) -> Result<Syntax, ExpressionError> {
        let offset = self.offset();
        if let Some(literal) = self.literal()? {
            return self.node(SyntaxKind::Literal(literal), offset, 0);
        }
        let is_not = self.take("!");
        if is_not || self.take("-") {
            let operand = self.within(Self::unary)?;
            let depth = operand.depth;
            let operand = Box::new(operand);
            let kind = if is_not {
                SyntaxKind::Not(operand)
            } else {
                SyntaxKind::Negate(operand)
            };
            return self.node(kind, offset, depth);
        }
        self.primary(offset)
    }

    fn primary(&mut self, offset: usize) -> Result<Syntax, ExpressionError> {
        if self.take("(") {
            let mut inner = self.within(|parser| parser.binary(1))?;
            self.require(")")?;
            inner.depth += 1;
            if inner.depth > MAX_DEPTH {
                return Err(too_deep(offset));
            }
            return Ok(inner);
        }
        let name = match self.peek() {
            Some(Token::Quoted(name)) => {
                let name = name.clone();
                self.at += 1;
                return self.node(SyntaxKind::Field(name), offset, 0);
            }
            Some(Token::Name(name)) => name.clone(),
            _ => return Err(self.unexpected("expected a value")),
        };
        let is_call = matches!(self.tokens.get(self.at + 1), Some((_, Token::Symbol("("))));
        if !(is_call && (name == "if" || !RESERVED.contains(&name.as_str())))
            && RESERVED.contains(&name.as_str())
        {
            let message = match name.as_str() {
                "not" => "`not` is a reserved word; write `!`".to_owned(),
                _ => format!(
                    "`{name}` is a reserved word; write a field with this name in backticks"
                ),
            };
            return Err(syntax(message, offset));
        }
        self.at += 1;
        if !is_call {
            return self.node(SyntaxKind::Field(name), offset, 0);
        }
        self.at += 1;
        let (arguments, named) = self.within(Self::arguments)?;
        self.require(")")?;
        let below = arguments.iter().map(|argument| argument.depth).max();
        let kind = SyntaxKind::Call {
            name,
            arguments,
            named,
        };
        self.node(kind, offset, below.unwrap_or_default())
    }

    fn arguments(&mut self) -> Result<(Vec<Syntax>, Vec<Named>), ExpressionError> {
        let mut arguments = Vec::new();
        let mut named = Vec::new();
        if self.is(")") {
            return Ok((arguments, named));
        }
        loop {
            let offset = self.offset();
            let next = self.tokens.get(self.at + 1).map(|(_, token)| token);
            if let (Some(Token::Name(name)), Some(Token::Symbol("="))) = (self.peek(), next) {
                let name = name.clone();
                self.at += 2;
                named.push(Named {
                    name,
                    value: self.named_value()?,
                    offset,
                });
            } else if named.is_empty() {
                arguments.push(self.binary(1)?);
            } else {
                return Err(syntax(
                    "an argument without a name comes before those with a name",
                    offset,
                ));
            }
            if !self.take(",") {
                return Ok((arguments, named));
            }
        }
    }

    fn named_value(&mut self) -> Result<NamedValue, ExpressionError> {
        if self.is("[") {
            let items = self.list()?.into_iter().map(|(_, item)| item);
            return Ok(NamedValue::List(items.collect()));
        }
        let offset = self.offset();
        let Some(literal) = self.literal()? else {
            return Err(self.unexpected("a named argument is a literal or a list of literals"));
        };
        self.count(offset)?;
        Ok(NamedValue::Literal(literal))
    }
}

impl Token {
    fn is_number(&self) -> bool {
        matches!(self, Self::Integer(_) | Self::Decimal(_))
    }
}

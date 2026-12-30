use moldette_core::{ExpressionError, ExpressionErrorKind, SpecError, Type, Value};

use crate::library::{Library, TextFunction};
use crate::node::{Extreme, Function, Node, Rounding};
use crate::parser::{Literal, Named, NamedValue, Operator, Syntax, SyntaxKind};

/// The most decimal places `round` takes.
const MAX_DIGITS: i64 = 15;

/// Gives each part of an expression its type and compiles its functions.
pub(crate) struct Checker<'l, L: Library> {
    library: &'l L,
    functions: Vec<L::Function>,
    /// What each of `functions` was compiled from.
    declared: Vec<TextFunction>,
}

type Typed = (Node, Type);

fn type_error(message: impl Into<String>, offset: usize) -> ExpressionError {
    ExpressionError::new(ExpressionErrorKind::Type, message, offset)
}

fn argument_error(message: impl Into<String>, offset: usize) -> ExpressionError {
    ExpressionError::new(ExpressionErrorKind::Argument, message, offset)
}

fn is_number(ty: Type) -> bool {
    matches!(ty, Type::Int | Type::Float)
}

fn value(literal: Literal) -> (Value<'static>, Type) {
    match literal {
        Literal::Text(text) => (Value::Str(text.into()), Type::String),
        Literal::Int(value) => (Value::Int(value), Type::Int),
        Literal::Float(value) => (Value::Float(value), Type::Float),
        Literal::Bool(value) => (Value::Bool(value), Type::Bool),
    }
}

impl<'l, L: Library> Checker<'l, L> {
    pub(crate) fn new(library: &'l L) -> Self {
        Self {
            library,
            functions: Vec::new(),
            declared: Vec::new(),
        }
    }

    pub(crate) fn into_functions(self) -> (Vec<L::Function>, Vec<TextFunction>) {
        (self.functions, self.declared)
    }

    pub(crate) fn check(&mut self, syntax: Syntax) -> Result<Typed, ExpressionError> {
        let offset = syntax.offset;
        Ok(match syntax.kind {
            SyntaxKind::Literal(literal) => {
                let (value, ty) = value(literal);
                (Node::Literal(value), ty)
            }
            SyntaxKind::Field(name) => (Node::Field(name), Type::String),
            SyntaxKind::Not(operand) => match self.check(*operand)? {
                (node, Type::Bool) => (Node::Not(Box::new(node)), Type::Bool),
                (_, ty) => return Err(type_error(format!("`!` takes a bool, not {ty}"), offset)),
            },
            SyntaxKind::Negate(operand) => match self.check(*operand)? {
                (node, ty) if is_number(ty) => (Node::Negate(Box::new(node)), ty),
                (_, ty) => {
                    return Err(type_error(needs_number("-", ty), offset));
                }
            },
            SyntaxKind::Binary {
                operator,
                left,
                right,
            } => {
                let (left, right) = (self.check(*left)?, self.check(*right)?);
                binary(operator, left, right, offset)?
            }
            SyntaxKind::Chain {
                operator,
                first,
                rest,
            } => self.chain(operator, *first, rest)?,
            SyntaxKind::In(operand, items) => {
                let (node, ty) = self.check(*operand)?;
                let mut values = Vec::with_capacity(items.len());
                for (offset, item) in items {
                    let (value, item) = value(item);
                    if ty != item && !(is_number(ty) && is_number(item)) {
                        return Err(type_error(cannot_compare("in", ty, item), offset));
                    }
                    values.push(value);
                }
                (Node::In(Box::new(node), values), Type::Bool)
            }
            SyntaxKind::Call {
                name,
                arguments,
                named,
            } => self.call(&name, arguments, named, offset)?,
        })
    }

    fn chain(
        &mut self,
        operator: Operator,
        first: Syntax,
        rest: Vec<(usize, Syntax)>,
    ) -> Result<Typed, ExpressionError> {
        let (first, mut left) = self.check(first)?;
        let mut parts = Vec::with_capacity(1 + rest.len());
        let mut add = |part| match (operator, part) {
            (Operator::And, Node::And(own)) | (Operator::Or, Node::Or(own)) => parts.extend(own),
            (_, part) => parts.push(part),
        };
        add(first);
        for (offset, condition) in rest {
            let (part, right) = self.check(condition)?;
            if let Some(ty) = [left, right].into_iter().find(|ty| *ty != Type::Bool) {
                return Err(type_error(
                    format!("`{}` takes two bool, not {ty}", operator.symbol()),
                    offset,
                ));
            }
            add(part);
            left = right;
        }
        let node = match operator {
            Operator::And => Node::And(parts),
            _ => Node::Or(parts),
        };
        Ok((node, Type::Bool))
    }

    fn call(
        &mut self,
        name: &str,
        arguments: Vec<Syntax>,
        named: Vec<Named>,
        offset: usize,
    ) -> Result<Typed, ExpressionError> {
        if let Some(argument) = named.first()
            && name != "timestamp"
        {
            let message = format!("`{name}` takes no argument with a name");
            return Err(argument_error(message, argument.offset));
        }
        let mut arguments = Arguments {
            function: name,
            count: arguments.len(),
            values: arguments.into_iter(),
            offset,
        };
        match name {
            "if" => {
                arguments.expect(3..=3)?;
                let condition = arguments.next()?;
                let condition_offset = condition.offset;
                let (condition, ty) = self.check(condition)?;
                if ty != Type::Bool {
                    let message = format!("the first argument of `if` is a bool, not {ty}");
                    return Err(type_error(message, condition_offset));
                }
                let (yes, no) = (arguments.next()?, arguments.next()?);
                let (yes, no) = (self.check(yes)?, self.check(no)?);
                let (yes, no, ty) = one_type("if", yes, no, offset)?;
                Ok((Node::If(Box::new([condition, yes, no])), ty))
            }
            "exists" => {
                arguments.expect(1..=1)?;
                let argument = arguments.next()?;
                match argument.kind {
                    SyntaxKind::Field(name) => Ok((Node::Exists(name), Type::Bool)),
                    _ => Err(argument_error(
                        "`exists` takes the name of a field",
                        argument.offset,
                    )),
                }
            }
            "concat" => {
                arguments.expect(1..=usize::MAX)?;
                let mut parts = Vec::with_capacity(arguments.count);
                for argument in arguments.values {
                    parts.push(self.text("concat", argument)?);
                }
                Ok((Node::Concat(parts), Type::String))
            }
            "seconds_between" => {
                arguments.expect(2..=2)?;
                let from = self.timestamp("seconds_between", arguments.next()?)?;
                let to = self.timestamp("seconds_between", arguments.next()?)?;
                let node = Node::SecondsBetween(Box::new(from), Box::new(to));
                Ok((node, Type::Float))
            }
            "int" => self.number("int", Type::Int, arguments),
            "float" => self.number("float", Type::Float, arguments),
            "bool" => self.conversion("bool", Type::Bool, arguments),
            "ip" => self.conversion("ip", Type::Ip, arguments),
            "timestamp" if named.is_empty() => {
                self.conversion("timestamp", Type::Timestamp, arguments)
            }
            "string" => {
                arguments.expect(1..=1)?;
                let (node, _) = self.check(arguments.next()?)?;
                Ok((Node::Call(Function::String, Box::new(node)), Type::String))
            }
            "round" => {
                arguments.expect(1..=2)?;
                let node = self.numeric("round", arguments.next()?)?;
                let (function, ty) = if arguments.count == 2 {
                    let digits = arguments.integer(0..=MAX_DIGITS)?;
                    (Function::Round(digits), Type::Float)
                } else {
                    (Function::ToInteger(Rounding::Nearest), Type::Int)
                };
                Ok((Node::Call(function, Box::new(node)), ty))
            }
            "min" => self.extreme(Extreme::Least, arguments),
            "max" => self.extreme(Extreme::Greatest, arguments),
            "abs" => {
                arguments.expect(1..=1)?;
                let argument = arguments.next()?;
                let offset = argument.offset;
                match self.check(argument)? {
                    (node, ty) if is_number(ty) => {
                        Ok((Node::Call(Function::Abs, Box::new(node)), ty))
                    }
                    (_, ty) => Err(type_error(needs_number("abs", ty), offset)),
                }
            }
            "pow" => {
                arguments.expect(2..=2)?;
                let base = self.numeric("pow", arguments.next()?)?;
                let exponent = self.numeric("pow", arguments.next()?)?;
                Ok((Node::Power(Box::new(base), Box::new(exponent)), Type::Float))
            }
            "floor" => self.integer("floor", Rounding::Down, arguments),
            "ceil" => self.integer("ceil", Rounding::Up, arguments),
            _ => self.text_function(name, arguments, named),
        }
    }

    fn numeric(&mut self, name: &str, argument: Syntax) -> Result<Node, ExpressionError> {
        let offset = argument.offset;
        match self.check(argument)? {
            (node, ty) if is_number(ty) => Ok(node),
            (_, ty) => Err(type_error(needs_number(name, ty), offset)),
        }
    }

    /// `min` or `max`: an `int` for `int` arguments, or else a `float`.
    fn extreme(
        &mut self,
        extreme: Extreme,
        arguments: Arguments<'_>,
    ) -> Result<Typed, ExpressionError> {
        arguments.expect(2..=usize::MAX)?;
        let mut parts = Vec::with_capacity(arguments.count);
        for argument in arguments.values {
            let offset = argument.offset;
            let part = self.check(argument)?;
            if !is_number(part.1) {
                return Err(type_error(needs_number(extreme.name(), part.1), offset));
            }
            parts.push(part);
        }
        if parts.iter().all(|(_, ty)| *ty == Type::Int) {
            let parts = parts.into_iter().map(|(node, _)| node).collect();
            return Ok((Node::Extreme(extreme, parts), Type::Int));
        }
        let parts = parts.into_iter().map(to_float).collect();
        Ok((Node::Extreme(extreme, parts), Type::Float))
    }

    fn integer(
        &mut self,
        name: &str,
        rounding: Rounding,
        mut arguments: Arguments<'_>,
    ) -> Result<Typed, ExpressionError> {
        arguments.expect(1..=1)?;
        let node = self.numeric(name, arguments.next()?)?;
        let call = Node::Call(Function::ToInteger(rounding), Box::new(node));
        Ok((call, Type::Int))
    }

    /// The conversion of a text or a number to `ty`.
    fn number(
        &mut self,
        name: &'static str,
        ty: Type,
        mut arguments: Arguments<'_>,
    ) -> Result<Typed, ExpressionError> {
        arguments.expect(1..=1)?;
        let argument = arguments.next()?;
        let offset = argument.offset;
        let (node, given) = self.check(argument)?;
        if given != Type::String && !is_number(given) {
            let message = format!("`{name}` takes a string or a number, not {given}");
            return Err(type_error(message, offset));
        }
        let function = Function::Convert(name, ty);
        Ok((Node::Call(function, Box::new(node)), ty))
    }

    /// The conversion of a text to `ty`.
    fn conversion(
        &mut self,
        name: &'static str,
        ty: Type,
        mut arguments: Arguments<'_>,
    ) -> Result<Typed, ExpressionError> {
        arguments.expect(1..=1)?;
        let node = self.text(name, arguments.next()?)?;
        let function = Function::Convert(name, ty);
        Ok((Node::Call(function, Box::new(node)), ty))
    }

    fn text(&mut self, name: &str, argument: Syntax) -> Result<Node, ExpressionError> {
        let offset = argument.offset;
        match self.check(argument)? {
            (node, Type::String) => Ok(node),
            (_, ty) => Err(type_error(
                format!("`{name}` takes a string, not {ty}; convert it with `string`"),
                offset,
            )),
        }
    }

    fn timestamp(&mut self, name: &str, argument: Syntax) -> Result<Node, ExpressionError> {
        let offset = argument.offset;
        match self.check(argument)? {
            (node, Type::Timestamp) => Ok(node),
            (_, ty) => {
                let hint = match ty {
                    Type::String => "; convert it with `timestamp`",
                    _ => "",
                };
                let message = format!("`{name}` takes a timestamp, not {ty}{hint}");
                Err(type_error(message, offset))
            }
        }
    }

    /// A function that the library runs on its first argument.
    fn text_function(
        &mut self,
        name: &str,
        mut arguments: Arguments<'_>,
        named: Vec<Named>,
    ) -> Result<Typed, ExpressionError> {
        let offset = arguments.offset;
        let (name, count) = match name {
            "trim" => ("trim", 1),
            "lowercase" => ("lowercase", 1),
            "uppercase" => ("uppercase", 1),
            "empty_as_none" => ("empty_as_none", 1),
            "timestamp" => ("timestamp", 1),
            "extract" => ("extract", 2),
            "matches" => ("matches", 2),
            "split" => ("split", 3),
            "replace" => ("replace", 3),
            _ => {
                let message = format!("there is no function `{name}`");
                return Err(argument_error(message, offset));
            }
        };
        arguments.expect(count..=count)?;
        let node = self.text(name, arguments.next()?)?;
        let function = match name {
            "trim" => TextFunction::Trim,
            "lowercase" => TextFunction::Lowercase,
            "uppercase" => TextFunction::Uppercase,
            "empty_as_none" => TextFunction::EmptyAsNone,
            "extract" => TextFunction::Extract {
                pattern: arguments.string()?,
            },
            "matches" => TextFunction::Matches {
                pattern: arguments.string()?,
            },
            "split" => TextFunction::Split {
                separator: arguments.character()?,
                index: arguments.integer(0..=i64::MAX)?,
            },
            "replace" => TextFunction::Replace {
                pattern: arguments.string()?,
                with: arguments.string()?,
            },
            _ => timestamp(named, offset)?,
        };
        let ty = match function {
            TextFunction::Matches { .. } => Type::Bool,
            TextFunction::Timestamp { .. } => Type::Timestamp,
            _ => Type::String,
        };
        let compiled = (self.library.compile(function.clone())).map_err(|error| {
            let kind = match error {
                SpecError::InvalidPattern { kind, .. } => ExpressionErrorKind::Pattern(kind),
                _ => ExpressionErrorKind::Argument,
            };
            ExpressionError::new(kind, error.to_string(), offset)
        })?;
        self.declared.push(function);
        let function = Function::Library(name, self.functions.len());
        self.functions.push(compiled);
        Ok((Node::Call(function, Box::new(node)), ty))
    }
}

/// The arguments of a call that are not checked yet.
struct Arguments<'n> {
    function: &'n str,
    count: usize,
    values: std::vec::IntoIter<Syntax>,
    offset: usize,
}

impl Arguments<'_> {
    fn expect(&self, counts: std::ops::RangeInclusive<usize>) -> Result<(), ExpressionError> {
        if counts.contains(&self.count) {
            return Ok(());
        }
        let expected = match (*counts.start(), *counts.end()) {
            (1, 1) => "one argument".to_owned(),
            (least, most) if least == most => format!("{least} arguments"),
            (least, usize::MAX) => format!("{least} or more arguments"),
            (least, most) => format!("{least} to {most} arguments"),
        };
        let message = format!("`{}` takes {expected}, not {}", self.function, self.count);
        Err(argument_error(message, self.offset))
    }

    fn next(&mut self) -> Result<Syntax, ExpressionError> {
        self.values
            .next()
            .ok_or_else(|| argument_error("an argument is missing", self.offset))
    }

    fn string(&mut self) -> Result<String, ExpressionError> {
        let argument = self.next()?;
        match argument.kind {
            SyntaxKind::Literal(Literal::Text(text)) => Ok(text),
            _ => Err(self.not_literal("a text in quotes", argument.offset)),
        }
    }

    fn character(&mut self) -> Result<char, ExpressionError> {
        let offset = self.values.as_slice().first().map(|next| next.offset);
        let text = self.string()?;
        let mut characters = text.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => Ok(character),
            _ => Err(self.not_literal("one character in quotes", offset.unwrap_or(self.offset))),
        }
    }

    fn integer(&mut self, range: std::ops::RangeInclusive<i64>) -> Result<usize, ExpressionError> {
        let argument = self.next()?;
        let value = match argument.kind {
            SyntaxKind::Literal(Literal::Int(value)) if range.contains(&value) => value,
            _ => {
                let expected = match *range.end() {
                    i64::MAX => format!("an integer from {}", range.start()),
                    most => format!("an integer from {} to {most}", range.start()),
                };
                return Err(self.not_literal(&expected, argument.offset));
            }
        };
        usize::try_from(value).map_err(|_| self.not_literal("a smaller integer", argument.offset))
    }

    fn not_literal(&self, expected: &str, offset: usize) -> ExpressionError {
        let message = format!("this argument of `{}` is {expected}", self.function);
        argument_error(message, offset)
    }
}

fn timestamp(named: Vec<Named>, offset: usize) -> Result<TextFunction, ExpressionError> {
    let mut names: Vec<String> = Vec::with_capacity(named.len());
    let mut formats = None;
    let mut year = None;
    let mut utc_offset = None;
    let mut time_zone = None;
    for argument in named {
        let at = argument.offset;
        if names.contains(&argument.name) {
            let message = format!("`{}` appears more than once", argument.name);
            return Err(argument_error(message, at));
        }
        match (argument.name.as_str(), argument.value) {
            ("formats", NamedValue::List(items)) => {
                let texts = items.into_iter().map(|item| match item {
                    Literal::Text(text) => Some(text),
                    _ => None,
                });
                let texts = texts.collect::<Option<Vec<_>>>();
                formats =
                    Some(texts.ok_or_else(|| argument_error("`formats` is a list of texts", at))?);
            }
            ("formats", _) => return Err(argument_error("`formats` is a list of texts", at)),
            ("year", NamedValue::Literal(Literal::Int(value))) => {
                let value = i32::try_from(value);
                year = Some(value.map_err(|_| argument_error("`year` is out of range", at))?);
            }
            ("year", _) => return Err(argument_error("`year` is an integer", at)),
            ("offset", NamedValue::Literal(Literal::Text(text))) => utc_offset = Some(text),
            ("time_zone", NamedValue::Literal(Literal::Text(text))) => time_zone = Some(text),
            (name @ ("offset" | "time_zone"), _) => {
                return Err(argument_error(format!("`{name}` is a text"), at));
            }
            (name, _) => {
                let message = format!(
                    "`timestamp` has no argument `{name}`; it has formats, year, offset and time_zone"
                );
                return Err(argument_error(message, at));
            }
        }
        names.push(argument.name);
    }
    let formats = formats.ok_or_else(|| {
        argument_error("`timestamp` needs `formats` with these arguments", offset)
    })?;
    Ok(TextFunction::Timestamp {
        formats,
        year,
        offset: utc_offset,
        time_zone,
    })
}

fn needs_number(name: &str, ty: Type) -> String {
    let hint = match (ty, name) {
        (Type::String, "+") => "; convert it with `int` or `float`, or join texts with `concat`",
        (Type::String, _) => "; convert it with `int` or `float`",
        (Type::Timestamp, "-") => "; `seconds_between` gives the time between two timestamps",
        _ => "",
    };
    format!("`{name}` takes numbers, not {ty}{hint}")
}

fn cannot_compare(operator: &str, left: Type, right: Type) -> String {
    format!("`{operator}` does not compare {left} with {right}; convert one of them")
}

fn to_float((node, ty): Typed) -> Node {
    if ty == Type::Int {
        Node::ToFloat(Box::new(node))
    } else {
        node
    }
}

/// Two values of which one is taken, with the type of both.
fn one_type(
    name: &str,
    first: Typed,
    second: Typed,
    offset: usize,
) -> Result<(Node, Node, Type), ExpressionError> {
    if first.1 == second.1 {
        return Ok((first.0, second.0, first.1));
    }
    if is_number(first.1) && is_number(second.1) {
        return Ok((to_float(first), to_float(second), Type::Float));
    }
    let message = format!(
        "`{name}` needs values of one type, not {} and {}",
        first.1, second.1
    );
    Err(type_error(message, offset))
}

fn binary(
    operator: Operator,
    left: Typed,
    right: Typed,
    offset: usize,
) -> Result<Typed, ExpressionError> {
    let symbol = operator.symbol();
    let types = (left.1, right.1);
    match operator {
        Operator::Coalesce => {
            let (first, second, ty) = one_type(symbol, left, right, offset)?;
            Ok((Node::Coalesce(Box::new(first), Box::new(second)), ty))
        }
        Operator::Equal
        | Operator::NotEqual
        | Operator::Less
        | Operator::LessOrEqual
        | Operator::Greater
        | Operator::GreaterOrEqual => {
            let are_numbers = is_number(types.0) && is_number(types.1);
            if types.0 != types.1 && !are_numbers {
                return Err(type_error(cannot_compare(symbol, types.0, types.1), offset));
            }
            let is_equality = matches!(operator, Operator::Equal | Operator::NotEqual);
            if !is_equality && !are_numbers && types.0 != Type::Timestamp {
                let message = format!(
                    "`{symbol}` takes two numbers or two timestamps, not {}",
                    types.0
                );
                return Err(type_error(message, offset));
            }
            let (left, right) = (Box::new(left.0), Box::new(right.0));
            let node = if are_numbers {
                Node::CompareNumbers(operator, left, right)
            } else {
                Node::Compare(operator, left, right)
            };
            Ok((node, Type::Bool))
        }
        Operator::Remainder if types != (Type::Int, Type::Int) => Err(type_error(
            format!("`%` takes two int, not {} and {}", types.0, types.1),
            offset,
        )),
        _ => {
            if let Some(ty) = [types.0, types.1].into_iter().find(|ty| !is_number(*ty)) {
                return Err(type_error(needs_number(symbol, ty), offset));
            }
            let is_int = operator != Operator::Divide && types == (Type::Int, Type::Int);
            let (left, right, ty) = if is_int {
                (left.0, right.0, Type::Int)
            } else {
                (to_float(left), to_float(right), Type::Float)
            };
            let node = Node::Arithmetic(operator, Box::new(left), Box::new(right));
            Ok((node, ty))
        }
    }
}

use std::collections::HashMap;

use moldette_core::{Type, Value};

use crate::expression::Expression;
use crate::library::TextFunction;
use crate::node::{Extreme, Function, Node, Rounding};
use crate::parser::Operator;

/// Finds the parts that `expressions` have in common, such as a pattern that
/// many of them match on the same field, and gives their number. The
/// expressions must read the same record when they use one [`Memo`](crate::Memo).
pub fn share_parts<F>(expressions: &mut [&mut Expression<F>]) -> usize {
    let mut parts = Parts::default();
    let mut numbers = Vec::new();
    for expression in expressions.iter() {
        let root = parts.add(&expression.root, &expression.declared, &mut numbers);
        parts.used(root);
    }
    let mut numbers = numbers.into_iter();
    let mut count = 0;
    for expression in expressions {
        parts.mark(&mut expression.root, &mut numbers, &mut count);
    }
    count
}

/// What a node computes, with the numbers of its operands. Two nodes with the
/// same key have the same result for a record.
#[derive(Debug, PartialEq, Eq, Hash)]
struct Key {
    operation: Operation,
    operands: Vec<usize>,
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum Operation {
    Literal(Constant),
    Field(String),
    Exists(String),
    ToFloat,
    Not,
    Negate,
    And,
    Or,
    Coalesce,
    Compare(Operator),
    Arithmetic(Operator),
    In(Vec<Constant>),
    If,
    Concat,
    SecondsBetween,
    Power,
    Extreme(Extreme),
    Abs,
    Convert(Type),
    String,
    Round(usize),
    ToInteger(Rounding),
    Text(TextFunction),
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum Constant {
    Text(String),
    Int(i64),
    /// The bits of the double, as `0.0` and `-0.0` are not the same literal.
    Float(u64),
    Bool(bool),
}

impl Constant {
    fn of(value: &Value<'static>) -> Option<Self> {
        match value {
            Value::Str(text) => Some(Self::Text(text.to_string())),
            Value::Int(value) => Some(Self::Int(*value)),
            Value::Float(value) => Some(Self::Float(value.to_bits())),
            Value::Bool(value) => Some(Self::Bool(*value)),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Parts {
    numbers: HashMap<Key, usize>,
    /// How many expressions and different parts use each part directly.
    uses: Vec<usize>,
    /// The position in a [`Memo`](crate::Memo) of each part that has one.
    positions: Vec<Option<usize>>,
}

impl Parts {
    /// The number of the part `node`, the same for each node that computes the
    /// same. Adds the numbers of its operands and its own to `numbers`, in the
    /// order [`mark`](Self::mark) takes them.
    fn add(
        &mut self,
        node: &Node,
        declared: &[TextFunction],
        numbers: &mut Vec<Option<usize>>,
    ) -> Option<usize> {
        let operands: Vec<_> = (node.operands().into_iter())
            .map(|operand| self.add(operand, declared, numbers))
            .collect();
        let number = self.number(node, &operands, declared);
        numbers.push(number);
        number
    }

    fn number(
        &mut self,
        node: &Node,
        operands: &[Option<usize>],
        declared: &[TextFunction],
    ) -> Option<usize> {
        let key = Key {
            operation: operation(node, declared)?,
            operands: operands.iter().copied().collect::<Option<_>>()?,
        };
        if let Some(number) = self.numbers.get(&key) {
            return Some(*number);
        }
        for operand in operands {
            self.used(*operand);
        }
        let number = self.uses.len();
        self.uses.push(0);
        self.positions.push(None);
        self.numbers.insert(key, number);
        Some(number)
    }

    fn used(&mut self, number: Option<usize>) {
        if let Some(uses) = number.and_then(|number| self.uses.get_mut(number)) {
            *uses += 1;
        }
    }

    /// Puts each part of `node` that is used more than once into a
    /// [`Node::Shared`].
    fn mark(
        &mut self,
        node: &mut Node,
        numbers: &mut impl Iterator<Item = Option<usize>>,
        count: &mut usize,
    ) {
        for operand in node.operands_mut() {
            self.mark(operand, numbers, count);
        }
        let Some(number) = numbers.next().flatten() else {
            return;
        };
        let is_repeated = self.uses.get(number).is_some_and(|uses| *uses > 1);
        if !is_repeated || matches!(node, Node::Literal(_)) {
            return;
        }
        let Some(position) = self.positions.get_mut(number) else {
            return;
        };
        let position = *position.get_or_insert_with(|| {
            *count += 1;
            *count - 1
        });
        let part = std::mem::replace(node, Node::Literal(Value::Bool(false)));
        *node = Node::Shared(position, Box::new(part));
    }
}

fn operation(node: &Node, declared: &[TextFunction]) -> Option<Operation> {
    Some(match node {
        Node::Literal(value) => Operation::Literal(Constant::of(value)?),
        Node::Field(name) => Operation::Field(name.clone()),
        Node::Exists(name) => Operation::Exists(name.clone()),
        Node::ToFloat(_) => Operation::ToFloat,
        Node::Not(_) => Operation::Not,
        Node::Negate(_) => Operation::Negate,
        Node::And(_) => Operation::And,
        Node::Or(_) => Operation::Or,
        Node::Coalesce(..) => Operation::Coalesce,
        Node::Compare(operator, ..) | Node::CompareNumbers(operator, ..) => {
            Operation::Compare(*operator)
        }
        Node::Arithmetic(operator, ..) => Operation::Arithmetic(*operator),
        Node::In(_, items) => Operation::In(items.iter().map(Constant::of).collect::<Option<_>>()?),
        Node::If(_) => Operation::If,
        Node::Concat(_) => Operation::Concat,
        Node::SecondsBetween(..) => Operation::SecondsBetween,
        Node::Power(..) => Operation::Power,
        Node::Extreme(extreme, _) => Operation::Extreme(*extreme),
        Node::Call(Function::Abs, _) => Operation::Abs,
        Node::Call(Function::Convert(_, ty), _) => Operation::Convert(*ty),
        Node::Call(Function::String, _) => Operation::String,
        Node::Call(Function::Round(digits), _) => Operation::Round(*digits),
        Node::Call(Function::ToInteger(rounding), _) => Operation::ToInteger(*rounding),
        Node::Call(Function::Library(_, index), _) => {
            Operation::Text(declared.get(*index)?.clone())
        }
        Node::Shared(..) => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use moldette_core::{SpecError, Timestamp};

    use super::*;
    use crate::expression::Environment;
    use crate::library::Library;
    use crate::memo::{Memo, Missing};

    struct Declared;

    impl Library for Declared {
        type Function = TextFunction;

        fn compile(&self, function: TextFunction) -> Result<TextFunction, SpecError> {
            Ok(function)
        }
    }

    /// A record with the field `qty`, which holds "7", and counts of what the
    /// expressions ask for.
    #[derive(Default)]
    struct Order {
        texts: usize,
        calls: usize,
    }

    impl<'a> Environment<'a, TextFunction> for Order {
        fn text(&mut self, field: &'a str) -> Option<Cow<'a, str>> {
            self.texts += 1;
            (field == "qty").then_some(Cow::Borrowed("7"))
        }

        fn exists(&mut self, field: &'a str) -> bool {
            field == "qty"
        }

        fn call(
            &mut self,
            function: &'a TextFunction,
            text: Cow<'_, Cow<'a, str>>,
        ) -> Option<Value<'a>> {
            self.calls += 1;
            match function {
                TextFunction::Matches { pattern } => Some(Value::Bool(**text == **pattern)),
                TextFunction::Trim => Some(Value::Str(text.into_owned())),
                _ => None,
            }
        }

        fn convert(&mut self, text: Cow<'a, str>, _: Type) -> Option<Value<'a>> {
            text.parse().ok().map(Value::Int)
        }

        fn timestamp_text(&self, _: Timestamp) -> Option<String> {
            None
        }
    }

    fn conditions(texts: &[&str]) -> Vec<Expression<TextFunction>> {
        let compile = |text: &&str| Expression::for_condition(text, &Declared).expect("valid");
        texts.iter().map(compile).collect()
    }

    fn share(expressions: &mut [Expression<TextFunction>]) -> usize {
        share_parts(&mut expressions.iter_mut().collect::<Vec<_>>())
    }

    #[test]
    fn computes_a_common_part_once_for_a_record() {
        let mut expressions = conditions(&[
            "matches(trim(qty), \"7\") && int(qty) > 5",
            "!matches(trim(qty), \"7\") || int(qty) > 6",
            "(matches(trim(qty), \"7\") ?? false) && true",
            "matches(trim(qty), \"8\")",
        ]);
        let parts = share(&mut expressions);
        let expected = [true, true, true, false];
        let mut order = Order::default();
        let memo = Memo::new(parts);
        let holds = expressions
            .iter()
            .map(|own| own.holds(&mut order, Some(&memo)));
        assert_eq!(holds.collect::<Vec<_>>(), expected);
        assert_eq!((order.texts, order.calls), (1, 3));

        let mut order = Order::default();
        let holds = expressions.iter().map(|own| own.holds(&mut order, None));
        assert_eq!(holds.collect::<Vec<_>>(), expected);
        assert_eq!((order.texts, order.calls), (6, 8));
    }

    #[test]
    fn keeps_the_reason_of_a_common_part_without_a_value() {
        let mut expressions = conditions(&["split(qty, \",\", 1) == \"a\"", "trim(note) == \"a\""]);
        expressions.extend(conditions(&[
            "split(qty, \",\", 1) == \"b\"",
            "trim(note) == \"b\"",
        ]));
        let memo = Memo::new(share(&mut expressions));
        let mut order = Order::default();
        let results = expressions
            .iter()
            .map(|own| own.evaluate(&mut order, Some(&memo)));
        let (split, absent) = (Err(Missing::Failed("split")), Err(Missing::Absent));
        assert_eq!(
            results.collect::<Vec<_>>(),
            [split.clone(), absent.clone(), split, absent]
        );
    }

    #[test]
    fn shares_nothing_that_differs() {
        for texts in [
            ["int(qty) > 5", "float(qty) > 5"],
            ["int(qty) > 5", "int(size) > 5"],
            ["round(float(qty)) > 5", "round(float(size), 1) > 5"],
            ["floor(int(qty)) > 5", "ceil(int(qty)) > 5"],
            [
                "split(qty, \",\", 1) == \"a\"",
                "split(size, \",\", 1) == \"b\"",
            ],
        ] {
            let shared = share(&mut conditions(&texts));
            let fields = usize::from(texts.iter().all(|text| text.contains("qty")));
            assert_eq!(shared, fields, "{texts:?}");
        }
    }
}

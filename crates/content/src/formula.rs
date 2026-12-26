//! Typed restricted-formula AST and recursive-descent parser.
//!
//! The grammar is intentionally small and ASCII-only. Parsing produces an
//! owned [`FormulaExpr`] tree that both edition emitters lower recursively, so
//! untrusted source text is never spliced directly into Typst math or MathML.

use std::fmt;

/// Maximum bytes in a single expression after trimming its outer whitespace.
pub const MAX_FORMULA_BYTES: usize = 16 * 1024;
/// Every variant, including a group or a combined script, counts as one node.
pub const MAX_FORMULA_NODES: usize = 1024;
/// Maximum number of edges from the root to a leaf. A leaf has height zero.
pub const MAX_FORMULA_DEPTH: usize = 32;
/// Maximum number of point labels in one `points(...)` sequence.
pub const MAX_POINT_LABELS: usize = 16;

/// A parsed, owned restricted formula expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulaExpr {
    Number(String),
    Identifier(String),
    Unary {
        op: UnaryOp,
        operand: Box<FormulaExpr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<FormulaExpr>,
        right: Box<FormulaExpr>,
    },
    /// A controlled chain such as `a = b = c` or `0 < e < h`.
    /// Every relation must be the same relation operator.
    RelationChain {
        terms: Vec<FormulaExpr>,
        relations: Vec<BinaryOp>,
    },
    Script {
        base: Box<FormulaExpr>,
        sub: Option<Box<FormulaExpr>>,
        sup: Option<Box<FormulaExpr>>,
    },
    Group {
        delimiter: GroupDelimiter,
        expr: Box<FormulaExpr>,
    },
    Sqrt(Box<FormulaExpr>),
    Fraction {
        numerator: Box<FormulaExpr>,
        denominator: Box<FormulaExpr>,
    },
    Function {
        name: MathFunction,
        argument: Box<FormulaExpr>,
    },
    /// Explicit symbolic application written as `apply(y, x)`.
    Apply {
        function: String,
        argument: Box<FormulaExpr>,
    },
    /// Bounded summation written as `sum(i, 1, n, body)`.
    Sum {
        index: String,
        lower: Box<FormulaExpr>,
        upper: Box<FormulaExpr>,
        body: Box<FormulaExpr>,
    },
    /// An ordered geometry-point sequence written as `points(O, M, B)`.
    Points(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Plus,
    Minus,
}

impl UnaryOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plus => "+",
            Self::Minus => "-",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Equal,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
}

impl BinaryOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Equal => "=",
            Self::Less => "<",
            Self::Greater => ">",
            Self::LessEqual => "<=",
            Self::GreaterEqual => ">=",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupDelimiter {
    Parentheses,
    Braces,
}

/// Explicit allowlist of single-argument mathematical functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathFunction {
    Sin,
    Cos,
    Tan,
    Log,
    Ln,
    Exp,
    Abs,
}

impl MathFunction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sin => "sin",
            Self::Cos => "cos",
            Self::Tan => "tan",
            Self::Log => "log",
            Self::Ln => "ln",
            Self::Exp => "exp",
            Self::Abs => "abs",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "sin" => Some(Self::Sin),
            "cos" => Some(Self::Cos),
            "tan" => Some(Self::Tan),
            "log" => Some(Self::Log),
            "ln" => Some(Self::Ln),
            "exp" => Some(Self::Exp),
            "abs" => Some(Self::Abs),
            _ => None,
        }
    }
}

impl fmt::Display for MathFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Only these positions rely on visual precedence. Fraction bars, radicals,
/// script slots and function arguments already delimit their contents.
pub(crate) enum Position {
    Left(BinaryOp),
    Right(BinaryOp),
    Sign,
    Base,
}

impl BinaryOp {
    const RELATION: u8 = 1;

    const fn is_relation(self) -> bool {
        matches!(
            self,
            Self::Equal | Self::Less | Self::Greater | Self::LessEqual | Self::GreaterEqual
        )
    }

    fn precedence(self) -> u8 {
        match self {
            Self::Equal | Self::Less | Self::Greater | Self::LessEqual | Self::GreaterEqual => {
                Self::RELATION
            }
            Self::Add | Self::Subtract => 2,
            Self::Multiply | Self::Divide => 3,
        }
    }
}

impl FormulaExpr {
    pub(crate) fn unbraced(&self) -> &Self {
        let mut node = self;
        while let Self::Group {
            delimiter: GroupDelimiter::Braces,
            expr,
        } = node
        {
            node = expr;
        }
        node
    }

    fn is_simple_inline(&self) -> bool {
        match self {
            Self::Number(_) | Self::Identifier(_) => true,
            Self::Script { base, sub, sup } => {
                matches!(base.as_ref(), Self::Number(_) | Self::Identifier(_))
                    && sub.as_ref().is_none_or(|slot| {
                        matches!(slot.as_ref(), Self::Number(_) | Self::Identifier(_))
                    })
                    && sup.as_ref().is_none_or(|slot| {
                        matches!(slot.as_ref(), Self::Number(_) | Self::Identifier(_))
                    })
            }
            _ => false,
        }
    }

    /// Accessible name used by inline math in both editions and in locators.
    /// Simple leaf/script expressions use their normalized restricted syntax;
    /// complex expressions use an unambiguous, AST-derived Chinese reading.
    pub(crate) fn accessible_name(&self) -> String {
        if self.is_simple_inline() {
            self.canonical_source()
        } else {
            spoken_expression(self)
        }
    }

    fn canonical_source(&self) -> String {
        match self {
            Self::Number(value) => value.clone(),
            Self::Identifier(name) => name.clone(),
            Self::Unary { op, operand } => {
                format!(
                    "{}{}",
                    op.as_str(),
                    canonical_operand(operand, Position::Sign)
                )
            }
            Self::Binary {
                op: BinaryOp::Divide,
                left,
                right,
            } => format!(
                "{} / {}",
                canonical_operand(left, Position::Left(BinaryOp::Divide)),
                canonical_operand(right, Position::Right(BinaryOp::Divide))
            ),
            Self::Binary { op, left, right } => format!(
                "{} {} {}",
                canonical_operand(left, Position::Left(*op)),
                op.as_str(),
                canonical_operand(right, Position::Right(*op))
            ),
            Self::RelationChain { terms, relations } => {
                let mut body = String::new();
                for (index, term) in terms.iter().enumerate() {
                    if index > 0 {
                        body.push(' ');
                        body.push_str(relations[index - 1].as_str());
                        body.push(' ');
                    }
                    let position = if index == 0 {
                        Position::Left(relations[0])
                    } else if index + 1 == terms.len() {
                        Position::Right(relations[index - 1])
                    } else {
                        Position::Left(relations[index - 1])
                    };
                    body.push_str(&canonical_operand(term, position));
                }
                body
            }
            Self::Script { base, sub, sup } => {
                let mut body = canonical_operand(base, Position::Base);
                for (marker, slot) in [('_', sub), ('^', sup)] {
                    if let Some(slot) = slot {
                        body.push(marker);
                        let operand = slot.unbraced();
                        body.push_str(&canonical_operand(operand, Position::Sign));
                    }
                }
                body
            }
            Self::Group {
                delimiter: GroupDelimiter::Parentheses,
                expr,
            } => format!("({})", expr.canonical_source()),
            Self::Group {
                delimiter: GroupDelimiter::Braces,
                expr,
            } => expr.canonical_source(),
            Self::Sqrt(expr) => format!("sqrt({})", expr.canonical_source()),
            Self::Fraction {
                numerator,
                denominator,
            } => format!(
                "frac({}, {})",
                numerator.canonical_source(),
                denominator.canonical_source()
            ),
            Self::Function { name, argument } => {
                format!("{}({})", name.as_str(), argument.canonical_source())
            }
            Self::Apply { function, argument } => {
                format!("apply({}, {})", function, argument.canonical_source())
            }
            Self::Sum {
                index,
                lower,
                upper,
                body,
            } => format!(
                "sum({}, {}, {}, {})",
                index,
                lower.canonical_source(),
                upper.canonical_source(),
                body.canonical_source()
            ),
            Self::Points(labels) => format!("points({})", labels.join(", ")),
        }
    }

    pub(crate) fn needs_parentheses(&self, position: Position) -> bool {
        match self.unbraced() {
            Self::Binary {
                op: BinaryOp::Divide,
                ..
            }
            | Self::Fraction { .. } => {
                matches!(position, Position::Base)
            }
            Self::Binary { op, .. } => match position {
                // Arithmetic associates to the left. Relations never chain.
                Position::Left(parent) => {
                    op.precedence() < parent.precedence() || op.precedence() == BinaryOp::RELATION
                }
                Position::Right(parent) => op.precedence() <= parent.precedence(),
                Position::Sign | Position::Base => true,
            },
            Self::Unary { .. } => !matches!(position, Position::Left(_)),
            Self::Script { .. } | Self::Points(_) => matches!(position, Position::Base),
            Self::RelationChain { .. } => true,
            _ => false,
        }
    }

    // Callers may build a tree without the parser. Borrow it without recursively
    // cloning, formatting or descending into a potentially oversized subtree.
    pub(crate) fn validate(&self) -> Result<(), ()> {
        let mut pending = vec![(self, 0)];
        let mut nodes = 0;
        let mut bytes = MAX_FORMULA_BYTES;
        while let Some((node, depth)) = pending.pop() {
            nodes += 1;
            if nodes > MAX_FORMULA_NODES || depth > MAX_FORMULA_DEPTH {
                return Err(());
            }
            let mut child = |expr| pending.push((expr, depth + 1));
            match node {
                Self::Number(value) => {
                    bytes = bytes.checked_sub(value.len()).ok_or(())?;
                    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
                    let valid = match value.split_once('.') {
                        Some((whole, part)) => digits(whole) && digits(part),
                        None => digits(value),
                    };
                    if !valid {
                        return Err(());
                    }
                }
                Self::Identifier(name) => {
                    bytes = bytes.checked_sub(name.len()).ok_or(())?;
                    let mut chars = name.bytes();
                    if !chars.next().is_some_and(|b| b.is_ascii_alphabetic())
                        || !chars.all(|b| b.is_ascii_alphanumeric())
                    {
                        return Err(());
                    }
                }
                Self::Unary { operand, .. }
                | Self::Group { expr: operand, .. }
                | Self::Sqrt(operand)
                | Self::Function {
                    argument: operand, ..
                } => child(operand),
                Self::Binary { left, right, .. }
                | Self::Fraction {
                    numerator: left,
                    denominator: right,
                } => {
                    child(left);
                    child(right);
                }
                Self::RelationChain { terms, relations } => {
                    if terms.len() < 2 || relations.len() + 1 != terms.len() {
                        return Err(());
                    }
                    let relation = relations[0];
                    if !relation.is_relation() || relations.iter().any(|op| *op != relation) {
                        return Err(());
                    }
                    for term in terms {
                        child(term);
                    }
                }
                Self::Script { base, sub, sup } => {
                    if sub.is_none() && sup.is_none() {
                        return Err(());
                    }
                    child(base);
                    if let Some(sub) = sub {
                        child(sub);
                    }
                    if let Some(sup) = sup {
                        child(sup);
                    }
                }
                Self::Apply { function, argument } => {
                    bytes = bytes.checked_sub(function.len()).ok_or(())?;
                    if function.len() != 1 || !function.bytes().all(|b| b.is_ascii_alphabetic()) {
                        return Err(());
                    }
                    child(argument);
                }
                Self::Sum {
                    index,
                    lower,
                    upper,
                    body,
                } => {
                    bytes = bytes.checked_sub(index.len()).ok_or(())?;
                    if index.len() != 1 || !index.bytes().all(|b| b.is_ascii_alphabetic()) {
                        return Err(());
                    }
                    if !contains_identifier(body, index)
                        || contains_identifier(lower, index)
                        || contains_identifier(upper, index)
                    {
                        return Err(());
                    }
                    child(lower);
                    child(upper);
                    child(body);
                }
                Self::Points(labels) => {
                    if !(2..=MAX_POINT_LABELS).contains(&labels.len()) {
                        return Err(());
                    }
                    for label in labels {
                        bytes = bytes.checked_sub(label.len()).ok_or(())?;
                        if label.len() != 1 || !label.bytes().all(|b| b.is_ascii_uppercase()) {
                            return Err(());
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn contains_identifier(expr: &FormulaExpr, name: &str) -> bool {
    let mut pending = vec![expr];
    while let Some(node) = pending.pop() {
        match node {
            FormulaExpr::Identifier(value) if value == name => return true,
            FormulaExpr::Number(_) | FormulaExpr::Identifier(_) | FormulaExpr::Points(_) => {}
            FormulaExpr::Unary { operand, .. }
            | FormulaExpr::Group { expr: operand, .. }
            | FormulaExpr::Sqrt(operand)
            | FormulaExpr::Function {
                argument: operand, ..
            }
            | FormulaExpr::Apply {
                argument: operand, ..
            } => pending.push(operand),
            FormulaExpr::Binary { left, right, .. }
            | FormulaExpr::Fraction {
                numerator: left,
                denominator: right,
            } => {
                pending.push(left);
                pending.push(right);
            }
            FormulaExpr::RelationChain { terms, .. } => pending.extend(terms),
            FormulaExpr::Script { base, sub, sup } => {
                pending.push(base);
                if let Some(sub) = sub {
                    pending.push(sub);
                }
                if let Some(sup) = sup {
                    pending.push(sup);
                }
            }
            FormulaExpr::Sum {
                lower, upper, body, ..
            } => {
                pending.push(lower);
                pending.push(upper);
                pending.push(body);
            }
        }
    }
    false
}

fn binary_word(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "加",
        BinaryOp::Subtract => "减",
        BinaryOp::Multiply => "乘",
        BinaryOp::Divide => "除以",
        BinaryOp::Equal => "等于",
        BinaryOp::Less => "小于",
        BinaryOp::Greater => "大于",
        BinaryOp::LessEqual => "小于等于",
        BinaryOp::GreaterEqual => "大于等于",
    }
}

fn canonical_operand(expr: &FormulaExpr, position: Position) -> String {
    let body = expr.canonical_source();
    if expr.needs_parentheses(position) {
        format!("({body})")
    } else {
        body
    }
}

fn spoken_operand(expr: &FormulaExpr, position: Position) -> String {
    let body = spoken_expression(expr);
    if expr.needs_parentheses(position) {
        format!("（{body}）")
    } else {
        body
    }
}

fn spoken_expression(expr: &FormulaExpr) -> String {
    match expr {
        FormulaExpr::Number(value) => value.clone(),
        FormulaExpr::Identifier(name) => name.clone(),
        FormulaExpr::Unary { op, operand } => format!(
            "{}{}",
            match op {
                UnaryOp::Plus => "正 ",
                UnaryOp::Minus => "负 ",
            },
            spoken_operand(operand, Position::Sign)
        ),
        FormulaExpr::Binary { op, left, right } => format!(
            "{} {} {}",
            spoken_operand(left, Position::Left(*op)),
            binary_word(*op),
            spoken_operand(right, Position::Right(*op))
        ),
        FormulaExpr::RelationChain { terms, relations } => {
            let mut reading = String::new();
            for (index, term) in terms.iter().enumerate() {
                if index > 0 {
                    reading.push(' ');
                    reading.push_str(binary_word(relations[index - 1]));
                    reading.push(' ');
                }
                let position = if index == 0 {
                    Position::Left(relations[0])
                } else if index + 1 == terms.len() {
                    Position::Right(relations[index - 1])
                } else {
                    Position::Left(relations[index - 1])
                };
                reading.push_str(&spoken_operand(term, position));
            }
            reading
        }
        FormulaExpr::Script { base, sub, sup } => {
            let base = spoken_operand(base, Position::Base);
            match (sub, sup) {
                (Some(sub), Some(sup)) => format!(
                    "{base} 下标 {}，上标 {}",
                    spoken_operand(sub, Position::Sign),
                    spoken_operand(sup, Position::Sign)
                ),
                (Some(sub), None) => {
                    format!("{base} 下标 {}", spoken_operand(sub, Position::Sign))
                }
                (None, Some(sup)) => {
                    format!("{base} 的 {} 次方", spoken_operand(sup, Position::Sign))
                }
                (None, None) => base,
            }
        }
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Parentheses,
            expr,
        } => format!("（{}）", spoken_expression(expr)),
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Braces,
            expr,
        } => spoken_expression(expr),
        FormulaExpr::Sqrt(expr) => format!("根号下 {}", spoken_expression(expr)),
        FormulaExpr::Fraction {
            numerator,
            denominator,
        } => format!(
            "分数，分子为 {}，分母为 {}",
            spoken_expression(numerator),
            spoken_expression(denominator)
        ),
        FormulaExpr::Function { name, argument } => {
            format!("{} 作用于 {}", name.as_str(), spoken_expression(argument))
        }
        FormulaExpr::Apply { function, argument } => {
            format!("{} 作用于 {}", function, spoken_expression(argument))
        }
        FormulaExpr::Sum {
            index,
            lower,
            upper,
            body,
        } => format!(
            "从 {} 等于 {} 到 {} 对 {} 求和",
            index,
            spoken_expression(lower),
            spoken_expression(upper),
            spoken_expression(body)
        ),
        FormulaExpr::Points(labels) => labels
            .iter()
            .map(|label| format!("点 {label}"))
            .collect::<Vec<_>>()
            .join("、"),
    }
}

pub(crate) fn parse_formula(source: &str) -> Result<FormulaExpr, ()> {
    if source.is_empty() || source.len() > MAX_FORMULA_BYTES || !source.is_ascii() {
        return Err(());
    }
    let mut parser = Parser {
        source,
        position: 0,
        nodes: 0,
    };
    parser.skip_whitespace();
    let expression = parser.parse_expression(0)?;
    parser.skip_whitespace();
    if parser.position == source.len() {
        Ok(expression.expr)
    } else {
        Err(())
    }
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
    nodes: usize,
}

// Parser recursion bounds descent, but a loop can also grow the left subtree.
struct Parsed {
    expr: FormulaExpr,
    height: usize,
}

impl<'a> Parser<'a> {
    fn node(&mut self, height: usize, build: impl FnOnce() -> FormulaExpr) -> Result<Parsed, ()> {
        if height > MAX_FORMULA_DEPTH || self.nodes >= MAX_FORMULA_NODES {
            return Err(());
        }
        self.nodes += 1;
        Ok(Parsed {
            expr: build(),
            height,
        })
    }

    fn binary(&mut self, op: BinaryOp, left: Parsed, right: Parsed) -> Result<Parsed, ()> {
        self.node(1 + left.height.max(right.height), || FormulaExpr::Binary {
            op,
            left: Box::new(left.expr),
            right: Box::new(right.expr),
        })
    }

    fn bytes(&self) -> &[u8] {
        self.source.as_bytes()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes().get(self.position).copied()
    }

    fn peek_next(&self) -> Option<u8> {
        self.bytes().get(self.position + 1).copied()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    fn consume(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn check_depth(depth: usize) -> Result<(), ()> {
        if depth <= MAX_FORMULA_DEPTH {
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_expression(&mut self, depth: usize) -> Result<Parsed, ()> {
        Self::check_depth(depth)?;
        self.parse_relation(depth)
    }

    fn parse_relation(&mut self, depth: usize) -> Result<Parsed, ()> {
        let left = self.parse_additive(depth)?;
        let mut terms = vec![left];
        let mut relations = Vec::new();
        loop {
            self.skip_whitespace();
            let op = match (self.peek(), self.peek_next()) {
                (Some(b'<'), Some(b'=')) => Some((BinaryOp::LessEqual, 2)),
                (Some(b'>'), Some(b'=')) => Some((BinaryOp::GreaterEqual, 2)),
                (Some(b'='), _) => Some((BinaryOp::Equal, 1)),
                (Some(b'<'), _) => Some((BinaryOp::Less, 1)),
                (Some(b'>'), _) => Some((BinaryOp::Greater, 1)),
                _ => None,
            };
            let Some((op, width)) = op else {
                break;
            };
            if relations.first().is_some_and(|first| *first != op) {
                return Err(());
            }
            self.position += width;
            relations.push(op);
            terms.push(self.parse_additive(depth)?);
        }
        if relations.is_empty() {
            return Ok(terms.pop().expect("left term exists"));
        }
        if relations.len() == 1 {
            let right = terms.pop().expect("right term exists");
            let left = terms.pop().expect("left term exists");
            return self.binary(relations[0], left, right);
        }
        let mut height = 0;
        let mut expressions = Vec::with_capacity(terms.len());
        for term in terms {
            height = height.max(term.height);
            expressions.push(term.expr);
        }
        self.node(height + 1, || FormulaExpr::RelationChain {
            terms: expressions,
            relations,
        })
    }

    fn parse_additive(&mut self, depth: usize) -> Result<Parsed, ()> {
        let mut expression = self.parse_multiplicative(depth)?;
        loop {
            self.skip_whitespace();
            let op = match self.peek() {
                Some(b'+') => BinaryOp::Add,
                Some(b'-') => BinaryOp::Subtract,
                _ => break,
            };
            self.position += 1;
            let right = self.parse_multiplicative(depth)?;
            expression = self.binary(op, expression, right)?;
        }
        Ok(expression)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> Result<Parsed, ()> {
        let mut expression = self.parse_signed(depth, true)?;
        loop {
            self.skip_whitespace();
            let op = match self.peek() {
                Some(b'*') => BinaryOp::Multiply,
                Some(b'/') => BinaryOp::Divide,
                _ => break,
            };
            self.position += 1;
            let right = self.parse_signed(depth, true)?;
            expression = self.binary(op, expression, right)?;
        }
        Ok(expression)
    }

    fn parse_signed(&mut self, depth: usize, scripts: bool) -> Result<Parsed, ()> {
        Self::check_depth(depth)?;
        self.skip_whitespace();
        let op = match self.peek() {
            Some(b'+') => Some(UnaryOp::Plus),
            Some(b'-') => Some(UnaryOp::Minus),
            _ => None,
        };
        if let Some(op) = op {
            self.position += 1;
            let operand = self.parse_signed(depth + 1, scripts)?;
            return self.node(operand.height + 1, || FormulaExpr::Unary {
                op,
                operand: Box::new(operand.expr),
            });
        }
        if scripts {
            self.parse_script(depth)
        } else {
            self.parse_primary(depth)
        }
    }

    fn parse_script(&mut self, depth: usize) -> Result<Parsed, ()> {
        let base = self.parse_primary(depth)?;
        let mut height = base.height;
        let mut sub = None;
        let mut sup = None;
        loop {
            self.skip_whitespace();
            let slot = match self.peek() {
                Some(b'_') => &mut sub,
                Some(b'^') => &mut sup,
                _ => break,
            };
            if slot.is_some() {
                return Err(());
            }
            self.position += 1;
            let operand = self.parse_signed(depth + 1, false)?;
            height = height.max(operand.height);
            *slot = Some(Box::new(operand.expr));
        }
        if sub.is_none() && sup.is_none() {
            Ok(base)
        } else {
            self.node(height + 1, || FormulaExpr::Script {
                base: Box::new(base.expr),
                sub,
                sup,
            })
        }
    }

    fn parse_identifier_token(&mut self) -> Result<&'a str, ()> {
        self.skip_whitespace();
        let start = self.position;
        if !self.peek().is_some_and(|byte| byte.is_ascii_alphabetic()) {
            return Err(());
        }
        self.position += 1;
        while self.peek().is_some_and(|byte| byte.is_ascii_alphanumeric()) {
            self.position += 1;
        }
        Ok(&self.source[start..self.position])
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Parsed, ()> {
        Self::check_depth(depth)?;
        self.skip_whitespace();
        match self.peek() {
            Some(byte) if byte.is_ascii_alphabetic() => {
                let start = self.position;
                self.position += 1;
                while self.peek().is_some_and(|next| next.is_ascii_alphanumeric()) {
                    self.position += 1;
                }
                let name = &self.source[start..self.position];
                self.skip_whitespace();
                if self.peek() == Some(b'(') {
                    self.parse_call(name, depth)
                } else {
                    self.node(0, || FormulaExpr::Identifier(name.to_string()))
                }
            }
            Some(byte) if byte.is_ascii_digit() => self.parse_number(),
            Some(b'(') => self.parse_group(GroupDelimiter::Parentheses, b')', depth),
            Some(b'{') => self.parse_group(GroupDelimiter::Braces, b'}', depth),
            _ => Err(()),
        }
    }

    fn parse_number(&mut self) -> Result<Parsed, ()> {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if !self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(());
            }
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.position += 1;
            }
        }
        let value = &self.source[start..self.position];
        self.node(0, || FormulaExpr::Number(value.to_string()))
    }

    fn parse_group(
        &mut self,
        delimiter: GroupDelimiter,
        close: u8,
        depth: usize,
    ) -> Result<Parsed, ()> {
        self.position += 1;
        let expr = self.parse_expression(depth + 1)?;
        self.skip_whitespace();
        if !self.consume(close) {
            return Err(());
        }
        self.node(expr.height + 1, || FormulaExpr::Group {
            delimiter,
            expr: Box::new(expr.expr),
        })
    }

    fn parse_call(&mut self, name: &str, depth: usize) -> Result<Parsed, ()> {
        self.position += 1;
        match name {
            "sqrt" => {
                let argument = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                self.node(argument.height + 1, || {
                    FormulaExpr::Sqrt(Box::new(argument.expr))
                })
            }
            "frac" => {
                let numerator = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b',') {
                    return Err(());
                }
                let denominator = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                self.node(1 + numerator.height.max(denominator.height), || {
                    FormulaExpr::Fraction {
                        numerator: Box::new(numerator.expr),
                        denominator: Box::new(denominator.expr),
                    }
                })
            }
            "apply" => {
                let function = self.parse_identifier_token()?;
                if function.len() != 1 || !function.bytes().all(|b| b.is_ascii_alphabetic()) {
                    return Err(());
                }
                self.skip_whitespace();
                if !self.consume(b',') {
                    return Err(());
                }
                let argument = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                let function = function.to_string();
                self.node(argument.height + 1, || FormulaExpr::Apply {
                    function,
                    argument: Box::new(argument.expr),
                })
            }
            "sum" => {
                let index = self.parse_identifier_token()?;
                if index.len() != 1 || !index.bytes().all(|b| b.is_ascii_alphabetic()) {
                    return Err(());
                }
                self.skip_whitespace();
                if !self.consume(b',') {
                    return Err(());
                }
                let lower = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b',') {
                    return Err(());
                }
                let upper = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b',') {
                    return Err(());
                }
                let body = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                if !contains_identifier(&body.expr, index)
                    || contains_identifier(&lower.expr, index)
                    || contains_identifier(&upper.expr, index)
                {
                    return Err(());
                }
                let index = index.to_string();
                let height = 1 + lower.height.max(upper.height).max(body.height);
                self.node(height, || FormulaExpr::Sum {
                    index,
                    lower: Box::new(lower.expr),
                    upper: Box::new(upper.expr),
                    body: Box::new(body.expr),
                })
            }
            "points" => {
                let mut labels = Vec::new();
                loop {
                    let label = self.parse_identifier_token()?;
                    if label.len() != 1 || !label.bytes().all(|b| b.is_ascii_uppercase()) {
                        return Err(());
                    }
                    labels.push(label.to_string());
                    self.skip_whitespace();
                    if self.consume(b',') {
                        if labels.len() >= MAX_POINT_LABELS {
                            return Err(());
                        }
                        continue;
                    }
                    if !self.consume(b')') {
                        return Err(());
                    }
                    break;
                }
                if labels.len() < 2 {
                    return Err(());
                }
                self.node(0, || FormulaExpr::Points(labels))
            }
            _ => {
                let Some(name) = MathFunction::from_name(name) else {
                    return Err(());
                };
                let argument = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                self.node(argument.height + 1, || FormulaExpr::Function {
                    name,
                    argument: Box::new(argument.expr),
                })
            }
        }
    }
}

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
            Self::Script { .. } => matches!(position, Position::Base),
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
            }
        }
        Ok(())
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
            },
            spoken_operand(right, Position::Right(*op))
        ),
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

impl Parser<'_> {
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
            return Ok(left);
        };
        self.position += width;
        let right = self.parse_additive(depth)?;
        self.binary(op, left, right)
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

//! Typed restricted-formula AST and recursive-descent parser.
//!
//! The grammar is intentionally small and ASCII-only. Parsing produces an
//! owned [`FormulaExpr`] tree that both edition emitters lower recursively, so
//! untrusted source text is never spliced directly into Typst math or MathML.

use std::fmt;

/// Maximum nesting depth for groups, calls, unary operators and scripts.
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

pub(crate) fn parse_formula(source: &str) -> Result<FormulaExpr, ()> {
    if source.is_empty() || !source.is_ascii() {
        return Err(());
    }
    let mut parser = Parser {
        source,
        position: 0,
    };
    parser.skip_whitespace();
    let expression = parser.parse_expression(0)?;
    parser.skip_whitespace();
    if parser.position == source.len() {
        Ok(expression)
    } else {
        Err(())
    }
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
}

impl Parser<'_> {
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

    fn parse_expression(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
        Self::check_depth(depth)?;
        self.parse_relation(depth)
    }

    fn parse_relation(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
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
        Ok(FormulaExpr::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn parse_additive(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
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
            expression = FormulaExpr::Binary {
                op,
                left: Box::new(expression),
                right: Box::new(right),
            };
        }
        Ok(expression)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
        let mut expression = self.parse_unary(depth)?;
        loop {
            self.skip_whitespace();
            let op = match self.peek() {
                Some(b'*') => BinaryOp::Multiply,
                Some(b'/') => BinaryOp::Divide,
                _ => break,
            };
            self.position += 1;
            let right = self.parse_unary(depth)?;
            expression = FormulaExpr::Binary {
                op,
                left: Box::new(expression),
                right: Box::new(right),
            };
        }
        Ok(expression)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
        Self::check_depth(depth)?;
        self.skip_whitespace();
        let op = match self.peek() {
            Some(b'+') => Some(UnaryOp::Plus),
            Some(b'-') => Some(UnaryOp::Minus),
            _ => None,
        };
        if let Some(op) = op {
            self.position += 1;
            let operand = self.parse_unary(depth + 1)?;
            return Ok(FormulaExpr::Unary {
                op,
                operand: Box::new(operand),
            });
        }
        self.parse_script(depth)
    }

    fn parse_script(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
        let base = self.parse_primary(depth)?;
        let mut sub = None;
        let mut sup = None;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'_') => {
                    if sub.is_some() {
                        return Err(());
                    }
                    self.position += 1;
                    sub = Some(Box::new(self.parse_script_operand(depth + 1)?));
                }
                Some(b'^') => {
                    if sup.is_some() {
                        return Err(());
                    }
                    self.position += 1;
                    sup = Some(Box::new(self.parse_script_operand(depth + 1)?));
                }
                _ => break,
            }
        }
        if sub.is_none() && sup.is_none() {
            Ok(base)
        } else {
            Ok(FormulaExpr::Script {
                base: Box::new(base),
                sub,
                sup,
            })
        }
    }

    fn parse_script_operand(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
        Self::check_depth(depth)?;
        self.skip_whitespace();
        let op = match self.peek() {
            Some(b'+') => Some(UnaryOp::Plus),
            Some(b'-') => Some(UnaryOp::Minus),
            _ => None,
        };
        if let Some(op) = op {
            self.position += 1;
            let operand = self.parse_script_operand(depth + 1)?;
            return Ok(FormulaExpr::Unary {
                op,
                operand: Box::new(operand),
            });
        }
        self.parse_primary(depth)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<FormulaExpr, ()> {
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
                    Ok(FormulaExpr::Identifier(name.to_string()))
                }
            }
            Some(byte) if byte.is_ascii_digit() => self.parse_number(),
            Some(b'(') => self.parse_group(GroupDelimiter::Parentheses, b')', depth),
            Some(b'{') => self.parse_group(GroupDelimiter::Braces, b'}', depth),
            _ => Err(()),
        }
    }

    fn parse_number(&mut self) -> Result<FormulaExpr, ()> {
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
        Ok(FormulaExpr::Number(
            self.source[start..self.position].to_string(),
        ))
    }

    fn parse_group(
        &mut self,
        delimiter: GroupDelimiter,
        close: u8,
        depth: usize,
    ) -> Result<FormulaExpr, ()> {
        self.position += 1;
        let expr = self.parse_expression(depth + 1)?;
        self.skip_whitespace();
        if !self.consume(close) {
            return Err(());
        }
        Ok(FormulaExpr::Group {
            delimiter,
            expr: Box::new(expr),
        })
    }

    fn parse_call(&mut self, name: &str, depth: usize) -> Result<FormulaExpr, ()> {
        self.position += 1;
        match name {
            "sqrt" => {
                let argument = self.parse_expression(depth + 1)?;
                self.skip_whitespace();
                if !self.consume(b')') {
                    return Err(());
                }
                Ok(FormulaExpr::Sqrt(Box::new(argument)))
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
                Ok(FormulaExpr::Fraction {
                    numerator: Box::new(numerator),
                    denominator: Box::new(denominator),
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
                Ok(FormulaExpr::Function {
                    name,
                    argument: Box::new(argument),
                })
            }
        }
    }
}

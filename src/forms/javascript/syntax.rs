//! Parse just the statement and expression grammar used by form actions.
//! No fallback to a host language, even in a branch that would be skipped.
use super::Value;
use anyhow::{Context, Result, bail, ensure};
use regex::{Regex, RegexBuilder};

pub(super) const MAX_DEPTH: usize = 24;
const MAX_TOKENS: usize = 1024;

#[derive(Clone, Debug)]
pub(in crate::forms) struct Program(pub(super) Vec<Statement>);

#[derive(Clone, Debug)]
pub(super) enum Statement {
    Block(Vec<Statement>),
    If(Expr, Box<Statement>, Option<Box<Statement>>),
    Assign(String, String, Expr),
    Run(Expr),
}

#[derive(Clone, Debug)]
pub(super) enum Expr {
    Literal(Value),
    Read(String),
    Property(Box<Expr>, String),
    Call(String, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Matches(Regex, Box<Expr>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Choose(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Symbol(&'static str),
    Text(String),
    Number(f64),
    Pattern(String, bool),
    End,
}

fn quoted(input: &mut &str, quote: char) -> Result<String> {
    let mut text = String::new();
    while let Some(ch) = input.chars().next() {
        *input = &input[ch.len_utf8()..];
        match ch {
            c if c == quote => return Ok(text),
            '\n' | '\r' => bail!("Unterminated string"),
            '\\' => {
                let escaped = input.chars().next().context("Incomplete escape")?;
                *input = &input[escaped.len_utf8()..];
                text.push(match escaped {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '\\' | '\'' | '"' | '/' => escaped,
                    'x' | 'u' => {
                        let n = if escaped == 'x' { 2 } else { 4 };
                        let hex = input.get(..n).context("Incomplete character escape")?;
                        let code = u32::from_str_radix(hex, 16)?;
                        *input = &input[n..];
                        char::from_u32(code).context("Invalid character escape")?
                    }
                    _ => bail!("Unsupported escape"),
                });
            }
            c => text.push(c),
        }
    }
    bail!("Unterminated string")
}

fn lex(mut s: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    const OPS: &[&str] = &[
        "===", "!==", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "(", ")", "{",
        "}", "[", "]", ";", ",", "?", ":", ".", "+", "-", "*", "/", "%", "!", "<", ">", "=",
    ];
    while !s.trim_start().is_empty() {
        s = s.trim_start();
        ensure!(tokens.len() < MAX_TOKENS, "Script has too many tokens");
        let c = s.as_bytes()[0];
        if s.starts_with("//") {
            s = &s[s
                .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                .unwrap_or(s.len())..];
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest.split_once("*/").context("Unterminated comment")?.1;
        } else if c == b'"' || c == b'\'' {
            s = &s[1..];
            tokens.push(Token::Text(quoted(&mut s, char::from(c))?));
        } else if c.is_ascii_alphabetic() || matches!(c, b'_' | b'$') {
            let len = s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'$'))
                .count();
            tokens.push(Token::Word(s[..len].into()));
            s = &s[len..];
        } else if c.is_ascii_digit()
            || c == b'.' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            let len = super::decimal_len(s);
            let number = s[..len].parse::<f64>()?;
            ensure!(number.is_finite(), "Numeric literal is out of range");
            tokens.push(Token::Number(number));
            s = &s[len..];
        } else if c == b'/'
            && !matches!(
                tokens.last(),
                Some(Token::Word(_) | Token::Number(_) | Token::Text(_) | Token::Symbol(")" | "]"))
            )
        {
            let mut escaped = false;
            let end = s[1..]
                .find(|c: char| {
                    let delimiter = !escaped && c == '/';
                    escaped = !escaped && c == '\\';
                    delimiter
                })
                .context("Unterminated pattern")?
                + 1;
            ensure!(end <= 257, "Validation pattern too large");
            let pattern = s[1..end].replace("\\/", "/");
            s = &s[end + 1..];
            let insensitive = s.starts_with('i');
            if insensitive {
                s = &s[1..];
            }
            tokens.push(Token::Pattern(pattern, insensitive));
        } else {
            ensure!(
                !s.starts_with("++") && !s.starts_with("--"),
                "Unsupported increment or decrement"
            );
            let op = OPS
                .iter()
                .find(|op| s.starts_with(**op))
                .context("Unsupported JavaScript token")?;
            tokens.push(Token::Symbol(op));
            s = &s[op.len()..];
        }
    }
    tokens.push(Token::End);
    Ok(tokens)
}

struct Parser {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    locals: Vec<(String, bool)>,
    patterns: usize,
}

impl Program {
    pub fn parse(source: &str) -> Result<Self> {
        let mut parser = Parser {
            tokens: lex(source)?.into_iter().peekable(),
            locals: vec![],
            patterns: 0,
        };
        let mut statements = vec![];
        while parser.tokens.peek() != Some(&Token::End) {
            statements.push(parser.statement(0)?);
        }
        Ok(Self(statements))
    }
}

impl Parser {
    fn eat(&mut self, sym: &str) -> bool {
        self.tokens
            .next_if(|t| matches!(t, Token::Symbol(s) if *s == sym))
            .is_some()
    }

    fn require(&mut self, sym: &str) -> Result<()> {
        ensure!(self.eat(sym), "Expected {sym}");
        Ok(())
    }

    fn word(&mut self, name: &str) -> bool {
        self.tokens
            .next_if(|t| matches!(t, Token::Word(s) if s == name))
            .is_some()
    }

    fn identifier(&mut self) -> Result<String> {
        match self.tokens.next() {
            Some(Token::Word(name)) => Ok(name),
            _ => bail!("Expected a name"),
        }
    }

    fn statement(&mut self, depth: usize) -> Result<Statement> {
        ensure!(depth < MAX_DEPTH, "Nested statements exceed the form limit");
        if self.eat(";") {
            return Ok(Statement::Block(vec![]));
        }
        if self.eat("{") {
            let mut block = Vec::new();
            while !self.eat("}") {
                block.push(self.statement(depth + 1)?);
            }
            return Ok(Statement::Block(block));
        }
        if self.word("if") {
            self.require("(")?;
            let test = self.expr(0, depth + 1)?;
            self.require(")")?;
            let yes = Box::new(self.statement(depth + 1)?);
            let no = if self.word("else") {
                Some(Box::new(self.statement(depth + 1)?))
            } else {
                None
            };
            return Ok(Statement::If(test, yes, no));
        }
        let constant = self.word("const");
        let lexical = constant || self.word("let");
        let statement = if lexical || self.word("var") {
            ensure!(
                !lexical || depth == 0,
                "Block-scoped declarations are unsupported"
            );
            let name = self.identifier()?;
            ensure!(
                self.locals.len() < 64
                    && !self.locals.iter().any(|(n, _)| n == &name)
                    && !matches!(
                        name.as_str(),
                        "event"
                            | "app"
                            | "this"
                            | "Math"
                            | "util"
                            | "true"
                            | "false"
                            | "null"
                            | "new"
                            | "Number"
                            | "String"
                    ),
                "Invalid or repeated variable"
            );
            let expr = if self.eat("=") {
                self.expr(0, depth + 1)?
            } else {
                ensure!(!constant, "A constant needs a value");
                Expr::Literal(Value::Undefined)
            };
            self.locals.push((name.clone(), constant));
            Statement::Assign(name, "=".into(), expr)
        } else {
            let expr = self.expr(0, depth + 1)?;
            if let Some(Token::Symbol(op)) = self
                .tokens
                .next_if(|t| matches!(t, Token::Symbol("=" | "+=" | "-=" | "*=" | "/=")))
            {
                let Expr::Read(name) = expr else {
                    bail!("Only event.value, event.rc and local variables can be assigned")
                };
                ensure!(
                    matches!(name.as_str(), "event.value" | "event.rc")
                        || self.locals.iter().any(|(n, c)| n == &name && !c),
                    "This property is read-only"
                );
                Statement::Assign(name, op.into(), self.expr(0, depth + 1)?)
            } else {
                Statement::Run(expr)
            }
        };
        ensure!(
            self.eat(";") || matches!(self.tokens.peek(), Some(Token::End | Token::Symbol("}"))),
            "Expected end of statement"
        );
        Ok(statement)
    }

    fn args(&mut self, depth: usize) -> Result<Vec<Expr>> {
        let mut args = vec![];
        if !self.eat(")") {
            loop {
                ensure!(args.len() < 128, "Too many arguments");
                args.push(self.expr(0, depth + 1)?);
                if self.eat(")") {
                    break;
                }
                self.require(",")?;
            }
        }
        Ok(args)
    }

    fn names(&mut self, end: &str) -> Result<Expr> {
        let mut names = Vec::new();
        loop {
            let Some(Token::Text(name)) = self.tokens.next() else {
                bail!("Expected a field name")
            };
            ensure!(names.len() < 128, "Too many field references");
            names.push(name);
            if self.eat(end) {
                break;
            }
            self.require(",")?;
        }
        Ok(Expr::Literal(Value::Names(names.into())))
    }

    fn primary(&mut self, depth: usize) -> Result<Expr> {
        Ok(match self.tokens.next() {
            Some(Token::Symbol("(")) => {
                let e = self.expr(0, depth + 1)?;
                self.require(")")?;
                e
            }
            Some(Token::Symbol("[")) => self.names("]")?,
            Some(Token::Symbol(op @ ("!" | "+" | "-"))) => {
                Expr::Unary(op.into(), Box::new(self.expr(7, depth + 1)?))
            }
            Some(Token::Number(n)) => Expr::Literal(Value::Number(n)),
            Some(Token::Text(s)) => Expr::Literal(Value::Text(s)),
            Some(Token::Pattern(p, i)) => {
                self.patterns += 1;
                ensure!(
                    self.patterns <= 4 && !p.contains("(?"),
                    "Unsupported validation pattern"
                );
                let re = RegexBuilder::new(&p)
                    .case_insensitive(i)
                    .unicode(false)
                    .nest_limit(12)
                    .size_limit(32_768)
                    .dfa_size_limit(32_768)
                    .build()
                    .context("Unsupported validation pattern")?;
                self.require(".")?;
                ensure!(self.word("test"), "Only pattern.test is supported");
                self.require("(")?;
                let arg = self.expr(0, depth + 1)?;
                self.require(")")?;
                Expr::Matches(re, Box::new(arg))
            }
            Some(Token::Word(mut name)) => {
                if name == "new" {
                    ensure!(self.word("Array"), "Constructors are unavailable");
                    name = "Array".into();
                }
                if matches!(name.as_str(), "event" | "Math" | "util" | "app" | "this") {
                    self.require(".")?;
                    name.push('.');
                    name.push_str(&self.identifier()?);
                }
                if self.eat("(") {
                    if name == "Array" {
                        return self.names(")");
                    }
                    ensure!(
                        super::functions::allowed(&name),
                        "Unsupported form function"
                    );
                    Expr::Call(name, self.args(depth)?)
                } else {
                    match name.as_str() {
                        "true" | "false" => Expr::Literal(Value::Bool(name == "true")),
                        "null" => Expr::Literal(Value::Null),
                        "undefined" => Expr::Literal(Value::Undefined),
                        "NaN" => Expr::Literal(Value::Number(f64::NAN)),
                        "event.value" | "event.rc" | "event.target" | "event.source"
                        | "event.willCommit" | "event.name" | "event.targetName" => {
                            Expr::Read(name)
                        }
                        _ if self.locals.iter().any(|(n, _)| n == &name) => Expr::Read(name),
                        _ => bail!("Unknown identifier in field script"),
                    }
                }
            }
            _ => bail!("Expected a JavaScript expression"),
        })
    }

    fn expr(&mut self, min: u8, mut depth: usize) -> Result<Expr> {
        ensure!(depth < MAX_DEPTH, "Expression nesting limit exceeded");
        let mut lhs = self.primary(depth)?;
        loop {
            depth += 1;
            ensure!(depth <= MAX_DEPTH, "Expression nesting limit exceeded");
            if self.eat(".") {
                let key = self.identifier()?;
                lhs = if self.eat("(") {
                    ensure!(
                        matches!(
                            key.as_str(),
                            "toFixed" | "toString" | "trim" | "toUpperCase" | "toLowerCase"
                        ),
                        "Unsupported method"
                    );
                    Expr::Method(Box::new(lhs), key, self.args(depth)?)
                } else {
                    ensure!(
                        matches!(key.as_str(), "name" | "value" | "valueAsString" | "length"),
                        "Unsupported property"
                    );
                    Expr::Property(Box::new(lhs), key)
                };
                continue;
            }
            if min == 0 && self.eat("?") {
                let yes = self.expr(0, depth)?;
                self.require(":")?;
                lhs = Expr::Choose(Box::new(lhs), Box::new(yes), Box::new(self.expr(0, depth)?));
                break;
            }
            let Some(Token::Symbol(op)) = self.tokens.peek() else {
                break;
            };
            let op = *op;
            let prec = match op {
                "||" => 1,
                "&&" => 2,
                "==" | "!=" | "===" | "!==" => 3,
                "<" | ">" | "<=" | ">=" => 4,
                "+" | "-" => 5,
                "*" | "/" | "%" => 6,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.tokens.next();
            lhs = Expr::Binary(
                op.into(),
                Box::new(lhs),
                Box::new(self.expr(prec + 1, depth)?),
            );
        }
        Ok(lhs)
    }
}

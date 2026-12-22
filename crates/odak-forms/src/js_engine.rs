use std::collections::HashMap;

use chrono::NaiveDate;
use odak_tr_locale::{
    equals_ignore_case_tr, format_number_tr, normalize_nfc, parse_date_tr, parse_number_tr,
    to_lowercase_tr, to_uppercase_tr,
};
use regex::Regex;

use crate::error::FormError;
use crate::model::{
    validate_turkish_tc_kimlik, CalcOp, CalculationSpec, FieldFormatKind, FieldValidationResult,
    FormFieldKind, FormFieldRecord, JsPreviewResult, ValidationSpec, VisibilityAction,
    VisibilityOp, VisibilityRule,
};

pub const JS_MAX_STEPS: usize = 20_000;
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    True,
    False,
    Null,
    Undefined,
    Var,
    Let,
    Const,
    If,
    Else,
    While,
    For,
    Return,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    QMark,
    Colon,
    PlusPlus,
    MinusMinus,
    EqEqEq,
    NotEqEq,
    EqEq,
    NotEq,
    Le,
    Ge,
    AndAnd,
    OrOr,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    Eq,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Lt,
    Gt,
    Bang,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, FormError> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        // Yorum satırları
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 < chars.len() {
                i += 2;
            } else {
                return Err(FormError::JsEval("Kapatılmamış blok yorum /* ... */.".into()));
            }
            continue;
        }
        // Sayı sabitleri
        if ch.is_ascii_digit()
            || (ch == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = i;
            let mut has_dot = ch == '.';
            i += 1;
            while i < chars.len() {
                let c = chars[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !has_dot {
                    has_dot = true;
                    i += 1;
                } else if (c == 'e' || c == 'E') && i + 1 < chars.len() {
                    i += 1;
                    if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    break;
                } else {
                    break;
                }
            }
            let slice: String = chars[start..i].iter().collect();
            let val: f64 = slice.parse().map_err(|_| {
                FormError::JsEval(format!("Geçersiz sayısal ifade: {slice}"))
            })?;
            out.push(Tok::Num(val));
            continue;
        }
        // Dize sabitleri
        if ch == '"' || ch == '\'' {
            let quote = ch;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let c = chars[i];
                if c == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                if c == '\\' && i + 1 < chars.len() {
                    i += 1;
                    let esc = chars[i];
                    match esc {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        '\'' => s.push('\''),
                        'u' if i + 4 < chars.len() => {
                            let hex: String = chars[i + 1..i + 5].iter().collect();
                            if let Ok(code) = u32::from_str_radix(&hex, 16) {
                                if let Some(u_ch) = char::from_u32(code) {
                                    s.push(u_ch);
                                    i += 4;
                                }
                            }
                        }
                        other => s.push(other),
                    }
                    i += 1;
                } else {
                    s.push(c);
                    i += 1;
                }
            }
            if !closed {
                return Err(FormError::JsEval("Kapatılmamış metin dizesi.".into()));
            }
            out.push(Tok::Str(normalize_nfc(&s)));
            continue;
        }
        // Tanımlayıcılar ve anahtar sözcükler
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            i += 1;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let tok = match word.as_str() {
                "true" => Tok::True,
                "false" => Tok::False,
                "null" => Tok::Null,
                "undefined" => Tok::Undefined,
                "var" => Tok::Var,
                "let" => Tok::Let,
                "const" => Tok::Const,
                "if" => Tok::If,
                "else" => Tok::Else,
                "while" => Tok::While,
                "for" => Tok::For,
                "return" => Tok::Return,
                _ => Tok::Ident(word),
            };
            out.push(tok);
            continue;
        }

        // Çok karakterli işleçler
        let rem2: Option<(char, char)> = if i + 1 < chars.len() {
            Some((ch, chars[i + 1]))
        } else {
            None
        };
        let rem3: Option<(char, char, char)> = if i + 2 < chars.len() {
            Some((ch, chars[i + 1], chars[i + 2]))
        } else {
            None
        };

        if let Some(('=', '=', '=')) = rem3 {
            out.push(Tok::EqEqEq);
            i += 3;
            continue;
        }
        if let Some(('!', '=', '=')) = rem3 {
            out.push(Tok::NotEqEq);
            i += 3;
            continue;
        }
        match rem2 {
            Some(('+', '+')) => {
                out.push(Tok::PlusPlus);
                i += 2;
                continue;
            }
            Some(('-', '-')) => {
                out.push(Tok::MinusMinus);
                i += 2;
                continue;
            }
            Some(('=', '=')) => {
                out.push(Tok::EqEq);
                i += 2;
                continue;
            }
            Some(('!', '=')) => {
                out.push(Tok::NotEq);
                i += 2;
                continue;
            }
            Some(('<', '=')) => {
                out.push(Tok::Le);
                i += 2;
                continue;
            }
            Some(('>', '=')) => {
                out.push(Tok::Ge);
                i += 2;
                continue;
            }
            Some(('&', '&')) => {
                out.push(Tok::AndAnd);
                i += 2;
                continue;
            }
            Some(('|', '|')) => {
                out.push(Tok::OrOr);
                i += 2;
                continue;
            }
            Some(('+', '=')) => {
                out.push(Tok::PlusEq);
                i += 2;
                continue;
            }
            Some(('-', '=')) => {
                out.push(Tok::MinusEq);
                i += 2;
                continue;
            }
            Some(('*', '=')) => {
                out.push(Tok::StarEq);
                i += 2;
                continue;
            }
            Some(('/', '=')) => {
                out.push(Tok::SlashEq);
                i += 2;
                continue;
            }
            _ => {}
        }

        let single = match ch {
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '{' => Tok::LBrace,
            '}' => Tok::RBrace,
            '[' => Tok::LBracket,
            ']' => Tok::RBracket,
            ';' => Tok::Semi,
            ',' => Tok::Comma,
            '.' => Tok::Dot,
            '?' => Tok::QMark,
            ':' => Tok::Colon,
            '=' => Tok::Eq,
            '+' => Tok::Plus,
            '-' => Tok::Minus,
            '*' => Tok::Star,
            '/' => Tok::Slash,
            '%' => Tok::Percent,
            '<' => Tok::Lt,
            '>' => Tok::Gt,
            '!' => Tok::Bang,
            other => {
                return Err(FormError::JsEval(format!(
                    "Desteklenmeyen JS karakteri: '{other}'"
                )));
            }
        };
        out.push(single);
        i += 1;
    }

    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
    Undefined,
    Ident(String),
    Array(Vec<Expr>),
    ObjectLit(Vec<(String, Expr)>),
    Member { obj: Box<Expr>, prop: String },
    Index { obj: Box<Expr>, idx: Box<Expr> },
    Call { callee: Box<Expr>, args: Vec<Expr> },
    Unary { op: UnaryOp, expr: Box<Expr> },
    Update { target: Box<Expr>, inc: bool, prefix: bool },
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr> },
    Assign { op: AssignOp, target: Box<Expr>, value: Box<Expr> },
    Ternary { cond: Box<Expr>, then_e: Box<Expr>, else_e: Box<Expr> },
}

#[derive(Debug, Clone, Copy)]
enum UnaryOp {
    Neg,
    Pos,
    Not,
}

#[derive(Debug, Clone, Copy)]
enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, Copy)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    StrictEq,
    Neq,
    StrictNeq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone)]
enum Stmt {
    VarDecl { name: String, init: Option<Expr> },
    Block(Vec<Stmt>),
    If { cond: Expr, then_b: Box<Stmt>, else_b: Option<Box<Stmt>> },
    While { cond: Expr, body: Box<Stmt> },
    For { init: Option<Box<Stmt>>, cond: Option<Expr>, post: Option<Expr>, body: Box<Stmt> },
    Return(Option<Expr>),
    Expr(Expr),
    Empty,
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn new(toks: Vec<Tok>) -> Self {
        Self { toks, pos: 0 }
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        if self.pos < self.toks.len() {
            let t = self.toks[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }

    fn matches(&mut self, target: &Tok) -> bool {
        if self.peek() == Some(target) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, target: &Tok, msg: &str) -> Result<(), FormError> {
        if self.matches(target) {
            Ok(())
        } else {
            Err(FormError::JsEval(msg.into()))
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, FormError> {
        let mut stmts = Vec::new();
        while self.peek().is_some() {
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn consume_semi(&mut self) {
        let _ = self.matches(&Tok::Semi);
    }

    fn parse_stmt(&mut self) -> Result<Stmt, FormError> {
        match self.peek() {
            Some(Tok::Semi) => {
                self.pos += 1;
                Ok(Stmt::Empty)
            }
            Some(Tok::LBrace) => self.parse_block(),
            Some(Tok::Var) | Some(Tok::Let) | Some(Tok::Const) => {
                self.pos += 1;
                let s = self.parse_var_decl()?;
                self.consume_semi();
                Ok(s)
            }
            Some(Tok::If) => {
                self.pos += 1;
                self.expect(&Tok::LParen, "if koşulu için '(' bekleniyordu.")?;
                let cond = self.parse_expr()?;
                self.expect(&Tok::RParen, "if koşulu için ')' bekleniyordu.")?;
                let then_b = Box::new(self.parse_stmt()?);
                let else_b = if self.matches(&Tok::Else) {
                    Some(Box::new(self.parse_stmt()?))
                } else {
                    None
                };
                Ok(Stmt::If { cond, then_b, else_b })
            }
            Some(Tok::While) => {
                self.pos += 1;
                self.expect(&Tok::LParen, "while koşulu için '(' bekleniyordu.")?;
                let cond = self.parse_expr()?;
                self.expect(&Tok::RParen, "while koşulu için ')' bekleniyordu.")?;
                let body = Box::new(self.parse_stmt()?);
                Ok(Stmt::While { cond, body })
            }
            Some(Tok::For) => {
                self.pos += 1;
                self.expect(&Tok::LParen, "for döngüsü için '(' bekleniyordu.")?;
                let init = if self.matches(&Tok::Semi) {
                    None
                } else if matches!(self.peek(), Some(Tok::Var) | Some(Tok::Let) | Some(Tok::Const)) {
                    self.pos += 1;
                    let decl = self.parse_var_decl()?;
                    self.expect(&Tok::Semi, "for başlatıcı sonrası ';' bekleniyordu.")?;
                    Some(Box::new(decl))
                } else {
                    let e = self.parse_expr()?;
                    self.expect(&Tok::Semi, "for başlatıcı sonrası ';' bekleniyordu.")?;
                    Some(Box::new(Stmt::Expr(e)))
                };
                let cond = if self.matches(&Tok::Semi) {
                    None
                } else {
                    let c = self.parse_expr()?;
                    self.expect(&Tok::Semi, "for koşulu sonrası ';' bekleniyordu.")?;
                    Some(c)
                };
                let post = if self.matches(&Tok::RParen) {
                    None
                } else {
                    let p = self.parse_expr()?;
                    self.expect(&Tok::RParen, "for başlığı için ')' bekleniyordu.")?;
                    Some(p)
                };
                let body = Box::new(self.parse_stmt()?);
                Ok(Stmt::For { init, cond, post, body })
            }
            Some(Tok::Return) => {
                self.pos += 1;
                let expr = if matches!(self.peek(), Some(Tok::Semi) | Some(Tok::RBrace) | None) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.consume_semi();
                Ok(Stmt::Return(expr))
            }
            _ => {
                let expr = self.parse_expr()?;
                self.consume_semi();
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn parse_var_decl(&mut self) -> Result<Stmt, FormError> {
        let mut stmts = Vec::new();
        loop {
            let name = match self.next() {
                Some(Tok::Ident(id)) => id,
                _ => return Err(FormError::JsEval("Değişken adı bekleniyordu.".into())),
            };
            let init = if self.matches(&Tok::Eq) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            stmts.push(Stmt::VarDecl { name, init });
            if !self.matches(&Tok::Comma) {
                break;
            }
        }
        if stmts.len() == 1 {
            Ok(stmts.into_iter().next().unwrap())
        } else {
            Ok(Stmt::Block(stmts))
        }
    }

    fn parse_block(&mut self) -> Result<Stmt, FormError> {
        self.expect(&Tok::LBrace, "'{' bekleniyordu.")?;
        let mut out = Vec::new();
        while !self.matches(&Tok::RBrace) {
            if self.peek().is_none() {
                return Err(FormError::JsEval("Kapatılmamış kod bloğu '}'.".into()));
            }
            out.push(self.parse_stmt()?);
        }
        Ok(Stmt::Block(out))
    }

    fn parse_expr(&mut self) -> Result<Expr, FormError> {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Result<Expr, FormError> {
        let left = self.parse_ternary()?;
        let op = match self.peek() {
            Some(Tok::Eq) => Some(AssignOp::Set),
            Some(Tok::PlusEq) => Some(AssignOp::Add),
            Some(Tok::MinusEq) => Some(AssignOp::Sub),
            Some(Tok::StarEq) => Some(AssignOp::Mul),
            Some(Tok::SlashEq) => Some(AssignOp::Div),
            _ => None,
        };
        if let Some(aop) = op {
            self.pos += 1;
            let right = self.parse_assign()?;
            return Ok(Expr::Assign {
                op: aop,
                target: Box::new(left),
                value: Box::new(right),
            });
        }
        Ok(left)
    }

    fn parse_ternary(&mut self) -> Result<Expr, FormError> {
        let cond = self.parse_or()?;
        if self.matches(&Tok::QMark) {
            let then_e = self.parse_assign()?;
            self.expect(&Tok::Colon, "Üçlü koşullu ifade için ':' bekleniyordu.")?;
            let else_e = self.parse_assign()?;
            return Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_e: Box::new(then_e),
                else_e: Box::new(else_e),
            });
        }
        Ok(cond)
    }

    fn parse_or(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_and()?;
        while self.matches(&Tok::OrOr) {
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_eq()?;
        while self.matches(&Tok::AndAnd) {
            let right = self.parse_eq()?;
            left = Expr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_eq(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_rel()?;
        loop {
            let op = match self.peek() {
                Some(Tok::EqEq) => BinOp::Eq,
                Some(Tok::EqEqEq) => BinOp::StrictEq,
                Some(Tok::NotEq) => BinOp::Neq,
                Some(Tok::NotEqEq) => BinOp::StrictNeq,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_rel()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_rel(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Lt) => BinOp::Lt,
                Some(Tok::Le) => BinOp::Le,
                Some(Tok::Gt) => BinOp::Gt,
                Some(Tok::Ge) => BinOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_add()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_mul()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, FormError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => BinOp::Mul,
                Some(Tok::Slash) => BinOp::Div,
                Some(Tok::Percent) => BinOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, FormError> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.pos += 1;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Tok::Plus) => {
                self.pos += 1;
                Ok(Expr::Unary {
                    op: UnaryOp::Pos,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Tok::Bang) => {
                self.pos += 1;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Tok::PlusPlus) => {
                self.pos += 1;
                Ok(Expr::Update {
                    target: Box::new(self.parse_unary()?),
                    inc: true,
                    prefix: true,
                })
            }
            Some(Tok::MinusMinus) => {
                self.pos += 1;
                Ok(Expr::Update {
                    target: Box::new(self.parse_unary()?),
                    inc: false,
                    prefix: true,
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, FormError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.matches(&Tok::Dot) {
                let prop = match self.next() {
                    Some(Tok::Ident(id)) => id,
                    _ => return Err(FormError::JsEval("'.' sonrası özellik adı bekleniyordu.".into())),
                };
                expr = Expr::Member {
                    obj: Box::new(expr),
                    prop,
                };
            } else if self.matches(&Tok::LBracket) {
                let idx = self.parse_expr()?;
                self.expect(&Tok::RBracket, "Dizin erişimi için ']' bekleniyordu.")?;
                expr = Expr::Index {
                    obj: Box::new(expr),
                    idx: Box::new(idx),
                };
            } else if self.matches(&Tok::LParen) {
                let mut args = Vec::new();
                if !self.matches(&Tok::RParen) {
                    loop {
                        args.push(self.parse_expr()?);
                        if !self.matches(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(&Tok::RParen, "Fonksiyon çağrısı için ')' bekleniyordu.")?;
                }
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else if self.matches(&Tok::PlusPlus) {
                expr = Expr::Update {
                    target: Box::new(expr),
                    inc: true,
                    prefix: false,
                };
            } else if self.matches(&Tok::MinusMinus) {
                expr = Expr::Update {
                    target: Box::new(expr),
                    inc: false,
                    prefix: false,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, FormError> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::True) => Ok(Expr::Bool(true)),
            Some(Tok::False) => Ok(Expr::Bool(false)),
            Some(Tok::Null) => Ok(Expr::Null),
            Some(Tok::Undefined) => Ok(Expr::Undefined),
            Some(Tok::Ident(s)) => Ok(Expr::Ident(s)),
            Some(Tok::LParen) => {
                let e = self.parse_expr()?;
                self.expect(&Tok::RParen, "Parantez ')' bekleniyordu.")?;
                Ok(e)
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                if !self.matches(&Tok::RBracket) {
                    loop {
                        items.push(self.parse_expr()?);
                        if !self.matches(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(&Tok::RBracket, "Dizi kapatma ']' bekleniyordu.")?;
                }
                Ok(Expr::Array(items))
            }
            Some(Tok::LBrace) => {
                let mut pairs = Vec::new();
                if !self.matches(&Tok::RBrace) {
                    loop {
                        let key = match self.next() {
                            Some(Tok::Ident(k)) | Some(Tok::Str(k)) => k,
                            _ => return Err(FormError::JsEval("Nesne anahtarı bekleniyordu.".into())),
                        };
                        self.expect(&Tok::Colon, "Nesne özelliğinde ':' bekleniyordu.")?;
                        let val = self.parse_expr()?;
                        pairs.push((key, val));
                        if !self.matches(&Tok::Comma) {
                            break;
                        }
                        if matches!(self.peek(), Some(Tok::RBrace)) {
                            break;
                        }
                    }
                    self.expect(&Tok::RBrace, "Nesne kapatma '}' bekleniyordu.")?;
                }
                Ok(Expr::ObjectLit(pairs))
            }
            other => Err(FormError::JsEval(format!(
                "Beklenmeyen JS simgesi: {other:?}"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
enum JsVal {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Array(Vec<JsVal>),
    Obj(HashMap<String, JsVal>),
    FieldRef(String),
    EventObj,
    DisplayObj,
    MathObj,
    ThisDoc,
}

impl JsVal {
    fn as_bool(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0 && !n.is_nan(),
            Self::Str(s) => !s.is_empty(),
            Self::Array(_) | Self::Obj(_) | Self::FieldRef(_) | Self::EventObj | Self::DisplayObj | Self::MathObj | Self::ThisDoc => true,
        }
    }

    fn as_num(&self) -> f64 {
        match self {
            Self::Undefined => f64::NAN,
            Self::Null => 0.0,
            Self::Bool(true) => 1.0,
            Self::Bool(false) => 0.0,
            Self::Num(n) => *n,
            Self::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    0.0
                } else {
                    parse_flexible_number(t).unwrap_or(f64::NAN)
                }
            }
            _ => f64::NAN,
        }
    }

    fn as_str(&self) -> String {
        match self {
            Self::Undefined => String::new(),
            Self::Null => "null".to_string(),
            Self::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Self::Num(n) => format_js_number(*n),
            Self::Str(s) => s.clone(),
            Self::Array(items) => items.iter().map(Self::as_str).collect::<Vec<_>>().join(","),
            _ => "[object Object]".to_string(),
        }
    }
}

fn format_js_number(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_string()
    } else if n.is_infinite() {
        if n.is_sign_negative() { "-Infinity".into() } else { "Infinity".into() }
    } else if (n - n.round()).abs() < 1e-12 && n.abs() < 1e15 {
        format!("{}", n.round() as i64)
    } else {
        let s = format!("{n:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Hem Türkçe (`1.250,50`, `%18`, `100,5 ₺`) hem İngilizce (`1250.50`) sayıları güvenle ayrıştırır.
pub fn parse_flexible_number(raw: &str) -> Option<f64> {
    let cleaned = raw
        .trim()
        .replace(['₺', '$', '€', '%', ' '], "");
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.contains(',') {
        return parse_number_tr(&cleaned).ok();
    }
    if let Ok(n) = cleaned.parse::<f64>() {
        if n.is_finite() {
            return Some(n);
        }
    }
    parse_number_tr(&cleaned).ok()
}

struct JsVm<'a> {
    field_values: &'a HashMap<String, String>,
    field_hidden: &'a mut HashMap<String, bool>,
    event_value: JsVal,
    event_rc: bool,
    event_error: Option<String>,
    event_target_name: String,
    vars: HashMap<String, JsVal>,
    steps: usize,
    depth: usize,
}

enum ControlFlow {
    None(JsVal),
    Return(JsVal),
}

impl<'a> JsVm<'a> {
    fn tick(&mut self) -> Result<(), FormError> {
        self.steps += 1;
        if self.steps > JS_MAX_STEPS {
            return Err(FormError::JsEval(format!(
                "Korumalı JS adım sınırı aşıldı (>{JS_MAX_STEPS} adım — sonsuz döngü koruması)."
            )));
        }
        Ok(())
    }

    fn resolve_field_val(&self, name: &str) -> String {
        if let Some(v) = self.field_values.get(name) {
            return v.clone();
        }
        for (k, v) in self.field_values {
            if equals_ignore_case_tr(k, name) {
                return v.clone();
            }
        }
        String::new()
    }

    fn resolve_field_hidden(&self, name: &str) -> bool {
        if let Some(h) = self.field_hidden.get(name) {
            return *h;
        }
        for (k, h) in self.field_hidden.iter() {
            if equals_ignore_case_tr(k, name) {
                return *h;
            }
        }
        false
    }

    fn set_field_hidden(&mut self, name: &str, hidden: bool) {
        for (k, v) in self.field_hidden.iter_mut() {
            if equals_ignore_case_tr(k, name) {
                *v = hidden;
                return;
            }
        }
        self.field_hidden.insert(name.to_string(), hidden);
    }

    fn run_stmts(&mut self, stmts: &[Stmt]) -> Result<ControlFlow, FormError> {
        let mut last = JsVal::Undefined;
        for st in stmts {
            match self.exec_stmt(st)? {
                ControlFlow::None(v) => last = v,
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
            }
        }
        Ok(ControlFlow::None(last))
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<ControlFlow, FormError> {
        self.tick()?;
        if self.depth > MAX_DEPTH {
            return Err(FormError::JsEval("JS iç içe derinlik sınırı aşıldı.".into()));
        }
        self.depth += 1;
        let res = self.exec_stmt_inner(stmt);
        self.depth -= 1;
        res
    }

    fn exec_stmt_inner(&mut self, stmt: &Stmt) -> Result<ControlFlow, FormError> {
        match stmt {
            Stmt::Empty => Ok(ControlFlow::None(JsVal::Undefined)),
            Stmt::VarDecl { name, init } => {
                let val = match init {
                    Some(e) => self.eval_expr(e)?,
                    None => JsVal::Undefined,
                };
                self.vars.insert(name.clone(), val.clone());
                Ok(ControlFlow::None(val))
            }
            Stmt::Block(list) => self.run_stmts(list),
            Stmt::If { cond, then_b, else_b } => {
                if self.eval_expr(cond)?.as_bool() {
                    self.exec_stmt(then_b)
                } else if let Some(eb) = else_b {
                    self.exec_stmt(eb)
                } else {
                    Ok(ControlFlow::None(JsVal::Undefined))
                }
            }
            Stmt::While { cond, body } => {
                while self.eval_expr(cond)?.as_bool() {
                    self.tick()?;
                    if let ControlFlow::Return(v) = self.exec_stmt(body)? {
                        return Ok(ControlFlow::Return(v));
                    }
                }
                Ok(ControlFlow::None(JsVal::Undefined))
            }
            Stmt::For { init, cond, post, body } => {
                if let Some(i_stmt) = init {
                    self.exec_stmt(i_stmt)?;
                }
                loop {
                    self.tick()?;
                    if let Some(c) = cond {
                        if !self.eval_expr(c)?.as_bool() {
                            break;
                        }
                    }
                    if let ControlFlow::Return(v) = self.exec_stmt(body)? {
                        return Ok(ControlFlow::Return(v));
                    }
                    if let Some(p) = post {
                        self.eval_expr(p)?;
                    }
                }
                Ok(ControlFlow::None(JsVal::Undefined))
            }
            Stmt::Return(expr) => {
                let v = match expr {
                    Some(e) => self.eval_expr(e)?,
                    None => JsVal::Undefined,
                };
                Ok(ControlFlow::Return(v))
            }
            Stmt::Expr(e) => {
                let v = self.eval_expr(e)?;
                Ok(ControlFlow::None(v))
            }
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<JsVal, FormError> {
        self.tick()?;
        if self.depth > MAX_DEPTH {
            return Err(FormError::JsEval("JS ifade derinlik sınırı aşıldı.".into()));
        }
        self.depth += 1;
        let out = self.eval_expr_inner(expr);
        self.depth -= 1;
        out
    }

    fn eval_expr_inner(&mut self, expr: &Expr) -> Result<JsVal, FormError> {
        match expr {
            Expr::Num(n) => Ok(JsVal::Num(*n)),
            Expr::Str(s) => Ok(JsVal::Str(s.clone())),
            Expr::Bool(b) => Ok(JsVal::Bool(*b)),
            Expr::Null => Ok(JsVal::Null),
            Expr::Undefined => Ok(JsVal::Undefined),
            Expr::Ident(name) => Ok(match name.as_str() {
                "event" => JsVal::EventObj,
                "display" => JsVal::DisplayObj,
                "Math" => JsVal::MathObj,
                "this" => JsVal::ThisDoc,
                "NaN" => JsVal::Num(f64::NAN),
                "Infinity" => JsVal::Num(f64::INFINITY),
                other => self.vars.get(other).cloned().unwrap_or(JsVal::Undefined),
            }),
            Expr::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item)?);
                }
                Ok(JsVal::Array(out))
            }
            Expr::ObjectLit(pairs) => {
                let mut map = HashMap::new();
                for (k, v) in pairs {
                    map.insert(k.clone(), self.eval_expr(v)?);
                }
                Ok(JsVal::Obj(map))
            }
            Expr::Member { obj, prop } => {
                let o = self.eval_expr(obj)?;
                self.read_member(&o, prop)
            }
            Expr::Index { obj, idx } => {
                let o = self.eval_expr(obj)?;
                let k = self.eval_expr(idx)?;
                match o {
                    JsVal::Array(arr) => {
                        let index = k.as_num() as isize;
                        if index >= 0 && (index as usize) < arr.len() {
                            Ok(arr[index as usize].clone())
                        } else {
                            Ok(JsVal::Undefined)
                        }
                    }
                    JsVal::Obj(map) => Ok(map.get(&k.as_str()).cloned().unwrap_or(JsVal::Undefined)),
                    JsVal::Str(s) => {
                        let index = k.as_num() as isize;
                        if index >= 0 {
                            Ok(s.chars()
                                .nth(index as usize)
                                .map(|c| JsVal::Str(c.to_string()))
                                .unwrap_or(JsVal::Undefined))
                        } else {
                            Ok(JsVal::Undefined)
                        }
                    }
                    _ => Ok(JsVal::Undefined),
                }
            }
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr)?;
                Ok(match op {
                    UnaryOp::Neg => JsVal::Num(-v.as_num()),
                    UnaryOp::Pos => JsVal::Num(v.as_num()),
                    UnaryOp::Not => JsVal::Bool(!v.as_bool()),
                })
            }
            Expr::Update { target, inc, prefix } => {
                let delta = if *inc { 1.0 } else { -1.0 };
                let cur = self.eval_expr(target)?.as_num();
                let next = cur + delta;
                self.write_target(target, JsVal::Num(next))?;
                Ok(JsVal::Num(if *prefix { next } else { cur }))
            }
            Expr::Assign { op, target, value } => {
                let rhs = self.eval_expr(value)?;
                let final_val = match op {
                    AssignOp::Set => rhs,
                    AssignOp::Add => {
                        let lhs = self.eval_expr(target)?;
                        add_vals(lhs, rhs)
                    }
                    AssignOp::Sub => JsVal::Num(self.eval_expr(target)?.as_num() - rhs.as_num()),
                    AssignOp::Mul => JsVal::Num(self.eval_expr(target)?.as_num() * rhs.as_num()),
                    AssignOp::Div => JsVal::Num(self.eval_expr(target)?.as_num() / rhs.as_num()),
                };
                self.write_target(target, final_val.clone())?;
                Ok(final_val)
            }
            Expr::Binary { op, left, right } => match op {
                BinOp::And => {
                    let l = self.eval_expr(left)?;
                    if !l.as_bool() { Ok(l) } else { self.eval_expr(right) }
                }
                BinOp::Or => {
                    let l = self.eval_expr(left)?;
                    if l.as_bool() { Ok(l) } else { self.eval_expr(right) }
                }
                _ => {
                    let l = self.eval_expr(left)?;
                    let r = self.eval_expr(right)?;
                    Ok(eval_binary(*op, l, r))
                }
            },
            Expr::Ternary { cond, then_e, else_e } => {
                if self.eval_expr(cond)?.as_bool() {
                    self.eval_expr(then_e)
                } else {
                    self.eval_expr(else_e)
                }
            }
            Expr::Call { callee, args } => {
                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a)?);
                }
                self.eval_call(callee, eval_args)
            }
        }
    }

    fn read_member(&self, obj: &JsVal, prop: &str) -> Result<JsVal, FormError> {
        match obj {
            JsVal::EventObj => Ok(match prop {
                "value" => self.event_value.clone(),
                "rc" => JsVal::Bool(self.event_rc),
                "errorMessage" => self
                    .event_error
                    .as_ref()
                    .map(|s| JsVal::Str(s.clone()))
                    .unwrap_or_else(|| JsVal::Str(String::new())),
                "targetName" => JsVal::Str(self.event_target_name.clone()),
                _ => JsVal::Undefined,
            }),
            JsVal::DisplayObj => Ok(match prop {
                "visible" => JsVal::Num(0.0),
                "hidden" => JsVal::Num(1.0),
                "noPrint" => JsVal::Num(2.0),
                "noView" => JsVal::Num(3.0),
                _ => JsVal::Undefined,
            }),
            JsVal::FieldRef(name) => {
                let raw = self.resolve_field_val(name);
                match prop {
                    "value" => {
                        let t = raw.trim();
                        if t.is_empty() {
                            Ok(JsVal::Str(String::new()))
                        } else if t.eq_ignore_ascii_case("true") {
                            Ok(JsVal::Bool(true))
                        } else if t.eq_ignore_ascii_case("false") {
                            Ok(JsVal::Bool(false))
                        } else if let Some(n) = parse_flexible_number(t) {
                            Ok(JsVal::Num(n))
                        } else {
                            Ok(JsVal::Str(raw))
                        }
                    }
                    "valueAsString" => Ok(JsVal::Str(raw)),
                    "display" => Ok(JsVal::Num(if self.resolve_field_hidden(name) {
                        1.0
                    } else {
                        0.0
                    })),
                    "name" => Ok(JsVal::Str(name.clone())),
                    _ => Ok(JsVal::Undefined),
                }
            }
            JsVal::MathObj => Ok(match prop {
                "PI" => JsVal::Num(std::f64::consts::PI),
                "E" => JsVal::Num(std::f64::consts::E),
                _ => JsVal::Undefined,
            }),
            JsVal::Str(s) => Ok(match prop {
                "length" => JsVal::Num(s.chars().count() as f64),
                _ => JsVal::Undefined,
            }),
            JsVal::Array(arr) => Ok(match prop {
                "length" => JsVal::Num(arr.len() as f64),
                _ => JsVal::Undefined,
            }),
            JsVal::Obj(map) => Ok(map.get(prop).cloned().unwrap_or(JsVal::Undefined)),
            _ => Ok(JsVal::Undefined),
        }
    }

    fn write_target(&mut self, target: &Expr, val: JsVal) -> Result<(), FormError> {
        match target {
            Expr::Ident(name) => {
                self.vars.insert(name.clone(), val);
                Ok(())
            }
            Expr::Member { obj, prop } => {
                let receiver = self.eval_expr(obj)?;
                match receiver {
                    JsVal::EventObj => {
                        match prop.as_str() {
                            "value" => self.event_value = val,
                            "rc" => self.event_rc = val.as_bool(),
                            "errorMessage" => {
                                let s = val.as_str();
                                self.event_error = if s.is_empty() { None } else { Some(s) };
                            }
                            _ => {}
                        }
                        Ok(())
                    }
                    JsVal::FieldRef(field_name) => {
                        if prop == "display" {
                            let hidden = (val.as_num() as i64) == 1;
                            self.set_field_hidden(&field_name, hidden);
                        }
                        Ok(())
                    }
                    _ => Err(FormError::JsEval(format!(
                        "Salt okunur veya geçersiz özellik yazımı: '.{prop}'"
                    ))),
                }
            }
            _ => Err(FormError::JsEval("Geçersiz atama hedefi.".into())),
        }
    }

    fn eval_call(&mut self, callee: &Expr, args: Vec<JsVal>) -> Result<JsVal, FormError> {
        match callee {
            Expr::Ident(fn_name) => self.call_global_fn(fn_name, args),
            Expr::Member { obj, prop } => {
                let recv = self.eval_expr(obj)?;
                self.call_method(recv, prop, args)
            }
            _ => Err(FormError::JsEval("Çağrılabilir ifade bekleniyordu.".into())),
        }
    }

    fn call_global_fn(&mut self, fn_name: &str, args: Vec<JsVal>) -> Result<JsVal, FormError> {
        match fn_name {
            "getField" => {
                let name = args.first().map(JsVal::as_str).unwrap_or_default();
                Ok(JsVal::FieldRef(name))
            }
            "Number" | "parseFloat" => {
                let v = args.first().map(JsVal::as_num).unwrap_or(0.0);
                Ok(JsVal::Num(v))
            }
            "parseInt" => {
                let v = args.first().map(JsVal::as_num).unwrap_or(0.0);
                Ok(JsVal::Num(v.trunc()))
            }
            "String" => Ok(JsVal::Str(
                args.first().map(JsVal::as_str).unwrap_or_default(),
            )),
            "Boolean" => Ok(JsVal::Bool(
                args.first().map(JsVal::as_bool).unwrap_or(false),
            )),
            "isNaN" => Ok(JsVal::Bool(
                args.first().map(|v| v.as_num().is_nan()).unwrap_or(true),
            )),
            "isFinite" => Ok(JsVal::Bool(
                args.first().map(|v| v.as_num().is_finite()).unwrap_or(false),
            )),
            "parseNumberTr" => {
                let s = args.first().map(JsVal::as_str).unwrap_or_default();
                Ok(JsVal::Num(parse_flexible_number(&s).unwrap_or(0.0)))
            }
            "formatNumberTr" => {
                let num = args.first().map(JsVal::as_num).unwrap_or(0.0);
                let dec = args.get(1).map(|v| v.as_num().clamp(0.0, 6.0) as usize).unwrap_or(2);
                Ok(JsVal::Str(format_number_tr(num, dec)))
            }
            "parseDateTr" => {
                let s = args.first().map(JsVal::as_str).unwrap_or_default();
                Ok(JsVal::Bool(parse_date_tr(&s).is_ok()))
            }
            "toLowerTr" => Ok(JsVal::Str(to_lowercase_tr(
                &args.first().map(JsVal::as_str).unwrap_or_default(),
            ))),
            "toUpperTr" => Ok(JsVal::Str(to_uppercase_tr(
                &args.first().map(JsVal::as_str).unwrap_or_default(),
            ))),
            "AFSimple_Calculate" => {
                let op_str = args.first().map(JsVal::as_str).unwrap_or_else(|| "SUM".into());
                let names: Vec<String> = match args.get(1) {
                    Some(JsVal::Array(arr)) => arr.iter().map(JsVal::as_str).collect(),
                    Some(JsVal::Str(s)) => s
                        .split(',')
                        .map(|p| p.trim().to_string())
                        .filter(|p| !p.is_empty())
                        .collect(),
                    _ => Vec::new(),
                };
                let op = match op_str.trim().to_ascii_uppercase().as_str() {
                    "PRD" => CalcOp::Product,
                    "AVG" => CalcOp::Average,
                    "MIN" => CalcOp::Min,
                    "MAX" => CalcOp::Max,
                    _ => CalcOp::Sum,
                };
                let result = self.compute_af_simple(op, &names);
                self.event_value = JsVal::Num(result);
                Ok(JsVal::Num(result))
            }
            "AFRange_Validate" => {
                let b_gt = args.first().map(JsVal::as_bool).unwrap_or(false);
                let n_gt = args.get(1).map(JsVal::as_num).unwrap_or(f64::NEG_INFINITY);
                let b_lt = args.get(2).map(JsVal::as_bool).unwrap_or(false);
                let n_lt = args.get(3).map(JsVal::as_num).unwrap_or(f64::INFINITY);
                let cur = self.event_value.as_num();
                if !cur.is_nan() {
                    if b_gt && cur < n_gt {
                        self.event_rc = false;
                        self.event_error = Some(format!(
                            "Değer en az {} olmalıdır.",
                            format_number_tr(n_gt, 2)
                        ));
                    } else if b_lt && cur > n_lt {
                        self.event_rc = false;
                        self.event_error = Some(format!(
                            "Değer en fazla {} olmalıdır.",
                            format_number_tr(n_lt, 2)
                        ));
                    }
                }
                Ok(JsVal::Bool(self.event_rc))
            }
            "AFNumber_Format" => {
                let dec = args.first().map(|v| v.as_num().clamp(0.0, 6.0) as usize).unwrap_or(2);
                let num = self.event_value.as_num();
                if !num.is_nan() {
                    let s = format_number_tr(num, dec);
                    self.event_value = JsVal::Str(s.clone());
                    return Ok(JsVal::Str(s));
                }
                Ok(self.event_value.clone())
            }
            "AFPercent_Format" => {
                let dec = args.first().map(|v| v.as_num().clamp(0.0, 6.0) as usize).unwrap_or(1);
                let num = self.event_value.as_num();
                if !num.is_nan() {
                    let s = format!("%{}", format_number_tr(num * 100.0, dec));
                    self.event_value = JsVal::Str(s.clone());
                    return Ok(JsVal::Str(s));
                }
                Ok(self.event_value.clone())
            }
            "AFDate_FormatEx" => Ok(self.event_value.clone()),
            other => Err(FormError::JsEval(format!(
                "Tanımlı olmayan JS fonksiyonu: '{other}'"
            ))),
        }
    }

    fn compute_af_simple(&self, op: CalcOp, names: &[String]) -> f64 {
        if names.is_empty() {
            return 0.0;
        }
        let mut numeric_all = Vec::with_capacity(names.len());
        let mut numeric_non_empty = Vec::new();
        for name in names {
            let raw = self.resolve_field_val(name);
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                numeric_all.push(0.0);
            } else {
                let n = parse_flexible_number(trimmed).unwrap_or(0.0);
                numeric_all.push(n);
                numeric_non_empty.push(n);
            }
        }
        match op {
            CalcOp::Sum => numeric_all.into_iter().sum(),
            CalcOp::Product => numeric_all.into_iter().product(),
            CalcOp::Average => {
                if numeric_non_empty.is_empty() {
                    0.0
                } else {
                    numeric_non_empty.iter().sum::<f64>() / (numeric_non_empty.len() as f64)
                }
            }
            CalcOp::Min => numeric_non_empty
                .into_iter()
                .reduce(f64::min)
                .unwrap_or(0.0),
            CalcOp::Max => numeric_non_empty
                .into_iter()
                .reduce(f64::max)
                .unwrap_or(0.0),
        }
    }

    fn call_method(
        &mut self,
        recv: JsVal,
        method: &str,
        args: Vec<JsVal>,
    ) -> Result<JsVal, FormError> {
        match recv {
            JsVal::ThisDoc => {
                if method == "getField" {
                    let name = args.first().map(JsVal::as_str).unwrap_or_default();
                    return Ok(JsVal::FieldRef(name));
                }
                Ok(JsVal::Undefined)
            }
            JsVal::MathObj => {
                let a = args.first().map(JsVal::as_num).unwrap_or(f64::NAN);
                let b = args.get(1).map(JsVal::as_num).unwrap_or(f64::NAN);
                let res = match method {
                    "round" => a.round(),
                    "floor" => a.floor(),
                    "ceil" => a.ceil(),
                    "abs" => a.abs(),
                    "sqrt" => a.sqrt(),
                    "pow" => a.powf(b),
                    "min" => args
                        .iter()
                        .map(JsVal::as_num)
                        .reduce(f64::min)
                        .unwrap_or(f64::INFINITY),
                    "max" => args
                        .iter()
                        .map(JsVal::as_num)
                        .reduce(f64::max)
                        .unwrap_or(f64::NEG_INFINITY),
                    other => {
                        return Err(FormError::JsEval(format!("Bilinmeyen Math metodu: {other}")))
                    }
                };
                Ok(JsVal::Num(res))
            }
            JsVal::Num(n) => {
                if method == "toFixed" {
                    let d = args
                        .first()
                        .map(|v| v.as_num().clamp(0.0, 10.0) as usize)
                        .unwrap_or(0);
                    return Ok(JsVal::Str(format!("{n:.d$}")));
                }
                if method == "toString" {
                    return Ok(JsVal::Str(format_js_number(n)));
                }
                Err(FormError::JsEval(format!(
                    "Desteklenmeyen sayı metodu: .{method}"
                )))
            }
            JsVal::Str(s) => match method {
                "trim" => Ok(JsVal::Str(s.trim().to_string())),
                "toLowerCase" | "toLocaleLowerCase" => Ok(JsVal::Str(to_lowercase_tr(&s))),
                "toUpperCase" | "toLocaleUpperCase" => Ok(JsVal::Str(to_uppercase_tr(&s))),
                "includes" => {
                    let pat = args.first().map(JsVal::as_str).unwrap_or_default();
                    Ok(JsVal::Bool(s.contains(&pat)))
                }
                "startsWith" => {
                    let pat = args.first().map(JsVal::as_str).unwrap_or_default();
                    Ok(JsVal::Bool(s.starts_with(&pat)))
                }
                "endsWith" => {
                    let pat = args.first().map(JsVal::as_str).unwrap_or_default();
                    Ok(JsVal::Bool(s.ends_with(&pat)))
                }
                "replace" => {
                    let from = args.first().map(JsVal::as_str).unwrap_or_default();
                    let to = args.get(1).map(JsVal::as_str).unwrap_or_default();
                    Ok(JsVal::Str(s.replacen(&from, &to, 1)))
                }
                "slice" => {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len() as isize;
                    let raw_start = args.first().map(|v| v.as_num() as isize).unwrap_or(0);
                    let start = if raw_start < 0 {
                        (len + raw_start).max(0) as usize
                    } else {
                        (raw_start.min(len)) as usize
                    };
                    let raw_end = args.get(1).map(|v| v.as_num() as isize).unwrap_or(len);
                    let end = if raw_end < 0 {
                        (len + raw_end).max(0) as usize
                    } else {
                        (raw_end.min(len)) as usize
                    };
                    if start >= end {
                        Ok(JsVal::Str(String::new()))
                    } else {
                        Ok(JsVal::Str(chars[start..end].iter().collect()))
                    }
                }
                _ => Err(FormError::JsEval(format!(
                    "Desteklenmeyen metin metodu: .{method}"
                ))),
            },
            JsVal::Array(arr) => match method {
                "includes" => {
                    let needle = args.first().map(JsVal::as_str).unwrap_or_default();
                    Ok(JsVal::Bool(arr.iter().any(|x| x.as_str() == needle)))
                }
                "join" => {
                    let sep = args
                        .first()
                        .map(JsVal::as_str)
                        .unwrap_or_else(|| ",".to_string());
                    let joined: Vec<String> = arr.iter().map(JsVal::as_str).collect();
                    Ok(JsVal::Str(joined.join(&sep)))
                }
                _ => Err(FormError::JsEval(format!(
                    "Desteklenmeyen dizi metodu: .{method}"
                ))),
            },
            _ => Err(FormError::JsEval(format!(
                "Yöntem çağrısı desteklenmiyor: .{method}"
            ))),
        }
    }
}

fn add_vals(l: JsVal, r: JsVal) -> JsVal {
    match (&l, &r) {
        (JsVal::Str(_), _) | (_, JsVal::Str(_)) => {
            JsVal::Str(format!("{}{}", l.as_str(), r.as_str()))
        }
        _ => JsVal::Num(l.as_num() + r.as_num()),
    }
}

fn eval_binary(op: BinOp, l: JsVal, r: JsVal) -> JsVal {
    match op {
        BinOp::Add => add_vals(l, r),
        BinOp::Sub => JsVal::Num(l.as_num() - r.as_num()),
        BinOp::Mul => JsVal::Num(l.as_num() * r.as_num()),
        BinOp::Div => JsVal::Num(l.as_num() / r.as_num()),
        BinOp::Mod => JsVal::Num(l.as_num() % r.as_num()),
        BinOp::StrictEq => JsVal::Bool(strict_eq(&l, &r)),
        BinOp::StrictNeq => JsVal::Bool(!strict_eq(&l, &r)),
        BinOp::Eq => JsVal::Bool(loose_eq(&l, &r)),
        BinOp::Neq => JsVal::Bool(!loose_eq(&l, &r)),
        BinOp::Lt => JsVal::Bool(compare_rel(&l, &r) == Some(std::cmp::Ordering::Less)),
        BinOp::Le => JsVal::Bool(matches!(
            compare_rel(&l, &r),
            Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
        )),
        BinOp::Gt => JsVal::Bool(compare_rel(&l, &r) == Some(std::cmp::Ordering::Greater)),
        BinOp::Ge => JsVal::Bool(matches!(
            compare_rel(&l, &r),
            Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
        )),
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

fn strict_eq(l: &JsVal, r: &JsVal) -> bool {
    match (l, r) {
        (JsVal::Undefined, JsVal::Undefined) | (JsVal::Null, JsVal::Null) => true,
        (JsVal::Bool(a), JsVal::Bool(b)) => a == b,
        (JsVal::Num(a), JsVal::Num(b)) => a == b,
        (JsVal::Str(a), JsVal::Str(b)) => a == b,
        _ => false,
    }
}

fn loose_eq(l: &JsVal, r: &JsVal) -> bool {
    match (l, r) {
        (JsVal::Null, JsVal::Undefined) | (JsVal::Undefined, JsVal::Null) => true,
        (JsVal::Num(_), JsVal::Str(_)) | (JsVal::Str(_), JsVal::Num(_)) => {
            l.as_num() == r.as_num()
        }
        (JsVal::Bool(_), _) | (_, JsVal::Bool(_)) => l.as_num() == r.as_num(),
        _ => strict_eq(l, r),
    }
}

fn compare_rel(l: &JsVal, r: &JsVal) -> Option<std::cmp::Ordering> {
    if let (JsVal::Str(a), JsVal::Str(b)) = (l, r) {
        return Some(a.cmp(b));
    }
    l.as_num().partial_cmp(&r.as_num())
}

/// Hazır hesaplama tanımını standart AcroForm `AFSimple_Calculate` betiğine çevirir.
pub fn format_calc_preset_to_js(op: CalcOp, source_fields: &[String]) -> String {
    let op_str = match op {
        CalcOp::Sum => "SUM",
        CalcOp::Product => "PRD",
        CalcOp::Average => "AVG",
        CalcOp::Min => "MIN",
        CalcOp::Max => "MAX",
    };
    let quoted: Vec<String> = source_fields
        .iter()
        .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("AFSimple_Calculate(\"{op_str}\", [{}]);", quoted.join(", "))
}

/// Korumalı çevrimdışı JS betiğini alan bağlamında çalıştırır ve ayrıntılı önizleme döndürür.
pub fn preview_js_script(
    script: &str,
    target_field_name: &str,
    initial_value: &str,
    field_values: &HashMap<String, String>,
) -> JsPreviewResult {
    let mut hidden_map: HashMap<String, bool> =
        field_values.keys().map(|k| (k.clone(), false)).collect();
    let mut vm = JsVm {
        field_values,
        field_hidden: &mut hidden_map,
        event_value: initial_value_to_js(initial_value),
        event_rc: true,
        event_error: None,
        event_target_name: target_field_name.to_string(),
        vars: HashMap::new(),
        steps: 0,
        depth: 0,
    };

    match run_script_on_vm(&mut vm, script) {
        Ok(()) => JsPreviewResult {
            success: true,
            value_str: vm.event_value.as_str(),
            accepted: vm.event_rc,
            display_hidden: vm.field_hidden.get(target_field_name).copied(),
            steps_executed: vm.steps,
            error_tr: vm.event_error,
        },
        Err(e) => JsPreviewResult {
            success: false,
            value_str: initial_value.to_string(),
            accepted: false,
            display_hidden: None,
            steps_executed: vm.steps,
            error_tr: Some(e.to_string()),
        },
    }
}

fn initial_value_to_js(raw: &str) -> JsVal {
    let t = raw.trim();
    if t.is_empty() {
        JsVal::Str(String::new())
    } else if let Some(n) = parse_flexible_number(t) {
        JsVal::Num(n)
    } else {
        JsVal::Str(raw.to_string())
    }
}

fn run_script_on_vm(vm: &mut JsVm<'_>, script: &str) -> Result<(), FormError> {
    let toks = tokenize(script)?;
    let mut parser = Parser::new(toks);
    let stmts = parser.parse_program()?;
    let _ = vm.run_stmts(&stmts)?;
    Ok(())
}

/// Tek bir hesaplama alanının yeni değerini hesaplar (Preset veya Custom JS).
pub fn evaluate_calculation_field(
    field: &FormFieldRecord,
    field_values: &HashMap<String, String>,
    field_hidden: &mut HashMap<String, bool>,
) -> Result<Option<String>, FormError> {
    match &field.calculation {
        CalculationSpec::None => Ok(None),
        CalculationSpec::Preset {
            op,
            source_fields,
            decimal_places,
            turkish_format,
        } => {
            if source_fields.is_empty() {
                return Ok(None);
            }
            let vm = JsVm {
                field_values,
                field_hidden,
                event_value: JsVal::Num(0.0),
                event_rc: true,
                event_error: None,
                event_target_name: field.name.clone(),
                vars: HashMap::new(),
                steps: 0,
                depth: 0,
            };
            let result = vm.compute_af_simple(*op, source_fields);
            let formatted = if *turkish_format {
                format_number_tr(result, *decimal_places as usize)
            } else {
                let d = *decimal_places as usize;
                let s = format!("{result:.d$}");
                s
            };
            Ok(Some(formatted))
        }
        CalculationSpec::CustomJs { script } => {
            if script.trim().is_empty() {
                return Ok(None);
            }
            let mut vm = JsVm {
                field_values,
                field_hidden,
                event_value: initial_value_to_js(&field.value),
                event_rc: true,
                event_error: None,
                event_target_name: field.name.clone(),
                vars: HashMap::new(),
                steps: 0,
                depth: 0,
            };
            run_script_on_vm(&mut vm, script)?;
            let out = match vm.event_value {
                JsVal::Num(n) => format_number_tr_if_needed(n),
                other => other.as_str(),
            };
            Ok(Some(out))
        }
    }
}

fn format_number_tr_if_needed(n: f64) -> String {
    if n.is_nan() {
        return String::new();
    }
    if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 {
        format!("{}", n.round() as i64)
    } else {
        format_js_number(n)
    }
}

/// Alanın zorunluluk, biçim (Türkçe sayı, GG.AA.YYYY tarih, T.C. Kimlik, Regex, E-posta)
/// ve özel JS doğrulamasını çalıştırır.
pub fn evaluate_validation_field(
    field: &FormFieldRecord,
    field_values: &HashMap<String, String>,
) -> FieldValidationResult {
    let val = normalize_nfc(field.value.trim());
    let is_unchecked_btn = matches!(field.kind, FormFieldKind::Checkbox | FormFieldKind::Radio)
        && (val.is_empty() || val.eq_ignore_ascii_case("Off"));
    let is_empty = val.is_empty() || is_unchecked_btn;

    if field.required && is_empty {
        return FieldValidationResult {
            field_name: field.name.clone(),
            valid: false,
            message_tr: Some(
                field
                    .validation
                    .custom_error_tr
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("'{}' alanı zorunludur.", field.name)),
            ),
        };
    }

    if !is_empty {
        if let Some(msg) = check_format_and_range(&field.validation, &val) {
            return FieldValidationResult {
                field_name: field.name.clone(),
                valid: false,
                message_tr: Some(
                    field
                        .validation
                        .custom_error_tr
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(msg),
                ),
            };
        }
    }

    if let Some(script) = &field.validation.custom_js {
        if !script.trim().is_empty() {
            let mut hidden_dummy = HashMap::new();
            let mut vm = JsVm {
                field_values,
                field_hidden: &mut hidden_dummy,
                event_value: initial_value_to_js(&val),
                event_rc: true,
                event_error: None,
                event_target_name: field.name.clone(),
                vars: HashMap::new(),
                steps: 0,
                depth: 0,
            };
            match run_script_on_vm(&mut vm, script) {
                Ok(()) => {
                    if !vm.event_rc {
                        return FieldValidationResult {
                            field_name: field.name.clone(),
                            valid: false,
                            message_tr: Some(
                                vm.event_error
                                    .or_else(|| field.validation.custom_error_tr.clone())
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        format!("'{}' alanı doğrulama kuralını geçemedi.", field.name)
                                    }),
                            ),
                        };
                    }
                }
                Err(e) => {
                    return FieldValidationResult {
                        field_name: field.name.clone(),
                        valid: false,
                        message_tr: Some(e.to_string()),
                    };
                }
            }
        }
    }

    FieldValidationResult {
        field_name: field.name.clone(),
        valid: true,
        message_tr: None,
    }
}

fn check_format_and_range(spec: &ValidationSpec, val: &str) -> Option<String> {
    match spec.format {
        FieldFormatKind::None => {
            if let (Some(min), Some(n)) = (spec.min_number, parse_flexible_number(val)) {
                if n < min {
                    return Some(format!("Değer en az {} olmalıdır.", format_number_tr(min, 2)));
                }
            }
            if let (Some(max), Some(n)) = (spec.max_number, parse_flexible_number(val)) {
                if n > max {
                    return Some(format!("Değer en fazla {} olmalıdır.", format_number_tr(max, 2)));
                }
            }
            None
        }
        FieldFormatKind::NumberTr | FieldFormatKind::CurrencyTry | FieldFormatKind::Percent => {
            let clean = val.replace(['₺', '%', ' '], "");
            let Ok(num) = parse_number_tr(&clean) else {
                return Some("Geçerli bir Türkçe sayı girin (ör. 1.250,50).".into());
            };
            if let Some(min) = spec.min_number {
                if num < min {
                    return Some(format!("Değer en az {} olmalıdır.", format_number_tr(min, 2)));
                }
            }
            if let Some(max) = spec.max_number {
                if num > max {
                    return Some(format!("Değer en fazla {} olmalıdır.", format_number_tr(max, 2)));
                }
            }
            None
        }
        FieldFormatKind::NumberEn => {
            let clean = val.replace([',', '$', ' '], "");
            let Ok(num) = clean.parse::<f64>() else {
                return Some("Geçerli bir ondalık sayı girin (ör. 1250.50).".into());
            };
            if let Some(min) = spec.min_number {
                if num < min {
                    return Some(format!("Değer en az {min} olmalıdır."));
                }
            }
            if let Some(max) = spec.max_number {
                if num > max {
                    return Some(format!("Değer en fazla {max} olmalıdır."));
                }
            }
            None
        }
        FieldFormatKind::DateTr => {
            if parse_date_tr(val).is_err() {
                Some("Geçerli bir tarih girin (GG.AA.YYYY, örn. 18.12.2026).".into())
            } else {
                None
            }
        }
        FieldFormatKind::DateIso => {
            if NaiveDate::parse_from_str(val.trim(), "%Y-%m-%d").is_err() {
                Some("Geçerli bir ISO tarihi girin (YYYY-AA-GG).".into())
            } else {
                None
            }
        }
        FieldFormatKind::Email => {
            let re = Regex::new(r"^[^\s@]+@[^\s@]+\.[^\s@]{2,}$").ok();
            if re.map(|r| r.is_match(val)).unwrap_or(false) {
                None
            } else {
                Some("Geçerli bir e-posta adresi girin.".into())
            }
        }
        FieldFormatKind::TurkishTcKimlik => {
            if validate_turkish_tc_kimlik(val) {
                None
            } else {
                Some("Geçerli 11 haneli T.C. Kimlik Numarası girin.".into())
            }
        }
        FieldFormatKind::Regex => {
            let Some(pat) = &spec.pattern else {
                return None;
            };
            let trimmed = pat.trim();
            if trimmed.is_empty() {
                return None;
            }
            match Regex::new(trimmed) {
                Ok(re) => {
                    if re.is_match(val) {
                        None
                    } else {
                        Some("Girilen değer belirtilen desenle eşleşmiyor.".into())
                    }
                }
                Err(e) => Some(format!("Geçersiz düzenli ifade kuralı: {e}")),
            }
        }
    }
}

/// Koşullu görünürlük kuralına göre alanın `hidden` (gizli) olması gerekip gerekmediğini hesaplar.
pub fn evaluate_visibility_rule(
    rule: &VisibilityRule,
    field_values: &HashMap<String, String>,
) -> bool {
    let actual = field_values
        .iter()
        .find(|(k, _)| equals_ignore_case_tr(k, &rule.trigger_field))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let a_trim = actual.trim();
    let t_trim = rule.target_value.trim();

    let matched = match rule.op {
        VisibilityOp::Equals => equals_ignore_case_tr(a_trim, t_trim),
        VisibilityOp::NotEquals => !equals_ignore_case_tr(a_trim, t_trim),
        VisibilityOp::Contains => to_lowercase_tr(a_trim).contains(&to_lowercase_tr(t_trim)),
        VisibilityOp::NotEmpty => !a_trim.is_empty() && !a_trim.eq_ignore_ascii_case("Off"),
        VisibilityOp::IsEmpty => a_trim.is_empty() || a_trim.eq_ignore_ascii_case("Off"),
        VisibilityOp::Checked => !a_trim.is_empty() && !a_trim.eq_ignore_ascii_case("Off"),
        VisibilityOp::Unchecked => a_trim.is_empty() || a_trim.eq_ignore_ascii_case("Off"),
        VisibilityOp::GreaterThan => matches!(
            (parse_flexible_number(a_trim), parse_flexible_number(t_trim)),
            (Some(a), Some(b)) if a > b
        ),
        VisibilityOp::LessThan => matches!(
            (parse_flexible_number(a_trim), parse_flexible_number(t_trim)),
            (Some(a), Some(b)) if a < b
        ),
    };

    match rule.action {
        VisibilityAction::ShowWhenMatched => !matched,
        VisibilityAction::HideWhenMatched => matched,
    }
}

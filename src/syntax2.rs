//! AHPL v2 "cell form" front end.
//!
//! One operation per line, fixed fields, numbered cells instead of names:
//!
//!   @fib 1                 ; function fib with 1 param (cells 0..0)
//!     ? < 0 #2             ; if c0 < 2
//!       r 0                ; return c0
//!     :
//!       - 1 0 #1           ; c1 = c0 - 1
//!       c 2 @fib 1         ; c2 = fib(c1)
//!       ...
//!
//! Operands are cells (`3`), immediates (`#5`), strings (`"hi"`) or
//! function refs (`@fib`). Blocks are indentation based. Cells default to 0.
//! The output AST is identical to v1, so every optimisation still applies.

use crate::ast::*;
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
enum Item {
    Word(String),
    Str(String),
}

#[derive(Debug, Clone)]
struct Line {
    indent: usize,
    items: Vec<Item>,
    line: usize,
}

pub fn parse(src: &str) -> Result<Program, String> {
    let lines = split_lines(src)?;
    let mut p = Parser { lines, pos: 0 };
    p.program()
}

fn split_lines(src: &str) -> Result<Vec<Line>, String> {
    let mut out = Vec::new();
    for (ln, raw) in src.lines().enumerate() {
        let line_no = ln + 1;
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        let mut indent = 0;
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            if chars[i] == '\t' {
                return Err(format!("{}:1: tab indentation is not allowed, use spaces", line_no));
            }
            indent += 1;
            i += 1;
        }
        let mut items = Vec::new();
        while i < chars.len() {
            let c = chars[i];
            if c == ' ' || c == '\t' {
                i += 1;
                continue;
            }
            if c == ';' {
                break;
            }
            if c == '"' {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        let esc = chars[i + 1];
                        s.push(match esc {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            '\\' => '\\',
                            '"' => '"',
                            '0' => '\0',
                            other => other,
                        });
                        i += 2;
                        continue;
                    }
                    if ch == '"' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if !closed {
                    return Err(format!("{}: unterminated string literal", line_no));
                }
                items.push(Item::Str(s));
                continue;
            }
            let start = i;
            while i < chars.len() && chars[i] != ' ' && chars[i] != '\t' && chars[i] != ';' {
                i += 1;
            }
            let w: String = chars[start..i].iter().collect();
            items.push(Item::Word(w));
        }
        if items.is_empty() {
            continue;
        }
        out.push(Line { indent, items, line: line_no });
    }
    Ok(out)
}

struct Parser {
    lines: Vec<Line>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Line> {
        self.lines.get(self.pos)
    }

    fn program(&mut self) -> Result<Program, String> {
        let mut fns = Vec::new();
        while let Some(l) = self.peek() {
            if l.indent != 0 {
                return Err(format!("{}: function header must start at column 0", l.line));
            }
            fns.push(self.fn_decl()?);
        }
        Ok(Program { fns })
    }

    fn fn_decl(&mut self) -> Result<FnDecl, String> {
        let l = self.lines[self.pos].clone();
        let name = match &l.items[0] {
            Item::Word(w) if w.starts_with('@') && w.len() > 1 => w[1..].to_string(),
            other => return Err(format!("{}: expected @name function header (function body must be indented), got {:?}", l.line, other)),
        };
        let nparams = match l.items.get(1) {
            Some(Item::Word(w)) => parse_usize(w).map_err(|_| format!("{}: bad param count '{}'", l.line, w))?,
            _ => return Err(format!("{}: expected param count after {}", l.line, l.items[0].as_word())),
        };
        if l.items.len() > 2 {
            return Err(format!("{}: unexpected tokens after function header", l.line));
        }
        self.pos += 1;
        let body = if let Some(next) = self.peek() {
            if next.indent > 0 {
                self.block(0)?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let params: Vec<String> = (0..nparams).map(|i| format!("c{}", i)).collect();
        let cells = collect_cells(&body);
        let mut full = Vec::new();
        for idx in cells {
            if idx >= nparams {
                full.push(Stmt::Let(format!("c{}", idx), Expr::Int(0)));
            }
        }
        full.extend(body);
        Ok(FnDecl { name, params, body: full })
    }

    /// Parse statements whose indentation equals the first line's indentation.
    fn block(&mut self, header_indent: usize) -> Result<Vec<Stmt>, String> {
        let Some(first) = self.peek() else {
            return Ok(Vec::new());
        };
        if first.indent <= header_indent {
            return Ok(Vec::new());
        }
        let ind = first.indent;
        let mut stmts = Vec::new();
        while let Some(l) = self.peek() {
            if l.indent < ind {
                break;
            }
            if l.indent > ind {
                return Err(format!("{}: unexpected indentation", l.line));
            }
            if l.items[0].as_word() == ":" {
                break;
            }
            stmts.push(self.stmt(ind)?);
        }
        Ok(stmts)
    }

    fn stmt(&mut self, ind: usize) -> Result<Stmt, String> {
        let l = self.lines[self.pos].clone();
        let ln = l.line;
        let op = l.items[0].as_word();
        let expect_len = |n: usize| -> Result<(), String> {
            if l.items.len() != n {
                return Err(format!(
                    "{}: '{}' expects {} fields, got {}",
                    ln, op, n, l.items.len()
                ));
            }
            Ok(())
        };

        // Control flow first (they consume nested blocks).
        if op == "?" {
            let cond = parse_cond(&l.items[1..], ln)?;
            self.pos += 1;
            let then_s = self.block(ind)?;
            let mut else_s = Vec::new();
            if let Some(next) = self.peek() {
                if next.indent == ind && next.items[0].as_word() == ":" {
                    if next.items.len() != 1 {
                        return Err(format!("{}: ':' takes no operands", next.line));
                    }
                    self.pos += 1;
                    else_s = self.block(ind)?;
                }
            }
            return Ok(Stmt::If(cond, then_s, else_s));
        }
        if op == "^" {
            let cond = parse_cond(&l.items[1..], ln)?;
            self.pos += 1;
            let body = self.block(ind)?;
            if body.is_empty() {
                return Err(format!("{}: '^' needs an indented body", ln));
            }
            return Ok(Stmt::While(cond, body));
        }

        // Simple single-line instructions.
        self.pos += 1;
        match op {
            "=" => {
                expect_len(3)?;
                Ok(Stmt::Assign(cell_name(&l.items[1], ln)?, operand(&l.items[2], ln)?))
            }
            "~" => {
                expect_len(3)?;
                Ok(Stmt::Assign(
                    cell_name(&l.items[1], ln)?,
                    Expr::Not(Box::new(operand(&l.items[2], ln)?)),
                ))
            }
            "-" if l.items.len() == 3 => Ok(Stmt::Assign(
                cell_name(&l.items[1], ln)?,
                Expr::Neg(Box::new(operand(&l.items[2], ln)?)),
            )),
            "l" => {
                expect_len(4)?;
                let base = cell_name(&l.items[2], ln)?;
                let idx = operand(&l.items[3], ln)?;
                Ok(Stmt::Assign(
                    cell_name(&l.items[1], ln)?,
                    Expr::Index(Box::new(Expr::Var(base)), Box::new(idx)),
                ))
            }
            "s" => {
                expect_len(4)?;
                let base = cell_name(&l.items[1], ln)?;
                let idx = operand(&l.items[2], ln)?;
                let val = operand(&l.items[3], ln)?;
                Ok(Stmt::IndexAssign(base, idx, val))
            }
            "c" => {
                if l.items.len() < 3 {
                    return Err(format!("{}: 'c' expects destination, @fn and args", ln));
                }
                let fname = match &l.items[2] {
                    Item::Word(w) if w.starts_with('@') && w.len() > 1 => w[1..].to_string(),
                    other => return Err(format!("{}: expected @fn in call, got {:?}", ln, other)),
                };
                let mut args = Vec::new();
                for it in &l.items[3..] {
                    args.push(operand(it, ln)?);
                }
                let call = Expr::Call(fname, args);
                let dst = l.items[1].as_word();
                if dst == "_" {
                    Ok(Stmt::ExprStmt(call))
                } else {
                    Ok(Stmt::Assign(cell_name(&l.items[1], ln)?, call))
                }
            }
            "p" => {
                expect_len(2)?;
                Ok(Stmt::Print(operand(&l.items[1], ln)?))
            }
            "r" => {
                if l.items.len() == 1 {
                    Ok(Stmt::Return(None))
                } else if l.items.len() ==2 {
                    Ok(Stmt::Return(Some(operand(&l.items[1], ln)?)))
                } else {
                    Err(format!("{}: 'r' takes zero or one operand", ln))
                }
            }
            "+" | "*" | "/" | "%" | "&" | "|" | "x" | "<<" | ">>" | "==" | "!=" | "<"
            | "<=" | ">" | ">=" | "-" => {
                expect_len(4)?;
                let bop = binop(op).ok_or_else(|| format!("{}: unknown op '{}'", ln, op))?;
                let a = operand(&l.items[2], ln)?;
                let b = operand(&l.items[3], ln)?;
                Ok(Stmt::Assign(
                    cell_name(&l.items[1], ln)?,
                    Expr::Bin(bop, Box::new(a), Box::new(b)),
                ))
            }
            other => Err(format!("{}: unknown instruction '{}'", ln, other)),
        }
    }
}

impl Item {
    fn as_word(&self) -> &str {
        match self {
            Item::Word(w) => w,
            Item::Str(_) => "\"<str>\"",
        }
    }
}

fn parse_usize(w: &str) -> Result<usize, ()> {
    if w.is_empty() || !w.chars().all(|c| c.is_ascii_digit()) {
        return Err(());
    }
    w.parse::<usize>().map_err(|_| ())
}

fn cell_name(it: &Item, ln: usize) -> Result<String, String> {
    match it {
        Item::Word(w) => parse_usize(w)
            .map(|n| format!("c{}", n))
            .map_err(|_| format!("{}: expected cell number, got '{}'", ln, w)),
        Item::Str(_) => Err(format!("{}: expected cell number, got string", ln)),
    }
}

fn operand(it: &Item, ln: usize) -> Result<Expr, String> {
    match it {
        Item::Str(s) => Ok(Expr::Str(s.clone())),
        Item::Word(w) => {
            if let Some(rest) = w.strip_prefix('#') {
                let v = rest
                    .parse::<i64>()
                    .map_err(|_| format!("{}: bad immediate '{}'", ln, w))?;
                Ok(Expr::Int(v))
            } else if let Ok(n) = parse_usize(w) {
                Ok(Expr::Var(format!("c{}", n)))
            } else {
                Err(format!("{}: bad operand '{}'", ln, w))
            }
        }
    }
}

fn parse_cond(items: &[Item], ln: usize) -> Result<Expr, String> {
    match items.len() {
        1 => operand(&items[0], ln),
        3 => {
            let op = items[0].as_word();
            let bop = binop(op).ok_or_else(|| format!("{}: bad condition op '{}'", ln, op))?;
            let a = operand(&items[1], ln)?;
            let b = operand(&items[2], ln)?;
            Ok(Expr::Bin(bop, Box::new(a), Box::new(b)))
        }
        _ => Err(format!(
            "{}: condition expects one operand or 'op a b', got {} items",
            ln,
            items.len()
        )),
    }
}

fn binop(op: &str) -> Option<BinOp> {
    Some(match op {
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Mod,
        "&" => BinOp::And,
        "|" => BinOp::Or,
        "x" => BinOp::Xor,
        "<<" => BinOp::Shl,
        ">>" => BinOp::Shr,
        "==" => BinOp::Eq,
        "!=" => BinOp::Ne,
        "<" => BinOp::Lt,
        "<=" => BinOp::Le,
        ">" => BinOp::Gt,
        ">=" => BinOp::Ge,
        _ => return None,
    })
}

// ---- collect referenced cells so they can be zero-initialised ----

fn collect_cells(body: &[Stmt]) -> BTreeSet<usize> {
    let mut set = BTreeSet::new();
    for s in body {
        collect_stmt(s, &mut set);
    }
    set
}

fn collect_stmt(s: &Stmt, set: &mut BTreeSet<usize>) {
    match s {
        Stmt::Let(n, e) => {
            add_cell(n, set);
            collect_expr(e, set);
        }
        Stmt::Assign(n, e) => {
            add_cell(n, set);
            collect_expr(e, set);
        }
        Stmt::IndexAssign(n, i, v) => {
            add_cell(n, set);
            collect_expr(i, set);
            collect_expr(v, set);
        }
        Stmt::If(c, t, e) => {
            collect_expr(c, set);
            collect_cells_into(t, set);
            collect_cells_into(e, set);
        }
        Stmt::While(c, b) => {
            collect_expr(c, set);
            collect_cells_into(b, set);
        }
        Stmt::Return(Some(e)) | Stmt::Print(e) | Stmt::ExprStmt(e) => collect_expr(e, set),
        Stmt::Return(None) => {}
    }
}

fn collect_cells_into(body: &[Stmt], set: &mut BTreeSet<usize>) {
    for s in body {
        collect_stmt(s, set);
    }
}

fn add_cell(n: &str, set: &mut BTreeSet<usize>) {
    if let Some(rest) = n.strip_prefix('c') {
        if let Ok(v) = rest.parse::<usize>() {
            set.insert(v);
        }
    }
}

fn collect_expr(e: &Expr, set: &mut BTreeSet<usize>) {
    match e {
        Expr::Var(n) => add_cell(n, set),
        Expr::Bin(_, a, b) => {
            collect_expr(a, set);
            collect_expr(b, set);
        }
        Expr::Neg(a) | Expr::Not(a) => collect_expr(a, set),
        Expr::Index(a, b) => {
            collect_expr(a, set);
            collect_expr(b, set);
        }
        Expr::Call(_, args) => {
            for a in args {
                collect_expr(a, set);
            }
        }
        Expr::Int(_) | Expr::Str(_) => {}
    }
}

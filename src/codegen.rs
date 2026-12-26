//! ARM64 (AArch64) machine-code generator.
//!
//! Emits raw instruction words for Apple Silicon / ARM64 Linux.
//! Calling convention: arguments in x0..x7, return in x0, x29 frame pointer.
//! Stack layout per frame:
//!   [x29]      saved x29
//!   [x29 + 8]  saved x30
//!   [x29 - 16] first local / parameter
//!   ...
//! Expression temporaries are pushed below sp.

use crate::ast::*;
use std::collections::{HashMap, HashSet};

const REG_X0: u32 = 0;
const REG_X1: u32 = 1;
const REG_X2: u32 = 2;
const REG_X3: u32 = 3;
const REG_X4: u32 = 4;
const REG_X5: u32 = 5;
const REG_X9: u32 = 9;
const REG_X16: u32 = 16;
const REG_X29: u32 = 29;
const REG_SP: u32 = 31;
const REG_XZR: u32 = 31;

const COND_EQ: u32 = 0;
const COND_NE: u32 = 1;
const COND_LT: u32 = 11;
const COND_LE: u32 = 13;
const COND_GT: u32 = 12;
const COND_GE: u32 = 10;

const SYS_EXIT: u16 = 1;
const SYS_READ: u16 = 3;
const SYS_WRITE: u16 = 4;
const SYS_OPEN: u16 = 5;
const SYS_CLOSE: u16 = 6;
const SYS_CHMOD: u16 = 15;
const SYS_FORK: u16 = 2;
const SYS_ACCEPT: u16 = 30;
const SYS_SELECT: u16 = 93;
const SYS_SOCKET: u16 = 97;
const SYS_BIND: u16 = 104;
const SYS_SETSOCKOPT: u16 = 105;
const SYS_LISTEN: u16 = 106;
const SYS_GETTIMEOFDAY: u16 = 116;

const PRELUDE: &str = r#"
@print_int 1
  < 1 0 #0
  ? 1
    c _ @putchar #45
    - 0 #0 0
  >= 2 0 #10
  ? 2
    / 3 0 #10
    c _ @print_int 3
  % 5 0 #10
  + 4 #48 5
  c _ @putchar 4

@strlen 1
  = 1 #0
  c 3 @byte 0 1
  != 2 3 #0
  ^ 2
    + 1 1 #1
    c 4 @byte 0 1
    != 2 4 #0
  r 1

@prints 1
  = 1 #0
  c 3 @byte 0 1
  != 2 3 #0
  ^ 2
    c 4 @byte 0 1
    c _ @putchar 4
    + 1 1 #1
    c 5 @byte 0 1
    != 2 5 #0

@str_eq 2
  = 2 #0
  = 5 #1
  ^ 5
    c 3 @byte 0 2
    c 4 @byte 1 2
    != 6 3 4
    ? 6
      r #0
    == 7 3 #0
    ? 7
      r #1
    + 2 2 #1
    = 5 #1

@mem_copy 3
  = 3 #0
  < 4 3 2
  ^ 4
    c 5 @byte 1 3
    c _ @setbyte 0 3 5
    + 3 3 #1
    < 4 3 2
  r 2

@mem_set 3
  = 3 #0
  < 4 3 2
  ^ 4
    c _ @setbyte 0 3 1
    + 3 3 #1
    < 4 3 2
  r 2

@str_copy 2
  = 2 #0
  c 4 @byte 1 2
  != 3 4 #0
  ^ 3
    c 5 @byte 1 2
    c _ @setbyte 0 2 5
    + 2 2 #1
    c 6 @byte 1 2
    != 3 6 #0
  c _ @setbyte 0 2 #0
  r 2

@str_cat 3
  c 3 @str_copy 0 1
  + 4 0 3
  c _ @str_copy 4 2
  c 6 @strlen 2
  + 5 3 6
  r 5

@str_find 2
  = 2 #0
  c 3 @strlen 1
  c 6 @byte 0 2
  != 5 6 #0
  ^ 5
    = 4 #0
    < 9 4 3
    + 12 2 4
    c 11 @byte 0 12
    != 10 11 #0
    & 8 9 10
    + 15 2 4
    c 14 @byte 0 15
    c 16 @byte 1 4
    == 13 14 16
    & 7 8 13
    ^ 7
      + 4 4 #1
      < 18 4 3
      + 21 2 4
      c 20 @byte 0 21
      != 19 20 #0
      & 17 18 19
      + 24 2 4
      c 23 @byte 0 24
      c 25 @byte 1 4
      == 22 23 25
      & 7 17 22
    == 26 4 3
    ? 26
      r 2
    + 2 2 #1
    c 27 @byte 0 2
    != 5 27 #0
  - 28 #0 #1
  r 28

@str_starts 2
  = 2 #0
  c 4 @byte 1 2
  != 3 4 #0
  ^ 3
    c 6 @byte 0 2
    c 7 @byte 1 2
    != 5 6 7
    ? 5
      r #0
    + 2 2 #1
    c 8 @byte 1 2
    != 3 8 #0
  r #1

@atoi 1
  = 1 #0
  = 2 #0
  c 5 @byte 0 1
  >= 4 5 #48
  c 7 @byte 0 1
  <= 6 7 #57
  & 3 4 6
  ^ 3
    * 8 2 #10
    c 10 @byte 0 1
    - 9 10 #48
    + 2 8 9
    + 1 1 #1
    c 12 @byte 0 1
    >= 11 12 #48
    c 14 @byte 0 1
    <= 13 14 #57
    & 3 11 13
  r 2
"#;

#[derive(Clone, Copy)]
enum FixKind {
    B,
    Bl,
    Cbz(u32),
    Cbnz(u32),
    BCond(u32),
    Adr(u32),
}

struct Fixup {
    idx: usize,
    label: String,
    kind: FixKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// arm64 macOS user space (raw Darwin syscalls).
    MachO,
    /// arm64 bare metal loaded at 0x40000000 (QEMU virt); PL011 UART output.
    BareMetal,
}

pub struct Compiled {
    /// Raw text segment payload: machine code followed by string data and the putchar cell.
    pub text: Vec<u8>,
}

struct Gen {
    insns: Vec<u32>,
    labels: HashMap<String, usize>,
    fixups: Vec<Fixup>,
    strings: Vec<String>,
    string_ids: HashMap<String, usize>,
    next_label: usize,
    locals: HashMap<String, i32>,
    frame_size: usize,
    /// Locals kept in callee-saved registers x21..x28.
    var_regs: HashMap<String, u32>,
    nregs: usize,
    cur_uses_fp: bool,
    /// Large integer constants in the current loop condition, held in x14/x15.
    hoisted: Vec<(i64, u32)>,
    /// Free callee-saved registers usable as call-preserved expression temps.
    temp_regs: Vec<u32>,
    temp_depth: usize,
    /// Non-zero when the prologue allocated one combined save area of this
    /// many bytes (one pre-index store, rest at positive offsets).
    save_total: usize,
    /// Variables proven non-negative in the current function (loop counters
    /// initialized >= 0 and only ever increased), enabling unsigned div/mod.
    nonneg: Vec<String>,
    /// Set while emitting the scalar remainder of a vectorized loop.
    no_vec: bool,
    bare: bool,
}

const REG_X17: u32 = 17;
const REG_X10: u32 = 10;
const REG_X11: u32 = 11;
const REG_X12: u32 = 12;

/// Rewrite `return E + f(args)` (where f is the enclosing function) into a
/// loop with an accumulator: accumulators are added to every other return.
fn transform_tail_add(f: &FnDecl) -> Option<FnDecl> {
    if f.params.is_empty() {
        return None;
    }
    let last = f.body.last()?;
    let expr = match last {
        Stmt::Return(Some(e)) => e,
        _ => return None,
    };
    let (tail_args, other) = match expr {
        Expr::Bin(BinOp::Add, l, r) => {
            if let Expr::Call(n, args) = &**r {
                if n == &f.name && args.len() == f.params.len() {
                    (args.clone(), (**l).clone())
                } else {
                    return None;
                }
            } else if let Expr::Call(n, args) = &**l {
                if n == &f.name && args.len() == f.params.len() {
                    (args.clone(), (**r).clone())
                } else {
                    return None;
                }
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let mut taken: Vec<String> = f.params.clone();
    collect_let_names(&f.body, &mut taken);
    let mut acc = "__ahpl_acc".to_string();
    while taken.iter().any(|n| n == &acc) {
        acc.push('_');
    }
    let param_assigns = |tail_args: &[Expr], temps: &[String]| -> Vec<Stmt> {
        let mut v = Vec::new();
        if f.params.len() == 1 {
            v.push(Stmt::Assign(f.params[0].clone(), tail_args[0].clone()));
        } else {
            for (arg, t) in tail_args.iter().zip(temps.iter()) {
                v.push(Stmt::Let(t.clone(), arg.clone()));
            }
            for (p, t) in f.params.iter().zip(temps.iter()) {
                v.push(Stmt::Assign(p.clone(), Expr::Var(t.clone())));
            }
        }
        v
    };
    // Fast path: `if (c) { return base; } return E + f(args);`
    // becomes `acc = 0; while (!c) { acc += E; params = args; } return base + acc;`
    // which compiles to a bottom-tested loop with a single conditional branch.
    if f.body.len() == 2 {
        if let Stmt::If(c, then_stmts, else_stmts) = &f.body[0] {
            if else_stmts.is_empty() && then_stmts.len() == 1 {
                if let Stmt::Return(Some(base)) = &then_stmts[0] {
                    if let Some(nc) = negate_cond(c) {
                        let mut temps = Vec::new();
                        for i in 0..tail_args.len() {
                            let mut t = format!("__ahpl_t{}", i);
                            while taken.iter().any(|n| n == &t) {
                                t.push('_');
                            }
                            temps.push(t);
                        }
                        let mut loop_body = vec![Stmt::Assign(
                            acc.clone(),
                            Expr::Bin(
                                BinOp::Add,
                                Box::new(Expr::Var(acc.clone())),
                                Box::new(other.clone()),
                            ),
                        )];
                        loop_body.extend(param_assigns(&tail_args, &temps));
                        let body = vec![
                            Stmt::Let(acc.clone(), Expr::Int(0)),
                            Stmt::While(nc, loop_body),
                            Stmt::Return(Some(Expr::Bin(
                                BinOp::Add,
                                Box::new(base.clone()),
                                Box::new(Expr::Var(acc.clone())),
                            ))),
                        ];
                        return Some(FnDecl {
                            name: f.name.clone(),
                            params: f.params.clone(),
                            body,
                        });
                    }
                }
            }
        }
    }
    let mut temps = Vec::new();
    for i in 0..tail_args.len() {
        let mut t = format!("__ahpl_t{}", i);
        while taken.iter().any(|n| n == &t) {
            t.push('_');
        }
        temps.push(t);
    }
    let mut loop_body: Vec<Stmt> = Vec::new();
    for st in &f.body[..f.body.len() - 1] {
        loop_body.push(add_acc_returns(st, &acc));
    }
    loop_body.push(Stmt::Assign(
        acc.clone(),
        Expr::Bin(
            BinOp::Add,
            Box::new(Expr::Var(acc.clone())),
            Box::new(other),
        ),
    ));
    if f.params.len() == 1 {
        loop_body.push(Stmt::Assign(f.params[0].clone(), tail_args[0].clone()));
    } else {
        for (arg, t) in tail_args.iter().zip(temps.iter()) {
            loop_body.push(Stmt::Let(t.clone(), arg.clone()));
        }
        for (p, t) in f.params.iter().zip(temps.iter()) {
            loop_body.push(Stmt::Assign(p.clone(), Expr::Var(t.clone())));
        }
    }
    let cond = Expr::Bin(
        BinOp::Eq,
        Box::new(Expr::Int(1)),
        Box::new(Expr::Int(1)),
    );
    let body = vec![
        Stmt::Let(acc.clone(), Expr::Int(0)),
        Stmt::While(cond, loop_body),
        Stmt::Return(Some(Expr::Var(acc.clone()))),
    ];
    Some(FnDecl {
        name: f.name.clone(),
        params: f.params.clone(),
        body,
    })
}

/// Logical negation of a comparison expression (None if not a comparison).
fn negate_cond(c: &Expr) -> Option<Expr> {
    if let Expr::Bin(op, l, r) = c {
        let inv = match op {
            BinOp::Eq => BinOp::Ne,
            BinOp::Ne => BinOp::Eq,
            BinOp::Lt => BinOp::Ge,
            BinOp::Le => BinOp::Gt,
            BinOp::Gt => BinOp::Le,
            BinOp::Ge => BinOp::Lt,
            _ => return None,
        };
        return Some(Expr::Bin(inv, l.clone(), r.clone()));
    }
    None
}

fn add_acc_returns(stmt: &Stmt, acc: &str) -> Stmt {
    match stmt {
        Stmt::Return(Some(e)) => Stmt::Return(Some(Expr::Bin(
            BinOp::Add,
            Box::new(e.clone()),
            Box::new(Expr::Var(acc.to_string())),
        ))),
        Stmt::Return(None) => Stmt::Return(Some(Expr::Var(acc.to_string()))),
        Stmt::If(c, t, e) => Stmt::If(
            c.clone(),
            t.iter().map(|s| add_acc_returns(s, acc)).collect(),
            e.iter().map(|s| add_acc_returns(s, acc)).collect(),
        ),
        Stmt::While(c, b) => Stmt::While(
            c.clone(),
            b.iter().map(|s| add_acc_returns(s, acc)).collect(),
        ),
        other => other.clone(),
    }
}

// ---- v2 cell-form normalization ----
// v2 programs are flat: every operation writes a numbered cell. This pass
// folds single-use temporaries back into expressions and collapses the
// "cond cell + while" idiom into `while cond`, so the downstream inliner,
// tail-call pass and NEON vectorizer see the same shapes as hand-written
// expression trees.

fn expr_mentions_var(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Var(v) => v == name,
        Expr::Bin(_, l, r) => expr_mentions_var(l, name) || expr_mentions_var(r, name),
        Expr::Neg(a) | Expr::Not(a) => expr_mentions_var(a, name),
        Expr::Index(b, i) => expr_mentions_var(b, name) || expr_mentions_var(i, name),
        Expr::Call(_, args) => args.iter().any(|a| expr_mentions_var(a, name)),
        _ => false,
    }
}

fn expr_eq(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::Int(x), Expr::Int(y)) => x == y,
        (Expr::Str(x), Expr::Str(y)) => x == y,
        (Expr::Var(x), Expr::Var(y)) => x == y,
        (Expr::Bin(o1, l1, r1), Expr::Bin(o2, l2, r2)) => {
            o1 == o2 && expr_eq(l1, l2) && expr_eq(r1, r2)
        }
        (Expr::Neg(x), Expr::Neg(y)) => expr_eq(x, y),
        (Expr::Not(x), Expr::Not(y)) => expr_eq(x, y),
        (Expr::Index(b1, i1), Expr::Index(b2, i2)) => expr_eq(b1, b2) && expr_eq(i1, i2),
        (Expr::Call(n1, a1), Expr::Call(n2, a2)) => {
            n1 == n2 && a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| expr_eq(x, y))
        }
        _ => false,
    }
}

fn count_vars_expr(e: &Expr, reads: &mut HashMap<String, usize>) {
    match e {
        Expr::Var(v) => {
            *reads.entry(v.clone()).or_insert(0) += 1;
        }
        Expr::Bin(_, l, r) => {
            count_vars_expr(l, reads);
            count_vars_expr(r, reads);
        }
        Expr::Neg(a) | Expr::Not(a) => count_vars_expr(a, reads),
        Expr::Index(b, i) => {
            count_vars_expr(b, reads);
            count_vars_expr(i, reads);
        }
        Expr::Call(_, args) => {
            for a in args {
                count_vars_expr(a, reads);
            }
        }
        _ => {}
    }
}

fn count_vars_stmt(
    s: &Stmt,
    reads: &mut HashMap<String, usize>,
    writes: &mut HashMap<String, usize>,
) {
    match s {
        Stmt::Let(_, e) => count_vars_expr(e, reads),
        Stmt::Assign(n, e) => {
            *writes.entry(n.clone()).or_insert(0) += 1;
            count_vars_expr(e, reads);
        }
        Stmt::IndexAssign(b, i, v) => {
            *reads.entry(b.clone()).or_insert(0) += 1;
            count_vars_expr(i, reads);
            count_vars_expr(v, reads);
        }
        Stmt::If(c, t, e) => {
            count_vars_expr(c, reads);
            for s in t {
                count_vars_stmt(s, reads, writes);
            }
            for s in e {
                count_vars_stmt(s, reads, writes);
            }
        }
        Stmt::While(c, b) => {
            count_vars_expr(c, reads);
            for s in b {
                count_vars_stmt(s, reads, writes);
            }
        }
        Stmt::Return(Some(e)) | Stmt::Print(e) | Stmt::ExprStmt(e) => count_vars_expr(e, reads),
        Stmt::Return(None) => {}
    }
}

/// Walk an expression in evaluation order. Returns true if `name` is read
/// before any call side effect; sets `seen_call` once a call is passed.
fn scan_var(e: &Expr, name: &str, seen_call: &mut bool) -> bool {
    match e {
        Expr::Var(v) => v == name,
        Expr::Bin(_, l, r) => {
            scan_var(l, name, seen_call) || scan_var(r, name, seen_call)
        }
        Expr::Neg(a) | Expr::Not(a) => scan_var(a, name, seen_call),
        Expr::Index(b, i) => scan_var(b, name, seen_call) || scan_var(i, name, seen_call),
        Expr::Call(_, args) => {
            for a in args {
                if scan_var(a, name, seen_call) {
                    return true;
                }
            }
            *seen_call = true;
            false
        }
        _ => false,
    }
}

/// Some(true) if `name` is read by this statement before any call side
/// effect, Some(false) if after, None if not read at statement level.
fn stmt_var_before_call(s: &Stmt, name: &str) -> Option<bool> {
    let mut seen_call = false;
    let found = match s {
        Stmt::Let(_, e)
        | Stmt::Assign(_, e)
        | Stmt::Print(e)
        | Stmt::ExprStmt(e)
        | Stmt::Return(Some(e)) => scan_var(e, name, &mut seen_call),
        Stmt::Return(None) => false,
        Stmt::IndexAssign(b, i, v) => {
            if b == name {
                return None;
            }
            scan_var(i, name, &mut seen_call) || scan_var(v, name, &mut seen_call)
        }
        Stmt::If(c, _, _) | Stmt::While(c, _) => scan_var(c, name, &mut seen_call),
    };
    if found {
        Some(!seen_call)
    } else {
        None
    }
}

fn subst_expr(e: &mut Expr, name: &str, rep: &Expr) {
    match e {
        Expr::Var(v) if v == name => *e = rep.clone(),
        Expr::Bin(_, l, r) => {
            subst_expr(l, name, rep);
            subst_expr(r, name, rep);
        }
        Expr::Neg(a) | Expr::Not(a) => subst_expr(a, name, rep),
        Expr::Index(b, i) => {
            subst_expr(b, name, rep);
            subst_expr(i, name, rep);
        }
        Expr::Call(_, args) => {
            for a in args {
                subst_expr(a, name, rep);
            }
        }
        _ => {}
    }
}

fn subst_stmt(s: &mut Stmt, name: &str, rep: &Expr) {
    match s {
        Stmt::Let(_, e)
        | Stmt::Assign(_, e)
        | Stmt::Print(e)
        | Stmt::ExprStmt(e)
        | Stmt::Return(Some(e)) => subst_expr(e, name, rep),
        Stmt::Return(None) => {}
        Stmt::IndexAssign(_, i, v) => {
            subst_expr(i, name, rep);
            subst_expr(v, name, rep);
        }
        Stmt::If(c, _, _) | Stmt::While(c, _) => subst_expr(c, name, rep),
    }
}

fn fold_v2_stmts(
    stmts: &mut Vec<Stmt>,
    reads: &HashMap<String, usize>,
    writes: &HashMap<String, usize>,
) {
    for s in stmts.iter_mut() {
        match s {
            Stmt::If(_, t, e) => {
                fold_v2_stmts(t, reads, writes);
                fold_v2_stmts(e, reads, writes);
            }
            Stmt::While(_, b) => fold_v2_stmts(b, reads, writes),
            _ => {}
        }
    }

    // `t = cond; while (t) { ...; t = cond; }` -> `while (cond) { ... }`
    let mut i = 0;
    while i + 1 < stmts.len() {
        let mut did = false;
        if let Stmt::Assign(t, cond) = &stmts[i] {
            if let Stmt::While(Expr::Var(cv), body) = &stmts[i + 1] {
                if cv == t && !body.is_empty() {
                    let last_ok = match body.last() {
                        Some(Stmt::Assign(lt, lc)) => lt == t && expr_eq(lc, cond),
                        _ => false,
                    };
                    if last_ok {
                        let new_body = body[..body.len() - 1].to_vec();
                        let cond_clone = cond.clone();
                        stmts[i + 1] = Stmt::While(cond_clone, new_body);
                        stmts.remove(i);
                        did = true;
                    }
                }
            }
        }
        if !did {
            i += 1;
        }
    }

    // Fold single-use temporaries into the immediately following statement.
    loop {
        let mut did = false;
        let mut i = 0;
        while i + 1 < stmts.len() {
            let mut fold: Option<(String, Expr)> = None;
            if let Stmt::Assign(t, e) = &stmts[i] {
                let w = writes.get(t).copied().unwrap_or(0);
                let r = reads.get(t).copied().unwrap_or(0);
                if w == 1 && r == 1 && !expr_mentions_var(e, t) {
                    let has_call = expr_has_call(e);
                    if let Some(before) = stmt_var_before_call(&stmts[i + 1], t) {
                        if !has_call || before {
                            fold = Some((t.clone(), e.clone()));
                        }
                    }
                }
            }
            if let Some((t, e)) = fold {
                subst_stmt(&mut stmts[i + 1], &t, &e);
                stmts.remove(i);
                did = true;
            } else {
                i += 1;
            }
        }
        if !did {
            break;
        }
    }
}

fn collect_var_refs_expr(e: &Expr, used: &mut HashSet<String>) {
    match e {
        Expr::Var(v) => {
            used.insert(v.clone());
        }
        Expr::Bin(_, l, r) => {
            collect_var_refs_expr(l, used);
            collect_var_refs_expr(r, used);
        }
        Expr::Neg(a) | Expr::Not(a) => collect_var_refs_expr(a, used),
        Expr::Index(b, i) => {
            collect_var_refs_expr(b, used);
            collect_var_refs_expr(i, used);
        }
        Expr::Call(_, args) => {
            for a in args {
                collect_var_refs_expr(a, used);
            }
        }
        _ => {}
    }
}

fn collect_var_refs_stmt(s: &Stmt, used: &mut HashSet<String>) {
    match s {
        Stmt::Let(_, e) => collect_var_refs_expr(e, used),
        Stmt::Assign(n, e) => {
            used.insert(n.clone());
            collect_var_refs_expr(e, used);
        }
        Stmt::IndexAssign(b, i, v) => {
            used.insert(b.clone());
            collect_var_refs_expr(i, used);
            collect_var_refs_expr(v, used);
        }
        Stmt::If(c, t, e) => {
            collect_var_refs_expr(c, used);
            for s in t {
                collect_var_refs_stmt(s, used);
            }
            for s in e {
                collect_var_refs_stmt(s, used);
            }
        }
        Stmt::While(c, b) => {
            collect_var_refs_expr(c, used);
            for s in b {
                collect_var_refs_stmt(s, used);
            }
        }
        Stmt::Return(Some(e)) | Stmt::Print(e) | Stmt::ExprStmt(e) => {
            collect_var_refs_expr(e, used)
        }
        Stmt::Return(None) => {}
    }
}

fn fold_v2_exprs(f: &mut FnDecl) {
    let mut reads = HashMap::new();
    let mut writes = HashMap::new();
    for s in &f.body {
        count_vars_stmt(s, &mut reads, &mut writes);
    }
    fold_v2_stmts(&mut f.body, &reads, &writes);
    // Drop zero-init `Let` declarations whose cell is no longer referenced:
    // removing temps that were folded away restores compact function bodies
    // (e.g. the two-statement fib shape the tail-recursion pass expects).
    let mut used = HashSet::new();
    for s in &f.body {
        collect_var_refs_stmt(s, &mut used);
    }
    f.body.retain(|s| match s {
        Stmt::Let(n, Expr::Int(0)) => used.contains(n),
        _ => true,
    });
}

/// Inline calls to small pure leaf functions (`fn f(x) { return <expr>; }`).
/// Only leaf arguments (or args used at most once) are substituted so
/// evaluation order and side effects are preserved and expansion terminates.
fn inline_leaf_calls(fns: &mut [FnDecl]) {
    let mut table: HashMap<String, (Vec<String>, Expr)> = HashMap::new();
    for f in fns.iter() {
        if matches!(
            f.name.as_str(),
            "main" | "print_int" | "strlen" | "prints"
        ) {
            continue;
        }
        if f.body.len() != 1 {
            continue;
        }
        if let Stmt::Return(Some(e)) = &f.body[0] {
            if !expr_has_call(e) && !expr_has_alloc(e) && expr_size(e) <= 40 {
                table.insert(f.name.clone(), (f.params.clone(), e.clone()));
            }
        }
    }
    if table.is_empty() {
        return;
    }
    for f in fns.iter_mut() {
        let mut body = std::mem::take(&mut f.body);
        inline_stmts(&mut body, &table);
        f.body = body;
    }
}

fn inline_stmts(stmts: &mut Vec<Stmt>, table: &HashMap<String, (Vec<String>, Expr)>) {
    for s in stmts.iter_mut() {
        match s {
            Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::Print(e) | Stmt::ExprStmt(e) => {
                inline_expr(e, table)
            }
            Stmt::IndexAssign(_, i, v) => {
                inline_expr(i, table);
                inline_expr(v, table);
            }
            Stmt::If(c, t, e) => {
                inline_expr(c, table);
                inline_stmts(t, table);
                inline_stmts(e, table);
            }
            Stmt::While(c, b) => {
                inline_expr(c, table);
                inline_stmts(b, table);
            }
            Stmt::Return(Some(e)) => inline_expr(e, table),
            Stmt::Return(None) => {}
        }
    }
}

fn inline_expr(e: &mut Expr, table: &HashMap<String, (Vec<String>, Expr)>) {
    match e {
        Expr::Bin(_, l, r) => {
            inline_expr(l, table);
            inline_expr(r, table);
        }
        Expr::Neg(i) | Expr::Not(i) => inline_expr(i, table),
        Expr::Index(b, i) => {
            inline_expr(b, table);
            inline_expr(i, table);
        }
        Expr::Call(_, args) => {
            for a in args.iter_mut() {
                inline_expr(a, table);
            }
            if let Expr::Call(name, args) = e {
                if let Some((params, body)) = table.get(name) {
                    if params.len() == args.len()
                        && params.iter().zip(args.iter()).all(|(p, a)| {
                            is_simple_expr(a) || (!expr_has_call(a) && count_var(body, p) <= 1)
                        })
                        && expr_size(body) + args.iter().map(expr_size).sum::<usize>() <= 80
                    {
                        let subst = substitute_expr(body, params, args);
                        *e = subst;
                    }
                }
            }
        }
        _ => {}
    }
}

fn count_var(e: &Expr, name: &str) -> usize {
    match e {
        Expr::Var(v) => {
            if v == name {
                1
            } else {
                0
            }
        }
        Expr::Bin(_, l, r) => count_var(l, name) + count_var(r, name),
        Expr::Neg(i) | Expr::Not(i) => count_var(i, name),
        Expr::Index(b, i) => count_var(b, name) + count_var(i, name),
        Expr::Call(_, args) => args.iter().map(|a| count_var(a, name)).sum(),
        _ => 0,
    }
}

fn expr_size(e: &Expr) -> usize {
    match e {
        Expr::Bin(_, l, r) => 1 + expr_size(l) + expr_size(r),
        Expr::Neg(i) | Expr::Not(i) => 1 + expr_size(i),
        Expr::Index(b, i) => 1 + expr_size(b) + expr_size(i),
        Expr::Call(_, args) => 1 + args.iter().map(expr_size).sum::<usize>(),
        _ => 1,
    }
}

fn substitute_expr(e: &Expr, params: &[String], args: &[Expr]) -> Expr {
    match e {
        Expr::Var(v) => {
            if let Some(i) = params.iter().position(|p| p == v) {
                args[i].clone()
            } else {
                e.clone()
            }
        }
        Expr::Bin(op, l, r) => Expr::Bin(
            *op,
            Box::new(substitute_expr(l, params, args)),
            Box::new(substitute_expr(r, params, args)),
        ),
        Expr::Neg(i) => Expr::Neg(Box::new(substitute_expr(i, params, args))),
        Expr::Not(i) => Expr::Not(Box::new(substitute_expr(i, params, args))),
        Expr::Index(b, i) => Expr::Index(
            Box::new(substitute_expr(b, params, args)),
            Box::new(substitute_expr(i, params, args)),
        ),
        Expr::Call(n, a) => Expr::Call(
            n.clone(),
            a.iter().map(|x| substitute_expr(x, params, args)).collect(),
        ),
        _ => e.clone(),
    }
}

/// Builtin arity table; None means variable arguments (not allowed for builtins).
fn builtin_arity(name: &str) -> Option<usize> {
    match name {
        "putchar" | "exit" | "alloc" | "arg" | "heap" | "buf" | "blen" | "hbuf"
        | "tcp_listen" | "tcp_accept" | "fd_close" | "sleep_ms" => Some(1),
        "byte" | "chmod" | "bget" => Some(2),
        "setbyte" | "readfile" | "writefile" | "bset" | "fd_read" | "fd_write" => Some(3),
        "argc" | "fork" | "now_ms" | "ticks" | "getchar" | "wfi" | "cur_el" | "cntp_ctl" | "cntfrq" | "heap_used" => Some(0),
        _ => None,
    }
}

/// Compile-time semantic checks: duplicate functions, unknown calls, arity.
fn check_program(program: &Program, fns: &[FnDecl]) -> Result<(), String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for f in &program.fns {
        if seen.insert(f.name.as_str(), f.params.len()).is_some() {
            return Err(format!("duplicate function '{}'", f.name));
        }
    }
    let mut arity: HashMap<&str, Option<usize>> = HashMap::new();
    for f in fns {
        arity.insert(f.name.as_str(), Some(f.params.len()));
    }
    fn check_expr(e: &Expr, arity: &HashMap<&str, Option<usize>>) -> Result<(), String> {
        match e {
            Expr::Bin(_, l, r) => {
                check_expr(l, arity)?;
                check_expr(r, arity)
            }
            Expr::Neg(i) | Expr::Not(i) => check_expr(i, arity),
            Expr::Index(b, i) => {
                check_expr(b, arity)?;
                check_expr(i, arity)
            }
            Expr::Call(name, args) => {
                for a in args {
                    check_expr(a, arity)?;
                }
                if name == "syscall" {
                    if args.is_empty() || args.len() > 7 {
                        return Err("syscall takes 1 to 7 arguments".to_string());
                    }
                    return Ok(());
                }
                let expected = match builtin_arity(name) {
                    Some(n) => Some(n),
                    None => match arity.get(name.as_str()) {
                        Some(a) => *a,
                        None => return Err(format!("call to undefined function '{}'", name)),
                    },
                };
                if let Some(n) = expected {
                    if args.len() != n {
                        return Err(format!(
                            "function '{}' expects {} argument(s), got {}",
                            name,
                            n,
                            args.len()
                        ));
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn check_stmts(stmts: &[Stmt], arity: &HashMap<&str, Option<usize>>) -> Result<(), String> {
        for s in stmts {
            match s {
                Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::Print(e) | Stmt::ExprStmt(e) => {
                    check_expr(e, arity)?
                }
                Stmt::IndexAssign(_, i, v) => {
                    check_expr(i, arity)?;
                    check_expr(v, arity)?
                }
                Stmt::If(c, t, e) => {
                    check_expr(c, arity)?;
                    check_stmts(t, arity)?;
                    check_stmts(e, arity)?
                }
                Stmt::While(c, b) => {
                    check_expr(c, arity)?;
                    check_stmts(b, arity)?
                }
                Stmt::Return(Some(e)) => check_expr(e, arity)?,
                Stmt::Return(None) => {}
            }
        }
        Ok(())
    }
    for f in &program.fns {
        if f.name == "argc" {
            return Err("'argc' is a builtin and cannot be redefined".to_string());
        }
        check_stmts(&f.body, &arity)?;
    }
    Ok(())
}

/// Loop shapes recognized by the NEON auto-vectorizer.
enum VecKind {
    Fill { base: String, k: i64 },
    Count { base: String, k: i64, cvar: String },
    Sum { base: String, svar: String, m: i64, c: i64 },
}

fn flatten_add<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    if let Expr::Bin(BinOp::Add, l, r) = e {
        flatten_add(l, out);
        flatten_add(r, out);
    } else {
        out.push(e);
    }
}

fn parse_vec_body(idx: &str, body: &[Stmt]) -> Option<VecKind> {
    if body.len() != 2 {
        return None;
    }
    // Second statement must be `i = i + 1`.
    let inc_ok = matches!(
        &body[1],
        Stmt::Assign(n, Expr::Bin(BinOp::Add, l, r))
            if n == idx
                && matches!(&**l, Expr::Var(v) if v == idx)
                && matches!(&**r, Expr::Int(1))
    );
    if !inc_ok {
        return None;
    }
    match &body[0] {
        Stmt::IndexAssign(base, i, val) => {
            let (Expr::Var(iv), Expr::Int(k)) = (i, val) else {
                return None;
            };
            if iv == idx {
                Some(VecKind::Fill {
                    base: base.clone(),
                    k: *k,
                })
            } else {
                None
            }
        }
        Stmt::If(cond, then_s, else_s) => {
            if !else_s.is_empty() || then_s.len() != 1 {
                return None;
            }
            let Expr::Bin(BinOp::Eq, l, r) = cond else {
                return None;
            };
            let (lhs, k) = match (&**l, &**r) {
                (lhs, Expr::Int(k)) => (lhs, *k),
                (Expr::Int(k), rhs) => (rhs, *k),
                _ => return None,
            };
            let Expr::Index(b, i) = lhs else {
                return None;
            };
            let (Expr::Var(bname), Expr::Var(iname)) = (&**b, &**i) else {
                return None;
            };
            if iname != idx {
                return None;
            }
            let Stmt::Assign(c, inc) = &then_s[0] else {
                return None;
            };
            let Expr::Bin(BinOp::Add, cl, cr) = inc else {
                return None;
            };
            let ok = match (&**cl, &**cr) {
                (Expr::Var(cv), Expr::Int(1)) => cv == c,
                (Expr::Int(1), Expr::Var(cv)) => cv == c,
                _ => false,
            };
            if !ok {
                return None;
            }
            Some(VecKind::Count {
                base: bname.clone(),
                k,
                cvar: c.clone(),
            })
        }
        Stmt::Assign(svar, e) => {
            let mut terms = Vec::new();
            flatten_add(e, &mut terms);
            let mut found_s = false;
            let mut base: Option<String> = None;
            let mut m: i64 = 0;
            let mut c: i64 = 0;
            let mut index_terms = 0;
            for t in terms {
                match t {
                    Expr::Var(v) if v == svar => {
                        if found_s {
                            return None;
                        }
                        found_s = true;
                    }
                    Expr::Int(k) => c = c.wrapping_add(*k),
                    Expr::Index(b, i) => {
                        if !matches!(&**i, Expr::Var(iv) if iv == idx) {
                            return None;
                        }
                        let Expr::Var(bname) = &**b else {
                            return None;
                        };
                        if base.as_ref().map_or(false, |x| x != bname) {
                            return None;
                        }
                        base = Some(bname.clone());
                        m = m.wrapping_add(1);
                        index_terms += 1;
                    }
                    Expr::Bin(BinOp::Mul, l, r) => {
                        let (expr_side, mval) = match (&**l, &**r) {
                            (Expr::Int(k), other) => (other, *k),
                            (other, Expr::Int(k)) => (other, *k),
                            _ => return None,
                        };
                        let Expr::Index(b, i) = expr_side else {
                            return None;
                        };
                        if !matches!(&**i, Expr::Var(iv) if iv == idx) {
                            return None;
                        }
                        let Expr::Var(bname) = &**b else {
                            return None;
                        };
                        if base.as_ref().map_or(false, |x| x != bname) {
                            return None;
                        }
                        base = Some(bname.clone());
                        m = m.wrapping_add(mval);
                        index_terms += 1;
                    }
                    _ => return None,
                }
            }
            if !found_s || index_terms != 1 || m <= 0 || !matches!(m, 1 | 2 | 3 | 4 | 5 | 8 | 9) {
                return None;
            }
            Some(VecKind::Sum {
                base: base?,
                svar: svar.clone(),
                m,
                c,
            })
        }
        _ => None,
    }
}

pub fn compile(program: &Program) -> Result<Compiled, String> {
    compile_for(program, Target::MachO)
}

pub fn compile_for(program: &Program, target: Target) -> Result<Compiled, String> {
    // Merge prelude functions unless the user defined them.
    let mut fns: Vec<FnDecl> = Vec::new();
    let prelude = crate::parser::parse(PRELUDE)?;
    for pf in prelude.fns {
        if !program.fns.iter().any(|f| f.name == pf.name) {
            fns.push(pf);
        }
    }
    fns.extend(program.fns.iter().cloned());

    check_program(program, &fns)?;
    for f in fns.iter_mut() {
        fold_v2_exprs(f);
    }
    inline_leaf_calls(&mut fns);

    // Tail-recursion modulo addition: rewrite self-recursive calls of the
    // form `return E + f(args)` into a loop with an accumulator.
    for f in fns.iter_mut() {
        if matches!(f.name.as_str(), "main" | "print_int" | "strlen" | "prints") {
            continue;
        }
        if let Some(nf) = transform_tail_add(f) {
            *f = nf;
        }
    }

    let mut g = Gen {
        insns: Vec::new(),
        labels: HashMap::new(),
        fixups: Vec::new(),
        strings: Vec::new(),
        string_ids: HashMap::new(),
        next_label: 0,
        locals: HashMap::new(),
        frame_size: 0,
        var_regs: HashMap::new(),
        nregs: 0,
        cur_uses_fp: false,
        hoisted: Vec::new(),
        temp_regs: Vec::new(),
        temp_depth: 0,
        save_total: 0,
        nonneg: Vec::new(),
        no_vec: false,
        bare: target == Target::BareMetal,
    };

    // Entry stub at offset 0: save sp in x19 (argc/argv live there), call main, exit(0).
    let has_main = fns.iter().any(|f| f.name == "main");
    if !has_main {
        return Err("no 'main' function defined".to_string());
    }
    if g.bare {
        g.emit_bare_boot();
    } else {
        g.emit(0xAA0003F3); // mov x19, x0  (argc)
        g.emit(0xAA0103F4); // mov x20, x1  (argv)
        g.emit_bl("fn:main");
        g.load_imm(REG_X0, 0);
        g.load_imm(REG_X16, SYS_EXIT as i64);
        g.svc();
    }

    for f in &fns {
        g.gen_fn(f)?;
    }

    g.resolve()?;

    let mut text = Vec::with_capacity(g.insns.len() * 4);
    for w in &g.insns {
        text.extend_from_slice(&w.to_le_bytes());
    }
    // Pad to 8 bytes so data is aligned.
    while text.len() % 8 != 0 {
        text.push(0);
    }
    let mut data_labels: HashMap<String, usize> = HashMap::new();
    for (i, s) in g.strings.iter().enumerate() {
        data_labels.insert(format!("__str:{}", i), text.len());
        text.extend_from_slice(s.as_bytes());
        text.push(0); // null terminator so strings work as C-style byte pointers
        while text.len() % 8 != 0 {
            text.push(0);
        }
    }
    data_labels.insert("__putchar_cell".to_string(), text.len());
    text.extend_from_slice(&[0u8; 8]);
    data_labels.insert("__ticks_cell".to_string(), text.len());
    text.extend_from_slice(&[0u8; 8]);
    data_labels.insert("__heap_cell".to_string(), text.len());
    text.extend_from_slice(&[0u8; 8]);

    // Resolve data-address fixups now that offsets are known.
    let code_len = g.insns.len() * 4;
    for fx in &g.fixups {
        if let FixKind::Adr(rd) = fx.kind {
            if let Some(&off) = data_labels.get(&fx.label) {
                let pc = fx.idx * 4;
                let delta = off as i64 - pc as i64;
                let w = encode_adr(delta, rd)?;
                g.insns[fx.idx] = w;
            }
        }
    }
    // Rebuild text with patched data-address instructions.
    text.clear();
    for w in &g.insns {
        text.extend_from_slice(&w.to_le_bytes());
    }
    while text.len() % 8 != 0 {
        text.push(0);
    }
    let mut cur = text.len();
    for (i, s) in g.strings.iter().enumerate() {
        debug_assert_eq!(data_labels[&format!("__str:{}", i)], cur);
        text.extend_from_slice(s.as_bytes());
        text.push(0);
        while text.len() % 8 != 0 {
            text.push(0);
        }
        cur = text.len();
    }
    debug_assert_eq!(data_labels["__putchar_cell"], cur);
    text.extend_from_slice(&[0u8; 8]);
    cur += 8;
    debug_assert_eq!(data_labels["__ticks_cell"], cur);
    text.extend_from_slice(&[0u8; 8]);
    cur += 8;
    debug_assert_eq!(data_labels["__heap_cell"], cur);
    text.extend_from_slice(&[0u8; 8]);
    let _ = code_len;

    Ok(Compiled { text })
}

impl Gen {
    fn emit(&mut self, w: u32) -> usize {
        self.insns.push(w);
        self.insns.len() - 1
    }

    fn label(&mut self, name: &str) {
        self.labels.insert(name.to_string(), self.insns.len());
    }

    fn new_label(&mut self, prefix: &str) -> String {
        let n = self.next_label;
        self.next_label += 1;
        format!("{}{}", prefix, n)
    }

    fn fixup(&mut self, idx: usize, label: &str, kind: FixKind) {
        self.fixups.push(Fixup { idx, label: label.to_string(), kind });
    }

    fn str_label(&mut self, s: &str) -> (String, usize) {
        let id = if let Some(&id) = self.string_ids.get(s) {
            id
        } else {
            let id = self.strings.len();
            self.strings.push(s.to_string());
            self.string_ids.insert(s.to_string(), id);
            id
        };
        (format!("__str:{}", id), s.len())
    }

    fn load_imm(&mut self, rd: u32, val: i64) {
        let v = val as u64;
        let hw0 = (v & 0xFFFF) as u32;
        let hw1 = ((v >> 16) & 0xFFFF) as u32;
        let hw2 = ((v >> 32) & 0xFFFF) as u32;
        let hw3 = ((v >> 48) & 0xFFFF) as u32;
        self.emit(0xD2800000 | (hw0 << 5) | rd);
        if hw1 != 0 {
            self.emit(0xF2800000 | (1 << 21) | (hw1 << 5) | rd);
        }
        if hw2 != 0 {
            self.emit(0xF2800000 | (2 << 21) | (hw2 << 5) | rd);
        }
        if hw3 != 0 {
            self.emit(0xF2800000 | (3 << 21) | (hw3 << 5) | rd);
        }
    }

    fn svc(&mut self) {
        self.emit(0xD4000001);
    }

    fn mov_reg(&mut self, rd: u32, rm: u32) {
        // orr rd, xzr, rm
        self.emit(0xAA000000 | (rm << 16) | (REG_XZR << 5) | rd);
    }

    fn push_x0(&mut self) {
        // str x0, [sp, #-16]!
        self.emit(0xF81F0FE0 | REG_X0);
    }

    fn pop_to(&mut self, rt: u32) {
        // ldr rt, [sp], #16
        self.emit(0xF84107E0 | rt);
    }

    fn emit_b(&mut self, label: &str) {
        let idx = self.emit(0x14000000);
        self.fixup(idx, label, FixKind::B);
    }

    fn emit_bl(&mut self, label: &str) {
        let idx = self.emit(0x94000000);
        self.fixup(idx, label, FixKind::Bl);
    }

    fn emit_cbz(&mut self, rt: u32, label: &str) {
        let idx = self.emit(0xB4000000 | rt);
        self.fixup(idx, label, FixKind::Cbz(rt));
    }

    fn emit_cbnz(&mut self, rt: u32, label: &str) {
        let idx = self.emit(0xB5000000 | rt);
        self.fixup(idx, label, FixKind::Cbnz(rt));
    }

    fn emit_bcond(&mut self, cond: u32, label: &str) {
        let idx = self.emit(0x54000000 | cond);
        self.fixup(idx, label, FixKind::BCond(cond));
    }

    fn emit_adr(&mut self, rd: u32, label: &str) {
        let idx = self.emit(0x10000000 | rd);
        self.fixup(idx, label, FixKind::Adr(rd));
    }

    fn stp_pre(&mut self, r1: u32, r2: u32) {
        // stp r1, r2, [sp, #-16]!
        self.emit(0xA9800000 | (0x7E << 15) | (r2 << 10) | (REG_SP << 5) | r1);
    }

    fn ldp_post(&mut self, r1: u32, r2: u32) {
        // ldp r1, r2, [sp], #16
        self.emit(0xA8C00000 | (2 << 15) | (r2 << 10) | (REG_SP << 5) | r1);
    }

    fn emit_bare_boot(&mut self) {
        // Entry at offset 0 jumps past the vector table.
        self.emit_b("bare_boot");
        // Pad to offset 0x800: 2KB-aligned exception vector table at 0x40080800.
        while self.insns.len() < 0x800 / 4 {
            self.emit(0xD503201F); // nop
        }
        for slot in 0..16u32 {
            let target = match slot {
                4 | 8 | 12 => "vec_sync",
                5 | 9 | 13 => "vec_irq",
                _ => "vec_other",
            };
            self.emit_b(target);
            for _ in 1..32 {
                self.emit(0xD503201F); // nop
            }
        }
        self.label("bare_boot");
        // If started at EL2, drop to EL1 (AArch64, physical timer accessible).
        self.emit(0xD5384240); // mrs x0, CurrentEL
        self.emit(0xD342FC00); // lsr x0, x0, #2
        self.emit(0x92400400); // and x0, x0, #3
        self.emit(0xF100081F); // cmp x0, #2
        self.emit_bcond(COND_NE, "el1_entry");
        self.load_imm(REG_X0, 0x8000_0000);
        self.emit(0xD51C1100); // msr hcr_el2, x0
        self.load_imm(REG_X0, 3);
        self.emit(0xD51CE100); // msr cnthctl_el2, x0
        self.emit(0xD51CE07F); // msr cntvoff_el2, xzr
        self.load_imm(REG_X0, 0x3C5);
        self.emit(0xD51C4000); // msr spsr_el2, x0
        self.emit_adr(REG_X0, "el1_entry");
        self.emit(0xD51C4020); // msr elr_el2, x0
        self.emit(0xD69F03E0); // eret
        self.label("el1_entry");
        // Boot: VBAR, stack, GICv2, EL1 physical timer (≈128Hz), unmask IRQ.
        self.load_imm(REG_X0, 0x4008_0800);
        self.emit(0xD518C000); // msr vbar_el1, x0
        self.emit(0xD5033FDF); // isb
        self.load_imm(REG_X9, 0x47F0_0000);
        self.emit(0x9100013F); // mov sp, x9
        // PL011: CR = UARTEN | TXE | RXE (0x301)
        self.load_imm(REG_X9, 0x0900_0030);
        self.load_imm(REG_X10, 0x301);
        self.emit(0xB900012A); // str w10, [x9]
        self.load_imm(REG_X9, 0x0800_0000);
        self.load_imm(REG_X10, 1);
        self.emit(0xB900012A); // str w10, [x9] GICD_CTLR
        self.load_imm(REG_X9, 0x0800_041C);
        self.load_imm(REG_X10, 0xA0A0_A0A0u32 as i64);
        self.emit(0xB900012A); // GICD_IPRIORITYR
        self.load_imm(REG_X9, 0x0800_0100);
        self.load_imm(REG_X10, 1 << 30);
        self.emit(0xB900012A); // GICD_ISENABLER0 bit 30
        self.load_imm(REG_X9, 0x0801_0000);
        self.load_imm(REG_X10, 1);
        self.emit(0xB900012A); // GICC_CTLR
        self.load_imm(REG_X9, 0x0801_0004);
        self.load_imm(REG_X10, 0xFF);
        self.emit(0xB900012A); // GICC_PMR
        self.emit(0xD53BE009); // mrs x9, cntfrq_el0
        self.emit(0xD347FD29); // lsr x9, x9, #7
        self.emit(0xD51BE209); // msr cntp_tval_el0, x9
        self.load_imm(REG_X10, 1);
        self.emit(0xD51BE22A); // msr cntp_ctl_el0, x10
        self.emit(0xD50342FF); // msr daifclr, #2
        self.emit_bl("fn:main");
        let halt = self.new_label("halt");
        self.label(&halt);
        self.emit(0xD503207F); // wfi
        self.emit_b(&halt);

        self.label("vec_irq");
        for p in 0..9u32 {
            self.stp_pre(p * 2, p * 2 + 1);
        }
        self.stp_pre(29, 30);
        self.load_imm(REG_X9, 0x0801_000C); // GICC_IAR
        self.emit(0xB940012A); // ldr w10, [x9]
        self.emit(0x7100795F); // cmp w10, #30
        let skip = self.new_label("irq_skip");
        self.emit_bcond(COND_NE, &skip);
        self.emit_adr(REG_X9, "__ticks_cell");
        self.emit(0xF940012B); // ldr x11, [x9]
        self.emit(0x9100056B); // add x11, x11, #1
        self.emit(0xF900012B); // str x11, [x9]
        self.emit(0xD53BE009); // mrs x9, cntfrq_el0
        self.emit(0xD347FD29); // lsr x9, x9, #7
        self.emit(0xD51BE209); // msr cntp_tval_el0, x9
        self.label(&skip);
        self.load_imm(REG_X9, 0x0801_0010); // GICC_EOIR
        self.emit(0xB900012A); // str w10, [x9]
        self.ldp_post(29, 30);
        for p in (0..9u32).rev() {
            self.ldp_post(p * 2, p * 2 + 1);
        }
        self.emit(0xD69F03E0); // eret

        self.label("vec_sync");
        self.load_imm(REG_X9, 0x0900_0000);
        self.load_imm(REG_X10, 33);
        self.emit(0x3900012A); // strb w10, [x9]
        let s_loop = self.new_label("sync_halt");
        self.label(&s_loop);
        self.emit_b(&s_loop);
        self.label("vec_other");
        self.load_imm(REG_X9, 0x0900_0000);
        self.load_imm(REG_X10, 63);
        self.emit(0x3900012A);
        let o_loop = self.new_label("other_halt");
        self.label(&o_loop);
        self.emit_b(&o_loop);
    }

    fn gen_fn(&mut self, f: &FnDecl) -> Result<(), String> {
        self.locals.clear();
        self.var_regs.clear();
        self.frame_size = 0;
        self.nregs = 0;
        if f.params.len() > 8 {
            return Err(format!("function '{}' has more than 8 parameters", f.name));
        }
        // Pre-scan: params first, then `let` names in source order.
        let mut names: Vec<String> = Vec::new();
        for p in &f.params {
            if !names.iter().any(|n| n == p) {
                names.push(p.clone());
            }
        }
        collect_let_names(&f.body, &mut names);
        for (i, name) in names.iter().enumerate() {
            if i < 8 {
                self.var_regs.insert(name.clone(), 21 + i as u32);
            } else {
                let off = 16 + 8 * (i - 8) as i32;
                if off > 2048 {
                    return Err(format!("too many locals/parameters (max 256) near '{}'", name));
                }
                self.locals.insert(name.clone(), off);
                if off as usize > self.frame_size {
                    self.frame_size = off as usize;
                }
            }
        }
        let var_count = names.len().min(8);
        // Spill-across-call temps: use remaining callee-saved regs x21..x28.
        self.temp_regs.clear();
        self.temp_depth = 0;
        let need_temps = stmts_spill_depth(&f.body);
        let mut treg = 21 + var_count as u32;
        while self.temp_regs.len() < need_temps && treg <= 28 {
            self.temp_regs.push(treg);
            treg += 1;
        }
        self.nregs = var_count + self.temp_regs.len();
        let uses_fp = self.frame_size > 0 || stmts_use_alloc(&f.body);
        self.cur_uses_fp = uses_fp;
        self.nonneg = find_nonneg_vars(&f.body, &f.params);

        // Align function entries to 16 bytes for instruction fetch efficiency.
        while self.insns.len() % 4 != 0 {
            self.emit(0xD503201F); // nop
        }
        self.label(&format!("fn:{}", f.name));
        // Prologue: reserve one save area with a single pre-index update.
        // [sp] holds x29/x30; callee-saved regs follow at positive offsets.
        self.save_total = 0;
        let save_total = 16 + ((self.nregs + 1) / 2) * 16;
        if save_total <= 504 {
            self.save_total = save_total;
            let imm = (-((save_total / 8) as i32)) as u32 & 0x7F;
            // stp x29, x30, [sp, #-save_total]!
            self.emit(0xA9800000 | (imm << 15) | (30 << 10) | (REG_SP << 5) | 29);
            let mut i = 0usize;
            let mut off = 16u32;
            while i + 1 < self.nregs {
                let r1 = 21 + i as u32;
                let r2 = r1 + 1;
                // stp r1, r2, [sp, #off]
                self.emit(0xA9000000 | ((off / 8) << 15) | (r2 << 10) | (REG_SP << 5) | r1);
                i += 2;
                off += 16;
            }
            if i < self.nregs {
                let r = 21 + i as u32;
                // str r, [sp, #off]
                self.emit(0xF9000000 | ((off / 8) << 10) | (REG_SP << 5) | r);
            }
        } else {
            self.emit(0xA9BF7BFD); // stp x29, x30, [sp, #-16]!
            // Save callee-saved registers x21..x(20+nregs)
            let mut i = 0usize;
            while i + 1 < self.nregs {
                let r1 = 21 + i as u32;
                let r2 = r1 + 1;
                // stp r1, r2, [sp, #-16]!
                self.emit(0xA9800000 | (0x7E << 15) | (r2 << 10) | (REG_SP << 5) | r1);
                i += 2;
            }
            if i < self.nregs {
                let r = 21 + i as u32;
                self.emit(0xF81F0FE0 | r); // str r, [sp, #-16]!
            }
        }
        let sub_idx = if uses_fp {
            self.emit(0x910003FD); // mov x29, sp
            self.emit(0xD10003FF) // sub sp, sp, #frame (patched)
        } else {
            usize::MAX
        };

        for (i, p) in f.params.iter().enumerate() {
            if let Some(&r) = self.var_regs.get(p) {
                if r != i as u32 {
                    self.mov_reg(r, i as u32);
                }
            } else {
                let off = *self.locals.get(p).ok_or_else(|| "internal: missing param".to_string())?;
                self.emit_store_stack(off, i as u32)?;
            }
        }

        for s in &f.body {
            self.gen_stmt(s)?;
        }
        // Default return 0.
        self.load_imm(REG_X0, 0);
        self.emit_epilogue();

        if uses_fp {
            let frame = (self.frame_size + 15) / 16 * 16;
            if frame > 4095 {
                return Err(format!("function '{}' uses too much stack", f.name));
            }
            self.insns[sub_idx] = if frame == 0 {
                0xD503201F // nop
            } else {
                0xD10003FF | ((frame as u32) << 10)
            };
        }
        Ok(())
    }

    fn emit_epilogue(&mut self) {
        if self.cur_uses_fp {
            self.emit(0x910003BF); // mov sp, x29
        }
        if self.save_total > 0 {
            // Restore callee-saved regs at positive offsets, then pop x29/x30.
            let mut i = 0usize;
            let mut off = 16u32;
            while i + 1 < self.nregs {
                let r1 = 21 + i as u32;
                let r2 = r1 + 1;
                // ldp r1, r2, [sp, #off]
                self.emit(0xA9400000 | ((off / 8) << 15) | (r2 << 10) | (REG_SP << 5) | r1);
                i += 2;
                off += 16;
            }
            if i < self.nregs {
                let r = 21 + i as u32;
                // ldr r, [sp, #off]
                self.emit(0xF9400000 | ((off / 8) << 10) | (REG_SP << 5) | r);
            }
            let imm = (self.save_total / 8) as u32;
            // ldp x29, x30, [sp], #save_total
            self.emit(0xA8C00000 | (imm << 15) | (30 << 10) | (REG_SP << 5) | 29);
            self.emit(0xD65F03C0); // ret
            return;
        }
        let mut i = self.nregs;
        if i % 2 == 1 {
            let r = 21 + (i - 1) as u32;
            self.emit(0xF84107E0 | r); // ldr r, [sp], #16
            i -= 1;
        }
        while i >= 2 {
            let r1 = 21 + (i - 2) as u32;
            let r2 = r1 + 1;
            // ldp r1, r2, [sp], #16
            self.emit(0xA8C00000 | (2 << 15) | (r2 << 10) | (REG_SP << 5) | r1);
            i -= 2;
        }
        self.emit(0xA8C17BFD); // ldp x29, x30, [sp], #16
        self.emit(0xD65F03C0); // ret
    }

    fn var_reg(&self, name: &str) -> Option<u32> {
        self.var_regs.get(name).copied()
    }

    fn emit_load_stack(&mut self, off: i32, rt: u32) {
        if off <= 256 {
            self.emit(0xF8400000 | (((-off) as u32 & 0x1FF) << 12) | (REG_X29 << 5) | rt);
        } else {
            // sub x9, x29, #off ; ldr rt, [x9]
            self.emit(0xD1000000 | ((off as u32) << 10) | (REG_X29 << 5) | REG_X9);
            self.emit(0xF9400000 | (REG_X9 << 5) | rt);
        }
    }

    fn emit_store_stack(&mut self, off: i32, rt: u32) -> Result<(), String> {
        if off <= 256 {
            self.emit(0xF8000000 | (((-off) as u32 & 0x1FF) << 12) | (REG_X29 << 5) | rt);
        } else {
            // sub x9, x29, #off ; str rt, [x9]
            self.emit(0xD1000000 | ((off as u32) << 10) | (REG_X29 << 5) | REG_X9);
            self.emit(0xF9000000 | (REG_X9 << 5) | rt);
        }
        Ok(())
    }

    fn slot_of(&self, name: &str) -> Result<i32, String> {
        self.locals
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown variable '{}'", name))
    }

    fn load_local(&mut self, name: &str, rt: u32) -> Result<(), String> {
        if let Some(r) = self.var_reg(name) {
            if rt != r {
                self.mov_reg(rt, r);
            }
            return Ok(());
        }
        let off = self.slot_of(name)?;
        self.emit_load_stack(off, rt);
        Ok(())
    }

    fn store_local(&mut self, name: &str, rt: u32) -> Result<(), String> {
        if let Some(r) = self.var_reg(name) {
            if rt != r {
                self.mov_reg(r, rt);
            }
            return Ok(());
        }
        let off = self.slot_of(name)?;
        self.emit_store_stack(off, rt)?;
        Ok(())
    }

    fn gen_stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Let(name, e) => {
                if let Some(r) = self.var_reg(name) {
                    if Self::is_simple(e) {
                        self.gen_simple_into(e, r, 0)?;
                        return Ok(());
                    }
                }
                self.gen_expr(e)?;
                self.store_local(name, REG_X0)?;
            }
            Stmt::Assign(name, e) => {
                // In-place update: x = x op rhs (rhs does not reference x).
                if let Some(r) = self.var_reg(name) {
                    if let Expr::Bin(op, l, rr) = e {
                        if let Expr::Var(ln) = &**l {
                            if ln == name && !expr_mentions(rr, name) {
                                match op {
                                    BinOp::Add | BinOp::Sub
                                        if matches!(**rr, Expr::Int(v) if (0..=4095).contains(&v)) =>
                                    {
                                        let v = match **rr {
                                            Expr::Int(v) => v as u32,
                                            _ => unreachable!(),
                                        };
                                        let base = if *op == BinOp::Add { 0x91000000 } else { 0xD1000000 };
                                        self.emit(base | (v << 10) | (r << 5) | r);
                                        return Ok(());
                                    }
                                    BinOp::Add
                                    | BinOp::Sub
                                    | BinOp::Mul
                                    | BinOp::And
                                    | BinOp::Or
                                    | BinOp::Xor
                                    | BinOp::Shl
                                    | BinOp::Shr => {
                                        let rr2 = if Self::is_simple(rr) {
                                            self.eval_operand(rr, REG_X0, 0)?
                                        } else {
                                            self.gen_expr(rr)?;
                                            REG_X0
                                        };
                                        self.emit_bin_to(*op, r, r, rr2);
                                        return Ok(());
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                if let Some(r) = self.var_reg(name) {
                    if Self::is_simple(e) && safe_eval_into(e, name) {
                        self.gen_simple_into(e, r, 0)?;
                        return Ok(());
                    }
                }
                self.gen_expr(e)?;
                self.store_local(name, REG_X0)?;
            }
            Stmt::IndexAssign(name, idx, val) => {
                if Self::is_simple(idx) && Self::is_simple(val) {
                    let breg = if let Some(r) = self.var_reg(name) {
                        r
                    } else {
                        let off = self.slot_of(name)?;
                        self.emit_load_stack(off, REG_X10);
                        REG_X10
                    };
                    if let Expr::Int(v) = *idx {
                        if (0..=4095).contains(&v) {
                            let vreg = self.eval_store_val(val, REG_X11, 2)?;
                            self.emit(0xF9000000 | ((v as u32) << 10) | (breg << 5) | vreg);
                            return Ok(());
                        }
                    }
                    let ireg = self.eval_operand(idx, REG_X11, 2)?;
                    let vreg = self.eval_store_val(val, REG_X12, 3)?;
                    self.emit(0xF8207800 | (ireg << 16) | (breg << 5) | vreg);
                    return Ok(());
                }
                self.load_local(name, REG_X0)?;
                self.push_x0();
                self.gen_expr(idx)?;
                self.push_x0();
                self.gen_expr(val)?;
                self.mov_reg(REG_X2, REG_X0);
                self.pop_to(REG_X1); // index
                self.pop_to(REG_X0); // base
                // lsl x9, x1, #3 ; add x9, x0, x9 ; str x2, [x9]
                self.emit(0xD37DF000 | (REG_X1 << 5) | REG_X9);
                self.emit(0x8B000000 | (REG_X9 << 16) | (REG_X0 << 5) | REG_X9);
                self.emit(0xF9000000 | (REG_X9 << 5) | REG_X2);
                self.load_imm(REG_X0, 0);
            }
            Stmt::If(cond, then, els) => {
                let else_l = self.new_label("else");
                let end_l = self.new_label("endif");
                self.emit_branch_if_false(cond, &else_l)?;
                for st in then {
                    self.gen_stmt(st)?;
                }
                if !els.is_empty() {
                    self.emit_b(&end_l);
                }
                self.label(&else_l);
                for st in els {
                    self.gen_stmt(st)?;
                }
                self.label(&end_l);
            }
            Stmt::While(cond, body) => {
                if self.try_emit_vec_while(cond, body)? {
                    return Ok(());
                }
                let start = self.new_label("while");
                let end = self.new_label("endwhile");
                let saved = std::mem::take(&mut self.hoisted);
                // Hoisted values live in caller-saved registers, so only hoist
                // when the loop is call-free; otherwise calls would clobber them.
                let has_call = expr_has_call(cond) || body.iter().any(stmt_has_call);
                if !has_call {
                    let mut consts = Vec::new();
                    collect_consts(cond, &mut consts);
                    for st in body {
                        collect_stmt_consts(st, &mut consts);
                    }
                    let mut divs = Vec::new();
                    collect_divisors(cond, &mut divs);
                    for st in body {
                        collect_stmt_divisors(st, &mut divs);
                    }
                    let pool: [u32; 9] = [14, 15, 2, 3, 4, 5, 6, 7, 8];
                    // Priority first: large constants and divisors; then any
                    // small constants stored/loaded in the body (e.g. `a[i] = 1`).
                    let mut ordered: Vec<i64> = consts
                        .iter()
                        .copied()
                        .filter(|v| !(0..=4095).contains(v) || divs.contains(v))
                        .collect();
                    for v in consts {
                        if !(0..=4095).contains(&v) || divs.contains(&v) {
                            continue;
                        }
                        if ordered.contains(&v) {
                            continue;
                        }
                        ordered.push(v);
                    }
                    for v in ordered {
                        if saved.iter().any(|(hv, _)| *hv == v) {
                            continue;
                        }
                        if let Some(&reg) = pool.iter().find(|&&r| {
                            !saved.iter().any(|(_, sr)| *sr == r)
                                && !self.hoisted.iter().any(|(_, hr)| *hr == r)
                        }) {
                            self.load_imm(reg, v);
                            self.hoisted.push((v, reg));
                        } else {
                            break;
                        }
                    }
                }
                match const_cond_truth(cond) {
                    Some(true) => {
                        // Infinite loop: no condition code at all.
                        self.label(&start);
                        for st in body {
                            self.gen_stmt(st)?;
                        }
                        self.emit_b(&start);
                        self.label(&end);
                    }
                    Some(false) => {}
                    None => {
                        let factor = unroll_factor(body);
                        if factor > 1 {
                            // Unrolled rotated loop: entry test jumps straight
                            // to the exit when false; the taken back-branch is
                            // shared across `factor` iterations.
                            let check_bottom = self.new_label("while_check");
                            self.emit_branch_if_false(cond, &end)?;
                            self.label(&start);
                            for iter in 0..factor {
                                for st in body {
                                    self.gen_stmt(st)?;
                                }
                                if iter + 1 < factor {
                                    self.emit_branch_if_false(cond, &end)?;
                                }
                            }
                            self.label(&check_bottom);
                            self.emit_branch_if_true(cond, &start)?;
                            self.label(&end);
                        } else {
                            // Rotate the loop so the condition is checked at the
                            // bottom: one taken conditional branch per iteration.
                            let check = self.new_label("while_check");
                            self.emit_branch_if_false(cond, &end)?;
                            self.label(&start);
                            for st in body {
                                self.gen_stmt(st)?;
                            }
                            self.label(&check);
                            self.emit_branch_if_true(cond, &start)?;
                            self.label(&end);
                        }
                    }
                }
                self.hoisted = saved;
            }
            Stmt::Return(e) => {
                match e {
                    Some(e) => self.gen_expr(e)?,
                    None => self.load_imm(REG_X0, 0),
                }
                self.emit_epilogue();
            }
            Stmt::Print(e) => {
                if let Expr::Str(s) = e {
                    let (lbl, len) = self.str_label(s);
                    if self.bare {
                        self.emit_adr(REG_X9, &lbl);
                        self.load_imm(REG_X11, 0x0900_0000);
                        let lp = self.new_label("uart_str");
                        let done = self.new_label("uart_str_done");
                        self.label(&lp);
                        self.emit(0x3940012A); // ldrb w10, [x9]
                        self.emit_cbz(REG_X10, &done);
                        self.emit(0x3900016A); // strb w10, [x11]
                        self.emit(0x91000529); // add x9, x9, #1
                        self.emit_b(&lp);
                        self.label(&done);
                    } else {
                        self.emit_adr(REG_X1, &lbl);
                        self.load_imm(REG_X0, 1);
                        self.load_imm(REG_X2, len as i64);
                        self.load_imm(REG_X16, SYS_WRITE as i64);
                        self.svc();
                    }
                } else {
                    self.gen_expr(e)?;
                    self.emit_bl("fn:print_int");
                }
            }
            Stmt::ExprStmt(e) => {
                self.gen_expr(e)?;
            }
        }
        Ok(())
    }

    fn is_simple(e: &Expr) -> bool {
        match e {
            Expr::Int(_) | Expr::Var(_) | Expr::Str(_) => true,
            Expr::Neg(inner) | Expr::Not(inner) => Self::is_simple(inner),
            Expr::Bin(_, l, r) => Self::is_simple(l) && Self::is_simple(r),
            Expr::Index(base, idx) => Self::is_simple(base) && Self::is_simple(idx),
            Expr::Call(_, _) => false,
        }
    }

    fn is_leaf(e: &Expr) -> bool {
        match e {
            Expr::Int(_) | Expr::Var(_) | Expr::Str(_) => true,
            Expr::Neg(inner) | Expr::Not(inner) => Self::is_leaf(inner),
            Expr::Bin(_, l, r) => Self::is_leaf(l) && Self::is_leaf(r),
            Expr::Index(base, idx) => Self::is_leaf(base) && Self::is_leaf(idx),
            Expr::Call(_, _) => false,
        }
    }

    /// Auto-vectorize simple counted array loops with NEON:
    ///   fill:  while (i < n) { a[i] = k; i = i + 1; }
    ///   count: while (i < n) { if (a[i] == k) { c = c + 1; } i = i + 1; }
    ///   sum:   while (i < n) { s = s + a[i]*m + c; i = i + 1; }
    /// Emits a 2-lane main loop and falls back to the scalar loop for the
    /// remaining elements. Returns false (emitting nothing) if the loop does
    /// not match one of these shapes.
    fn try_emit_vec_while(&mut self, cond: &Expr, body: &[Stmt]) -> Result<bool, String> {
        if self.no_vec {
            return Ok(false);
        }
        let (idx, nvar, nconst): (String, Option<String>, i64) = match cond {
            Expr::Bin(BinOp::Lt, l, r) => match (&**l, &**r) {
                (Expr::Var(i), Expr::Var(n)) => (i.clone(), Some(n.clone()), 0),
                (Expr::Var(i), Expr::Int(k)) if *k >= 2 => (i.clone(), None, *k),
                _ => return Ok(false),
            },
            _ => return Ok(false),
        };
        let kind = match parse_vec_body(&idx, body) {
            Some(k) => k,
            None => return Ok(false),
        };
        // Check all referenced variables exist before emitting anything.
        let mut names: Vec<&str> = vec![&idx];
        if let Some(n) = &nvar {
            names.push(n);
        }
        match &kind {
            VecKind::Fill { base, .. } => names.push(base),
            VecKind::Count { base, cvar, .. } => {
                names.push(base);
                names.push(cvar);
            }
            VecKind::Sum { base, svar, .. } => {
                names.push(base);
                names.push(svar);
            }
        }
        if names
            .iter()
            .any(|n| !self.var_regs.contains_key(*n) && !self.locals.contains_key(*n))
        {
            return Ok(false);
        }

        let two = self.new_label("vec2_chk");
        let tail = self.new_label("vec_tail");
        let start = self.new_label("vec_loop8");
        let start2 = self.new_label("vec_loop2");
        // x9 = base, x10 = i, x11 = N, x13 = limit
        match &kind {
            VecKind::Fill { base, .. } | VecKind::Count { base, .. } | VecKind::Sum { base, .. } => {
                self.load_local(base, REG_X9)?;
            }
        }
        self.load_local(&idx, REG_X10)?;
        match &nvar {
            Some(n) => self.load_local(n, REG_X11)?,
            None => self.load_imm(REG_X11, nconst),
        }
        // if (N < 8) goto two-lane check
        self.emit(0xF1000000 | (8 << 10) | (REG_X11 << 5) | REG_XZR); // cmp x11, #8
        self.emit_bcond(COND_LT, &two);
        // sub x13, x11, #8  (limit)
        self.emit(0xD1000000 | (8 << 10) | (REG_X11 << 5) | 13);
        // cmp x10, x13
        self.emit(0xEB000000 | (13 << 16) | (REG_X10 << 5) | REG_XZR);
        self.emit_bcond(COND_GT, &two);

        // 8-lane main loop: four 2-lane blocks per iteration.
        match &kind {
            VecKind::Fill { k, .. } => {
                self.load_imm(REG_X12, *k);
                self.emit(0x4E080C00 | (REG_X12 << 5) | 0); // dup v0.2d, x12
            }
            VecKind::Count { k, .. } => {
                self.emit(0x6F00E400); // movi v0.2d, #0
                self.load_imm(REG_X12, *k);
                self.emit(0x4E080C00 | (REG_X12 << 5) | 1); // dup v1.2d, x12
            }
            VecKind::Sum { c, .. } => {
                self.emit(0x6F00E400); // movi v0.2d, #0
                if *c != 0 {
                    self.load_imm(REG_X12, *c);
                    self.emit(0x4E080C00 | (REG_X12 << 5) | 5); // dup v5.2d, x12
                }
            }
        }

        self.label(&start);
        // add x16, x9, x10, lsl #3
        self.emit(0x8B000000 | (3 << 10) | (REG_X10 << 16) | (REG_X9 << 5) | 16);
        for blk in 0..4u32 {
            let off = blk * 16;
            match &kind {
                VecKind::Fill { .. } => {
                    // str q0, [x16, #off]
                    self.emit(0x3D800000 | ((off / 16) << 10) | (16 << 5) | 0);
                }
                VecKind::Count { .. } => {
                    // ldr q2, [x16, #off]
                    self.emit(0x3DC00000 | ((off / 16) << 10) | (16 << 5) | 2);
                    // cmeq v3.2d, v2.2d, v1.2d
                    self.emit(0x6EE08C00 | (1 << 16) | (2 << 5) | 3);
                    // sub v0.2d, v0.2d, v3.2d
                    self.emit(0x6EE08400 | (3 << 16) | (0 << 5) | 0);
                }
                VecKind::Sum { m, c, .. } => {
                    // ldr q2, [x16, #off]
                    self.emit(0x3DC00000 | ((off / 16) << 10) | (16 << 5) | 2);
                    let term: u32 = match *m {
                        1 => 2,
                        2 | 4 | 8 => {
                            let sh = match *m {
                                2 => 1,
                                4 => 2,
                                _ => 3,
                            };
                            self.emit(0x4F405400 | (sh << 16) | (2 << 5) | 3);
                            3
                        }
                        3 | 5 | 9 => {
                            let sh = match *m {
                                3 => 1,
                                5 => 2,
                                _ => 3,
                            };
                            self.emit(0x4F405400 | (sh << 16) | (2 << 5) | 4);
                            self.emit(0x4EE08400 | (4 << 16) | (2 << 5) | 3);
                            3
                        }
                        _ => 2,
                    };
                    if *c != 0 {
                        if term == 2 {
                            self.emit(0x4EE08400 | (2 << 16) | (5 << 5) | 3);
                        } else {
                            self.emit(0x4EE08400 | (5 << 16) | (3 << 5) | 3);
                        }
                        self.emit(0x4EE08400 | (3 << 16) | (0 << 5) | 0);
                    } else {
                        self.emit(0x4EE08400 | (term << 16) | (0 << 5) | 0);
                    }
                }
            }
        }
        // add x10, x10, #8
        self.emit(0x91000000 | (8 << 10) | (REG_X10 << 5) | REG_X10);
        // cmp x10, x13 ; b.le start
        self.emit(0xEB000000 | (13 << 16) | (REG_X10 << 5) | REG_XZR);
        self.emit_bcond(COND_LE, &start);

        // 2-lane loop for the remaining 2..7 elements.
        self.label(&two);
        // if (N < 2) goto tail
        self.emit(0xF1000000 | (2 << 10) | (REG_X11 << 5) | REG_XZR); // cmp x11, #2
        self.emit_bcond(COND_LT, &tail);
        // sub x13, x11, #2  (limit)
        self.emit(0xD1000000 | (2 << 10) | (REG_X11 << 5) | 13);
        // cmp x10, x13
        self.emit(0xEB000000 | (13 << 16) | (REG_X10 << 5) | REG_XZR);
        self.emit_bcond(COND_GT, &tail);

        self.label(&start2);
        // add x16, x9, x10, lsl #3
        self.emit(0x8B000000 | (3 << 10) | (REG_X10 << 16) | (REG_X9 << 5) | 16);
        match &kind {
            VecKind::Fill { .. } => {
                // str q0, [x16]
                self.emit(0x3D800000 | (16 << 5) | 0);
            }
            VecKind::Count { .. } => {
                // ldr q2, [x16]
                self.emit(0x3DC00000 | (16 << 5) | 2);
                // cmeq v3.2d, v2.2d, v1.2d
                self.emit(0x6EE08C00 | (1 << 16) | (2 << 5) | 3);
                // sub v0.2d, v0.2d, v3.2d
                self.emit(0x6EE08400 | (3 << 16) | (0 << 5) | 0);
            }
            VecKind::Sum { m, c, .. } => {
                // ldr q2, [x16]
                self.emit(0x3DC00000 | (16 << 5) | 2);
                let term: u32 = match *m {
                    1 => 2,
                    2 | 4 | 8 => {
                        let sh = match *m {
                            2 => 1,
                            4 => 2,
                            _ => 3,
                        };
                        // shl v3.2d, v2.2d, #sh
                        self.emit(0x4F405400 | (sh << 16) | (2 << 5) | 3);
                        3
                    }
                    3 | 5 | 9 => {
                        let sh = match *m {
                            3 => 1,
                            5 => 2,
                            _ => 3,
                        };
                        // shl v4.2d, v2.2d, #sh ; add v3.2d, v2.2d, v4.2d
                        self.emit(0x4F405400 | (sh << 16) | (2 << 5) | 4);
                        self.emit(0x4EE08400 | (4 << 16) | (2 << 5) | 3);
                        3
                    }
                    _ => 2,
                };
                if *c != 0 {
                    // add v3.2d, v3.2d, v5.2d (or v2 path needs v3)
                    if term == 2 {
                        self.emit(0x4EE08400 | (2 << 16) | (5 << 5) | 3);
                    } else {
                        self.emit(0x4EE08400 | (5 << 16) | (3 << 5) | 3);
                    }
                    // add v0.2d, v0.2d, v3.2d
                    self.emit(0x4EE08400 | (3 << 16) | (0 << 5) | 0);
                } else {
                    // add v0.2d, v0.2d, term
                    self.emit(0x4EE08400 | (term << 16) | (0 << 5) | 0);
                }
            }
        }
        // add x10, x10, #2
        self.emit(0x91000000 | (2 << 10) | (REG_X10 << 5) | REG_X10);
        // cmp x10, x13 ; b.le start2
        self.emit(0xEB000000 | (13 << 16) | (REG_X10 << 5) | REG_XZR);
        self.emit_bcond(COND_LE, &start2);

        self.label(&tail);
        match &kind {
            VecKind::Fill { .. } => {}
            VecKind::Count { cvar, .. } => {
                // addp d4, v0.2d ; fmov x17, d4
                self.emit(0x5EF1B800 | (0 << 5) | 4);
                self.emit(0x9E660000 | (4 << 5) | 17);
                self.load_local(cvar, REG_X0)?;
                // add x0, x0, x17
                self.emit(0x8B000000 | (17 << 16) | (REG_X0 << 5) | REG_X0);
                self.store_local(cvar, REG_X0)?;
            }
            VecKind::Sum { svar, .. } => {
                self.emit(0x5EF1B800 | (0 << 5) | 4);
                self.emit(0x9E660000 | (4 << 5) | 17);
                self.load_local(svar, REG_X0)?;
                self.emit(0x8B000000 | (17 << 16) | (REG_X0 << 5) | REG_X0);
                self.store_local(svar, REG_X0)?;
            }
        }
        self.store_local(&idx, REG_X10)?;
        // Scalar tail for the remaining elements.
        self.no_vec = true;
        let res = self.gen_stmt(&Stmt::While(cond.clone(), body.to_vec()));
        self.no_vec = false;
        res?;
        Ok(true)
    }

    /// Strength-reduce `n / d` or `n % d` for a positive constant d using
    /// the same signed-magic sequence clang emits (smulh + sign fixup).
    fn emit_const_divmod(
        &mut self,
        op: BinOp,
        dst: u32,
        lr: u32,
        d: i64,
        nonneg: bool,
    ) -> Result<(), String> {
        let n = if lr == dst {
            self.mov_reg(REG_X17, lr);
            REG_X17
        } else {
            lr
        };
        if nonneg {
            // Operand is proven >= 0: the signed magic sequence needs no
            // sign-fixup add (the high half is non-negative), saving a step.
            if let Some((s, m, add)) = magic_signed(d) {
                let mreg = if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == m) {
                    hr
                } else {
                    self.load_imm(REG_X16, m);
                    REG_X16
                };
                // smulh x16, n, mreg
                self.emit(0x9B407C00 | (mreg << 16) | (n << 5) | REG_X16);
                if add {
                    // add x16, x16, n
                    self.emit(0x8B000000 | (n << 16) | (REG_X16 << 5) | REG_X16);
                }
                if s == 0 {
                    if dst != REG_X16 {
                        self.mov_reg(dst, REG_X16);
                    }
                } else {
                    // asr dst, x16, #s
                    self.emit(
                        0x93400000 | (s << 16) | (63 << 10) | (REG_X16 << 5) | dst,
                    );
                }
                if op == BinOp::Mod {
                    let dreg = if let Some(&(_, dr)) = self.hoisted.iter().find(|(hv, _)| *hv == d) {
                        dr
                    } else {
                        self.load_imm(REG_X9, d);
                        REG_X9
                    };
                    // msub dst, dst(q), dreg(d), n
                    self.emit(0x9B008000 | (dreg << 16) | (n << 10) | (dst << 5) | dst);
                }
                return Ok(());
            }
            // Operand is proven >= 0: unsigned magic needs no sign fixup.
            if d > 0 && (d & (d - 1)) == 0 {
                let k = d.trailing_zeros();
                if op == BinOp::Div {
                    if k == 0 {
                        if dst != n {
                            self.mov_reg(dst, n);
                        }
                    } else {
                        // lsr dst, n, #k
                        self.emit(
                            0xD3400000 | ((64 - k) << 16) | ((63 - k) << 10) | (n << 5) | dst,
                        );
                    }
                } else {
                    let mask = d - 1;
                    let mreg = if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == mask) {
                        hr
                    } else {
                        self.load_imm(REG_X9, mask);
                        REG_X9
                    };
                    // and dst, n, mreg
                    self.emit(0x8A000000 | (mreg << 16) | (n << 5) | dst);
                }
                return Ok(());
            }
            if let Some((s, m)) = magic_unsigned(d) {
                let mreg = if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == m) {
                    hr
                } else {
                    self.load_imm(REG_X16, m);
                    REG_X16
                };
                // umulh x16, n, mreg
                self.emit(0x9BC07C00 | (mreg << 16) | (n << 5) | REG_X16);
                if s == 0 {
                    if dst != REG_X16 {
                        self.mov_reg(dst, REG_X16);
                    }
                } else {
                    // lsr dst, x16, #s
                    self.emit(
                        0xD3400000 | ((64 - s) << 16) | ((63 - s) << 10) | (REG_X16 << 5) | dst,
                    );
                }
                if op == BinOp::Mod {
                    let dreg = if let Some(&(_, dr)) = self.hoisted.iter().find(|(hv, _)| *hv == d) {
                        dr
                    } else {
                        self.load_imm(REG_X9, d);
                        REG_X9
                    };
                    // msub dst, dst(q), dreg(d), n
                    self.emit(0x9B008000 | (dreg << 16) | (n << 10) | (dst << 5) | dst);
                }
                return Ok(());
            }
        }
        let (s, m, add) = match magic_signed(d) {
            Some(v) => v,
            None => {
                // Fallback: hardware divide.
                if op == BinOp::Div {
                    self.emit(0x9AC00C00 | (REG_X1 << 16) | (n << 5) | dst);
                } else {
                    self.emit(0x9AC00C00 | (REG_X1 << 16) | (n << 5) | REG_X9);
                    self.emit(0x9B008000 | (REG_X1 << 16) | (n << 10) | (REG_X9 << 5) | dst);
                }
                return Ok(());
            }
        };
        // Reuse a hoisted magic multiplier when available (e.g. inside loops).
        let mreg = if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == m) {
            hr
        } else {
            self.load_imm(REG_X16, m);
            REG_X16
        };
        // smulh x16, n, mreg  (x16 is scratch; mreg may be a hoisted register)
        self.emit(0x9B407C00 | (mreg << 16) | (n << 5) | REG_X16);
        if add {
            // add x16, x16, n
            self.emit(0x8B000000 | (n << 16) | (REG_X16 << 5) | REG_X16);
        }
        // asr x9, x16, #s  (immr = s, imms = 63)
        self.emit(0x93400000 | (s << 16) | (63 << 10) | (REG_X16 << 5) | REG_X9);
        // add dst, x9, x16, lsr #63
        self.emit(0x8B400000 | (63 << 10) | (REG_X16 << 16) | (REG_X9 << 5) | dst);
        if op == BinOp::Mod {
            let dreg = if let Some(&(_, dr)) = self.hoisted.iter().find(|(hv, _)| *hv == d) {
                dr
            } else {
                self.load_imm(REG_X9, d);
                REG_X9
            };
            // msub dst, dst(q), dreg(d), n
            self.emit(0x9B008000 | (dreg << 16) | (n << 10) | (dst << 5) | dst);
        }
        Ok(())
    }

    /// Deep-nesting fallback: evaluate `e` via the stack evaluator and place
    /// the result in `dst`. The stack evaluator uses x0 as its accumulator, so
    /// when `dst` is not x0 (meaning an outer expression may hold a live value
    /// in x0) x0 is saved and restored around the evaluation.
    fn gen_simple_fallback(&mut self, e: &Expr, dst: u32) -> Result<(), String> {
        // The stack evaluator uses x0 (accumulator) and x1 (second operand).
        // Preserve any of them that could be live in an outer expression,
        // while leaving `dst` free to receive the result.
        let save_x1 = dst != REG_X1;
        let save_x0 = dst != REG_X0;
        if save_x1 {
            self.emit(0xF81F0FE1); // str x1, [sp, #-16]!
        }
        if save_x0 {
            self.push_x0();
        }
        self.gen_simple_stack(e)?;
        if save_x0 {
            self.mov_reg(dst, REG_X0);
            self.pop_to(REG_X0);
        }
        if save_x1 {
            self.emit(0xF84107E1); // ldr x1, [sp], #16
        }
        Ok(())
    }

    /// Stack-based evaluator for deeply nested simple expressions.
    /// Uses only x0, x1, x9 and the stack; never touches scratch or hoisted regs.
    fn gen_simple_stack(&mut self, e: &Expr) -> Result<(), String> {
        match e {
            Expr::Int(v) => self.load_imm(REG_X0, *v),
            Expr::Str(s) => {
                let (lbl, _) = self.str_label(s);
                self.emit_adr(REG_X0, &lbl);
            }
            Expr::Var(name) => self.load_local(name, REG_X0)?,
            Expr::Neg(inner) => {
                self.gen_simple_stack(inner)?;
                self.emit(0xCB0003E0 | (REG_X0 << 16) | REG_X0);
            }
            Expr::Not(inner) => {
                self.gen_simple_stack(inner)?;
                self.emit(0xAA2003E0 | (REG_X0 << 16) | REG_X0);
            }
            Expr::Index(base, idx) => {
                self.gen_simple_stack(base)?;
                self.push_x0();
                self.gen_simple_stack(idx)?;
                self.mov_reg(REG_X1, REG_X0);
                self.pop_to(REG_X0);
                self.emit(0xD37DF000 | (REG_X1 << 5) | REG_X9);
                self.emit(0x8B000000 | (REG_X9 << 16) | (REG_X0 << 5) | REG_X9);
                self.emit(0xF9400000 | (REG_X9 << 5) | REG_X0);
            }
            Expr::Bin(op, l, r) => {
                self.gen_simple_stack(l)?;
                self.push_x0();
                self.gen_simple_stack(r)?;
                self.mov_reg(REG_X1, REG_X0);
                self.pop_to(REG_X0);
                self.emit_bin(*op, REG_X0, REG_X1);
            }
            _ => return Err("internal: non-simple expression in stack path".to_string()),
        }
        Ok(())
    }

    /// Evaluate an operand: a register-allocated variable is used directly,
    /// otherwise it is computed into `tmp`.
    fn eval_operand(&mut self, e: &Expr, tmp: u32, depth: usize) -> Result<u32, String> {
        if let Expr::Var(name) = e {
            if let Some(r) = self.var_reg(name) {
                return Ok(r);
            }
        }
        self.gen_simple_into(e, tmp, depth)?;
        Ok(tmp)
    }

    /// Value for a store: variables in registers and the literal 0 (xzr) need no code.
    fn eval_store_val(&mut self, e: &Expr, tmp: u32, depth: usize) -> Result<u32, String> {
        if let Expr::Var(name) = e {
            if let Some(r) = self.var_reg(name) {
                return Ok(r);
            }
        }
        if let Expr::Int(0) = e {
            return Ok(REG_XZR);
        }
        if let Expr::Int(v) = e {
            if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == *v) {
                return Ok(hr);
            }
        }
        self.gen_simple_into(e, tmp, depth)?;
        Ok(tmp)
    }

    /// Evaluate a simple (call-free) expression into `dst` without stack traffic.
    /// Uses scratch registers x10..x15 for nested operands; x9/x16/x17 are
    /// reserved for division/modulo intermediates.
    fn gen_simple_into(&mut self, e: &Expr, dst: u32, depth: usize) -> Result<(), String> {
        const SCRATCH: [u32; 4] = [10, 11, 12, 13];
        match e {
            Expr::Int(v) => {
                if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == *v) {
                    if dst != hr {
                        self.mov_reg(dst, hr);
                    }
                } else {
                    self.load_imm(dst, *v);
                }
            }
            Expr::Str(s) => {
                let (lbl, _) = self.str_label(s);
                self.emit_adr(dst, &lbl);
            }
            Expr::Var(name) => self.load_local(name, dst)?,
            Expr::Neg(inner) => {
                let r = self.eval_operand(inner, dst, depth + 1)?;
                // sub dst, xzr, r
                self.emit(0xCB000000 | (r << 16) | (REG_XZR << 5) | dst);
            }
            Expr::Not(inner) => {
                let r = self.eval_operand(inner, dst, depth + 1)?;
                // mvn dst, r = orn dst, xzr, r
                self.emit(0xAA200000 | (r << 16) | (REG_XZR << 5) | dst);
            }
            Expr::Index(base, idx) => {
                if depth >= SCRATCH.len() {
                    // Deep nesting: evaluate on the stack using only x0/x1/x9
                    // so live scratch registers are preserved.
                    self.gen_simple_fallback(e, dst)?;
                    return Ok(());
                }
                let breg = self.eval_operand(base, dst, depth + 1)?;
                if let Expr::Int(v) = **idx {
                    if (0..=4095).contains(&v) {
                        // ldr dst, [breg, #v*8]
                        self.emit(0xF9400000 | ((v as u32) << 10) | (breg << 5) | dst);
                        return Ok(());
                    }
                }
                let tmp = SCRATCH[depth];
                let ireg = self.eval_operand(idx, tmp, depth + 1)?;
                // ldr dst, [breg, ireg, lsl #3]
                self.emit(0xF8607800 | (ireg << 16) | (breg << 5) | dst);
            }
            Expr::Bin(op, l, r) => {
                if let Expr::Int(v) = **r {
                    match op {
                        BinOp::Add | BinOp::Sub if (0..=4095).contains(&v) => {
                            let lr = self.eval_operand(l, dst, depth + 1)?;
                            let base = if *op == BinOp::Add { 0x91000000 } else { 0xD1000000 };
                            self.emit(base | ((v as u32) << 10) | (lr << 5) | dst);
                            return Ok(());
                        }
                        BinOp::Add | BinOp::Sub if self.hoisted.iter().any(|(hv, _)| *hv == v) => {
                            let hr = self.hoisted.iter().find(|(hv, _)| *hv == v).unwrap().1;
                            let lr = self.eval_operand(l, dst, depth + 1)?;
                            let base = if *op == BinOp::Add { 0x8B000000 } else { 0xCB000000 };
                            self.emit(base | (hr << 16) | (lr << 5) | dst);
                            return Ok(());
                        }
                        BinOp::Div | BinOp::Mod if v > 1 => {
                            let nonneg = matches!(&**l, Expr::Var(n) if self.nonneg.iter().any(|x| x == n));
                            let lr = self.eval_operand(l, dst, depth + 1)?;
                            self.emit_const_divmod(*op, dst, lr, v, nonneg)?;
                            return Ok(());
                        }
                        BinOp::Mul if matches!(v, 2 | 3 | 4 | 5 | 8 | 9) => {
                            let lr = self.eval_operand(l, dst, depth + 1)?;
                            match v {
                                2 | 4 | 8 => {
                                    let k = match v {
                                        2 => 1u32,
                                        4 => 2,
                                        _ => 3,
                                    };
                                    // lsl dst, lr, #k (UBFM alias)
                                    self.emit(
                                        0xD3400000
                                            | ((64 - k) << 16)
                                            | ((63 - k) << 10)
                                            | (lr << 5)
                                            | dst,
                                    );
                                }
                                _ => {
                                    let sh = match v {
                                        3 => 1u32,
                                        5 => 2,
                                        _ => 3,
                                    };
                                    // add dst, lr, lr, lsl #sh
                                    self.emit(
                                        0x8B000000
                                            | (sh << 10)
                                            | (lr << 16)
                                            | (lr << 5)
                                            | dst,
                                    );
                                }
                            }
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                if depth >= SCRATCH.len() {
                    self.gen_simple_fallback(e, dst)?;
                    return Ok(());
                }
                let tmp = SCRATCH[depth];
                let lr = self.eval_operand(l, dst, depth + 1)?;
                let rr = self.eval_operand(r, tmp, depth + 1)?;
                self.emit_bin_to(*op, dst, lr, rr);
            }
            _ => return Err("internal: non-simple expression in simple path".to_string()),
        }
        Ok(())
    }

    /// Emit `x0 = xl op xr`.
    fn emit_bin(&mut self, op: BinOp, xl: u32, xr: u32) {
        self.emit_bin_to(op, REG_X0, xl, xr);
    }

    /// Emit `rd = xl op xr`.
    fn emit_bin_to(&mut self, op: BinOp, rd: u32, xl: u32, xr: u32) {
        match op {
            BinOp::Add => {
                self.emit(0x8B000000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Sub => {
                self.emit(0xCB000000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Mul => {
                self.emit(0x9B007C00 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Div => {
                self.emit(0x9AC00C00 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Mod => {
                // sdiv x9, xl, xr ; msub rd, x9, xr, xl
                self.emit(0x9AC00C00 | (xr << 16) | (xl << 5) | REG_X9);
                self.emit(0x9B008000 | (xr << 16) | (xl << 10) | (REG_X9 << 5) | rd);
            }
            BinOp::And => {
                self.emit(0x8A000000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Or => {
                self.emit(0xAA000000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Xor => {
                self.emit(0xCA000000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Shl => {
                self.emit(0x9AC02000 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Shr => {
                self.emit(0x9AC02400 | (xr << 16) | (xl << 5) | rd);
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                // cmp xl, xr -> subs xzr, xl, xr
                self.emit(0xEB000000 | (xr << 16) | (xl << 5) | REG_XZR);
                let cond = Self::cond_of(op);
                // cset rd, cond = csinc rd, xzr, xzr, invert(cond)
                self.emit(0x9A9F07E0 | ((cond ^ 1) << 12) | rd);
            }
        }
    }

    fn cond_of(op: BinOp) -> u32 {
        match op {
            BinOp::Eq => COND_EQ,
            BinOp::Ne => COND_NE,
            BinOp::Lt => COND_LT,
            BinOp::Le => COND_LE,
            BinOp::Gt => COND_GT,
            BinOp::Ge => COND_GE,
            _ => unreachable!(),
        }
    }

    /// Branch to `label` when `cond` is false, fusing comparisons into cmp+b.cond.
    fn emit_branch_if_false(&mut self, cond: &Expr, label: &str) -> Result<(), String> {
        self.emit_branch(cond, label, false)
    }

    fn emit_branch_if_true(&mut self, cond: &Expr, label: &str) -> Result<(), String> {
        self.emit_branch(cond, label, true)
    }

    fn emit_branch(&mut self, cond: &Expr, label: &str, jump_if_true: bool) -> Result<(), String> {
        // Constant comparisons: fold at compile time.
        if let Expr::Bin(op, l, r) = cond {
            if let (Expr::Int(a), Expr::Int(b)) = (&**l, &**r) {
                let truth = match op {
                    BinOp::Eq => a == b,
                    BinOp::Ne => a != b,
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    BinOp::Ge => a >= b,
                    _ => true,
                };
                if truth == jump_if_true {
                    self.emit_b(label);
                }
                return Ok(());
            }
        }
        if let Expr::Bin(op, l, r) = cond {
            if matches!(
                op,
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
            ) && Self::is_simple(l)
                && Self::is_simple(r)
            {
                let lr = self.eval_operand(l, REG_X0, 0)?;
                let cond_code = if jump_if_true {
                    Self::cond_of(*op)
                } else {
                    Self::cond_of(*op) ^ 1
                };
                if let Expr::Int(v) = **r {
                    if (0..=4095).contains(&v) {
                        // subs xzr, lr, #v
                        self.emit(0xF1000000 | ((v as u32) << 10) | (lr << 5) | REG_XZR);
                        self.emit_bcond(cond_code, label);
                        return Ok(());
                    }
                    if let Some(&(_, hr)) = self.hoisted.iter().find(|(hv, _)| *hv == v) {
                        // subs xzr, lr, hr
                        self.emit(0xEB000000 | (hr << 16) | (lr << 5) | REG_XZR);
                        self.emit_bcond(cond_code, label);
                        return Ok(());
                    }
                }
                let rr = self.eval_operand(r, REG_X1, 0)?;
                // subs xzr, lr, rr
                self.emit(0xEB000000 | (rr << 16) | (lr << 5) | REG_XZR);
                self.emit_bcond(cond_code, label);
                return Ok(());
            }
        }
        self.gen_expr(cond)?;
        if jump_if_true {
            self.emit_cbnz(REG_X0, label);
        } else {
            self.emit_cbz(REG_X0, label);
        }
        Ok(())
    }

    fn is_commutative(op: BinOp) -> bool {
        matches!(
            op,
            BinOp::Add | BinOp::Mul | BinOp::Eq | BinOp::Ne | BinOp::And | BinOp::Or | BinOp::Xor
        )
    }

    fn swapped(op: BinOp) -> BinOp {
        match op {
            BinOp::Lt => BinOp::Gt,
            BinOp::Le => BinOp::Ge,
            BinOp::Gt => BinOp::Lt,
            BinOp::Ge => BinOp::Le,
            other => other,
        }
    }

    fn gen_expr(&mut self, e: &Expr) -> Result<(), String> {
        if Self::is_simple(e) {
            return self.gen_simple_into(e, REG_X0, 0);
        }
        match e {
            Expr::Int(v) => self.load_imm(REG_X0, *v),
            Expr::Str(s) => {
                let (lbl, _) = self.str_label(s);
                self.emit_adr(REG_X0, &lbl);
            }
            Expr::Var(name) => self.load_local(name, REG_X0)?,
            Expr::Neg(inner) => {
                self.gen_expr(inner)?;
                // sub x0, xzr, x0
                self.emit(0xCB0003E0 | (REG_X0 << 16) | REG_X0);
            }
            Expr::Not(inner) => {
                self.gen_expr(inner)?;
                // mvn x0, x0
                self.emit(0xAA2003E0 | (REG_X0 << 16) | REG_X0);
            }
            Expr::Index(base, idx) => {
                self.gen_expr(base)?;
                self.push_x0();
                self.gen_expr(idx)?;
                self.mov_reg(REG_X1, REG_X0);
                self.pop_to(REG_X0);
                // lsl x9, x1, #3 ; add x9, x0, x9 ; ldr x0, [x9]
                self.emit(0xD37DF000 | (REG_X1 << 5) | REG_X9);
                self.emit(0x8B000000 | (REG_X9 << 16) | (REG_X0 << 5) | REG_X9);
                self.emit(0xF9400000 | (REG_X9 << 5) | REG_X0);
            }
            Expr::Bin(op, l, r) => {
                let tmp = if self.temp_depth < self.temp_regs.len() {
                    Some(self.temp_regs[self.temp_depth])
                } else {
                    None
                };
                if let Some(t) = tmp {
                    self.temp_depth += 1;
                    if Self::is_simple(r) {
                        // Right is cheap: evaluate left, hold in t, eval right into x1.
                        self.gen_expr(l)?;
                        self.mov_reg(t, REG_X0);
                        self.gen_simple_into(r, REG_X1, 0)?;
                        self.temp_depth -= 1;
                        self.emit_bin(*op, t, REG_X1);
                    } else if Self::is_simple(l) {
                        self.gen_expr(r)?;
                        self.mov_reg(t, REG_X0);
                        self.gen_simple_into(l, REG_X1, 0)?;
                        self.temp_depth -= 1;
                        // x1 holds left, t holds right -> x0 = left op right
                        self.emit_bin_to(*op, REG_X0, REG_X1, t);
                    } else {
                        self.gen_expr(l)?;
                        self.mov_reg(t, REG_X0);
                        self.gen_expr(r)?;
                        self.temp_depth -= 1;
                        if Self::is_commutative(*op) {
                            self.emit_bin_to(*op, REG_X0, t, REG_X0);
                        } else {
                            self.mov_reg(REG_X1, REG_X0);
                            self.emit_bin(*op, t, REG_X1);
                        }
                    }
                } else if Self::is_simple(r) {
                    // Right operand needs no temporaries: keep it in x1.
                    self.gen_expr(l)?;
                    self.push_x0();
                    self.gen_simple_into(r, REG_X0, 0)?;
                    self.mov_reg(REG_X1, REG_X0);
                    self.pop_to(REG_X0);
                    self.emit_bin(*op, REG_X0, REG_X1);
                } else if Self::is_simple(l) {
                    // Left is cheap: evaluate right first, then left into x1.
                    self.gen_expr(r)?;
                    self.push_x0();
                    self.gen_simple_into(l, REG_X0, 0)?;
                    self.mov_reg(REG_X1, REG_X0);
                    self.pop_to(REG_X0);
                    // x0 holds right, x1 holds left -> x0 = x1 op x0
                    if Self::is_commutative(*op) {
                        self.emit_bin(*op, REG_X1, REG_X0);
                    } else {
                        self.emit_bin(Self::swapped(*op), REG_X0, REG_X1);
                    }
                } else {
                    self.gen_expr(l)?;
                    self.push_x0();
                    self.gen_expr(r)?;
                    self.mov_reg(REG_X1, REG_X0);
                    self.pop_to(REG_X0);
                    self.emit_bin(*op, REG_X0, REG_X1);
                }
            }
            Expr::Call(name, args) => {
                if name == "putchar" {
                    if args.len() != 1 {
                        return Err("putchar takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    if self.bare {
                        // PL011 UARTDR at 0x09000000
                        self.load_imm(REG_X9, 0x0900_0000);
                        self.emit(0x39000000 | (REG_X9 << 5) | REG_X0); // strb w0, [x9]
                        self.load_imm(REG_X0, 0);
                        return Ok(());
                    }
                    // sub sp, sp, #16 ; strb w0, [sp] ; mov x1, sp
                    self.emit(0xD10003FF | (16 << 10));
                    self.emit(0x39000000 | (REG_SP << 5) | REG_X0);
                    self.emit(0x91000000 | (REG_SP << 5) | REG_X1);
                    self.load_imm(REG_X0, 1);
                    self.load_imm(REG_X2, 1);
                    self.load_imm(REG_X16, SYS_WRITE as i64);
                    self.svc();
                    // add sp, sp, #16
                    self.emit(0x910003FF | (16 << 10));
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "exit" {
                    if args.len() != 1 {
                        return Err("exit takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    if self.bare {
                        self.emit(0x14000000); // b .
                        return Ok(());
                    }
                    self.load_imm(REG_X16, SYS_EXIT as i64);
                    self.svc();
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "alloc" {
                    if args.len() != 1 {
                        return Err("alloc takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    if self.bare {
                        // Bump allocator over static kernel heap starting at 0x42000000.
                        self.emit(0x91000000 | (15 << 10) | REG_X0); // add x0, x0, #15
                        self.load_imm(REG_X9, -16);
                        self.emit(0x8A000000 | (REG_X9 << 16) | (REG_X0 << 5) | REG_X0); // and x0, x0, x9
                        self.emit_adr(REG_X9, "__heap_cell");
                        self.emit(0xF940012A); // ldr x10, [x9]
                        let have = self.new_label("heap_have");
                        self.emit_cbnz(REG_X10, &have);
                        self.load_imm(REG_X10, 0x4200_0000);
                        self.label(&have);
                        self.emit(0xAA0A03EB); // mov x11, x10
                        self.emit(0x8B00014A); // add x10, x10, x0
                        self.emit(0xF900012A); // str x10, [x9]
                        self.mov_reg(REG_X0, 11);
                        return Ok(());
                    }
                    // add x0, x0, #15 ; mov x9, -16 ; and x0, x0, x9 ; sub sp, sp, x0 ; mov x0, sp
                    self.emit(0x91000000 | (15 << 10) | REG_X0);
                    self.load_imm(REG_X9, -16);
                    self.emit(0x8A000000 | (REG_X9 << 16) | (REG_X0 << 5) | REG_X0);
                    self.emit(0xCB2063FF); // sub sp, sp, x0
                    self.emit(0x910003E0); // mov x0, sp
                    return Ok(());
                }
                if name == "byte" {
                    if args.len() != 2 {
                        return Err("byte takes exactly 2 arguments".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.push_x0();
                    self.gen_expr(&args[1])?;
                    self.mov_reg(REG_X1, REG_X0);
                    self.pop_to(REG_X0);
                    // add x9, x0, x1 ; ldrb w0, [x9]
                    self.emit(0x8B000000 | (REG_X1 << 16) | (REG_X0 << 5) | REG_X9);
                    self.emit(0x39400000 | (REG_X9 << 5) | REG_X0);
                    return Ok(());
                }
                if name == "setbyte" {
                    if args.len() != 3 {
                        return Err("setbyte takes exactly 3 arguments".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.push_x0();
                    self.gen_expr(&args[1])?;
                    self.push_x0();
                    self.gen_expr(&args[2])?;
                    self.mov_reg(REG_X2, REG_X0);
                    self.pop_to(REG_X1);
                    self.pop_to(REG_X0);
                    // add x9, x0, x1 ; strb w2, [x9]
                    self.emit(0x8B000000 | (REG_X1 << 16) | (REG_X0 << 5) | REG_X9);
                    self.emit(0x39000000 | (REG_X9 << 5) | REG_X2);
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "readfile" || name == "writefile" {
                    if args.len() != 3 {
                        return Err(format!("{} takes exactly 3 arguments", name));
                    }
                    self.gen_args(args)?;
                    // x0=path, x1=buf, x2=len
                    self.mov_reg(3, 0);
                    self.mov_reg(4, 1);
                    self.mov_reg(5, 2);
                    if name == "readfile" {
                        self.mov_reg(0, 3);
                        self.load_imm(REG_X1, 0);
                        self.load_imm(REG_X2, 0);
                        self.load_imm(REG_X16, SYS_OPEN as i64);
                        self.svc();
                    } else {
                        self.mov_reg(0, 3);
                        self.load_imm(REG_X1, 0x601);
                        self.load_imm(REG_X2, 0o644);
                        self.load_imm(REG_X16, SYS_OPEN as i64);
                        self.svc();
                    }
                    let fail = self.new_label("iofail");
                    let end = self.new_label("ioend");
                    // XNU returns errno in x0 with carry set on failure.
                    let open_ok = self.new_label("openok");
                    self.emit_bcond(3, &open_ok);
                    self.emit(0xCB0003E0 | (REG_X0 << 16) | REG_X0); // neg x0, x0
                    self.label(&open_ok);
                    // cmp x0, #0 ; b.lt fail
                    self.emit(0xF100001F);
                    self.emit_bcond(COND_LT, &fail);
                    self.mov_reg(3, 0); // fd
                    self.mov_reg(0, 3);
                    self.mov_reg(1, 4);
                    self.mov_reg(2, 5);
                    self.load_imm(
                        REG_X16,
                        if name == "readfile" { SYS_READ } else { SYS_WRITE } as i64,
                    );
                    self.svc();
                    self.mov_reg(4, 0); // result (bytes read/written)
                    self.mov_reg(0, 3);
                    self.load_imm(REG_X16, SYS_CLOSE as i64);
                    self.svc();
                    self.mov_reg(0, 4);
                    self.emit_b(&end);
                    self.label(&fail);
                    self.load_imm(REG_X0, -1);
                    self.label(&end);
                    return Ok(());
                }
                if name == "chmod" {
                    if args.len() != 2 {
                        return Err("chmod takes exactly 2 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    self.load_imm(REG_X16, SYS_CHMOD as i64);
                    self.svc();
                    return Ok(());
                }
                if name == "argc" {
                    // mov x0, x19
                    self.emit(0xAA1303E0);
                    return Ok(());
                }
                if name == "arg" {
                    if args.len() != 1 {
                        return Err("arg takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.mov_reg(REG_X1, REG_X0);
                    // ldr x0, [x20, x1, lsl #3]
                    self.emit(0xF8607800 | (REG_X1 << 16) | (20 << 5) | REG_X0);
                    return Ok(());
                }
                // Safe buffer API: header word holds length, data follows.
                if name == "heap" {
                    if args.len() != 1 {
                        return Err("heap takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    // mmap(0, n, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANON, -1, 0)
                    self.mov_reg(REG_X1, REG_X0);
                    self.load_imm(REG_X0, 0);
                    self.load_imm(REG_X2, 3);
                    self.load_imm(REG_X3, 0x1002);
                    self.load_imm(REG_X4, -1);
                    self.load_imm(REG_X5, 0);
                    self.load_imm(REG_X16, 197);
                    self.svc();
                    return Ok(());
                }
                if name == "buf" {
                    if args.len() != 1 {
                        return Err("buf takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    // x1 = n ; x0 = ((n+1)*8 + 15) & ~15 ; sp -= x0 ; x0 = sp ; [x0] = x1
                    self.mov_reg(REG_X1, REG_X0);
                    self.emit(0x91000400); // add x0, x0, #1
                    self.emit(0xD37DF000); // lsl x0, x0, #3
                    self.emit(0x91003C00); // add x0, x0, #15
                    self.load_imm(REG_X9, -16);
                    self.emit(0x8A090000); // and x0, x0, x9
                    self.emit(0xCB2063FF); // sub sp, sp, x0
                    self.emit(0x910003E0); // mov x0, sp
                    self.emit(0xF9000001); // str x1, [x0]
                    return Ok(());
                }
                if name == "blen" {
                    if args.len() != 1 {
                        return Err("blen takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.emit(0xF9400000); // ldr x0, [x0]
                    return Ok(());
                }
                if name == "bget" {
                    if args.len() != 2 {
                        return Err("bget takes exactly 2 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    // x0 = header, x1 = index
                    self.emit(0xF9400009); // ldr x9, [x0]  (length)
                    self.emit(0xEB09003F); // cmp x1, x9   (unsigned)
                    let ok = self.new_label("bok");
                    self.emit_bcond(3, &ok); // b.lo ok (unsigned index < len)
                    self.load_imm(REG_X0, 134);
                    self.load_imm(REG_X16, SYS_EXIT as i64);
                    self.svc();
                    self.label(&ok);
                    self.emit(0x8B010C09); // add x9, x0, x1, lsl #3
                    self.emit(0xF9400520); // ldr x0, [x9, #8]
                    return Ok(());
                }
                if name == "bset" {
                    if args.len() != 3 {
                        return Err("bset takes exactly 3 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    // x0 = header, x1 = index, x2 = value
                    self.emit(0xF9400009); // ldr x9, [x0]
                    self.emit(0xEB09003F); // cmp x1, x9
                    let ok = self.new_label("bok");
                    self.emit_bcond(3, &ok);
                    self.load_imm(REG_X0, 134);
                    self.load_imm(REG_X16, SYS_EXIT as i64);
                    self.svc();
                    self.label(&ok);
                    self.emit(0x8B010C09); // add x9, x0, x1, lsl #3
                    self.emit(0xF9000522); // str x2, [x9, #8]
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "hbuf" {
                    // Heap buffer with the same layout as buf: [len][elem0]...
                    if args.len() != 1 {
                        return Err("hbuf takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.push_x0();
                    // x1 = (n + 1) * 8
                    self.mov_reg(REG_X1, REG_X0);
                    self.emit(0x91000000 | (1 << 10) | (REG_X1 << 5) | REG_X1);
                    self.emit(0xD37DF000 | (REG_X1 << 5) | REG_X1);
                    self.load_imm(REG_X0, 0);
                    self.load_imm(REG_X2, 3);
                    self.load_imm(REG_X3, 0x1002);
                    self.load_imm(REG_X4, -1);
                    self.load_imm(REG_X5, 0);
                    self.load_imm(REG_X16, 197);
                    self.svc();
                    self.pop_to(REG_X10);
                    self.emit(0xF900000A); // str x10, [x0] (store length)
                    return Ok(());
                }
                if name == "tcp_listen" {
                    if args.len() != 1 {
                        return Err("tcp_listen takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    // 32 bytes: [0..8) opt, [16..32) sockaddr_in
                    self.emit(0xD10003FF | (32 << 10)); // sub sp, sp, #32
                    self.emit(0x910003E9); // mov x9, sp
                    self.emit(0xF900013F); // str xzr, [x9]
                    self.emit(0xF900053F); // str xzr, [x9, #8]
                    self.emit(0xF900093F); // str xzr, [x9, #16]
                    self.emit(0xF9000D3F); // str xzr, [x9, #24]
                    // opt = 1 (SO_REUSEADDR)
                    self.load_imm(REG_X10, 1);
                    self.emit(0xB900012A); // str w10, [x9]
                    // sin_len = 16, sin_family = AF_INET (2)
                    self.load_imm(REG_X10, 0x0210);
                    self.emit(0x7900212A); // strh w10, [x9, #16]
                    // sin_port = htons(port)
                    self.emit(0x5AC0040A); // rev16 w10, w0
                    self.emit(0x7900252A); // strh w10, [x9, #18]
                    // fd = socket(AF_INET, SOCK_STREAM, 0)
                    self.load_imm(REG_X0, 2);
                    self.load_imm(REG_X1, 1);
                    self.load_imm(REG_X2, 0);
                    self.load_imm(REG_X16, SYS_SOCKET as i64);
                    self.svc();
                    self.mov_reg(12, 0);
                    // setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &opt, 4)
                    self.mov_reg(0, 12);
                    self.load_imm(REG_X1, 0xffff);
                    self.load_imm(REG_X2, 4);
                    self.mov_reg(REG_X3, REG_X9);
                    self.load_imm(REG_X4, 4);
                    self.load_imm(REG_X16, SYS_SETSOCKOPT as i64);
                    self.svc();
                    // bind(fd, &addr, 16)
                    self.mov_reg(0, 12);
                    self.emit(0x91000000 | (16 << 10) | (REG_X9 << 5) | REG_X1);
                    self.load_imm(REG_X2, 16);
                    self.load_imm(REG_X16, SYS_BIND as i64);
                    self.svc();
                    // listen(fd, 16)
                    self.mov_reg(0, 12);
                    self.load_imm(REG_X1, 16);
                    self.load_imm(REG_X16, SYS_LISTEN as i64);
                    self.svc();
                    self.mov_reg(0, 12);
                    self.emit(0x910003FF | (32 << 10)); // add sp, sp, #32
                    return Ok(());
                }
                if name == "tcp_accept" {
                    if args.len() != 1 {
                        return Err("tcp_accept takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.load_imm(REG_X1, 0);
                    self.load_imm(REG_X2, 0);
                    self.load_imm(REG_X16, SYS_ACCEPT as i64);
                    self.svc();
                    return Ok(());
                }
                if name == "fd_read" {
                    if args.len() != 3 {
                        return Err("fd_read takes exactly 3 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    self.load_imm(REG_X16, SYS_READ as i64);
                    self.svc();
                    return Ok(());
                }
                if name == "fd_write" {
                    if args.len() != 3 {
                        return Err("fd_write takes exactly 3 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    self.load_imm(REG_X16, SYS_WRITE as i64);
                    self.svc();
                    return Ok(());
                }
                if name == "fd_close" {
                    if args.len() != 1 {
                        return Err("fd_close takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    self.load_imm(REG_X16, SYS_CLOSE as i64);
                    self.svc();
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "fork" {
                    if !args.is_empty() {
                        return Err("fork takes no arguments".to_string());
                    }
                    self.load_imm(REG_X16, SYS_FORK as i64);
                    self.svc();
                    // XNU sets carry on error and x1=1 in the child; libc's
                    // __fork turns that into x0=0 for the child.
                    let ok = self.new_label("forkok");
                    self.emit_bcond(3, &ok); // b.cc ok
                    self.load_imm(REG_X0, -1);
                    self.label(&ok);
                    let parent = self.new_label("forkparent");
                    self.emit_cbz(REG_X1, &parent);
                    self.load_imm(REG_X0, 0);
                    self.label(&parent);
                    return Ok(());
                }
                if name == "sleep_ms" {
                    if args.len() != 1 {
                        return Err("sleep_ms takes exactly 1 argument".to_string());
                    }
                    self.gen_expr(&args[0])?;
                    // usec = ms * 1000
                    self.load_imm(REG_X1, 1000);
                    self.emit(0x9B000000 | (REG_X1 << 16) | (REG_X0 << 5) | REG_X0); // mul x0, x0, x1
                    self.emit(0xD10003FF | (16 << 10)); // sub sp, sp, #16
                    self.emit(0x910003E9); // mov x9, sp
                    self.emit(0xF900013F); // str xzr, [x9]  (tv_sec = 0)
                    self.mov_reg(REG_X10, REG_X0);
                    self.emit(0xB900092A); // str w10, [x9, #8] (tv_usec)
                    self.load_imm(REG_X0, 0);
                    self.load_imm(REG_X1, 0);
                    self.load_imm(REG_X2, 0);
                    self.load_imm(REG_X3, 0);
                    self.mov_reg(REG_X4, REG_X9);
                    self.load_imm(REG_X16, SYS_SELECT as i64);
                    self.svc();
                    self.emit(0x910003FF | (16 << 10)); // add sp, sp, #16
                    self.load_imm(REG_X0, 0);
                    return Ok(());
                }
                if name == "now_ms" {
                    if !args.is_empty() {
                        return Err("now_ms takes no arguments".to_string());
                    }
                    self.emit(0xD10003FF | (16 << 10)); // sub sp, sp, #16
                    self.emit(0x910003E9); // mov x9, sp
                    self.mov_reg(0, REG_X9);
                    self.load_imm(REG_X1, 0);
                    self.load_imm(REG_X16, SYS_GETTIMEOFDAY as i64);
                    self.svc();
                    self.emit(0xF9400121); // ldr x1, [x9]      (tv_sec)
                    self.emit(0xB9400922); // ldr w2, [x9, #8]  (tv_usec)
                    self.load_imm(REG_X3, 1000);
                    self.emit(0x9B037C21); // mul x1, x1, x3
                    self.emit(0x1AC30842); // udiv w2, w2, w3
                    self.emit(0x8B020020); // add x0, x1, x2
                    self.emit(0x910003FF | (16 << 10)); // add sp, sp, #16
                    return Ok(());
                }
                if name == "heap_used" {
                    if !args.is_empty() { return Err("heap_used takes no arguments".to_string()); }
                    if self.bare {
                        self.emit_adr(REG_X9, "__heap_cell");
                        self.emit(0xF940012A); // ldr x10, [x9]
                        let zero = self.new_label("heap_zero");
                        self.emit_cbz(REG_X10, &zero);
                        self.load_imm(REG_X11, 0x4200_0000);
                        self.emit(0xCB0B0140); // sub x0, x10, x11
                        let done = self.new_label("heap_used_done");
                        self.emit_b(&done);
                        self.label(&zero);
                        self.load_imm(REG_X0, 0);
                        self.label(&done);
                    } else {
                        self.load_imm(REG_X0, 0);
                    }
                    return Ok(());
                }
                if name == "cntp_ctl" {
                    if !args.is_empty() { return Err("cntp_ctl takes no arguments".to_string()); }
                    if self.bare { self.emit(0xD53BE220); } else { self.load_imm(REG_X0, 0); } // mrs x0, cntp_ctl_el0
                    return Ok(());
                }
                if name == "cntfrq" {
                    if !args.is_empty() { return Err("cntfrq takes no arguments".to_string()); }
                    if self.bare { self.emit(0xD53BE000); } else { self.load_imm(REG_X0, 0); } // mrs x0, cntfrq_el0
                    return Ok(());
                }
                if name == "cur_el" {
                    if !args.is_empty() {
                        return Err("cur_el takes no arguments".to_string());
                    }
                    if self.bare {
                        self.emit(0xD5384240); // mrs x0, CurrentEL
                        self.emit(0xD342FC00); // lsr x0, x0, #2
                    } else {
                        self.load_imm(REG_X0, 0);
                    }
                    return Ok(());
                }
                if name == "ticks" {
                    if !args.is_empty() {
                        return Err("ticks takes no arguments".to_string());
                    }
                    if self.bare {
                        self.emit_adr(REG_X9, "__ticks_cell");
                        self.emit(0xF9400120); // ldr x0, [x9]
                    } else {
                        self.load_imm(REG_X0, 0);
                    }
                    return Ok(());
                }
                if name == "getchar" {
                    if !args.is_empty() {
                        return Err("getchar takes no arguments".to_string());
                    }
                    if self.bare {
                        // Poll PL011 FR (bit 4 = RXFE) at 0x09000018, then read DR.
                        self.load_imm(REG_X9, 0x0900_0000);
                        let wait = self.new_label("uart_wait");
                        self.label(&wait);
                        self.emit(0xB940192A); // ldr w10, [x9, #0x18]
                        self.emit(0x721C015F); // tst w10, #0x10
                        self.emit_bcond(COND_NE, &wait);
                        self.emit(0xB9400120); // ldr w0, [x9]
                        self.emit(0x92401C00); // and x0, x0, #0xff
                    } else {
                        self.load_imm(REG_X0, 0);
                    }
                    return Ok(());
                }
                if name == "wfi" {
                    if !args.is_empty() {
                        return Err("wfi takes no arguments".to_string());
                    }
                    if self.bare {
                        self.emit(0xD503207F); // wfi
                    }
                    return Ok(());
                }
                if name == "syscall" {
                    if args.is_empty() || args.len() > 7 {
                        return Err("syscall takes 1 to 7 arguments".to_string());
                    }
                    self.gen_args(args)?;
                    // x0 = syscall number, x1..x6 = arguments
                    self.mov_reg(REG_X16, REG_X0);
                    let n = args.len();
                    for i in 1..n {
                        self.mov_reg((i - 1) as u32, i as u32);
                    }
                    for i in (n - 1)..6 {
                        self.mov_reg(i as u32, REG_XZR);
                    }
                    self.svc();
                    // XNU sets carry on error: convert to -errno.
                    let ok = self.new_label("sok");
                    self.emit_bcond(3, &ok);
                    self.emit(0xCB0003E0 | (REG_X0 << 16) | REG_X0);
                    self.label(&ok);
                    return Ok(());
                }
                if args.len() > 8 {
                    return Err(format!("call to '{}' has more than 8 arguments", name));
                }
                self.gen_args(args)?;
                self.emit_bl(&format!("fn:{}", name));
            }
        }
        Ok(())
    }

    /// Evaluate call arguments into x0..x7 (up to 8).
    fn gen_args(&mut self, args: &[Expr]) -> Result<(), String> {
        if args.len() > 8 {
            return Err("more than 8 arguments".to_string());
        }
        // Fast path: all arguments are call-free. Compute from last to first
        // directly into x{i}; gen_simple_into only clobbers its dst and scratch.
        if args.iter().all(Self::is_leaf) {
            for i in (0..args.len()).rev() {
                self.gen_simple_into(&args[i], i as u32, 0)?;
            }
            return Ok(());
        }
        for a in args {
            self.gen_expr(a)?;
            self.push_x0();
        }
        for i in (0..args.len()).rev() {
            self.pop_to(i as u32);
        }
        Ok(())
    }

    fn resolve(&mut self) -> Result<(), String> {
        for fx in &self.fixups {
            if let FixKind::Adr(rd) = fx.kind {
                if let Some(&target) = self.labels.get(&fx.label) {
                    let delta = target as i64 - fx.idx as i64;
                    let w = encode_adr(delta, rd)?;
                    self.insns[fx.idx] = w;
                }
                continue; // otherwise data address, resolved once data offsets are known
            }
            let target = *self
                .labels
                .get(&fx.label)
                .ok_or_else(|| format!("internal: undefined label '{}'", fx.label))?;
            let delta = target as i64 - fx.idx as i64;
            let w = match fx.kind {
                FixKind::B => encode_branch(0x14000000, delta)?,
                FixKind::Bl => encode_branch(0x94000000, delta)?,
                FixKind::Cbz(rt) => {
                    let imm = check_range(delta, 19)?;
                    0xB4000000 | (imm << 5) | rt
                }
                FixKind::Cbnz(rt) => {
                    let imm = check_range(delta, 19)?;
                    0xB5000000 | (imm << 5) | rt
                }
                FixKind::BCond(cond) => {
                    let imm = check_range(delta, 19)?;
                    0x54000000 | (imm << 5) | cond
                }
                FixKind::Adr(_) => continue, // handled later
            };
            self.insns[fx.idx] = w;
        }
        Ok(())
    }
}

fn check_range(delta: i64, bits: u32) -> Result<u32, String> {
    let min = -(1i64 << (bits - 1));
    let max = (1i64 << (bits - 1)) - 1;
    if delta < min || delta > max {
        return Err("branch target out of range".to_string());
    }
    Ok((delta as u32) & ((1u32 << bits) - 1))
}

fn encode_branch(base: u32, delta: i64) -> Result<u32, String> {
    let imm = check_range(delta, 26)?;
    Ok(base | imm)
}

fn encode_adr(delta: i64, rd: u32) -> Result<u32, String> {
    if delta < -(1 << 20) || delta >= (1 << 20) {
        return Err("data address out of range for adr".to_string());
    }
    let imm = delta as u32 & 0x1FFFFF;
    let immlo = imm & 0x3;
    let immhi = (imm >> 2) & 0x7FFFF;
    Ok(0x10000000 | (immlo << 29) | (immhi << 5) | rd)
}

/// Compile-time truth value of a comparison between two integer literals.
fn expr_has_str(e: &Expr) -> bool {
    match e {
        Expr::Str(_) => true,
        Expr::Bin(_, l, r) => expr_has_str(l) || expr_has_str(r),
        Expr::Neg(i) | Expr::Not(i) => expr_has_str(i),
        Expr::Index(b, i) => expr_has_str(b) || expr_has_str(i),
        Expr::Call(_, args) => args.iter().any(expr_has_str),
        _ => false,
    }
}

/// How many times a straight-line, call-free loop body can be unrolled.
fn unroll_factor(body: &[Stmt]) -> usize {
    if body.is_empty() || body.len() > 6 {
        return 1;
    }
    for s in body {
        let ok = match s {
            Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::ExprStmt(e) => {
                !expr_has_call(e) && !expr_has_str(e)
            }
            Stmt::IndexAssign(_, i, v) => {
                !expr_has_call(i)
                    && !expr_has_call(v)
                    && !expr_has_str(i)
                    && !expr_has_str(v)
                    && is_simple_expr(i)
                    && is_simple_expr(v)
            }
            _ => false,
        };
        if !ok {
            return 1;
        }
    }
    if body.len() <= 3 {
        4
    } else {
        2
    }
}

fn const_cond_truth(cond: &Expr) -> Option<bool> {
    if let Expr::Bin(op, l, r) = cond {
        if let (Expr::Int(a), Expr::Int(b)) = (&**l, &**r) {
            return match op {
                BinOp::Eq => Some(a == b),
                BinOp::Ne => Some(a != b),
                BinOp::Lt => Some(a < b),
                BinOp::Le => Some(a <= b),
                BinOp::Gt => Some(a > b),
                BinOp::Ge => Some(a >= b),
                _ => None,
            };
        }
    }
    None
}

fn expr_has_call(e: &Expr) -> bool {
    match e {
        Expr::Call(_, _) => true,
        Expr::Bin(_, l, r) => expr_has_call(l) || expr_has_call(r),
        Expr::Neg(i) | Expr::Not(i) => expr_has_call(i),
        Expr::Index(b, i) => expr_has_call(b) || expr_has_call(i),
        _ => false,
    }
}

fn stmt_has_call(s: &Stmt) -> bool {
    match s {
        Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::ExprStmt(e) => expr_has_call(e),
        Stmt::Print(e) => true || expr_has_call(e),
        Stmt::IndexAssign(_, i, v) => expr_has_call(i) || expr_has_call(v),
        Stmt::If(c, t, e) => {
            expr_has_call(c) || t.iter().any(stmt_has_call) || e.iter().any(stmt_has_call)
        }
        Stmt::While(c, b) => expr_has_call(c) || b.iter().any(stmt_has_call),
        Stmt::Return(Some(e)) => expr_has_call(e),
        Stmt::Return(None) => false,
    }
}

fn collect_divisors(e: &Expr, out: &mut Vec<i64>) {
    match e {
        Expr::Bin(op, l, r) => {
            collect_divisors(l, out);
            collect_divisors(r, out);
            if matches!(op, BinOp::Div | BinOp::Mod) {
                if let Expr::Int(d) = **r {
                    if d > 1 && !out.contains(&d) {
                        out.push(d);
                    }
                }
            }
        }
        Expr::Neg(i) | Expr::Not(i) => collect_divisors(i, out),
        Expr::Index(b, i) => {
            collect_divisors(b, out);
            collect_divisors(i, out);
        }
        Expr::Call(_, args) => {
            for a in args {
                collect_divisors(a, out);
            }
        }
        _ => {}
    }
}

fn collect_stmt_divisors(s: &Stmt, out: &mut Vec<i64>) {
    match s {
        Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::Print(e) | Stmt::ExprStmt(e) => {
            collect_divisors(e, out)
        }
        Stmt::IndexAssign(_, i, v) => {
            collect_divisors(i, out);
            collect_divisors(v, out);
        }
        Stmt::If(c, t, e) => {
            collect_divisors(c, out);
            for st in t {
                collect_stmt_divisors(st, out);
            }
            for st in e {
                collect_stmt_divisors(st, out);
            }
        }
        Stmt::While(c, b) => {
            collect_divisors(c, out);
            for st in b {
                collect_stmt_divisors(st, out);
            }
        }
        Stmt::Return(Some(e)) => collect_divisors(e, out),
        Stmt::Return(None) => {}
    }
}

fn collect_stmt_consts(s: &Stmt, out: &mut Vec<i64>) {
    match s {
        Stmt::Let(_, e) | Stmt::Assign(_, e) | Stmt::Print(e) | Stmt::ExprStmt(e) => {
            collect_consts(e, out)
        }
        Stmt::IndexAssign(_, i, v) => {
            collect_consts(i, out);
            collect_consts(v, out);
        }
        Stmt::If(c, t, e) => {
            collect_consts(c, out);
            for st in t {
                collect_stmt_consts(st, out);
            }
            for st in e {
                collect_stmt_consts(st, out);
            }
        }
        Stmt::While(c, b) => {
            collect_consts(c, out);
            for st in b {
                collect_stmt_consts(st, out);
            }
        }
        Stmt::Return(Some(e)) => collect_consts(e, out),
        Stmt::Return(None) => {}
    }
}

fn collect_let_names(stmts: &[Stmt], names: &mut Vec<String>) {
    for s in stmts {
        match s {
            Stmt::Let(name, _) => {
                if !names.iter().any(|n| n == name) {
                    names.push(name.clone());
                }
            }
            Stmt::If(_, t, e) => {
                collect_let_names(t, names);
                collect_let_names(e, names);
            }
            Stmt::While(_, b) => collect_let_names(b, names),
            _ => {}
        }
    }
}

/// True when evaluating `e` directly into the register that holds `name`
/// cannot read `name` after that register has been overwritten.
fn safe_eval_into(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Int(_) | Expr::Str(_) | Expr::Var(_) => true,
        Expr::Neg(i) | Expr::Not(i) => safe_eval_into(i, name),
        Expr::Index(b, i) => {
            let b_is_self = matches!(&**b, Expr::Var(n) if n == name);
            safe_eval_into(b, name) && (b_is_self || !expr_mentions(i, name))
        }
        Expr::Bin(_, l, r) => {
            let l_is_self = matches!(&**l, Expr::Var(n) if n == name);
            safe_eval_into(l, name) && (l_is_self || !expr_mentions(r, name))
        }
        Expr::Call(_, _) => false,
    }
}

fn expr_mentions(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Int(_) | Expr::Str(_) => false,
        Expr::Var(v) => v == name,
        Expr::Bin(_, l, r) => expr_mentions(l, name) || expr_mentions(r, name),
        Expr::Neg(i) | Expr::Not(i) => expr_mentions(i, name),
        Expr::Index(b, i) => expr_mentions(b, name) || expr_mentions(i, name),
        Expr::Call(_, args) => args.iter().any(|a| expr_mentions(a, name)),
    }
}

fn expr_has_alloc(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::Str(_) | Expr::Var(_) => false,
        Expr::Bin(_, l, r) => expr_has_alloc(l) || expr_has_alloc(r),
        Expr::Neg(i) | Expr::Not(i) => expr_has_alloc(i),
        Expr::Index(b, i) => expr_has_alloc(b) || expr_has_alloc(i),
        Expr::Call(name, args) => {
            (name == "alloc" || name == "buf") || args.iter().any(expr_has_alloc)
        }
    }
}

fn stmts_use_alloc(stmts: &[Stmt]) -> bool {
    for s in stmts {
        let hit = match s {
            Stmt::Let(_, e) | Stmt::Assign(_, e) => expr_has_alloc(e),
            Stmt::IndexAssign(_, i, v) => expr_has_alloc(i) || expr_has_alloc(v),
            Stmt::If(c, t, e) => expr_has_alloc(c) || stmts_use_alloc(t) || stmts_use_alloc(e),
            Stmt::While(c, b) => expr_has_alloc(c) || stmts_use_alloc(b),
            Stmt::Return(e) => e.as_ref().map_or(false, expr_has_alloc),
            Stmt::Print(e) | Stmt::ExprStmt(e) => expr_has_alloc(e),
        };
        if hit {
            return true;
        }
    }
    false
}

fn collect_consts(e: &Expr, out: &mut Vec<i64>) {
    match e {
        Expr::Int(v) => {
            if !out.contains(v) {
                out.push(*v);
            }
        }
        Expr::Bin(op, l, r) => {
            collect_consts(l, out);
            collect_consts(r, out);
            // A division/modulo by a constant uses a large magic multiplier;
            // collect it so loops can hoist the movz/movk sequence.
            if matches!(op, BinOp::Div | BinOp::Mod) {
                if let Expr::Int(d) = **r {
                    if d > 1 {
                        if let Some((_, m, _)) = magic_signed(d) {
                            if !out.contains(&m) {
                                out.push(m);
                            }
                        }
                    }
                }
            }
        }
        Expr::Neg(i) | Expr::Not(i) => collect_consts(i, out),
        Expr::Index(b, i) => {
            collect_consts(b, out);
            collect_consts(i, out);
        }
        Expr::Call(_, args) => {
            for a in args {
                collect_consts(a, out);
            }
        }
        _ => {}
    }
}

fn smulh(a: i64, b: i64) -> i64 {
    (((a as i128) * (b as i128)) >> 64) as i64
}

fn magic_works(d: i64, m: i64, s: u32, add: bool) -> bool {
    let mut tests: Vec<i64> = vec![
        0, 1, d - 1, d, d + 1, -1, -d, -d - 1,
        i64::MAX, i64::MIN, i64::MAX / 2, i64::MIN / 2,
    ];
    let mut x: u64 = 0x9E3779B97F4A7C15;
    for _ in 0..128 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        tests.push(x as i64);
    }
    for &n in &tests {
        let mut t = smulh(n, m);
        if add {
            t = t.wrapping_add(n);
        }
        let q = (t >> s).wrapping_add(if t < 0 { 1 } else { 0 });
        let exp = (n as i128 / d as i128) as i64;
        if q != exp {
            return false;
        }
    }
    true
}

/// Find (shift, magic, needs_add) for signed division by positive constant d.
/// Unsigned division by constant d > 1: returns (shift, magic) such that
/// `(n * magic) >> (64 + shift) == n / d` for every u64 n.
fn magic_unsigned(d: i64) -> Option<(u32, i64)> {
    if d <= 1 {
        return None;
    }
    let d = d as u128;
    for s in 0..64u32 {
        let num = 1u128 << (64 + s);
        let m = num.div_ceil(d);
        if m >= (1u128 << 64) {
            continue;
        }
        // Granlund-Montgomery correctness condition for all n < 2^64.
        let e = m * d - num;
        if e <= (1u128 << s) {
            return Some((s, m as i64));
        }
    }
    None
}

/// Variables proven non-negative: initialized from a non-negative literal (or
/// a non-negative expression of proven variables) and only ever increased by
/// non-negative constants.
fn find_nonneg_vars(body: &[Stmt], params: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    collect_let_names(body, &mut names);
    let mut assigned: HashMap<String, bool> = HashMap::new();
    fn walk(stmts: &[Stmt], assigned: &mut HashMap<String, bool>, exprs: &mut Vec<(String, Expr)>) {
        for s in stmts {
            match s {
                Stmt::Let(n, e) | Stmt::Assign(n, e) => {
                    assigned.insert(n.clone(), true);
                    exprs.push((n.clone(), e.clone()));
                }
                Stmt::If(_, t, e) => {
                    walk(t, assigned, exprs);
                    walk(e, assigned, exprs);
                }
                Stmt::While(_, b) => walk(b, assigned, exprs),
                _ => {}
            }
        }
    }
    let mut exprs = Vec::new();
    walk(body, &mut assigned, &mut exprs);
    let mut nonneg: Vec<String> = Vec::new();
    for n in &names {
        // Params with no assignments are unknown; skip them.
        if params.iter().any(|p| p == n) && !assigned.contains_key(n) {
            continue;
        }
        let mut has_base = false;
        let mut ok = true;
        let mut seen = false;
        for (name, e) in &exprs {
            if name != n {
                continue;
            }
            seen = true;
            let this_ok = match e {
                Expr::Int(v) if *v >= 0 => {
                    has_base = true;
                    true
                }
                Expr::Bin(BinOp::Add, l, r) => match (&**l, &**r) {
                    (Expr::Var(v), Expr::Int(k)) => v == n && *k >= 0,
                    _ => false,
                },
                _ => false,
            };
            if !this_ok {
                ok = false;
                break;
            }
        }
        if seen && ok && has_base {
            nonneg.push(n.clone());
        }
    }
    nonneg
}

fn magic_signed(d: i64) -> Option<(u32, i64, bool)> {
    if d <= 1 {
        return None;
    }
    for s in 0..63u32 {
        let base = ((1u128 << (64 + s)) / d as u128) as i64;
        for delta in 0..=1i64 {
            let cand = base.wrapping_add(delta);
            for m in [cand, cand.wrapping_sub(i64::MIN).wrapping_add(i64::MIN)] {
                for add in [false, true] {
                    if magic_works(d, m, s, add) {
                        return Some((s, m, add));
                    }
                }
            }
            let neg = (base as i128 + delta as i128 - (1i128 << 64)) as i64;
            for add in [false, true] {
                if magic_works(d, neg, s, add) {
                    return Some((s, neg, add));
                }
            }
        }
    }
    None
}

/// Maximum number of simultaneous spill slots needed by non-simple binary
/// expressions in these statements.
fn stmts_spill_depth(stmts: &[Stmt]) -> usize {
    let mut m = 0usize;
    for s in stmts {
        let d = match s {
            Stmt::Assign(name, e) => {
                // In-place updates evaluate the RHS without spilling a temp.
                if let Expr::Bin(_, l, r) = e {
                    if let Expr::Var(ln) = &**l {
                        if ln == name && !expr_mentions(r, name) {
                            expr_spill_depth(r)
                        } else {
                            expr_spill_depth(e)
                        }
                    } else {
                        expr_spill_depth(e)
                    }
                } else {
                    expr_spill_depth(e)
                }
            }
            Stmt::Let(_, e) | Stmt::Print(e) | Stmt::ExprStmt(e) => expr_spill_depth(e),
            Stmt::IndexAssign(_, i, v) => expr_spill_depth(i).max(expr_spill_depth(v)),
            Stmt::If(c, t, e) => expr_spill_depth(c)
                .max(stmts_spill_depth(t))
                .max(stmts_spill_depth(e)),
            Stmt::While(c, b) => expr_spill_depth(c).max(stmts_spill_depth(b)),
            Stmt::Return(e) => e.as_ref().map_or(0, expr_spill_depth),
        };
        m = m.max(d);
    }
    m
}

fn expr_spill_depth(e: &Expr) -> usize {
    match e {
        Expr::Bin(_, l, r) => {
            let inner = expr_spill_depth(l).max(expr_spill_depth(r));
            let simple_l = is_simple_expr(l);
            let simple_r = is_simple_expr(r);
            let here = if !simple_l || !simple_r { 1 } else { 0 };
            // nested non-simple operands need their own slot while we hold ours
            if here == 1 && (!simple_l || !simple_r) && inner > 0 {
                inner + 1
            } else {
                here.max(inner)
            }
        }
        Expr::Neg(i) | Expr::Not(i) => expr_spill_depth(i),
        Expr::Index(b, i) => expr_spill_depth(b).max(expr_spill_depth(i)),
        Expr::Call(_, args) => args.iter().map(expr_spill_depth).max().unwrap_or(0),
        _ => 0,
    }
}

fn is_simple_expr(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::Var(_) | Expr::Str(_) => true,
        Expr::Neg(i) | Expr::Not(i) => is_simple_expr(i),
        Expr::Bin(_, l, r) => is_simple_expr(l) && is_simple_expr(r),
        Expr::Index(b, i) => is_simple_expr(b) && is_simple_expr(i),
        Expr::Call(_, _) => false,
    }
}

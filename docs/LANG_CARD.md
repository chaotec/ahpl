# AHPL v2 Language Card (cell form, ~350 tokens)

Every line is one instruction: `op dst a b`. No keywords, no parens, no
precedence, no semicolons. Operands: `3` = cell 3, `#5` = immediate,
`"s"` = string, `@f` = function. Cells are per-function and start at 0;
params are cells `0..n-1`; other cells default to 0. Blocks are indented
(spaces). `;` starts a comment.

```
@name n                 function, n params (cells 0..n-1)
= d a                   d = a
+ d a b                 d = a + b    also - * / % & | x << >> == != < <= > >=
- d a                   d = -a
~ d a                   d = ~a
l d a i                 d = a[i]
s a i v                 a[i] = v
c d @f a1 a2 ...        d = f(a1, ...)     d = _ discards result
p a                     print a
r a  /  r               return a / return
? cond                  if cond: indented block; optional ':' + else block
^ cond                  while cond: indented block
```

`cond` is one operand or `op a b` (e.g. `? < 0 #2`, `^ != 1 #0`).

## Builtins (called with `c`)
```
c d @putchar a          c d @exit a          c d @alloc n
c d @byte p i           c d @setbyte p i v   c d @buf n
c d @blen b             c d @bget b i        c d @bset b i v
c d @readfile p b n     c d @writefile p b n c d @chmod p m
c d @argc               c d @arg i           c d @heap n
c d @hbuf n             (heap buffer, same bget/bset/blen API)
c d @tcp_listen port    c d @tcp_accept fd   c d @fd_read fd buf n
c d @fd_write fd buf n  c d @fd_close fd     c d @fork
c d @sleep_ms ms        c d @now_ms          c d @syscall n a...
```
Prelude (auto-included): `print_int`, `strlen`, `prints`, `str_eq`, `str_copy`,
`str_cat`, `str_find`, `str_starts`, `atoi`, `mem_copy`, `mem_set`.
`@use "file.ahpl"` at top of a file inlines another file.

## Rules for AI
- Entry point is `@main 0`. One operation per line; fixed field count.
- Fix the first `line:col` error from `ahpl check` and re-check.
- `ahpl build file.ahpl -o out`; `ahpl run file.ahpl [args]`.
- Use `buf`/`hbuf` + `bget`/`bset` (checked) for memory; `p` prints ints and literals, `c _ @prints ptr` prints a string pointer.

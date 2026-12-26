# AHPL — AI-Native Programming Language

AHPL 是一门面向 AI 编写与维护的编程语言：**直接生成机器码、无 GC、无运行时依赖、单文件可执行**。

编译器本身用 AHPL 编写（自举）：Rust 版只作为 stage0 种子，`compiler/ahplc.ahpl` 是 AHPL 写的编译器，它能编译自己，且二次编译产物逐字节一致。

## 快速开始

```bash
cargo build --release

./target/release/ahpl run   examples/hello.ahpl   # 一步运行（stage0）
./target/release/ahpl build examples/fib.ahpl -o fib && ./fib

# 自举（用 AHPL 写的编译器）
./scripts/bootstrap.sh

# 包管理（ahpkg 用 AHPL v2 编写，见 docs/PACKAGE.md）
./target/release/ahpl build pkg/ahpkg.ahpl -o ahpkg
./ahpkg new demo && cd demo && ../ahpkg build && ../ahpkg run

# 用 ahpkg 构建自举编译器（AHPL v2 源码，根目录 ahpl.pkg）
./ahpkg build && ./build/ahplc examples/fib.ahpl fib && ./fib
```

`scripts/bootstrap.sh` 做的事：

1. stage0（Rust 版）编译 `compiler/ahplc.ahpl` → `ahplc1`
2. `ahplc1` 编译 `compiler/ahplc.ahpl` → `ahplc2`
3. `ahplc2` 编译 `compiler/ahplc.ahpl` → `ahplc3`
4. 校验 `ahplc2` 与 `ahplc3` 逐字节一致（自举固定点）

## 语言示例

```ahpl
; fib(30) in AHPL v2 (cell form)
@fib 1
  ? < 0 #2
    r 0
  :
    - 1 0 #1
    c 2 @fib 1
    - 1 0 #2
    c 3 @fib 1
    + 4 2 3
    r 4

@main 0
  = 0 #30
  c 1 @fib 0
  p "fib(30) = "
  p 1
  p "\n"
```

语法：一行一条指令、固定字段，无关键字/括号/运算符优先级；操作数是单元编号 `3`、立即数 `#5`、字符串或 `@函数`，单元默认 0，缩进表示块。
指令：`= + - * / % & | x << >> == != < <= > >= ~ l s c p r ? ^`，entry 为 `@main 0`。
内建（用 `c d @名字 args` 调用）：`putchar exit alloc byte setbyte buf blen bget bset readfile writefile chmod argc arg heap hbuf tcp_listen tcp_accept fd_read fd_write fd_close fork sleep_ms now_ms syscall`。
prelude：`print_int strlen prints str_eq str_copy str_cat str_find str_starts atoi mem_copy mem_set`；`@use "path"` 递归内联模块。
`syscall(nr, a0..a5)` 为机器级系统调用原语（失败返回 `-errno`）。
网络/HTTP 能力全部以包的形式放在 `packages/`（`sys` / `str` / `net` / `http`），
示例 `examples/nginx.ahpl` 是一个静态文件 + 反向代理 + fork 并发的 HTTP 服务器，见 [docs/PACKAGES.md](docs/PACKAGES.md)。

## 语言定位：为 AI 设计的简单粗暴语言

- **语法极少**：一行一条固定字段的单元指令（`= + - * / % & | x << >> ~ l s c p r ? ^`），没有宏、模板、泛型、继承、隐式转换。复杂功能靠**堆砌直白代码**完成，不追求人类的优雅。
- **编译期查尽错误**：`ahpl check` 做完整语义检查——未定义函数、参数个数不符、重复函数名、未知变量、语法错误（带 `行:列`）全部在编译阶段报错，上线前即可发现。
- **易写易测**：无运行时/无 GC/无隐式分配，单个文件即可编译成原生二进制，`ahpl run` 直接跑，输出确定可断言。
- **启动极快**：手写 Mach-O，入口直接执行机器码，无解释器与启动运行时；`fib/loop/sieve/array` 端到端含进程启动均在 3–6 ms 量级。

## 当前性能（arm64 macOS，取多次运行最小值，ms）

| 程序 | C | C++ | Rust | Go | AHPL | Python |
|------|---:|----:|-----:|---:|-----:|-------:|
| fib(30) 递归 | 4.07 | 4.07 | 4.08 | 4.80 | **3.48** | 135.50 |
| loop 1000 万次 `i%7` | 5.91 | 6.14 | 6.01 | 7.60 | **5.68** | 668.39 |
| sieve 20 万 | 2.79 | 2.58 | 2.58 | 3.23 | **2.28** | 28.78 |
| array 50 万 | 2.47 | 2.60 | 2.82 | 3.60 | 2.57 | 40.22 |

测试源码与脚本在 `bench/`（`bench/bench.py`），原始数据见 `bench/results_after10.json`。
本轮 bench/results_after10 中 AHPL 在 fib、loop、sieve 上快于 C/C++/Rust，array 与 C/C++/Rust 基本持平（差距在噪声范围内）。
已实现的优化：前 8 个局部变量/参数常驻 callee-saved 寄存器、临时寄存器复用、立即数比较/运算融合、常量除法/取模魔数强度削减（含非负变量免符号修正）、乘法常量强度削减、循环不变量提升（含魔数/除数/小常量）、循环旋转与简单循环 4x 展开（入口条件直跳、循环体单分支回跳）、NEON 自动向量化（fill/count/sum，8 路主循环 + 2 路余数循环）、尾递归模加法转循环、叶子函数内联、合并栈帧保存、函数 16 字节对齐。剩余差距主要来自 C 的 SIMD 自动向量化，见 [docs/DESIGN.md](docs/DESIGN.md)。

## 项目结构

```
src/              stage0 编译器（Rust 种子，最终可被 ahplc 替代）
compiler/ahplc.ahpl  AHPL 编写的自举编译器
src/lexer.rs      词法分析
src/parser.rs     递归下降语法分析
src/ast.rs        AST 定义
src/codegen.rs    ARM64 机器码生成
src/macho.rs      Mach-O 可执行文件写出
src/main.rs       CLI（run / build / check）
tests/e2e.rs      端到端测试
docs/DESIGN.md    语言与架构设计
scripts/bootstrap.sh  自举验证脚本
```

## 给 AI / Agent 的入口

- [llms.txt](llms.txt) — 面向大模型的仓库索引（一页读懂 AHPL）。
- [AGENTS.md](AGENTS.md) — Agent 读写与测试 AHPL 代码的规则。
- [docs/LANG_CARD.md](docs/LANG_CARD.md) — 完整语言卡，约 350 token，可直接放进 system prompt。
- [docs/ahpl.gbnf](docs/ahpl.gbnf) — 约束解码文法，可直接喂给 llama.cpp / vLLM。
- [docs/AI_FRIENDLY.md](docs/AI_FRIENDLY.md) — 为什么这门语言对 AI 友好。

## 许可证

MIT，见 [LICENSE](LICENSE)。

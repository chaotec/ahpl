# AHPL 设计文档

## 1. 目标与边界

AHPL（AI-Native High-Performance Language）面向 AI 生成代码的场景，设计目标按优先级：

1. **AI 易写易改**：语法规则少、无隐藏语义、错误信息精确到行列、一段代码的语义可以局部推断。
2. **零构建步骤**：`ahpl run file.ahpl` 直接执行，内部完成词法 → 语法 → 机器码 → 签名，无中间文件、无构建系统。
3. **原生性能**：直接生成机器码，无解释器、无 GC、无运行时。目标是默认性能达到手写 C 的水平，热点通过特化/JIT 超过手写汇编。
4. **跨平台**：同一份源码面向 arm64 macOS、x86-64 Linux、x86-64 Windows、WASM。
5. **迁移友好**：语法贴近 C / Rust / JS 的公共子集，迁移工具可以把 C/JS 代码机械地转成 AHPL。

**关于“比汇编更快”的诚实说明**：通用计算上，任何语言最终都落到同样的硬件指令，不可能系统性超过手写汇编。AHPL 能做到的是：
- 消除抽象开销（无 GC、无边界检查、无虚调用），生成的代码与手写汇编同构；
- 在运行时利用**运行时已知信息**（常量特化、PGO、SIMD 自动向量化、热点 JIT 重编译）超过“事先写死”的静态汇编；
- 把优化负担从程序员转移给编译器，让 AI 生成的朴素代码也能跑出接近最优的性能。

## 2. 语言设计（当前原型 v0.1）

### 2.1 语法

```
program  := fn_decl*
fn_decl  := "fn" IDENT "(" [IDENT ("," IDENT)*] ")" block
block    := "{" stmt* "}"
stmt     := "let" IDENT "=" expr ";"
          | IDENT "=" expr ";"
          | "if" "(" expr ")" block ["else" (block | if_stmt)]
          | "while" "(" expr ")" block
          | "return" [expr] ";"
          | "print" "(" expr ")" ";"
          | expr ";"
expr     := cmp_expr
cmp_expr := add_expr (("=="|"!="|"<"|"<="|">"|">=") add_expr)*
add_expr := mul_expr (("+"|"-") mul_expr)*
mul_expr := unary (("*"|"/"|"%") unary)*
unary    := "-" unary | primary
primary  := INT | STRING | IDENT | IDENT "(" [expr ("," expr)*] ")" | "(" expr ")"
```

- 类型：原型只有 64 位有符号整数（`i64`）和字符串字面量（仅用于 `print`）。后续版本引入 `i8..i64/u8..u64/f32/f64/bool/struct/enum/array/slice/string`，并保持显式类型标注以方便 AI 精确推理。
- 变量：函数作用域，`let` 声明，参数按值传递。
- 内置：`putchar(c)`、`exit(code)`、`print(...)`（字符串走 `write` 系统调用，整数走预置 `print_int`）。
- 错误：解析错误带 `行:列`，未定义变量/函数在编译期报错。

### 2.2 AI 友好原则

| 原则 | 落地方式 |
|------|----------|
| 语法少且无歧义 | 只有一种写法；无隐式类型转换、无重载、无宏 |
| 语义局部 | 无全局可变状态、无隐式生命周期、无异常控制流 |
| 错误可定位 | 所有诊断带 `行:列` 与期望/实际 token |
| 可机械改写 | 文法可用 LL(1) 解析，适合 AI 做结构化编辑 |
| 单一真源 | 源文件即构建输入，无需工程配置 |

## 3. 编译器架构

```
源码 ──lexer──▶ Token[] ──parser──▶ AST ──codegen──▶ ARM64 机器码 ──macho──▶ 可执行文件
```

### 3.1 自举

编译器本身用 AHPL 编写：`compiler/ahplc.ahpl`（约 1170 行）。Rust 版仅作为 stage0 种子。

```
stage0 (Rust) ──编译──▶ ahplc1 ──编译──▶ ahplc2 ──编译──▶ ahplc3
                                          └────── cmp ──────┘  逐字节一致（固定点）
```

`scripts/bootstrap.sh` 一键完成上述过程。注意 macOS ad-hoc 签名会嵌入文件名，因此比较的是 `ahplc2` 的未签名副本与 `ahplc3`。

### 3.2 语言内建能力（支撑自举）

| 内建 | 作用 |
|------|------|
| `alloc(n)` | 栈上分配 n 字节，返回指针（8 字节对齐） |
| `byte(p, i)` / `setbyte(p, i, v)` | 字节读写，用于字符串与二进制缓冲 |
| `a[i]` / `a[i] = v` | 64 位数组读写（基址 + 索引*8） |
| 字符串字面量 | 求值为以 0 结尾的字节指针，可作为参数传递 |
| `readfile(path, buf, len)` / `writefile(path, buf, len)` / `chmod(path, mode)` | 文件 I/O（macOS arm64 系统调用） |
| `argc()` / `arg(i)` | 命令行参数（入口 x0/x1 → x19/x20） |
| `& \| ^ << >> ~` | 位运算 |

### 3.3 stage0（Rust）实现要点

- **lexer.rs**：手写扫描器，支持注释 `//`、字符串转义、行列记录。
- **parser.rs**：递归下降，产出 `Program`。
- **codegen.rs**：
  - 调用约定：参数 `x0..x7`，返回值 `x0`，帧指针 `x29`，栈 16 字节对齐。
  - 局部变量位于 `[x29 - 16 - 8*i]`，表达式临时值经 `sp` 压栈。
  - 简单表达式走寄存器直通路径（不压栈），叶子参数直接进寄存器。
  - `print_int` 用 AHPL 自身写在预置代码里，展示自举能力。
  - 内联系统调用：macOS arm64 `x16=4(write)`、`x16=1(exit)`。
- **macho.rs**：手写 Mach-O 64 头、`__PAGEZERO`/`__TEXT`/`__LINKEDIT` 段、`LC_MAIN`、`LC_LOAD_DYLINKER`、`LC_LOAD_DYLIB`、`LC_DYLD_INFO_ONLY`、`LC_BUILD_VERSION`、`LC_UUID`；签名由 `codesign --sign -` 完成（macOS arm64 强制要求代码签名）。

## 4. 性能模型与路线

### 现状
- 无解释器、无运行时、无 GC：启动即原生指令。
- 已实现：局部变量寄存器分配（x21..x28）、临时寄存器复用、立即数运算/比较融合、常量除法/取模魔数强度削减（非负变量免符号修正与无符号魔数）、乘法常量强度削减、循环不变量提升（含魔数/除数/小常量）、循环旋转与简单循环 4x 展开、NEON 自动向量化（fill/count/sum，8 路主循环 + 2 路余数循环）、尾递归模加法转循环（含入口直跳的旋转循环）、叶子函数内联、编译期语义检查（未定义函数/参数个数/重名）、合并栈帧保存、函数 16 字节对齐。
- 基准（arm64 macOS，`bench/results_after10.json`）：fib(30) AHPL 3.48ms vs C 4.07；loop 5.68 vs 5.91；sieve 2.28 vs 2.79；array 2.57 vs 2.47。四项均与 C/C++/Rust 持平或更快。
- 已实现 NEON 自动向量化（fill/count/sum 循环）；剩余方向为更广的向量化形态与更多内联。

### 路线（按收益排序）
1. **SIMD 自动向量化**：对数组归约与循环生成 NEON 指令。
2. **AOT 优化管线**：SSA IR、常量折叠、死代码消除、循环不变量外提。
3. **PGO + 热点 JIT**：运行时收集分支概率，对热点函数做特化重编译（超过静态汇编的关键）。
4. **更多内联**：带分支的小函数与递归函数展开。

## 5. 跨平台后端

统一抽象：`Target` 接口（指令编码、调用约定、目标文件格式、系统调用号）。

| 目标 | 状态 | 计划 |
|------|------|------|
| arm64 macOS (Mach-O) | ✅ 已实现 | 当前原型 |
| x86-64 Linux (ELF) | 计划 | 直接写 ELF64 头 + `syscall` |
| arm64 Linux (ELF) | 计划 | 复用 ARM64 codegen，换 ELF 写出 |
| x86-64 Windows (PE) | 计划 | PE32+ + 直接调用 kernel32 或 syscall |
| WASM | 计划 | 前端/后端共享同一 IR，输出 `.wasm` |

关键设计：**IR 与目标解耦**。当前原型直接从 AST 生成机器码；扩展多目标前先引入一层线性 IR（SSA），各后端只负责指令选择与目标文件写出。

## 6. 前后端与全栈

目标：同一门语言写后端服务、前端页面、WASM 组件。

- **后端**：原生二进制 + 内置最小 HTTP/JSON 库（无 GC、低延迟）。
- **前端**：编译到 WASM，提供声明式 UI 原语（`component`/`state`/`render`），由极小的 JS 胶水挂载到 DOM；或直接生成 HTML/CSS/JS。
- **同构**：服务端与客户端共享同一套类型和序列化定义，避免 API 漂移。

## 7. 迁移策略

- **语法兼容层**：AHPL 的表达式/语句文法刻意贴近 C/JS 公共子集，便于 AI 做逐行翻译。
- **迁移工具**（规划）：
  - `ahpl migrate c file.c`：C 子集 → AHPL（指针/结构体映射到引用/struct）。
  - `ahpl migrate js file.js`：JS 子集 → AHPL（async → 显式状态机或协程）。
- **互操作**：C ABI 兼容（`extern "C"`），可调用现有库；逐步替换热点模块。

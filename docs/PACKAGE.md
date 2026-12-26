# ahpkg — AHPL 原生包管理器

`ahpkg` 用 AHPL v2 编写（[pkg/ahpkg.ahpl](../pkg/ahpkg.ahpl)），不依赖 Cargo / npm / 任何外部运行时。

## 构建 ahpkg

```bash
./target/release/ahpl build pkg/ahpkg.ahpl -o ahpkg
```

（stage0 只用于生成第一个二进制；`ahpkg` 本身是 AHPL 程序，产物是原生 Mach-O。）

## 命令

| 命令 | 作用 |
|------|------|
| `ahpkg new <dir>` | 创建项目：`ahpl.pkg` + `main.ahpl` |
| `ahpkg add <name> <path>` | 在 `ahpl.pkg` 追加 `dep <name> <path>` |
| `ahpkg list` | 打印 `ahpl.pkg` |
| `ahpkg build` | 按 manifest 拼接依赖与主文件到 `build/out.ahpl`，编译为 `build/<name>` |
| `ahpkg run [args...]` | build 后直接 exec `build/<name>`，参数原样传入 |

## manifest：`ahpl.pkg`

```
name demo
version 0.1.0
main main.ahpl
dep util lib/util.ahpl
compiler /abs/path/to/ahpl
```

- `main` / `dep` 路径相对当前目录；`dep` 文件在编译前按顺序拼接到主文件之前。
- `compiler` 可省略；省略时依次查找：`ahpkg` 同目录的 `ahpl`、`target/release/ahpl`、`ahpl`。
- 编译器由 `ahpkg` 通过 `fork` + `execve` 调用；`run` 直接 `execve` 替换当前进程，无 shell 开销。

## 实现要点

- 文件读取/拼接：`heap` + `readfile` + prelude `str_cat`。
- 目录创建与进程执行：`@syscall`（`mkdir`=136、`fork`=2、`execve`=59、`wait4`=7）。
- 清单解析：逐行按 `\n` 切分并原地 NUL 截断，按前缀匹配 `name/main/compiler/dep`。
- 无外部依赖、单文件、启动毫秒级。

## 管理编译器自身

仓库根目录有 `ahpl.pkg`：

```
name ahplc
version 0.1.0
main compiler/ahplc.ahpl
```

```bash
ahpkg build          # -> build/ahplc（AHPL v2 写的自举编译器）
./build/ahplc examples/fib.ahpl fib && ./fib
```

自举编译器 `compiler/ahplc.ahpl` 已内置 v2 cell form 前端（行式词法、缩进块、单元指令直接生成 ARM64），
因此 v2 示例（hello / fib / snake）可以由 AHPL 自己编译，不再依赖 Rust stage0。

# AHPL v2 企业级能力与推理服务路线

目标：同一套 v2 cell form 语法，从十行算法到 HTTP 服务、到推理调度器都能写；
稳定性与安全由语言原语和编译期检查兜底；最终可用来重写 SGLang / vLLM 这类推理服务。

## 1. 现在能写什么（已实现）

| 能力 | 原语 |
|------|------|
| 计算/算法 | 64 位整数、位运算、函数、递归、`while`、`if`、内联与自动向量化 |
| 内存 | `buf`（栈上带长度）、`hbuf`（堆上带长度，`bget/bset` 越界陷入）、`heap`、`alloc` |
| 字符串 | `strlen/str_eq/str_copy/str_cat/str_find/str_starts/atoi`、`byte/setbyte` |
| 文件 | `readfile/writefile/chmod` |
| 网络 | `tcp_listen/tcp_accept/fd_read/fd_write/fd_close` |
| 并发 | `fork`（prefork 模型，每连接一进程）、`exit` |
| 时间 | `now_ms`、`sleep_ms` |
| 模块 | `@use "file.ahpl"` 递归内联，循环引用编译期报错 |
| 启动 | 直接 Mach-O、无运行时/无 GC，进程启动毫秒级 |

示例：[examples/httpd.ahpl](../examples/httpd.ahpl) 是一个 50 行、prefork 的 HTTP 服务，
`ahpl build` 后直接运行，`curl` 实测 200/404 正常。

## 2. 安全与稳定性约定

1. **编译期拒绝**：未定义函数、参数个数不符、重复函数名、未知变量、语法错误、循环 `@use`。
2. **越界即陷入**：`bget`/`bset` 越界 `exit(134)`，不产生未定义行为。
3. **进程隔离**：`fork` 后子进程崩溃不影响监听进程；父进程立即 `fd_close` 避免 fd 泄漏。
4. **无 GC/无隐式分配**：延迟可预测，适合推理服务的长尾延迟控制。
5. **确定性**：求值顺序固定、无并发数据竞争（进程隔离），见 [SEMANTICS.md](SEMANTICS.md)。

## 3. 企业级项目结构（约定）

```
project/
  main.ahpl        @use "http.ahpl" 等，入口 @main 0
  http.ahpl        路由与请求解析
  store.ahpl       数据结构与持久化
  lib/             共享模块
```

- 单文件可编译，多文件用 `@use` 拼接；`ahpl check` 校验整个展开后的程序。
- 错误处理约定：内置函数返回 `< 0` 表示失败（`tcp_listen`、`fd_read` 等）；
  业务层用状态单元或返回码向上传递，不引入异常。
- 性能关键循环使用 `buf`/`hbuf` 数组形态，可触发 NEON 自动向量化（fill/count/sum）。

## 4. 重写 SGLang / vLLM 的差距清单

推理服务需要的层次与本语言现状：

| 层 | 需求 | AHPL 现状 | 优先级 |
|----|------|-----------|--------|
| HTTP/OpenAI API | 路由、JSON 编解码、流式 SSE | TCP 原语已有；JSON/字符串解析需库 | P0 |
| 调度器 | 连续批处理、优先级、抢占 | `fork` + 共享内存（`hbuf`）可起步；需线程/锁或事件循环 | P0 |
| KV Cache | 大块内存池、分页、引用计数 | `hbuf` + 偏移算术可用；需 `free`/池分配器与类型化指针 | P0 |
| Tensor/算子 | GEMM、Attention、量化 | 整数标量 + NEON 自动向量化（fill/count/sum）；缺 FP32/FP16 与矩阵库 | P1 |
| GPU/CUDA | kernel 启动、显存管理 | 无；需 FFI 或 PTX 生成 | P1 |
| 模型加载 | safetensors/gguf 解析 | 文件读取已有；需内存映射与结构体/类型 | P1 |
| Tokenizer | BPE/SentencePiece | 字符串原语已有；需哈希表/动态数组 | P1 |
| Python 兼容 | 现有生态调用 | 需 C ABI/FFI 或子进程协议 | P2 |

### 分阶段路线

1. **阶段 1（服务化）**：补 JSON 解析/序列化、动态数组（可增长 `hbuf`）、哈希表；
   用 AHPL 写一个 OpenAI 兼容的 `/v1/completions` 转发/回显服务。
2. **阶段 2（调度）**：加线程（`bsdthread_create`）或单线程事件循环（`poll`/`kevent`），
   实现请求队列、批处理调度器与 KV Cache 池。
3. **阶段 3（算子）**：加 `f32`/`f64` 与 SIMD 类型、基础矩阵/Attention 内核（NEON），
   把调度器接到真实权重推理上（小模型验证）。
4. **阶段 4（GPU）**：FFI 调 Metal/CUDA，或生成 PTX；接入多卡。
5. **阶段 5（生态）**：兼容 OpenAI API 的完整端点（chat/completions、streaming），
   再逐步替换 SGLang/vLLM 中的 Python 组件。

**诚实的边界**：当前 AHPL 还缺类型系统、动态内存释放、线程、浮点、GPU 与 Python 绑定，
不能在本轮直接替换 vLLM/SGLang；本轮交付的是服务化底座（网络、进程并发、堆上带边界检查内存、
字符串库、模块、形式语义文档）与可运行的 HTTP 服务示例。

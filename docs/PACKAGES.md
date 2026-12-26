# AHPL 包与系统编程（syscall / packages / httpd）

语言核心只保留一个机器级原语 `syscall`，不内置任何人类友好的网络函数。
所有网络能力都在 `packages/` 里用 v2 cell 形式封装，应用通过 `@use` 组合复用。

## 1. 机器级原语：`syscall`

`syscall(nr, a0, a1, a2, a3, a4, a5)`：1~7 个参数，直接发 `svc #0`，
返回值遵循 XNU 约定并归一化为 **成功返回结果，失败返回 `-errno`**。

```ahpl
@main 0
  c 0 @syscall #20       ; getpid
  p 0
  p "\n"
  c 1 @syscall #6 #999999 ; close(-) -> -9 (EBADF)
  p 1
  p "\n"
```

没有 `socket`/`bind`/`listen` 之类内置函数；这些全部在包里实现。

## 2. 包机制：`@use`

```ahpl
@use "../packages/http.ahpl"
```

- 编译前递归内联被引用文件（相对当前文件目录解析）。
- 同一文件只展开一次（菱形依赖安全），循环引用报错 `circular @use`。
- 包可以自己 `@use` 依赖：`http -> {sys, str, net}`, `net -> sys`。

## 3. 包清单

| 包 | 内容 |
|----|------|
| `packages/sys.ahpl` | Darwin arm64 系统调用号与 `@dt_*` 薄封装（fork/read/write/open/close/wait4/lseek/getpid/pipe/chmod…）以及常量查询（AF_INET/SOCK_STREAM/SO_* 等） |
| `packages/str.ahpl` | 长度显式字节串工具：`str_len`、`eq_at`、`starts_at`、`find_lit`、`append_bytes/cstr/int`、`int_str`、`parse_int` |
| `packages/net.ahpl` | 基于 `@syscall` 的 BSD socket：`net_listen`、`net_accept`、`net_connect`、`net_send_all`、`net_recv`、`net_close`、`net_parse_ip` |
| `packages/http.ahpl` | HTTP/1.x 解析（`http_parse` 输出 method/path/header end/content-length/request-line end）、`http_path_safe`、`http_mime`、`http_build_head`、`http_send_error`、`http_send_file`、`http_proxy` |

注意：v2 没有全局变量；包内不保存状态，所有缓冲区由调用方 `alloc` 后传入。

## 4. 示例服务器：`examples/nginx.ahpl`

静态文件 + 反向代理 + 每连接 `fork` 并发：

```bash
./target/release/ahpl build examples/nginx.ahpl -o httpd
./httpd <port> <root> [<proxy_prefix> <backend_ip> <backend_port>]

./httpd 18080 ./site                                   # 纯静态
./httpd 18085 ./site /api 127.0.0.1 9000               # /api/* 代理到 127.0.0.1:9000
```

行为：

- 静态：`GET`/`HEAD`，`/` → `/index.html`，按扩展名给出 Content-Type，`Content-Length` + `Connection: close`。
- 安全：拒绝 `..` 路径穿越与控制字符（400）；非法请求 400；未匹配代理的非 GET/HEAD 405；文件不存在 404。
- 反向代理：匹配前缀后剥离前缀重写路径，转发 headers 与 Content-Length 请求体，回传完整响应；后端不可达 502。
- 并发：`accept` 后 `dt_fork`，子进程处理请求并退出，父进程关闭连接 fd 并 `wait4(WNOHANG)` 回收。

## 5. 平台说明与限制

- 目标平台为 **macOS arm64**（Mach-O，XNU 系统调用号）。
- arm64 Darwin 上裸 `fork` 在两个进程里都返回子进程 pid；`dt_fork` 通过比较 `getpid()` 与返回值判定子进程并归一化返回 0。
- 后端地址只接受 IPv4 字面量（无 DNS 解析）；无 TLS、无 keep-alive、无 HTTP/2；单连接一个进程。

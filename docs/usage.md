# 使用指南

配套终端客户端：[openspeedtest-r-client](https://github.com/onion83/openspeedtest-r-client)，用于可调并发和 100G 网络性能评估。

## 构建与运行

从仓库根目录执行：

```sh
cargo build --release
./target/release/openspeedtest-r
```

`Cargo.toml` 使用 Rust 2024 edition。已有与依赖声明匹配的 `Cargo.lock` 时，可加 `--locked` 锁定本次依赖解析。本地锁文件当前被忽略，且暂存区已有删除记录；在确认锁文件是否随仓库提交前，不应假定全新检出可以直接使用 `--locked`。

Release 使用 rust-embed 内嵌 `static/` 资源；开发构建的资源读取行为不同，部署时使用 Release。修改前端后需重新构建 Release。

程序启动后列出接口信息，并依次尝试绑定 `[::]:3000` 至 `[::]:3009`。所有端口绑定失败时以状态码 1 退出；失败原因也可能是 IPv6 不可用或权限问题，不一定是端口占用。没有自定义监听地址、端口、线程数或 `--help` 参数解析；修改这些设置需要改源码并重新构建。

将启动日志中的端口与服务器可达 IP 组合为浏览器地址。例如局域网地址是 `192.168.1.20`、实际端口是 `3002`，则访问 `http://192.168.1.20:3002/`。`[::]` 表示监听地址，远程客户端应使用服务器实际地址。按 Ctrl+C 结束前台进程，进程内统计随之消失。

## 页面参数

首页加载的是 `static/assets/js/app-2.5.4.js`。以下参数由前端处理：

| 示例 | 用途 |
| --- | --- |
| `http://127.0.0.1:3000/?Run` | 自动开始测速 |
| `http://127.0.0.1:3000/?Run=10` | 延迟 10 秒自动开始 |
| `http://127.0.0.1:3000/?Test=download` | 只运行下载测试 |
| `http://127.0.0.1:3000/?Test=upload` | 只运行上传测试 |
| `http://127.0.0.1:3000/?Test=ping` | 只运行延迟测试 |
| `http://127.0.0.1:3000/?XHR=4` | 调整并发 HTTP 请求数 |
| `http://127.0.0.1:3000/?Clean=0` | 将前端开销补偿设为零 |

参数以当前前端实现为准；`Test` 模式无需组合 `Run`。默认上传和下载的补偿系数为 1.04，默认各 6 路请求、基础时长各 12 秒，延迟采样为 10 次。初始化和状态切换会影响总耗时。页面允许压力测试参数；延长时长会持续产生网络流量。

## HTTP 接口

| 方法与路径 | 当前行为 |
| --- | --- |
| `GET /` | 返回测速首页 |
| `GET /assets/...` | 返回静态资源并推断 MIME 类型 |
| `GET /downloading` | 流式返回 30 MiB 零字节数据，块大小 128 KiB |
| `GET /upload` | 返回空响应，前端默认用于 HTTP 延迟探测 |
| `POST /upload` | 后台读取并丢弃请求体，处理函数立即返回空响应 |
| `GET /result` | 接收测速查询参数、打印终端结果并更新进程内计数 |

`/result` 参数为 `ping`、`download`、`upload`、`downloadBytes` 和 `uploadBytes`，响应正文为 `OK`。前三项用于显示；字节值解析失败或缺失时按 0 计。直接请求该接口也会增加累计次数，因此它不是查询统计的只读接口。

终端中的客户端地址来自 TCP 对端；经过反向代理时通常显示代理地址，不读取 `X-Forwarded-For`。时间使用服务器本地时区。标为 `GB` 的数值实际上按 2³⁰ 字节换算，即 GiB。

## 反向代理与容器

反向代理应保留原始路径，将 `/`、`/assets/`、`/downloading`、`/upload` 和 `/result` 转发至同一服务。前端结果上报使用绝对路径 `/result`，部署到子路径需要额外处理。

测速路径需要禁用压缩与缓存；下载内容是可高度压缩的零字节。避免请求和响应缓冲，并根据测试时长、30 MiB 上传负载与并发请求设置超时和请求体限制。HTTPS 可由代理终止，测试结果也会包含代理处理开销。

工作区现有 `Dockerfile` 使用 `scratch`，仅复制预先构建的 Linux x86_64 musl 二进制：

```sh
# 前提：已安装目标工具链以及所需的 musl 链接器
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
docker build -t openspeedtest-r:local .
docker run --rm -p 3000:3000 openspeedtest-r:local
```

这不是多阶段构建；在 macOS 等宿主机交叉编译还需对应工具链。容器须能成功绑定 IPv6 通配地址，映射端口须匹配容器内实际绑定端口。本轮未验证 Docker 构建和运行。

`build-all.sh` 当前列出 Linux x86_64/ARM64 musl、Windows x86_64 GNU、macOS x86_64/ARM64 五个目标。非 macOS 目标使用 `cargo zigbuild`，macOS 目标使用 Cargo，依赖 Zig、cargo-zigbuild 及目标平台工具链。脚本会先删除 `_release/`，各目标失败可能不反映为脚本整体失败；逐项核对日志与产物后才能发布。本轮没有执行该脚本。

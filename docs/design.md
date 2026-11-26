# 设计说明

## 总体架构

项目将 OpenSpeedTest 浏览器界面与 Rust HTTP 服务组合为单进程程序。测速计算与进度展示在浏览器中完成，服务端负责提供测试数据、接收上传流与展示上报结果。

```mermaid
flowchart LR
    browser[浏览器 OpenSpeedTest]
    listener[Axum / Tokio\n依次尝试端口 3000–3009]
    assets[Release 内嵌静态资源]
    download[共享 128 KiB 零字节块\n单次响应 30 MiB]
    upload[后台读取上传流并丢弃]
    result[解析浏览器上报结果]
    counters[进程内原子计数器]
    terminal[终端结果面板]
    browser --> listener
    listener --> assets
    listener --> download
    listener --> upload
    listener --> result
    result --> counters
    result --> terminal
```

入口和处理函数集中在 `src/main.rs`；前端配置位于 `static/index.html`，实际使用的测速引擎位于 `static/assets/js/app-2.5.4.js`。同目录的 `.min.js` 未由首页加载，不应假定两者行为一致。

## 数据传输与性能取舍

- **下载共享缓冲区**：`LazyLock<Bytes>` 持有 128 KiB 静态零字节块，重复克隆共享句柄 240 次，使用 `Body::from_stream` 生成响应。避免应用层每次生成完整的 30 MiB 缓冲区；不等于整个 HTTP、内核与网卡路径实现零拷贝。
- **上传流式丢弃**：请求体转为数据流，用 `ready_chunks(6)` 分批消费，数据不写文件或数据库。读取发生在后台任务，响应不等待消费结束，因此成功响应不是服务端完整接收上传的凭证。
- **异步处理并发**：Tokio 使用固定 8 个工作线程；浏览器默认以多路 XHR 持续请求。前端在进度事件中累计字节增量，完成后按测试状态继续发起请求。
- **Release 编译优化**：配置 `opt-level=3`、fat LTO、单 codegen unit、符号剥离和 `panic=abort`。这些是构建设置，不构成速度提升的实测证据。

## 测速与统计数据流

```mermaid
sequenceDiagram
    participant B as 浏览器
    participant S as Rust 服务
    participant T as 终端
    B->>S: GET / 与静态资源
    B->>S: GET /upload（HTTP 延迟采样）
    S-->>B: 空响应
    B->>S: 多路 GET /downloading
    S-->>B: 30 MiB 流式响应
    B->>S: 多路 POST /upload
    S-->>B: 空响应（不等待后台读取结束）
    B->>B: 计算速度与页面结果
    B->>S: GET /result?ping=...&downloadBytes=...
    S->>T: 打印结果与进程内汇总
    S-->>B: OK
```

`AtomicU64` 分别维护上报次数与上下行上报字节，使用 `Relaxed` 原子操作；计数器分别更新，并不提供多个字段的事务快照。重启清零，无历史查询 API 或数据库。

浏览器上报的是 `dTotal` / `uTotal`，这两个变量也在速率估计中按条件缩小权重；它们不是独立的完整流量计数器。服务端变量名中的 sent/received 表示上报的下载/上传方向，并非 socket 收发计量。

## 部署边界

网络接口列表用于帮助找到访问地址，不负责路由选择。监听 `[::]` 的 IPv4 兼容性由操作系统决定。前端使用相对测速路径及绝对结果上报路径，适合在站点根路径运行。

不持久化上传内容和累计统计，但终端会输出客户端 IP、端口及浏览器信息；日志是否保留由启动方式决定。服务没有内置鉴权、TLS 或限速，公开部署需要在外围配置访问边界。

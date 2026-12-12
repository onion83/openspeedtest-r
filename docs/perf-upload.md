# 下行快于上行：排查记录（2026-12-12）

分支 `investigate/upload-throughput`。现象：下行速度明显高于上行，
浏览器 arena 与配套客户端 openspeedtest-r-client 均可复现。

## 本地复现（VM loopback，client+server 同机，1.5 CPU）

配套客户端默认参数（上下行各 8 线程、**同时全双工**跑满时长）：

| 版本 | 上行 Mbps | 下行 Mbps |
|---|---:|---:|
| 原版（spawn drain + 立即响应） | 5,916 / 9,492 | 11,174 / 11,639 |
| 变体A（收完 body 再响应） | 8,134 | 11,627 |
| 变体B（A + TCP_NODELAY + hyper max_buf_size 1MB） | 7,713 / 7,764 | 11,010 / 12,646 |

单方向（原版）：tx-only 35,295 Mbps，rx-only 20,321 Mbps。
注意 tx-only 数字失真，见下「计数口径」。

结论：变体A 上行 +37%（同口径对比），变体B 无额外收益（噪声内），
已回退 B、保留 A。loopback 同机 CPU 共享，全双工时上下行互相抢
CPU，下行路径每字节成本更低（服务端零块 Bytes 克隆、零拷贝写出；
上行要 kernel→hyper 拷贝、逐帧 drain），差距被放大。真实局域网
（分机）需另测，不能直接套 loopback 比例。

## 根因分析

### 1. 服务端 /upload 立即响应（已修，变体A）

原实现：spawn 后台任务 drain body，handler 立即返回空响应。
后果：
- 客户端收到响应即把整包计入上行量，此时 body 还在路上，
  计数失真（把 client 的 CHUNK_SIZE 改 32MB 时测出 59 Gbps 假数）；
- 每请求多一个 spawn 任务 + ready_chunks(6) 批量等待；
- 浏览器 XHR 收到响应后连接复用/下一请求与未发完的 body 纠缠。

改为 inline 收完 body 再响应，计数口径恢复真实，任务数减半。

### 2. 请求粒度不对称（客户端/前端，未改）

| | 单请求大小 | 计数时机 |
|---|---:|---|
| 下载 | 30 MB（服务端 TOTAL_SIZE） | 收完整包后 |
| 客户端上传 | 2 MB（CHUNK_SIZE） | 收到响应时 |
| 浏览器上传 | 8 MB（Blob） | onprogress 已发送量 |

上行请求数是下行的 4–15 倍，每请求固定成本（HTTP 解析、路由、
任务调度、请求-响应往返）全压在上行。10 Gbps 下 2 MB 请求
约 1.6 ms 一个，往返延迟直接吃吞吐。
建议：客户端 CHUNK_SIZE 提到 16–32 MB（配合变体A 后计数才真实）；
浏览器 Blob 提到 32–64 MB；服务端下载 TOTAL_SIZE 提到 256 MB–1 GB
或无限流（前端/客户端都会主动断开）。

### 3. 客户端同时全双工（未改）

配套客户端上下行同时跑满整个时长，测的是全双工争抢下的结果，
与浏览器版分方向测的口径不同，两边数字不可直接对比。
建议：默认分方向顺序测，全双工做可选模式。

### 4. 浏览器驱动不对称（已知）

arena 下载可走 Fetch 流式计数，上传只能 XHR（流式请求体仅
Chromium 支持），Fetch 实测快于 XHR，本身就会拉开上下行差距。

### 5. 未证实/已排除

- hyper http1 读缓冲（max_buf_size 1MB）：无收益。
- TCP_NODELAY（服务端）：无收益（loopback）。
- 服务端 accept 单监听：8–32 连接量级不是瓶颈。

## 真实局域网验证清单（待分机实测）

1. iperf3 双向基线：`iperf3 -c <server> -P 8` 与 `-R`，先确认
   链路/NIC 本身上下行是否对称；
2. 本服务变体A 前后各测一轮（浏览器 + 客户端分方向）；
3. 服务端 CPU 占用：上行打满时单核是否先饱和（hyper 接收路径）；
4. 若服务端 CPU 先满：考虑 SO_REUSEPORT 多监听 + 多 runtime、
   或 io_uring 接收；若链路本身不对称（iperf3 同样差距），
   查 NIC offload（TSO/GRO/checksum）、交换机端口、线缆。

## 第二轮（请求粒度对齐）

- 服务端下载：30 MB → 256 MB/请求，块 128 KB → 1 MB；
- arena 上传 Blob：8 MB → 64 MB（XHR 停等式重连的气泡摊薄）；
- 配套客户端 CHUNK_SIZE：2 MB → 32 MB（client 仓同名分支）。

loopback 复测（变体A 服务端 + 32 MB 客户端）：
全双工上行 19,274 / 下行 8,607 Mbps；tx-only 41,473–44,225；
rx-only 20,510。loopback 同机 CPU 争抢下差距已反转，说明
请求粒度是主因之一；分机局域网仍待实测确认量级。

## 单工测试（jemalloc 服务端 + 32MB 客户端，loopback）

| 口径 | 上行 Mbps | 下行 Mbps |
|---|---:|---:|
| 单工 tx/rx-only（3 轮中位） | 42,520 | 20,384 |
| 单工，客户端下载改流式计数后 | 42,520 | 46,204 |
| 全双工（流式计数后） | 22,226 | 18,623 |

单工下行瓶颈在客户端 collect() 整包拼内存，已改逐帧计数
（client 仓同名分支），上下行单工基本对称。

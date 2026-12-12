# openspeedtest-r

### 基于 OpenSpeedTest 前端的单文件测速服务，打开浏览器即可测速；配合专用 openspeedtest-r-client，具备评估 100G 网络性能的能力。

`openspeedtest-r` 使用 Rust、Axum 和 Tokio 提供 HTTP 测速服务，集成 OpenSpeedTest 前端，并增加终端结果展示与进程内统计。适合在 NAS、局域网服务器或临时测试节点上部署，让电脑和手机通过浏览器检查下载、上传、延迟与抖动。

## 主要亮点

| 特点 | 实际价值 |
| --- | --- |
| **OpenSpeedTest 前端，轻量优化** | 浏览器界面来源于 OpenSpeedTest，在原有前端基础上做少量性能优化，保留打开网页即可测速的便利 |
| **跨平台、单文件部署** | 面向 Linux、macOS 和 Windows，Release 将页面、脚本、样式和字体一起打包；部署对应平台的可执行文件即可运行，无需 Node.js、数据库或独立 Web 服务器 |
| **精心优化的数据传输路径** | Rust 异步服务结合共享下载数据块和流式上传处理，减少大缓冲区分配；据维护者测试反馈，相比 OpenSpeedTest APP 版和 Docker 版，性能提升 **30% 以上**¹ |
| **服务端即时回显测速结果** | 收到客户端上报后，终端立即显示上传、下载速度、延迟及流量汇总，方便对照客户端结果和调试 |
| **配套终端客户端，评估 100G 网络** | `openspeedtest-r-client` 无需浏览器，摆脱浏览器 HTTP 并发连接限制，与服务端配合，具备评估 **100G（100 Gbps）网络**性能的能力 |
| **启动与连接更省事** | 显示本机网络接口地址，自动尝试 3000–3009 端口，减少临时部署时排查端口冲突的步骤 |

¹ 30% 以上为维护者提供的测试结论；对照版本、硬件和测试配置尚未随仓库提供，实际增益随环境变化。服务端当前在测试结果上报后回显，不连续刷新测试过程中的瞬时速率。

例如，将程序放在 NAS 上，分别用笔记本的网线连接与 Wi-Fi 连接访问同一个测速地址，即可对比两条客户端到 NAS 的路径。测得的是这段 HTTP 路径的表现；只有服务器位于外网时，测试路径才会包含互联网出口。

## 运行截图

### 浏览器测速

打开网页即可查看下载、上传、延迟与抖动。示例中浏览器显示下载约 **18.78 Gbps**、上传约 **9.07 Gbps**。

<a href="docs/openspeedtest-r-browser-test.png"><img src="docs/openspeedtest-r-browser-test.png" alt="OpenSpeedTest 浏览器测速界面，展示下载、上传、延迟和抖动" width="880"></a>

### 服务端终端回显

启动时显示网络接口与监听端口，收到测速上报后直接在终端展示结果，便于调试与核对。

<a href="docs/openspeedtest-r-server.png"><img src="docs/openspeedtest-r-server.png" alt="openspeedtest-r 服务端启动信息与测速结果回显" width="640"></a>

### 配套终端客户端

`openspeedtest-r-client` 直接在终端发起测速，并将结果回传服务端。示例中客户端显示下载约 **28.31 Gbps**、上传约 **16.32 Gbps**，适合展示脱离浏览器后的高吞吐测试方式。

<a href="docs/openspeedtest-r-client-test.png"><img src="docs/openspeedtest-r-client-test.png" alt="openspeedtest-r-client 与服务端并排显示测速结果" width="960"></a>

以上截图由维护者提供，测试目标为 `localhost` / `127.0.0.1`，属于本机回环测试，展示程序运行效果，不代表物理网卡或外部链路吞吐。两组截图也不构成相同条件下的性能对照。客户端为配套独立程序，不包含在本仓库的服务端构建中。

## 快速体验

### 方式一：Docker（推荐，开箱即用）

使用 GHCR 上预构建的镜像，支持 `amd64` 与 `arm64`：

```sh
docker run -d --name openspeedtest-r -p 3000:3000 \
  ghcr.io/onion83/openspeedtest-r:latest
```

浏览器打开 `http://服务器IP:3000/` 开始测速。切换经典界面可在镜像名后追加参数：

```sh
docker run -d --name openspeedtest-r -p 3000:3000 \
  ghcr.io/onion83/openspeedtest-r:latest --webui openspeedtest
```

停止并删除：`docker rm -f openspeedtest-r`。镜像基于 `scratch`，只含一个静态链接的可执行文件，无 shell、无额外依赖。

### 方式二：二进制（自己的机器上直接运行）

从 [Releases](https://github.com/onion83/openspeedtest-r/releases) 下载对应平台的压缩包，解压后运行：

```sh
# Linux / macOS（amd64 示例，按实际平台选择包名）
tar xzf openspeedtest-r-v*-linux-amd64.tar.gz
./openspeedtest-r

# Windows（PowerShell，通配符需先解析出具体文件名）
$zip = Get-ChildItem openspeedtest-r-v*-windows-amd64.zip | Select-Object -First 1
Expand-Archive $zip.FullName -DestinationPath ./ost-r -Force
.\ost-r\openspeedtest-r.exe
```

也可从源码构建（需 Rust 2024 edition 工具链）：

```sh
cargo build --release
./target/release/openspeedtest-r
```

### 访问与通用说明

- 本机访问 `http://127.0.0.1:3000/`；局域网访问 `http://服务器IP:3000/`；IPv6 地址需加方括号，如 `http://[::1]:3000/`。
- 端口被占用时程序会自动尝试 3000–3009，以启动日志中实际绑定的端口为准。
- 服务监听所有网络接口（IPv4/IPv6 双栈）；Windows 上已显式关闭 `IPV6_V6ONLY`，局域网 IPv4 接口可正常访问。
- 默认界面为 `arena`（游戏化风格）；追加 `--webui openspeedtest` 可切换到经典界面。
- 程序统计在进程内保存，重启即清零。

### 性能区别

部署形态与操作系统都会影响测速结果，选择时请参考：

- **二进制 vs Docker**：本机直接运行二进制少一层容器网络转发，通常延迟略低、吞吐略高；Docker 使用默认 bridge 网络时经 NAT 转发，会有额外开销。追求极限性能时可以给容器使用 `--network host`（仅 Linux），绕过 NAT。本项目镜像是 `scratch` + 静态二进制，容器自身开销很小，差异主要来自网络模式。
- **Linux vs Windows**：服务端使用 Tokio，在 Linux 上基于 epoll、在 Windows 上基于 IOCP。高并发、低延迟的 socket 负载下 Linux 通常有一定优势，这是平台 I/O 模型的固有差异，并非程序 bug；Windows 版通过显式双栈绑定修复了局域网访问问题，但吞吐差距仍可能存在。Windows 防火墙也可能影响局域网入站连接，如遇连接失败请先检查入站规则。
- **测速结果的含义**：浏览器测速受前端并发连接数、客户端系统与网络路径共同影响；终端客户端 `openspeedtest-r-client` 可摆脱浏览器并发限制，更适合评估高带宽（如 100G）链路。本机回环（localhost）结果不代表物理网卡或外部链路吞吐。

更多部署细节、URL 参数与反向代理配置见 [使用指南](docs/usage.md)。

## 实现与测量边界

服务端使用 Tokio 8 工作线程运行 Axum，单次下载响应为 30 MiB；前端默认使用 6 路下载和 6 路上传请求，分别以 12 秒为基础测试时长。共享数据块和流式处理是代码层面的优化；上述维护者性能反馈尚未附可复现的对照基准，不作为所有平台的吞吐保证。

终端流量来自浏览器上报，且前端累计变量参与测速平滑处理，**不能作为网卡实际收发量或计费依据**。累计测试次数按 `/result` 请求计数，重启清零。页面中的 Ping 是 HTTP 请求延迟，不是 ICMP Ping。

当前提供 HTTP 服务，没有内置 TLS 或鉴权。通过反向代理使用时，需要关闭测速路径的压缩、缓存和响应缓冲，避免改变测量结果。其他边界见 [已知问题](docs/known-issues.md)。

## 文档

- [使用指南](docs/usage.md)：构建、运行、页面参数、接口和部署。
- [设计说明](docs/design.md)：架构图、数据流与优化实现。
- [更新历史](docs/history.md)：根据本地 Git 提交整理的功能演进。
- [验证记录](docs/verification.md)：本轮检查结果与尚未验证的范围。
- [已知问题](docs/known-issues.md)：统计口径、协议行为及发布前待确认项。

## 相关项目

[终端客户端 openspeedtest-r-client](https://github.com/onion83/openspeedtest-r-client)

## 致谢与许可

采用 [MIT License](LICENSE)，允许使用、修改、分发和商业使用，须保留版权与许可声明。

浏览器前端来自 OpenSpeedTest，保留其 [MIT 许可与版权声明](static/License.md)。

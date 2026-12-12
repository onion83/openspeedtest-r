// Linux 下用 jemalloc 替代系统分配器：多线程高频分配/释放
// （hyper 接收帧、Bytes 切分）时减少锁竞争与碎片。
#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

use std::collections::HashMap;
use axum::{
    body::Body,
    extract::Path,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use bytes::Bytes;
use futures::{StreamExt};
use rust_embed::RustEmbed;
use std::net::SocketAddr;
use socket2::{Domain, Protocol, Socket, Type};
use std::sync::LazyLock;
use axum::extract::{ConnectInfo, Query};
use axum::http::HeaderMap; // 🔥 新增
use std::sync::atomic::{AtomicU64, Ordering}; // 🔥 新增

static ZERO_BLOCK: LazyLock<Bytes> = LazyLock::new(|| Bytes::from_static(&[0u8; 1024 * 1024]));

// 🔥 全局计数器
static TEST_COUNT: AtomicU64 = AtomicU64::new(0);           // 累计测试次数
static TOTAL_SENT_BYTES: AtomicU64 = AtomicU64::new(0);     // 累计发送字节（下载给客户端）
static TOTAL_RECEIVED_BYTES: AtomicU64 = AtomicU64::new(0); // 累计接收字节（客户端上传）

#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

// --- Web UI 选择：static/ 下每个含 index.html 的子目录是一套 UI ---
static WEBUI: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn available_uis() -> Vec<String> {
    let mut uis: Vec<String> = Assets::iter()
        .filter_map(|p| p.strip_suffix("/index.html").map(|d| d.to_string()))
        .filter(|d| !d.contains('/'))
        .collect();
    uis.sort();
    uis
}

fn parse_webui() -> String {
    let mut ui = "arena".to_string(); // 默认 arena
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--webui" {
            match args.next() {
                Some(v) => ui = v,
                None => {
                    eprintln!("❌ --webui 需要一个参数，可用 UI: {}", available_uis().join(", "));
                    std::process::exit(2);
                }
            }
        } else if let Some(v) = arg.strip_prefix("--webui=") {
            ui = v.to_string();
        } else if arg == "-h" || arg == "--help" {
            println!("用法: openspeedtest-r [--webui <名称>]");
            println!("  --webui <名称>  选择 Web UI（默认 arena），可用: {}", available_uis().join(", "));
            std::process::exit(0);
        } else {
            eprintln!("❌ 未知参数: {}（--help 查看用法）", arg);
            std::process::exit(2);
        }
    }
    if !available_uis().contains(&ui) {
        eprintln!("❌ 未知 Web UI: {}，可用: {}", ui, available_uis().join(", "));
        std::process::exit(2);
    }
    ui
}

// --- 静态文件处理：按所选 UI 目录为根 ---
async fn static_handler(Path(path): Path<String>) -> impl IntoResponse {
    let ui = WEBUI.get().map(|s| s.as_str()).unwrap_or("arena");
    let rel = if path.is_empty() { "index.html" } else { path.as_str() };
    let path = format!("{}/{}", ui, rel);
    let path = path.as_str();

    if let Some(file) = Assets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        (
            [(axum::http::header::CONTENT_TYPE, mime.to_string())],
            file.data.into_owned(),
        )
    } else {
        (
            [(axum::http::header::CONTENT_TYPE, "text/plain".to_string())],
            b"404 Not Found".to_vec(),
        )
    }
}
// --- /download: 流式随机数据输出 ---
async fn download_handler() -> impl IntoResponse {
    const TOTAL_SIZE: usize = 256 * 1024 * 1024; // 256 MB：减少重连碎片，客户端主动断开
    const CHUNK_SIZE: usize = 1024 * 1024; // 1 MB per chunk
    const NUM_CHUNKS: usize = TOTAL_SIZE / CHUNK_SIZE;

    let stream = futures::stream::repeat_with(|| Ok::<_, std::io::Error>(ZERO_BLOCK.clone()))
        .take(NUM_CHUNKS);
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/octet-stream"),
        ],
        Body::from_stream(stream),
    )
}

fn print_network_interfaces() {
    use std::collections::HashMap;
    use std::net::IpAddr;

    println!("\n📡 网络接口信息：\n");

    match if_addrs::get_if_addrs() {
        Ok(interfaces) => {
            // 按接口名称分组
            let mut interface_map: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();

            for iface in interfaces {
                let entry = interface_map.entry(iface.name.clone()).or_insert((None, None));

                match iface.ip() {
                    IpAddr::V4(ipv4) => {
                        entry.0 = Some(ipv4.to_string());
                    }
                    IpAddr::V6(ipv6) => {
                        // 过滤掉链路本地地址（以 fe80 开头）
                        let ipv6_str = ipv6.to_string();
                        if !ipv6_str.starts_with("fe80:") || entry.1.is_none() {
                            entry.1 = Some(ipv6_str);
                        }
                    }
                }
            }

            // 排序并打印
            let mut sorted_interfaces: Vec<_> = interface_map.into_iter().collect();
            sorted_interfaces.sort_by(|a, b| a.0.cmp(&b.0));

            for (name, (ipv4, ipv6)) in sorted_interfaces {
                let ipv4_str = ipv4.unwrap_or_else(|| "-".to_string());
                let ipv6_str = ipv6.unwrap_or_else(|| "-".to_string());
                println!("  {}: {}  {}", name, ipv4_str, ipv6_str);
            }
        }
        Err(e) => {
            eprintln!("❌ 获取网络接口失败: {}", e);
        }
    }
    println!();
}
// --- /upload: 空字节响应，POST ---
async fn upload_handler(body: Body) -> impl IntoResponse {
    // 收完 body 再响应。原实现 spawn 后台 drain + 立即响应：
    // 客户端收到响应即计数/发下一请求，body 还在路上，测量失真；
    // 且每请求多一个 spawn 任务。排查数据见 docs/perf-upload.md。
    let _ = body.into_data_stream()
        .for_each(|_chunk| async {})
        .await;

    (
        [(axum::http::header::CONTENT_TYPE, "text/plain")],
        Vec::<u8>::new(),
    )
}
// 🔥 新增: User-Agent 解析函数
fn parse_user_agent(ua: &str) -> String {
    let ua_lower = ua.to_lowercase();

    // 检测 Edge (必须在 Chrome 之前检测,因为 Edge 也包含 Chrome 标识)
    if ua_lower.contains("edg/") || ua_lower.contains("edge/") {
        if let Some(version) = extract_version(&ua, &["Edg/", "Edge/"]) {
            return format!("Edge / {}", version);
        }
        return "Edge / Unknown".to_string();
    }

    // 检测 Chrome (必须在 Safari 之前检测)
    if ua_lower.contains("chrome/") && !ua_lower.contains("edg") {
        if let Some(version) = extract_version(&ua, &["Chrome/"]) {
            return format!("Chrome / {}", version);
        }
        return "Chrome / Unknown".to_string();
    }

    // 检测 Firefox
    if ua_lower.contains("firefox/") {
        if let Some(version) = extract_version(&ua, &["Firefox/"]) {
            return format!("Firefox / {}", version);
        }
        return "Firefox / Unknown".to_string();
    }

    // 检测 Safari (必须在最后,因为很多浏览器都包含 Safari 标识)
    if ua_lower.contains("safari/") && !ua_lower.contains("chrome") && !ua_lower.contains("edg") {
        if let Some(version) = extract_version(&ua, &["Version/"]) {
            return format!("Safari / {}", version);
        }
        return "Safari / Unknown".to_string();
    }

    // 检测 Opera
    if ua_lower.contains("opr/") || ua_lower.contains("opera/") {
        if let Some(version) = extract_version(&ua, &["OPR/", "Opera/"]) {
            return format!("Opera / {}", version);
        }
        return "Opera / Unknown".to_string();
    }

    // 检测其他浏览器
    if ua_lower.contains("vivaldi/") {
        if let Some(version) = extract_version(&ua, &["Vivaldi/"]) {
            return format!("Vivaldi / {}", version);
        }
        return "Vivaldi / Unknown".to_string();
    }

    if ua_lower.contains("brave/") {
        return "Brave / Unknown".to_string();
    }

    // 未知浏览器
    //"Unknown / -".to_string()
    ua.to_string()
}

// 🔥 新增: 提取版本号
fn extract_version(ua: &str, patterns: &[&str]) -> Option<String> {
    for pattern in patterns {
        if let Some(pos) = ua.find(pattern) {
            let version_start = pos + pattern.len();
            let version_str = &ua[version_start..];

            // 提取版本号 (直到遇到空格或特殊字符)
            let version: String = version_str
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();

            if !version.is_empty() {
                // 只保留主版本号和次版本号 (例如: 114.23)
                let parts: Vec<&str> = version.split('.').collect();
                if parts.len() >= 2 {
                    return Some(format!("{}.{}", parts[0], parts[1]));
                } else if parts.len() == 1 {
                    return Some(parts[0].to_string());
                }
            }
        }
    }
    None
}

// --- /result: 接收测速结果 ---

// --- /result: 接收测速结果 ---
async fn result_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let ping = params.get("ping").map(|s| s.as_str()).unwrap_or("-");
    let upload = params.get("upload").map(|s| s.as_str()).unwrap_or("-");
    let download = params.get("download").map(|s| s.as_str()).unwrap_or("-");

    // 🔥 从查询参数获取传输字节数（客户端上报）
    let download_bytes = params.get("downloadBytes")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let upload_bytes = params.get("uploadBytes")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    // 🔥 转换为 GB
    let download_gb = download_bytes as f64 / 1_073_741_824.0;
    let upload_gb = upload_bytes as f64 / 1_073_741_824.0;

    // 🔥 累加全局计数器（原子操作，无锁高性能）
    TEST_COUNT.fetch_add(1, Ordering::Relaxed);
    TOTAL_SENT_BYTES.fetch_add(download_bytes, Ordering::Relaxed);
    TOTAL_RECEIVED_BYTES.fetch_add(upload_bytes, Ordering::Relaxed);

    // 🔥 读取当前统计数据
    let total_tests = TEST_COUNT.load(Ordering::Relaxed);
    let total_sent_gb = TOTAL_SENT_BYTES.load(Ordering::Relaxed) as f64 / 1_073_741_824.0;
    let total_received_gb = TOTAL_RECEIVED_BYTES.load(Ordering::Relaxed) as f64 / 1_073_741_824.0;

    // 转换 IPv4-mapped IPv6 地址为 IPv4 格式
    let client_ip = match addr.ip() {
        std::net::IpAddr::V6(ipv6) => {
            if let Some(ipv4) = ipv6.to_ipv4_mapped() {
                format!("{}:{}", ipv4, addr.port())
            } else {
                addr.to_string()
            }
        }
        std::net::IpAddr::V4(_) => addr.to_string(),
    };

    // 从 HTTP headers 获取 User-Agent
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("Unknown");

    // 解析浏览器类型和版本
    let client_type = parse_user_agent(user_agent);

    // 获取当前服务器时间
    let now = chrono::Local::now();
    let server_time = now.format("%Y-%m-%d %H:%M:%S").to_string();

    // 动态计算每行的内容
    let line0 = format!("服务器时间: {}", server_time);
    let line1 = format!("客户端类型: {}", client_type);
    let line2 = format!("IP 地址:   {}", client_ip);
    let line3 = format!("Ping:      {} ms", ping);
    let line4 = format!("下载速度:   {} Mbps", download);
    let line5 = format!("上传速度:   {} Mbps", upload);
    let line6 = format!("本次发送:   {:.3} GB", download_gb);
    let line7 = format!("本次接收:   {:.3} GB", upload_gb);
    let line8 = format!("累计测试:   {} 次", total_tests);
    let line9 = format!("累计发送:   {:.2} GB", total_sent_gb);
    let line10 = format!("累计接收:   {:.2} GB", total_received_gb);

    // 计算最长行的字符宽度（考虑中文字符占2个宽度）
    let lines = [&line0, &line1, &line2, &line3, &line4, &line5, &line6, &line7, &line8, &line9, &line10];
    let max_width = lines.iter().map(|line| {
        line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>()
    }).max().unwrap_or(40).max(20); // 最小宽度20

    // 生成动态宽度的边框
    let top_border = format!("╔{}╗", "═".repeat(max_width + 2));
    let mid_border = format!("╠{}╣", "═".repeat(max_width + 2));
    let bottom_border = format!("╚{}╝", "═".repeat(max_width + 2));

    // 辅助函数：计算字符串显示宽度
    let display_width = |s: &str| -> usize {
        s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
    };

    // 辅助函数：格式化行（居中标题或左对齐内容）
    let format_line = |content: &str, center: bool| -> String {
        let content_width = display_width(content);
        let padding = max_width.saturating_sub(content_width);

        if center {
            let left_pad = padding / 2;
            let right_pad = padding - left_pad;
            format!("║ {}{}{} ║", " ".repeat(left_pad), content, " ".repeat(right_pad))
        } else {
            format!("║ {}{} ║", content, " ".repeat(padding))
        }
    };

    // 美化输出（动态宽度）
    println!("{}", top_border);
    println!("{}", format_line("📊 测速结果", true));
    println!("{}", mid_border);
    println!("{}", format_line(&line0, false));
    println!("{}", format_line(&line1, false));
    println!("{}", format_line(&line2, false));
    println!("{}", format_line(&line3, false));
    println!("{}", format_line(&line4, false));
    println!("{}", format_line(&line5, false));
    println!("{}", mid_border);
    println!("{}", format_line(&line8, false));
    println!("{}", format_line(&line6, false));
    println!("{}", format_line(&line7, false));
    println!("{}", format_line(&line9, false));
    println!("{}", format_line(&line10, false));
    println!("{}", bottom_border);
    println!();

    (
        [(axum::http::header::CONTENT_TYPE, "text/plain")],
        "OK",
    )
}

fn print_banner() {
    println!(r#"
     ███████╗██████╗ ███████╗███████╗██████╗ ████████╗███████╗███████╗████████╗    ██████╗
     ██╔════╝██╔══██╗██╔════╝██╔════╝██╔══██╗╚══██╔══╝██╔════╝██╔════╝╚══██╔══╝    ██╔══██╗
     ███████╗██████╔╝█████╗  █████╗  ██║  ██║   ██║   █████╗  ███████╗   ██║       ██████╔╝
     ╚════██║██╔═══╝ ██╔══╝  ██╔══╝  ██║  ██║   ██║   ██╔══╝  ╚════██║   ██║       ██╔══██╗
     ███████║██║     ███████╗███████╗██████╔╝   ██║   ███████╗███████║   ██║       ██║  ██║
     ╚══════╝╚═╝     ╚══════╝╚══════╝╚═════╝    ╚═╝   ╚══════╝╚══════╝   ╚═╝       ╚═╝  ╚═╝
     ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
      🚀 Blazing-Fast Network Speed Test Server | Powered by Rust + Axum 🦀

     ⚡ Zero-Cost Abstractions - Native C/C++ level performance
     🔒 Memory Safety Guaranteed - No GC, No data races, No null pointers
     🌐 Dual-Stack Ready - Full IPv4/IPv6 support with intelligent routing
     📊 Real-Time Analytics - Live test reports & precise traffic statistics
     🔧 Smart Port Fallback - Auto port detection (3000-3009), zero-config deploy
     ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
    "#);
}

// Windows 上 IPv6 socket 默认 IPV6_V6ONLY=1，仅绑定 [::] 会导致
// 所有 IPv4 接口（含局域网地址）无法访问；显式关闭 V6ONLY 启用双栈。
fn bind_dual_stack(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_only_v6(false)?;
    let addr: SocketAddr = format!("[::]:{}", port).parse().unwrap();
    socket.bind(&addr.into())?;
    socket.listen(1024)?;
    let std_listener: std::net::TcpListener = socket.into();
    std_listener.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(std_listener)
}

// 优先双栈；IPv6 不可用时回退到 IPv4 通配地址，保证各网络接口可访问。
async fn bind_listener(port: u16) -> std::io::Result<(tokio::net::TcpListener, SocketAddr)> {
    let v6_addr: SocketAddr = format!("[::]:{}", port).parse().unwrap();
    match bind_dual_stack(port) {
        Ok(listener) => Ok((listener, v6_addr)),
        Err(_) => {
            let v4_addr: SocketAddr = format!("0.0.0.0:{}", port).parse().unwrap();
            let listener = tokio::net::TcpListener::bind(v4_addr).await?;
            Ok((listener, v4_addr))
        }
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() {
    let ui = parse_webui();
    let _ = WEBUI.set(ui.clone());
    print_banner();
    println!("🎨 Web UI: {}（--webui 切换，可用: {}）", ui, available_uis().join(", "));
    print_network_interfaces();

    // 端口回退功能：从 3000 到 3009
    const START_PORT: u16 = 3000;
    const END_PORT: u16 = 3009;

    let mut listener = None;
    let mut bound_addr = None;

    for port in START_PORT..=END_PORT {
        print!("🔍 尝试绑定端口 {} ... ", port);

        match bind_listener(port).await {
            Ok((l, addr)) => {
                println!("✅ 成功");
                listener = Some(l);
                bound_addr = Some(addr);
                break;
            }
            Err(e) => {
                println!("❌ 失败 ({})", e);
            }
        }
    }

    let listener = match listener {
        Some(l) => l,
        None => {
            eprintln!("\n❌ 错误：端口 {}-{} 全部被占用，无法启动服务器", START_PORT, END_PORT);
            std::process::exit(1);
        }
    };

    let app = Router::new()
        .route(
            "/",
            get(|| async { static_handler(Path("".to_string())).await }),
        )
        .route("/downloading", get(download_handler))
        .route("/upload", post(upload_handler))
        .route("/upload", get(upload_handler))
        .route("/result", get(result_handler))
        .route("/{*path}", get(static_handler));

    let app = app.into_make_service_with_connect_info::<SocketAddr>();

    let addr = bound_addr.unwrap();
    println!("\n✅ 服务启动成功（监听所有网络接口）：http://localhost:{}/", addr.port());

    axum::serve(listener, app)
        .await
        .unwrap();
}

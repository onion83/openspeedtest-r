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
use std::sync::LazyLock;
use axum::extract::{ConnectInfo, Query};
use axum::http::HeaderMap; // 🔥 新增

static ZERO_BLOCK: LazyLock<Bytes> = LazyLock::new(|| Bytes::from_static(&[0u8; 128 * 1024]));

#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

// --- 静态文件处理 ---
async fn static_handler(Path(path): Path<String>) -> impl IntoResponse {
    let path = if path.is_empty() {
        "index.html"
    } else {
        path.as_str()
    };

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
    const TOTAL_SIZE: usize = 30 * 1024 * 1024; // 30 MB
    const CHUNK_SIZE: usize = 128 * 1024; // 128 KB per chunk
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
   tokio::task::spawn(async move {
        let _ = body.into_data_stream()
            .ready_chunks(6)
            .for_each(|_chunks| async {})
            .await;
    });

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
    "Unknown / -".to_string()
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
async fn result_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,  // 🔥 新增: 获取 HTTP headers
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let ping = params.get("ping").map(|s| s.as_str()).unwrap_or("-");
    let upload = params.get("upload").map(|s| s.as_str()).unwrap_or("-");
    let download = params.get("download").map(|s| s.as_str()).unwrap_or("-");
    // 转换 IPv4-mapped IPv6 地址为 IPv4 格式
    let client_ip = match addr.ip() {
        std::net::IpAddr::V6(ipv6) => {
            // 检查是否是 IPv4-mapped IPv6 地址 (::ffff:x.x.x.x)
            if let Some(ipv4) = ipv6.to_ipv4_mapped() {
                format!("{}:{}", ipv4, addr.port())
            } else {
                addr.to_string()
            }
        }
        std::net::IpAddr::V4(_) => addr.to_string(),
    };
    // 🔥 从 HTTP headers 获取 User-Agent
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("Unknown");

    // 🔥 解析浏览器类型和版本
    let client_type = parse_user_agent(user_agent);

    // 🔥 美化输出
    println!("╔═════════════════════════════════════════════════╗");
    println!("║              📊 测速结果                        ║");
    println!("╠═════════════════════════════════════════════════╣");
    println!("║ 客户端类型: {:<35} ║", client_type);
    println!("║ IP 地址:   {:<35} ║", client_ip);
    println!("║ Ping:      {:>7} ms                          ║", ping);
    println!("║ 下载速度:   {:>7} Mbps                        ║", download);
    println!("║ 上传速度:   {:>7} Mbps                        ║", upload);
    println!("╚═════════════════════════════════════════════════╝");
    println!();

    (
        [(axum::http::header::CONTENT_TYPE, "text/plain")],
        "OK",
    )
}

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() {

    print_network_interfaces();

    // 端口回退功能：从 3000 到 3009
    const START_PORT: u16 = 3000;
    const END_PORT: u16 = 3009;

    let mut listener = None;
    let mut bound_addr = None;

    for port in START_PORT..=END_PORT {
        let addr: SocketAddr = format!("[::]:{}", port).parse().unwrap();
        print!("🔍 尝试绑定端口 {} ... ", port);

        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => {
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
    println!("\n✅ 服务启动成功（IPv4+IPv6）：http://{}/", addr);

    axum::serve(listener, app)
        .await
        .unwrap();
}

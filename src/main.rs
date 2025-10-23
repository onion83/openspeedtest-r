use axum::{
    body::Body,
    extract::Path,
    response::IntoResponse,
    routing::{get, post},
    Router
};
use futures::{stream};
use rust_embed::RustEmbed;
use std::{net::SocketAddr};
//use tokio_stream::StreamExt;

#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

// --- 静态文件处理 ---
async fn static_handler(Path(path): Path<String>) -> impl IntoResponse {
    let path = if path.is_empty() { "index.html" } else { path.as_str() };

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
    const ZERO_BLOCK: [u8; CHUNK_SIZE] = [0u8; CHUNK_SIZE];

    let num_chunks = TOTAL_SIZE / CHUNK_SIZE;

    // 直接重复引用相同块，不重新分配内存
    let stream = futures::StreamExt::map(stream::iter(0..num_chunks), |_| Ok::<_, std::io::Error>(ZERO_BLOCK.to_vec()));

    let body = Body::from_stream(stream);
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/octet-stream"),
        ],
        body,
    )
}

// --- /upload: 空字节响应，POST ---
async fn upload_handler(body: Body) -> impl IntoResponse {
    // 手动读取并丢弃所有内容
    let _bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap_or_default();
    ([(axum::http::header::CONTENT_TYPE, "text/plain")], Vec::<u8>::new())
}

// --- HEAD 请求处理 ---
/*async fn head_handler() -> impl IntoResponse {
    axum::http::StatusCode::OK
}*/

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() {

    let app = Router::new()
        .route("/downloading", get(download_handler))
        .route("/upload", post(upload_handler))
        .route("/upload", get(upload_handler))
        .route("/{*wildcard}", get(static_handler));

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));

    println!("✅ 服务器启动：http://{}/", addr);

    axum::serve(tokio::net::TcpListener::bind(addr).await.unwrap(), app)
        .await
        .unwrap();
}
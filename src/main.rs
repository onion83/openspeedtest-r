extern crate alloc;

use alloc::string::ToString;
use axum::{
    body::Body,
    extract::Path,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use bytes::Bytes;
use futures::{stream, StreamExt};
use rust_embed::RustEmbed;
use std::net::SocketAddr;
use std::sync::LazyLock;

//use tokio_stream::StreamExt;
// 使用 Bytes 实现零拷贝共享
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
    // 为空则返回 index.html
    //println!("path: {}", path);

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

    let num_chunks = TOTAL_SIZE / CHUNK_SIZE;

    // clone() 只增加引用计数，不复制数据
    /*let stream = futures::StreamExt::map(stream::iter(0..num_chunks), |_| {
        Ok::<_, std::io::Error>(ZERO_BLOCK.clone())
    });*/
    // 使用 iter + map，避免 Result 需要 Clone
    let stream = stream::iter(0..num_chunks).map(|_| {
        Ok::<_, std::io::Error>(ZERO_BLOCK.clone())
    });

    let body = Body::from_stream(stream);
    (
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        body,
    )
}

// --- /upload: 空字节响应，POST ---
async fn upload_handler(body: Body) -> impl IntoResponse {

    // 在后台任务中处理 body，立即返回
    /*tokio::spawn(async move {
        let mut body = body;
        while let Some(_chunk) = body.frame().move.await {
            // 丢弃每个 frame，不存储
        }
    });/

     */
  /*  tokio::spawn(async move {
        // 使用 for_each 流式丢弃所有数据
        body.into_data_stream()
            .for_each(|_| async {})
            .await;
    });*/

   tokio::task::spawn(async move {
        // ready_chunks 会批量收集多个 chunk，减少 poll 开销
        let _ = body.into_data_stream()
            .ready_chunks(6)  // 一次处理最多 6 个 chunk
            .for_each(|_chunks| async {})  // 批量丢弃
            .await;
    });

  /*

    // 批量处理，减少 poll 次数
    let mut stream = body.into_data_stream();
    loop {
        match stream.next().await {
            Some(Ok(_)) => continue,  // 快速丢弃
            Some(Err(_)) => break,    // 错误时停止
            None => break,            // 流结束
        }
    }*/

    (
        [(axum::http::header::CONTENT_TYPE, "text/plain")],
        Vec::<u8>::new(),
    )
}

// --- HEAD 请求处理 ---
/*async fn head_handler() -> impl IntoResponse {
    axum::http::StatusCode::OK
}*/

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() {
    let app = Router::new()
        .route(
            "/",
            get(|| async { static_handler(Path("".to_string())).await }),
        )
        .route("/downloading", get(download_handler))
        .route("/upload", post(upload_handler))
        .route("/upload", get(upload_handler))
        .route("/{*path}", get(static_handler));

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));

    println!("✅ 服务器启动：http://{}/", addr);

    axum::serve(tokio::net::TcpListener::bind(addr).await.unwrap(), app)
        .await
        .unwrap();
}

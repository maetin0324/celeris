//! 偽の Discord webhook: `POST /hook` に 204 を返し、受けた本文を残す。
//!
//! `#[path]` で読む。この module の親（読む側の module）に `fake_http`（`tests/support/http_async.rs`）が要る。
//! 読み手: `cos_delivery_suite`（`cos_chat_triage_scenarios`）・`root_done_summary.rs`・`credential_wait_notify.rs`・
//! celeris の unit 試験 `daemon::classify_tick::e2e`。

use std::sync::{Arc, Mutex};

use tokio::io::AsyncWriteExt;

use super::fake_http;

pub struct Hook {
    pub url: String,
    /// 受けた request の本文（受けた順）。応答を返す前に積むので、POST が返れば読める。
    pub bodies: Arc<Mutex<Vec<String>>>,
}

/// loopback の空き port で受け始め、その URL を持つ [`Hook`] を返す。
pub async fn hook() -> Hook {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}/hook", listener.local_addr().expect("addr"));
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = bodies.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let Some(raw) =
                    fake_http::read(&mut stream, |r| fake_http::matches(r, "POST", "/hook")).await
                else {
                    return;
                };
                let body = raw.split_once("\r\n\r\n").unwrap().1.to_owned();
                kept.lock().expect("bodies").push(body);
                let _ = stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                    .await;
            });
        }
    });
    Hook { url, bodies }
}

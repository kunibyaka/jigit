//! Loopback tests for GitHub release checks and AppImage self-update.

use jigit::updater::{UpdateInfo, check_for_update, expected_sha256, install_update};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_http_request(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

async fn serve(handler: impl Fn(String) -> Vec<u8> + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let request = read_http_request(&mut stream).await;
                let response = handler(request);
                let _ = stream.write_all(&response).await;
            });
        }
    });
    format!("http://{addr}")
}

fn response_bytes(content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

fn json_response(body: &str) -> Vec<u8> {
    response_bytes("application/json", body.as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("jigit-updater-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn checks_release_and_installs_verified_appimage() {
    let new_bytes = b"new-appimage-binary-contents".to_vec();
    let checksums = Arc::new(Mutex::new(String::new()));
    let base_slot: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let checksums_handler = Arc::clone(&checksums);
    let base_handler = Arc::clone(&base_slot);
    let bytes_handler = new_bytes.clone();
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default();
        let base = base_handler.lock().unwrap().clone();
        match target {
            "/releases/latest" => {
                json_response(&format!(
                    r#"{{
                        "tag_name":"v0.2.0",
                        "html_url":"{base}/releases/v0.2.0",
                        "body":"Bug fixes and features.",
                        "assets":[
                            {{"name":"Jigit-0.2.0-x86_64.AppImage","browser_download_url":"{base}/download/Jigit-0.2.0-x86_64.AppImage","size":{}}},
                            {{"name":"SHA256SUMS","browser_download_url":"{base}/download/SHA256SUMS","size":100}}
                        ]
                    }}"#,
                    bytes_handler.len()
                ))
            }
            "/download/SHA256SUMS" => {
                response_bytes("text/plain", checksums_handler.lock().unwrap().as_bytes())
            }
            "/download/Jigit-0.2.0-x86_64.AppImage" => {
                response_bytes("application/octet-stream", &bytes_handler)
            }
            _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        }
    })
    .await;
    *base_slot.lock().unwrap() = base.clone();
    *checksums.lock().unwrap() =
        format!("{}  Jigit-0.2.0-x86_64.AppImage\n", sha256_hex(&new_bytes));

    let dir = temp_dir("check");
    let appimage = dir.join("Jigit-0.1.0-x86_64.AppImage");
    std::fs::write(&appimage, b"old-appimage").unwrap();

    let http = reqwest::Client::new();
    let info = check_for_update(
        &http,
        &format!("{base}/releases/latest"),
        "0.1.0",
        Some(appimage.clone()),
    )
    .await
    .unwrap();
    assert!(info.available);
    assert_eq!(info.latest_version, "0.2.0");
    assert_eq!(
        info.asset.as_ref().map(|asset| asset.name.as_str()),
        Some("Jigit-0.2.0-x86_64.AppImage")
    );
    assert!(info.checksum_url.is_some());
    assert!(info.can_self_update);
    assert_eq!(info.notes, "Bug fixes and features.");

    let up_to_date = check_for_update(
        &http,
        &format!("{base}/releases/latest"),
        "0.2.0",
        Some(appimage.clone()),
    )
    .await
    .unwrap();
    assert!(!up_to_date.available);
    assert!(!up_to_date.can_self_update);

    let installed = install_update(&http, &info).await.unwrap();
    assert_eq!(installed.version, "0.2.0");
    assert_eq!(std::fs::read(&appimage).unwrap(), new_bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&appimage).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".update-"))
        .collect();
    assert!(leftovers.is_empty());

    // A tampered checksum must leave the existing AppImage untouched.
    *checksums.lock().unwrap() = format!("{}  Jigit-0.2.0-x86_64.AppImage\n", "0".repeat(64));
    let old_content = b"keep-this-appimage".to_vec();
    std::fs::write(&appimage, &old_content).unwrap();
    let mut tampered_info: UpdateInfo = info.clone();
    tampered_info.can_self_update = true;
    assert!(install_update(&http, &tampered_info).await.is_err());
    assert_eq!(std::fs::read(&appimage).unwrap(), old_content);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checksum_parser_prefers_matching_asset_name() {
    let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  other.AppImage\n";
    assert_eq!(expected_sha256(text, "Jigit.AppImage"), None);
    let single = format!("{}  Jigit.AppImage\n", "b".repeat(64));
    assert_eq!(
        expected_sha256(&single, "Jigit.AppImage").as_deref(),
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );
}

//! Checks that avatar image bytes are fetched through the worker thread.

use base64::Engine as _;
use jigit::forge::ForgeRegistry;
use jigit::worker::{Command, Event, Worker};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn worker_fetches_avatar_bytes() {
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
        .unwrap();
    image::load_from_memory(&png).expect("fixture must be a valid PNG");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let served = png.clone();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 2048];
        let _ = stream.read(&mut buf).await;
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            served.len()
        );
        let _ = stream.write_all(header.as_bytes()).await;
        let _ = stream.write_all(&served).await;
    });

    let worker = Worker::spawn(ForgeRegistry::with_defaults());
    worker.send(Command::LoadAvatar {
        url: format!("http://{addr}/avatar.png"),
        account: None,
    });
    let mut result = None;
    for _ in 0..150 {
        for event in worker.drain() {
            if let Event::AvatarLoaded {
                result: fetched, ..
            } = event
            {
                result = Some(fetched);
            }
        }
        if result.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let decoded = result
        .expect("worker should return avatar")
        .expect("image should decode in the worker");
    assert_eq!((decoded.width, decoded.height), (1, 1));
    assert_eq!(decoded.rgba.len(), 4);
    let expected = jigit::imaging::decode_image(&png).expect("fixture decodes");
    assert_eq!(decoded.rgba, expected.rgba);
}

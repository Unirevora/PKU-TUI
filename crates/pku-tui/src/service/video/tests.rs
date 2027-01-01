use super::*;
use crate::campus::api;
use std::io::{Read as _, Write as _};

fn transfer() -> Transfer<'static> {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    Transfer {
        cancel: &CANCEL,
        report: &|_, _, _, _| {},
    }
}

struct SegmentServer {
    base_url: String,
    requested: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    completed: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    max_active: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SegmentServer {
    fn new(responses: Vec<(&'static str, Vec<u8>, u64)>, expected_requests: usize) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let requested = Arc::new(Mutex::new(Vec::new()));
        let completed = Arc::new(Mutex::new(Vec::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));

        let handle = {
            let requested = requested.clone();
            let completed = completed.clone();
            let max_active = max_active.clone();
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                let mut workers = Vec::new();
                while workers.len() < expected_requests {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "timed out waiting for segment requests"
                    );
                    match listener.accept() {
                        Ok((mut socket, _)) => {
                            socket.set_nonblocking(false).unwrap();
                            let responses = responses.clone();
                            let requested = requested.clone();
                            let completed = completed.clone();
                            let active = active.clone();
                            let max_active = max_active.clone();
                            workers.push(std::thread::spawn(move || {
                                socket
                                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                                    .unwrap();
                                let mut request = Vec::new();
                                let mut buf = [0; 1024];
                                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                                    let n = socket.read(&mut buf).unwrap();
                                    assert!(n > 0, "client closed before sending headers");
                                    request.extend_from_slice(&buf[..n]);
                                }
                                let request = String::from_utf8(request).unwrap();
                                let path = request.split_whitespace().nth(1).unwrap().to_owned();
                                let (_, body, delay_ms) = responses
                                    .iter()
                                    .find(|(candidate, _, _)| *candidate == path)
                                    .unwrap();
                                requested.lock().unwrap().push(path.clone());

                                let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                                max_active.fetch_max(current, Ordering::SeqCst);
                                std::thread::sleep(std::time::Duration::from_millis(*delay_ms));
                                write!(
                                    socket,
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    body.len()
                                )
                                .unwrap();
                                socket.write_all(body).unwrap();
                                completed.lock().unwrap().push(path);
                                active.fetch_sub(1, Ordering::SeqCst);
                            }));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        Err(e) => panic!("accept segment request: {e}"),
                    }
                }
                for worker in workers {
                    worker.join().unwrap();
                }
            })
        };

        Self {
            base_url,
            requested,
            completed,
            max_active,
            handle: Some(handle),
        }
    }

    fn playlist_url(&self) -> String {
        format!("{}/playlist.m3u8", self.base_url)
    }

    fn finish(mut self) -> (Vec<String>, Vec<String>, usize) {
        self.handle.take().unwrap().join().unwrap();
        (
            self.requested.lock().unwrap().clone(),
            self.completed.lock().unwrap().clone(),
            self.max_active.load(std::sync::atomic::Ordering::SeqCst),
        )
    }
}

async fn test_video(server: &SegmentServer, playlist: String) -> CourseVideo {
    let client = api::Client::builder().build().await.unwrap();
    CourseVideo::new_for_test(client, server.playlist_url().parse().unwrap(), &playlist)
}

fn media_playlist(segments: &[&str]) -> String {
    let mut playlist = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:1\n");
    for segment in segments {
        playlist.push_str(&format!("#EXTINF:1,\n{segment}\n"));
    }
    playlist.push_str("#EXT-X-ENDLIST\n");
    playlist
}

async fn response(status: &str, advertised: usize, body: &[u8]) -> cyper::Response {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let status = status.to_owned();
    let body = body.to_vec();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = socket.read(&mut buf).unwrap();
            assert!(n > 0, "client closed before sending complete headers");
            request.extend_from_slice(&buf[..n]);
        }
        write!(
            socket,
            "HTTP/1.1 {status}\r\nContent-Length: {advertised}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        for chunk in body.chunks(4096) {
            socket.write_all(chunk).unwrap();
        }
    });
    let client = cyper::Client::builder().no_proxy().build().unwrap();
    let result = client
        .get(format!("http://{addr}/video.mp4"))
        .unwrap()
        .send()
        .await
        .unwrap();
    server.join().unwrap();
    result
}

#[compio::test]
async fn downloads_segments_in_parallel_and_preserves_playlist_order() {
    let responses = (0..4)
        .map(|i| {
            (
                match i {
                    0 => "/0.ts",
                    1 => "/1.ts",
                    2 => "/2.ts",
                    _ => "/3.ts",
                },
                format!("segment-{i}").into_bytes(),
                200,
            )
        })
        .collect();
    let server = SegmentServer::new(responses, 4);
    let video = test_video(&server, media_playlist(&["0.ts", "1.ts", "2.ts", "3.ts"])).await;
    let directory = tempfile::tempdir().unwrap();

    let paths = transfer()
        .download_segments(&video, directory.path(), 4)
        .await
        .unwrap();
    let (mut requested, mut completed, max_active) = server.finish();
    requested.sort();
    completed.sort();

    assert_eq!(requested, ["/0.ts", "/1.ts", "/2.ts", "/3.ts"]);
    assert_eq!(completed, requested);
    assert_eq!(max_active, 4);
    for (i, path) in paths.iter().enumerate() {
        assert_eq!(
            std::fs::read(path).unwrap(),
            format!("segment-{i}").as_bytes()
        );
    }

    let merged = directory.path().join("merged.ts");
    transfer()
        .merge_segments(&merged, &paths, false)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(merged).unwrap(),
        b"segment-0segment-1segment-2segment-3"
    );
}

#[compio::test]
async fn segment_download_obeys_concurrency_limit() {
    let responses = (0..6)
        .map(|i| {
            let path = match i {
                0 => "/0.ts",
                1 => "/1.ts",
                2 => "/2.ts",
                3 => "/3.ts",
                4 => "/4.ts",
                _ => "/5.ts",
            };
            (path, vec![i as u8], 50)
        })
        .collect();
    let server = SegmentServer::new(responses, 6);
    let video = test_video(
        &server,
        media_playlist(&["0.ts", "1.ts", "2.ts", "3.ts", "4.ts", "5.ts"]),
    )
    .await;
    let directory = tempfile::tempdir().unwrap();

    transfer()
        .download_segments(&video, directory.path(), 2)
        .await
        .unwrap();
    let (_, _, max_active) = server.finish();
    assert_eq!(max_active, 2);
}

#[compio::test]
async fn existing_segments_are_not_downloaded_again() {
    let server = SegmentServer::new(
        vec![
            ("/1.ts", b"remote-1".to_vec(), 20),
            ("/3.ts", b"remote-3".to_vec(), 0),
        ],
        2,
    );
    let video = test_video(&server, media_playlist(&["0.ts", "1.ts", "2.ts", "3.ts"])).await;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("0.ts"), b"existing-0").unwrap();
    std::fs::write(directory.path().join("2.ts"), b"existing-2").unwrap();

    let paths = transfer()
        .download_segments(&video, directory.path(), 4)
        .await
        .unwrap();
    let (mut requested, _, _) = server.finish();
    requested.sort();
    assert_eq!(requested, ["/1.ts", "/3.ts"]);
    assert_eq!(std::fs::read(&paths[0]).unwrap(), b"existing-0");
    assert_eq!(std::fs::read(&paths[1]).unwrap(), b"remote-1");
    assert_eq!(std::fs::read(&paths[2]).unwrap(), b"existing-2");
    assert_eq!(std::fs::read(&paths[3]).unwrap(), b"remote-3");
}

#[compio::test]
async fn parallel_download_uses_the_effective_key_for_each_segment() {
    use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};

    let keys = [[3_u8; 16], [4_u8; 16]];
    let ivs = [1_u128.to_be_bytes(), 2_u128.to_be_bytes()];
    let encrypt = |i: usize| {
        let key_index = i / 2;
        cbc::Encryptor::<aes::Aes128>::new(&keys[key_index].into(), &ivs[key_index].into())
            .encrypt_padded_vec_mut::<Pkcs7>(format!("plain-{i}").as_bytes())
    };
    let server = SegmentServer::new(
        vec![
            ("/key-0", keys[0].to_vec(), 0),
            ("/key-1", keys[1].to_vec(), 0),
            ("/0.ts", encrypt(0), 40),
            ("/1.ts", encrypt(1), 30),
            ("/2.ts", encrypt(2), 20),
            ("/3.ts", encrypt(3), 10),
        ],
        8,
    );
    let playlist = format!(
        "#EXTM3U\n\
         #EXT-X-TARGETDURATION:1\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"{0}/key-0\",IV=0x00000000000000000000000000000001\n\
         #EXTINF:1,\n0.ts\n\
         #EXTINF:1,\n1.ts\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"{0}/key-1\",IV=0x00000000000000000000000000000002\n\
         #EXTINF:1,\n2.ts\n\
         #EXTINF:1,\n3.ts\n\
         #EXT-X-ENDLIST\n",
        server.base_url
    );
    let video = test_video(&server, playlist).await;
    let directory = tempfile::tempdir().unwrap();

    let paths = transfer()
        .download_segments(&video, directory.path(), 4)
        .await
        .unwrap();
    let (requested, _, _) = server.finish();
    assert_eq!(requested.len(), 8);
    for (i, path) in paths.iter().enumerate() {
        assert_eq!(
            std::fs::read(path).unwrap(),
            format!("plain-{i}").as_bytes()
        );
    }
}

#[compio::test]
async fn publishes_complete_mp4_response() {
    let directory = tempfile::tempdir().unwrap();
    let dest = directory.path().join("video.mp4");
    let body = vec![42; 65536];
    let response = response("200 OK", body.len(), &body).await;
    transfer().download_mp4(response, &dest).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    assert!(!dest.with_extension("mp4.part").exists());
}

#[compio::test]
async fn truncated_response_removes_staging_and_preserves_existing_destination() {
    let directory = tempfile::tempdir().unwrap();
    let dest = directory.path().join("video.mp4");
    std::fs::write(&dest, b"existing video").unwrap();
    let response = response("200 OK", 1024, b"short body").await;
    assert!(transfer().download_mp4(response, &dest).await.is_err());
    assert_eq!(std::fs::read(&dest).unwrap(), b"existing video");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[compio::test]
async fn rejects_http_errors_without_publishing_video() {
    let directory = tempfile::tempdir().unwrap();
    let dest = directory.path().join("video.mp4");
    let response = response("404 Not Found", 0, b"").await;
    assert!(transfer().download_mp4(response, &dest).await.is_err());
    assert!(!dest.exists());
    assert!(!dest.with_extension("mp4.part").exists());
}

#[compio::test]
async fn rejects_empty_mp4_response() {
    let directory = tempfile::tempdir().unwrap();
    let dest = directory.path().join("video.mp4");
    let response = response("200 OK", 0, b"").await;
    assert!(transfer().download_mp4(response, &dest).await.is_err());
    assert!(!dest.exists());
}

#[compio::test]
#[ignore = "requires local ffmpeg"]
async fn publish_before_cleaning_replay() -> Result<()> {
    let ffmpeg = ffmpeg_path().context("FFmpeg 未安装")?;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = cache::video_dir(root, "abcd")?;
    std::fs::create_dir_all(&dir)?;
    let merged = dir.join("merged.ts");
    let dest = replay_path(root, "示例课", "第 1 讲");
    let bytes = root.join("with_cache_bytes-abc");
    std::fs::write(&bytes, b"raw")?;
    std::fs::write(&dest, b"previous")?;
    std::fs::write(&merged, b"incomplete")?;
    let cancel = AtomicBool::new(false);
    let transfer = Transfer {
        cancel: &cancel,
        report: &|_, _, _, _| {},
    };
    let paths = [merged.clone()];
    let run = || {
        transfer.finish_hls(
            Some(&ffmpeg),
            &dest,
            root.to_owned(),
            "abcd",
            Ok(HashSet::from(["with_cache_bytes-abc".to_string()])),
            &paths,
        )
    };
    assert!(run().await.is_err());
    assert!(merged.is_file() && bytes.is_file());
    assert_eq!(std::fs::read(&dest)?, b"previous");
    let generated = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=64x64:rate=25:duration=1",
            "-c:v",
            "mpeg2video",
            "-f",
            "mpegts",
        ])
        .arg(&merged)
        .status()?;
    assert!(generated.success());
    // Verify native TS publication with real packets. Reuse this file as
    // FFmpeg's input below to check that the published recording is readable.
    let ts_dir = cache::video_dir(root, "1234")?;
    std::fs::create_dir_all(&ts_dir)?;
    let ts_path = ts_dir.join("0.ts");
    std::fs::copy(&merged, &ts_path)?;
    transfer
        .finish_hls(
            None,
            &dest,
            root.to_owned(),
            "1234",
            Ok(HashSet::new()),
            &[ts_path],
        )
        .await?;
    assert!(!ts_dir.exists());
    std::fs::copy(dest.with_extension("ts"), &merged)?;
    cancel.store(true, Ordering::Relaxed);
    assert!(run().await.is_err());
    assert!(merged.is_file() && bytes.is_file());
    assert_eq!(std::fs::read(&dest)?, b"previous");
    cancel.store(false, Ordering::Relaxed);
    assert!(run().await?.contains("下载缓存已清理"));
    assert!(saved_video(&dest));
    assert_eq!(&std::fs::read(&dest)?[4..8], b"ftyp");
    assert!(!dir.exists() && !bytes.exists());
    Ok(())
}

#[test]
fn parses_hls_duration_without_fetching_media() {
    let raw = b"#EXTM3U\n#EXTINF:60.0,\na.ts\n#EXTINF:59.5,\nb.ts\n";
    assert_eq!(hls_duration(raw).as_deref(), Some("02:00"));
}

#[test]
fn formats_long_hls_duration_with_hours() {
    let raw = b"#EXTM3U\n#EXTINF:3601.2,\na.ts\n";
    assert_eq!(hls_duration(raw).as_deref(), Some("1:00:01"));
}

#[compio::test]
async fn ts_fallback_preserves_previous_recording_and_only_cleans_on_success() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = cache::video_dir(root, "abcd")?;
    std::fs::create_dir_all(&dir)?;
    let paths = [dir.join("0.ts"), dir.join("1.ts")];
    let dest = replay_path(root, "课程", "第一讲");
    let ts = dest.with_extension("ts");
    std::fs::write(&dest, b"previous mp4")?;
    std::fs::write(&ts, b"previous ts")?;
    let mut packet = [0_u8; 188];
    packet[0] = 0x47;
    std::fs::write(&paths[0], packet)?;
    std::fs::write(&paths[1], &packet[..187])?;
    let cancel = AtomicBool::new(false);
    let transfer = Transfer {
        cancel: &cancel,
        report: &|_, _, _, _| {},
    };
    let run = || {
        transfer.finish_hls(
            None,
            &dest,
            root.to_owned(),
            "abcd",
            Ok(HashSet::new()),
            &paths,
        )
    };
    assert!(run().await.is_err());
    assert!(paths[0].is_file() && paths[1].is_file());
    assert_eq!(std::fs::read(&ts)?, b"previous ts");
    packet[3] = 1;
    std::fs::write(&paths[1], packet)?;
    cancel.store(true, Ordering::Relaxed);
    assert!(run().await.is_err());
    assert!(dir.exists());
    assert_eq!(std::fs::read(&ts)?, b"previous ts");
    cancel.store(false, Ordering::Relaxed);
    assert!(run().await?.contains(".ts"));
    assert!(!dir.exists());
    assert_eq!(std::fs::read(&dest)?, b"previous mp4");
    let bytes = std::fs::read(&ts)?;
    assert_eq!(bytes.len(), 376);
    assert_eq!(bytes[3], 0);
    assert_eq!(&bytes[188..], &packet);
    Ok(())
}

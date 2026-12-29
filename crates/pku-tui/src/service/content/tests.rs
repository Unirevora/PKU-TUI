use super::*;
use crate::campus::api::Client;
use crate::data::DataSource;
use crate::domain::TaskKind;
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Local HTTP fixtures exercise the real client, task queue and file writer.
fn serve(responses: Vec<(&'static str, Vec<u8>)>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (headers, body) in responses {
            let (mut socket, _) = listener.accept().unwrap();
            for line in BufReader::new(&socket).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(socket, "HTTP/1.1 {headers}\r\nConnection: close\r\n\r\n").unwrap();
            let _ = socket.write_all(&body);
        }
    });
    url
}

fn request(dir: &Path, files: Vec<ContentFile>) -> TaskRequest {
    TaskRequest {
        id: "course-files".into(),
        kind: TaskKind::DownloadContent(files),
        title: "第一讲".into(),
        course_id: Some("course".into()),
        target_id: Some("content".into()),
        params: vec![("outdir".into(), dir.display().to_string())],
    }
}

#[compio::test]
async fn direct_and_redirected_files_survive_an_invalid_middle_attachment() -> Result<()> {
    let url = serve(vec![
        (
            "302 Found\r\nLocation: /doc/next\r\nContent-Length: 0",
            vec![],
        ),
        (
            "302 Found\r\nLocation: %E8%AE%B2%E4%B9%89.pdf?key=secret\r\nContent-Length: 0",
            vec![],
        ),
        ("200 OK\r\nContent-Length: 5", b"first".to_vec()),
        (
            "200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5",
            b"login".to_vec(),
        ),
        (
            "200 OK\r\nContent-Length: 6\r\nContent-Disposition: attachment; filename*=UTF-8''%E8%AE%B2%E4%B9%89.pdf",
            b"second".to_vec(),
        ),
    ]);
    let dir = tempfile::tempdir()?;
    let mut source = RealDataSource::new(None, false);
    source.client = Some(Client::builder().build().await?);
    let files = vec![
        ContentFile::Main {
            title: "课件".into(),
            url: Some(format!("{url}/first")),
        },
        ContentFile::Attachment(Attachment {
            name: "missing.pdf".into(),
            url: format!("{url}/private"),
        }),
        ContentFile::Attachment(Attachment {
            name: "练习".into(),
            url: format!("{url}/last"),
        }),
    ];
    let (tx, rx) = futures_channel::mpsc::unbounded();
    let result = source
        .run_task(request(dir.path(), files), tx, Arc::default())
        .await?;
    assert_eq!(
        (result.status, result.completed, result.total),
        (TaskStatus::Failed, 2, Some(3))
    );
    let events = rx.collect::<Vec<_>>().await;
    assert!(events.iter().any(|event| matches!(event, TaskEvent::Log { message, .. } if message.contains("missing.pdf") && message.contains("网页"))));
    assert!(!format!("{events:?}").contains("secret"));
    assert_eq!(std::fs::read(dir.path().join("讲义.pdf"))?, b"first");
    assert_eq!(std::fs::read(dir.path().join("讲义 (1).pdf"))?, b"second");
    assert_eq!(dir.path().read_dir()?.count(), 2);
    Ok(())
}

#[compio::test]
async fn text_only_items_are_saved_locally_once_without_a_network_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut source = RealDataSource::new(None, false);
    let (tx, _) = futures_channel::mpsc::unbounded();
    let file = ContentFile::Text {
        name: "本周/阅读.txt".into(),
        body: "阅读第一章\n\n问题一".into(),
    };
    let task = request(dir.path(), vec![file]);
    for label in ["已保存", "已跳过"] {
        let result = source
            .run_task(task.clone(), tx.clone(), Arc::default())
            .await?;
        assert_eq!(result.status, TaskStatus::Done);
        assert!(result.message.unwrap().contains(label));
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("本周_阅读.txt"))?,
        "阅读第一章\n\n问题一"
    );
    assert_eq!(dir.path().read_dir()?.count(), 1);
    Ok(())
}

#[compio::test]
async fn truncated_or_cancelled_downloads_leave_no_partial_files() -> Result<()> {
    let url = serve(vec![
        ("200 OK\r\nContent-Length: 100", vec![1; 5]),
        ("200 OK\r\nContent-Length: 1048576", vec![2; 1048576]),
    ]);
    let client = Client::builder().build().await?;
    let dir = tempfile::tempdir()?;
    let cancel = AtomicBool::new(false);
    for cancelled in [false, true] {
        let response = client.course_attachment_response(&url).await?;
        let error = save_response(response, dir.path(), "file.pdf", &cancel, |_| {
            cancel.store(true, Ordering::Relaxed);
        })
        .await
        .unwrap_err();
        assert_eq!(error.is::<crate::service::Cancelled>(), cancelled);
        assert_eq!(dir.path().read_dir()?.count(), 0);
    }
    Ok(())
}

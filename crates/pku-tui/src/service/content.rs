use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::campus::api::blackboard::CourseContentKind as UpstreamContentKind;
use crate::campus::filename;
use anyhow::{Context, Result};
use compio::io::AsyncWriteExt;
use futures_channel::mpsc::UnboundedSender;
use futures_util::StreamExt;

use super::{RealDataSource, check_cancel, emit, outdir, required_param, snapshot};
use crate::domain::{
    Attachment, ContentFile, CourseContentItem, CourseContentKind, TaskEvent, TaskProgress,
    TaskRequest, TaskStatus,
};

#[cfg(test)]
mod tests;

pub(super) async fn list_contents(
    source: &RealDataSource,
    course_id: &str,
) -> Result<Vec<CourseContentItem>> {
    let course = source.course_handle(course_id)?.get().await?;
    let mut stream = course.content_stream();
    let mut items = Vec::new();
    while let Some(batch) = stream.next_batch().await {
        for data in batch {
            let content = course.build_content(data);
            let kind = match content.kind() {
                UpstreamContentKind::Assignment => CourseContentKind::Assignment,
                UpstreamContentKind::WebLink => CourseContentKind::Link,
                UpstreamContentKind::File => CourseContentKind::File,
                UpstreamContentKind::Folder => CourseContentKind::Folder,
                UpstreamContentKind::Document | UpstreamContentKind::Announcement => {
                    CourseContentKind::Document
                }
                _ => CourseContentKind::Other,
            };
            let summary = if content.descriptions().is_empty() {
                None
            } else {
                Some(content.descriptions().join("\n"))
            };
            items.push(CourseContentItem {
                id: content.ccid().content_id().to_owned(),
                course_id: course_id.to_owned(),
                title: content.title().to_owned(),
                kind,
                summary,
                attachments: content
                    .attachments()
                    .iter()
                    .map(|(name, url)| Attachment {
                        name: name.clone(),
                        url: url.clone(),
                    })
                    .collect(),
                url: content.url().map(str::to_owned),
            });
        }
    }
    Ok(items)
}

pub(super) async fn download_attachment(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    let file = ContentFile::Attachment(Attachment {
        name: required_param(request, "name")?.to_owned(),
        url: required_param(request, "url")?.to_owned(),
    });
    download_content(source, request, &[file], progress, cancel).await
}

pub(super) async fn download_content(
    source: &RealDataSource,
    request: &TaskRequest,
    files: &[ContentFile],
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    check_cancel(cancel)?;
    anyhow::ensure!(!files.is_empty(), "没有可下载的内容");
    let dir = std::path::absolute(outdir(request))?;
    compio::fs::create_dir_all(&dir)
        .await
        .context("创建输出目录失败")?;
    let total = files.len() as u64;
    let mut completed = 0;
    let mut message = String::new();
    for (index, file) in files.iter().enumerate() {
        check_cancel(cancel)?;
        let label = match file {
            ContentFile::Main { title, .. } => title,
            ContentFile::Attachment(a) => &a.name,
            ContentFile::Text { name, .. } => name,
        };
        let report = file_report(progress, &request.id, completed, Some(total), index);
        report(label.to_owned(), 0, None);
        let result = download_one(source, request, file, &dir, cancel, report).await;
        message = match result {
            Ok(saved) => {
                completed += 1;
                saved
            }
            Err(error) if error.is::<super::Cancelled>() => return Err(error),
            Err(error) => format!("{label} 下载失败，{error:#}"),
        };
        if total > 1 {
            emit(
                progress,
                TaskEvent::Log {
                    id: Some(request.id.clone()),
                    message: message.clone(),
                },
            );
        }
    }

    let status = if completed == total {
        TaskStatus::Done
    } else {
        TaskStatus::Failed
    };
    if total > 1 {
        message = if completed == total {
            format!("{total} 个文件已就绪 · {}", dir.display())
        } else {
            format!("已完成 {completed}/{total} 个文件，按 F3 查看失败原因")
        };
    }
    Ok(snapshot(
        &request.id,
        status,
        completed,
        Some(total),
        Some(message),
    ))
}

/// Keep batch counters separate from the current file's byte count and rate.
pub(super) fn file_report<'a>(
    progress: &'a UnboundedSender<TaskEvent>,
    id: &'a str,
    completed: u64,
    total: Option<u64>,
    index: usize,
) -> impl Fn(String, u64, Option<u64>) + 'a {
    move |text, done, expected| {
        let label = match total {
            Some(n) if n > 1 => format!("{}/{n} · {text}", index + 1),
            _ => text,
        };
        let mut state = snapshot(id, TaskStatus::Running, completed, total, Some(label));
        state.transfer = Some(crate::domain::TransferSample {
            unit: crate::domain::TransferUnit::Bytes,
            part: index,
            done,
            total: expected,
        });
        emit(progress, TaskEvent::Progress(state));
    }
}

async fn download_one(
    source: &RealDataSource,
    request: &TaskRequest,
    file: &ContentFile,
    dir: &Path,
    cancel: &AtomicBool,
    report: impl Fn(String, u64, Option<u64>),
) -> Result<String> {
    if let ContentFile::Text { name, body } = file {
        let name = filename::sanitize(name);
        return Ok(saved_message(
            filename::save_new(dir, &name, body.as_bytes())?,
            dir,
            &name,
        ));
    }
    let client = source.client.as_ref().context("客户端未初始化")?;
    let (response, label) = match file {
        ContentFile::Main { title, url: None } => {
            let course = request.course_id.as_deref().context("缺少课程 ID")?;
            let id = request.target_id.as_deref().context("缺少内容 ID")?;
            (client.bb_course_content_file(course, id).await?, title)
        }
        ContentFile::Main {
            title,
            url: Some(url),
        }
        | ContentFile::Attachment(Attachment { name: title, url }) => {
            (client.course_attachment_response(url).await?, title)
        }
        ContentFile::Text { .. } => unreachable!(),
    };
    check_cancel(cancel)?;
    let name = filename::response_name(&response, label);
    report(name.clone(), 0, response.content_length());
    let saved = save_response(response, dir, &name, cancel, report).await?;
    Ok(saved_message(saved, dir, &name))
}

fn saved_message(saved: Option<PathBuf>, dir: &Path, name: &str) -> String {
    match saved {
        Some(path) => format!("已保存 {}", path.display()),
        None => format!("相同文件已跳过 · {name} · {}", dir.display()),
    }
}

pub(super) async fn save_response(
    response: cyper::Response,
    dir: &Path,
    name: &str,
    cancel: &AtomicBool,
    report: impl Fn(String, u64, Option<u64>),
) -> Result<Option<PathBuf>> {
    let expected = response.content_length();
    let partial = tempfile::Builder::new()
        .prefix(".pku-")
        .suffix(".part")
        .tempfile_in(dir)?
        .into_temp_path();
    let mut file = Cursor::new(compio::fs::File::create(&partial).await?);
    let mut stream = response.bytes_stream();
    let mut written = 0_u64;
    let mut last = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        check_cancel(cancel)?;
        let chunk = chunk.context("读取课件失败")?;
        written += chunk.len() as u64;
        compio::buf::buf_try!(@try file.write_all(chunk).await);
        if last.elapsed() >= std::time::Duration::from_millis(100) || Some(written) == expected {
            last = std::time::Instant::now();
            report(name.to_owned(), written, expected);
        }
    }
    drop(file);
    anyhow::ensure!(written > 0, "文件响应为空");
    anyhow::ensure!(expected.is_none_or(|n| n == written), "文件长度不匹配");
    check_cancel(cancel)?;
    let (dir, name) = (dir.to_owned(), name.to_owned());
    compio::runtime::spawn_blocking(move || filename::persist_new(partial, &dir, &name))
        .await
        .map_err(|_| anyhow::anyhow!("保存文件中断"))?
        .context("保存文件失败")
}

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::campus::api::blackboard::CourseContentKind as UpstreamContentKind;
use crate::campus::filename;
use anyhow::{Context, Result};
use futures_channel::mpsc::UnboundedSender;

use super::{RealDataSource, check_cancel, emit, outdir, param, snapshot};
use crate::domain::{
    Attachment, CourseContentItem, CourseContentKind, TaskEvent, TaskProgress, TaskRequest,
    TaskStatus,
};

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
                url: None,
            });
        }
    }
    Ok(items)
}

pub(super) async fn download_attachment(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &Arc<AtomicBool>,
) -> Result<TaskProgress> {
    let client = source.client.as_ref().context("客户端未初始化")?;
    let url = match param(request, "url") {
        Some(url) => url.to_owned(),
        None => {
            let course_id = request.course_id.as_ref().context("缺少 course_id")?;
            let content_id = request.target_id.as_ref().context("缺少 content_id")?;
            client
                .bb_course_content_file_uri(course_id, content_id)
                .await
                .context("获取课程内容文件链接失败")?
        }
    };
    let name = param(request, "name")
        .map(filename::sanitize)
        .unwrap_or_else(|| filename::from_url(&url));
    let outdir = outdir(request);
    compio::fs::create_dir_all(&outdir)
        .await
        .context("创建输出目录失败")?;
    let dest = outdir.join(filename::sanitize(&name));
    let redir = param(request, "url").is_some();

    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some(format!("下载 {name}")),
        )),
    );
    check_cancel(cancel)?;
    let saved = client
        .course_attachment_download(&url, &dest, redir)
        .await
        .with_context(|| format!("下载附件 {name} 失败"))?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(saved.map_or_else(
            || "已存在相同附件，跳过保存".to_owned(),
            |path| format!("已保存 {}", path.display()),
        )),
    ))
}

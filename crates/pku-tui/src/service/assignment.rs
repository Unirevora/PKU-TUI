use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::campus::api::blackboard::{CourseAssignment, CourseContentKind as UpstreamContentKind};
use crate::campus::filename;
use anyhow::{Context, Result, bail};
use compio::fs;
use futures_channel::mpsc::UnboundedSender;

use super::{RealDataSource, check_cancel, confirmed, emit, outdir, required_param, snapshot};
use crate::data::DataSource;
use crate::domain::{Attachment, TaskEvent, TaskProgress, TaskRequest, TaskStatus};

pub(super) async fn submission_files(
    source: &RealDataSource,
    course_id: &str,
    assignment_id: &str,
) -> Result<Vec<Attachment>> {
    let course = source.course_handle(course_id)?.get().await?;
    let mut stream = course.content_stream();
    while let Some(batch) = stream.next_batch().await {
        for data in batch {
            let content = course.build_content(data);
            if !matches!(content.kind(), UpstreamContentKind::Assignment) {
                continue;
            }
            if let Some(handle) = content.into_assignment_opt()
                && handle.id() == assignment_id
            {
                let files = handle
                    .submission_attachments()
                    .await
                    .context("获取本人提交附件失败")?;
                return Ok(files
                    .into_iter()
                    .map(|(name, url)| Attachment {
                        name,
                        url: url.to_string(),
                    })
                    .collect());
            }
        }
    }
    bail!("未找到作业 {assignment_id}")
}

pub(super) async fn download_submission(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &Arc<AtomicBool>,
) -> Result<TaskProgress> {
    let course_id = request.course_id.as_ref().context("缺少 course_id")?;
    let assignment_id = request.target_id.as_ref().context("缺少作业 ID")?;
    let files = source
        .assignment_submission_files(course_id, assignment_id)
        .await?;
    anyhow::ensure!(!files.is_empty(), "没有本人提交文件");
    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let outdir = outdir(request);
    fs::create_dir_all(&outdir)
        .await
        .context("创建输出目录失败")?;
    let total = files.len() as u64;
    let mut completed = 0_u64;

    for file in &files {
        check_cancel(cancel)?;
        let data = blackboard
            .download_attempt_file(&file.url)
            .await
            .with_context(|| format!("下载本人提交 {} 失败", file.name))?;
        check_cancel(cancel)?;
        filename::save_new(&outdir, &filename::sanitize(&file.name), &data)?;
        compio::time::sleep(Duration::from_secs(1)).await;
        completed += 1;
        emit(
            progress,
            TaskEvent::Progress(snapshot(
                &request.id,
                TaskStatus::Running,
                completed,
                Some(total),
                Some(format!("提交文件 {completed}/{total}")),
            )),
        );
    }

    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        completed,
        Some(total),
        Some(format!("已下载 {completed} 个提交文件")),
    ))
}

async fn find_assignment(
    source: &RealDataSource,
    course_id: &str,
    assignment_id: &str,
) -> Result<CourseAssignment> {
    let course = source.course_handle(course_id)?.get().await?;
    let mut stream = course.content_stream();
    while let Some(batch) = stream.next_batch().await {
        for data in batch {
            let content = course.build_content(data);
            if !matches!(content.kind(), UpstreamContentKind::Assignment) {
                continue;
            }
            if let Some(handle) = content.into_assignment_opt()
                && handle.id() == assignment_id
            {
                return handle.get().await.context("获取作业详情失败");
            }
        }
    }
    bail!("未找到作业 {assignment_id}")
}

pub(super) async fn submit(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &Arc<AtomicBool>,
) -> Result<TaskProgress> {
    anyhow::ensure!(confirmed(request), "作业提交需要显式确认");
    let course_id = request.course_id.as_ref().context("缺少 course_id")?;
    let assignment_id = request.target_id.as_ref().context("缺少作业 ID")?;
    let files_param = required_param(request, "files")?;
    let paths: Vec<PathBuf> = files_param
        .split('|')
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .collect();
    if paths.is_empty() {
        bail!("教学网客户端仅支持文件提交，不支持纯文本提交");
    }
    for path in &paths {
        anyhow::ensure!(path.is_file(), "文件不存在: {}", path.display());
    }
    let assignment = find_assignment(source, course_id, assignment_id).await?;
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some(format!("提交 {} 个文件", paths.len())),
        )),
    );
    check_cancel(cancel)?;
    assignment
        .submit_files(&paths.iter().map(|path| path.as_path()).collect::<Vec<_>>())
        .await
        .context("提交作业失败")?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(format!("已提交至 {}", assignment.title())),
    ))
}

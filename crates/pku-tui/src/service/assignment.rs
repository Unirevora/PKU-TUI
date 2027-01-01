use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::campus::api::blackboard::{CourseAssignmentHandle, GradeRecord};
use crate::campus::filename;
use anyhow::{Context, Result, bail};
use compio::fs;
use futures_channel::mpsc::UnboundedSender;
use futures_util::{StreamExt, stream};

use super::{RealDataSource, check_cancel, confirmed, emit, outdir, required_param, snapshot};
use crate::data::AssignmentFeed;
use crate::domain::{
    Assignment, Attachment, Grade, TaskEvent, TaskProgress, TaskRequest, TaskStatus,
};

pub(super) async fn list(source: &RealDataSource, course_id: &str) -> Result<AssignmentFeed> {
    let (work, grades) = futures_util::future::join(
        course_work(source, course_id),
        course_grades(source, course_id),
    )
    .await;
    let (records, grades_incomplete) = match grades {
        Ok((records, failed)) => (records, failed > 0),
        Err(err) => {
            log::warn!("grades unavailable for {course_id}: {err:#}");
            (Vec::new(), true)
        }
    };
    let (work, incomplete) = match work {
        Ok(result) => result,
        Err(err) if records.iter().any(|record| record.score.is_some()) => {
            log::warn!("assignments unavailable for {course_id}: {err:#}");
            (Vec::new(), true)
        }
        Err(err) => return Err(err),
    };
    Ok(AssignmentFeed {
        rows: merge_grades(course_id, work, records, incomplete),
        incomplete,
        grades_incomplete,
    })
}

async fn course_grades(
    source: &RealDataSource,
    course_id: &str,
) -> Result<(Vec<GradeRecord>, usize)> {
    let info = source.course_info.as_ref().context("未取得本人课程信息")?;
    let enrollment = info.enrollments.get(course_id).context("未取得课程身份")?;
    if enrollment.course_role_id != "Student" {
        return Ok(Default::default());
    }
    let detail = source.blackboard()?.course_detail(course_id).await?;
    if !detail.data().is_available() {
        return Ok(Default::default());
    }
    detail.all_grades(&info.user_id).await
}

async fn course_work(
    source: &RealDataSource,
    course_id: &str,
) -> Result<(Vec<(String, Assignment)>, bool)> {
    let course = source.course_handle(course_id)?.get().await?;
    let mut pages = course.content_stream();
    let mut handles = Vec::new();
    while let Some(batch) = pages.next_batch().await {
        handles.extend(
            batch
                .into_iter()
                .filter_map(|data| course.build_content(data).into_assignment_opt()),
        );
    }
    let mut incomplete = pages.num_failed() > 0;
    let mut requests = stream::iter(handles)
        .map(|handle| async move {
            let result = handle.get().await;
            (handle, result)
        })
        .buffered(2);
    let mut items = Vec::new();
    while let Some((handle, result)) = requests.next().await {
        let assignment = match result {
            Ok(item) => item,
            Err(err) => {
                incomplete = true;
                log::warn!("assignment {} unavailable: {err:#}", handle.id());
                continue;
            }
        };
        items.push((
            handle.content_id().to_owned(),
            Assignment {
                id: handle.id(),
                course_id: course_id.to_owned(),
                title: assignment.title().to_owned(),
                deadline: assignment
                    .deadline()
                    .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                    .or_else(|| assignment.deadline_raw().map(str::to_owned)),
                submitted: assignment.last_attempt().is_some(),
                grade: None,
                body: assignment.descriptions().to_vec(),
                attachments: super::map_attachments(assignment.attachments()),
            },
        ));
    }
    Ok((items, incomplete))
}

/// Match within one course. A column id is not a content id or the CLI's hashed assignment id.
fn merge_grades(
    course_id: &str,
    mut work: Vec<(String, Assignment)>,
    records: Vec<GradeRecord>,
    incomplete: bool,
) -> Vec<Assignment> {
    let title = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut by_id = HashMap::new();
    let mut by_title = HashMap::new();
    for (index, (id, item)) in work.iter().enumerate() {
        by_id.insert(id.clone(), index);
        by_title
            .entry(title(&item.title))
            .and_modify(|v| *v = None)
            .or_insert(Some(index));
    }
    // Reserve explicit links even when a score is missing or its request failed.
    let mut id_counts = HashMap::new();
    let mut name_counts = HashMap::new();
    for record in &records {
        if let Some(id) = &record.column.content_id {
            *id_counts.entry(id.clone()).or_insert(0) += 1;
        }
        *name_counts.entry(title(&record.column.name)).or_insert(0) += 1;
    }
    let mut extra = Vec::new();
    for record in records {
        let Some(score) = record.score else { continue };
        let column = record.column;
        let key = title(&column.name);
        let index = match column.content_id.as_deref() {
            Some(id) if id_counts[id] == 1 => by_id.get(id).copied(),
            None if !incomplete
                && !key.is_empty()
                && name_counts[&key] == 1
                && column
                    .grading
                    .as_ref()
                    .is_none_or(|g| g.grading_type == "Attempts") =>
            {
                by_title
                    .get(&key)
                    .copied()
                    .flatten()
                    .filter(|&i| !id_counts.contains_key(&work[i].0))
            }
            _ => None,
        };
        let grade = Grade {
            score: score.to_string(),
            possible: column
                .score
                .filter(|s| s.possible > 0.0)
                .map(|s| s.possible.to_string()),
            standalone: index.is_none(),
        };
        if let Some(index) = index {
            work[index].1.grade = Some(grade);
        } else {
            extra.push(Assignment {
                id: format!("grade:{}", column.id),
                course_id: course_id.to_owned(),
                title: column.name,
                deadline: None,
                submitted: false,
                grade: Some(grade),
                body: Vec::new(),
                attachments: Vec::new(),
            });
        }
    }
    work.into_iter()
        .map(|(_, item)| item)
        .chain(extra)
        .collect()
}

async fn find_assignment(
    source: &RealDataSource,
    course_id: &str,
    assignment_id: &str,
) -> Result<CourseAssignmentHandle> {
    let course = source.course_handle(course_id)?.get().await?;
    let mut stream = course.content_stream();
    while let Some(batch) = stream.next_batch().await {
        for data in batch {
            if let Some(handle) = course.build_content(data).into_assignment_opt()
                && handle.id() == assignment_id
            {
                return Ok(handle);
            }
        }
    }
    bail!("未找到作业 {assignment_id}")
}

pub(super) async fn submission_files(
    source: &RealDataSource,
    course_id: &str,
    assignment_id: &str,
) -> Result<Vec<Attachment>> {
    let files = find_assignment(source, course_id, assignment_id)
        .await?
        .submission_attachments()
        .await
        .context("获取本人提交附件失败")?;
    Ok(files
        .into_iter()
        .map(|(name, url)| Attachment {
            name,
            url: url.to_string(),
        })
        .collect())
}

pub(super) async fn download_submission(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &Arc<AtomicBool>,
) -> Result<TaskProgress> {
    let course_id = request.course_id.as_ref().context("缺少 course_id")?;
    let assignment_id = request.target_id.as_ref().context("缺少作业 ID")?;
    let assignment = find_assignment(source, course_id, assignment_id).await?;
    let files = assignment
        .submission_attachments()
        .await
        .context("获取本人提交附件失败")?;
    anyhow::ensure!(!files.is_empty(), "没有本人提交文件");
    let outdir = outdir(request);
    fs::create_dir_all(&outdir)
        .await
        .context("创建输出目录失败")?;
    let total = files.len() as u64;
    let mut completed = 0_u64;

    for (name, url) in &files {
        check_cancel(cancel)?;
        let response = assignment
            .submission_attachment_response(url)
            .await
            .with_context(|| format!("下载本人提交 {name} 失败"))?;
        let report = super::content::file_report(
            progress,
            &request.id,
            completed,
            Some(total),
            completed as usize,
        );
        report(name.clone(), 0, response.content_length());
        super::content::save_response(response, &outdir, &filename::sanitize(name), cancel, report)
            .await?;
        compio::time::sleep(Duration::from_secs(1)).await;
        completed += 1;
        emit(
            progress,
            TaskEvent::Progress(
                snapshot(
                    &request.id,
                    TaskStatus::Running,
                    completed,
                    Some(total),
                    Some(format!("提交文件 {completed}/{total}")),
                )
                .measured(crate::domain::TransferUnit::Files),
            ),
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
    check_cancel(cancel)?;
    let assignment = find_assignment(source, course_id, assignment_id)
        .await?
        .current()
        .await
        .context("核对本人提交记录失败")?;
    anyhow::ensure!(
        assignment.last_attempt().is_none(),
        "「{}」已有提交记录，已停止重复提交，请按 r 刷新作业列表",
        assignment.title()
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    fn work(id: &str, title: &str) -> (String, Assignment) {
        (
            id.into(),
            Assignment {
                id: format!("hashed-{id}"),
                course_id: "c".into(),
                title: title.into(),
                deadline: None,
                submitted: true,
                grade: None,
                body: Vec::new(),
                attachments: Vec::new(),
            },
        )
    }

    fn record(name: &str, content_id: Option<&str>, score: Option<f64>) -> GradeRecord {
        GradeRecord {
            course_name: "课程".into(),
            column: serde_json::from_value(serde_json::json!({
                "id":format!("column-{name}"), "contentId":content_id, "name":name,
                "grading":{"type":"Attempts"}, "score":{"possible":10.5}
            }))
            .unwrap(),
            score,
        }
    }

    #[test]
    fn matches_content_ids_first_then_unique_titles_and_preserves_precision() {
        let items = merge_grades(
            "c",
            vec![work("a", "实验"), work("b", "实验"), work("c", "习题 1")],
            vec![
                record("已更名", Some("b"), Some(0.0)),
                record(" 习题   1 ", None, Some(9.75)),
                record("实验", None, Some(8.0)),
                record("测验", None, None),
            ],
            false,
        );
        assert_eq!(items.len(), 4);
        assert!(items[0].grade.is_none());
        assert_eq!(items[1].grade.as_ref().unwrap().label(), "0 / 10.5");
        assert!(items[1].submitted);
        assert_eq!(items[2].grade.as_ref().unwrap().label(), "9.75 / 10.5");
        assert!(items[3].grade_only());
        assert!(!items[3].can_submit());
        assert_eq!(items[3].id, "grade:column-实验");
    }

    #[test]
    fn ambiguous_failed_and_unrelated_columns_do_not_take_over_assignments() {
        let mut manual = record("实验", None, Some(7.0));
        manual.column.grading.as_mut().unwrap().grading_type = "Manual".into();
        let score = || record("实验", None, Some(9.0));
        for (records, incomplete) in [
            (vec![record("实验", Some("different"), Some(8.0))], false),
            (vec![record("实验", None, None), score()], false),
            (vec![score(), record("更名", Some("a"), None)], false),
            (
                vec![
                    record("同一作业", Some("a"), Some(9.0)),
                    record("其他", Some("a"), None),
                ],
                false,
            ),
            (vec![manual], false),
            (vec![score()], true),
        ] {
            let rows = merge_grades("c", vec![work("a", "实验")], records, incomplete);
            assert!(rows[0].grade.is_none());
            assert_eq!(rows.len(), 2);
            assert!(rows[1].grade_only());
        }
    }
}

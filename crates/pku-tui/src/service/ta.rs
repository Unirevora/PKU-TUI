use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::campus::api::blackboard::{
    AttemptRecord, CourseDetailHandle, GradebookColumn, ReconcileAttempt,
};
use crate::campus::filename;
use anyhow::{Context, Result};
use futures_channel::mpsc::UnboundedSender;

use super::{RealDataSource, check_cancel, confirmed, emit, outdir, required_param, snapshot};
use crate::domain::{
    TaCourse, TaGradeEntry, TaGradeTask, TaskEvent, TaskProgress, TaskRequest, TaskStatus,
};

pub(super) async fn list_ta_courses(source: &RealDataSource) -> Result<Vec<TaCourse>> {
    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let user_id = blackboard.user_info_id().await?;
    let enrollments = blackboard.get_ta_courses(&user_id).await?;
    Ok(enrollments
        .into_iter()
        .map(|enrollment| TaCourse {
            id: enrollment.course_id.clone(),
            title: enrollment
                .course
                .map(|course| course.name)
                .unwrap_or(enrollment.course_id),
            role: Some(enrollment.course_role_id),
        })
        .collect())
}

pub(super) async fn list_ta_grades(
    source: &RealDataSource,
    course_id: &str,
) -> Result<Vec<TaGradeTask>> {
    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let detail = blackboard.course_detail(course_id).await?;
    let columns = detail.gradebook_columns().await?;
    let mut tasks = Vec::new();
    for column in columns.into_iter().filter(is_assignment) {
        let attempts = detail
            .get_attempts(&column.id)
            .await
            .with_context(|| format!("读取「{}」提交记录失败", column.name))?;
        let students: BTreeSet<_> = attempts
            .into_iter()
            .filter(|a| !a.exempt && a.status.as_deref() != Some("InProgress"))
            .map(|a| a.user_id)
            .collect();
        let mut grades = HashMap::new();
        if !students.is_empty() {
            for grade in detail
                .gradedata(&column.id)
                .await
                .with_context(|| format!("读取「{}」成绩失败", column.name))?
            {
                if let Some(score) = grade.display_grade.and_then(|value| value.score) {
                    grades.insert(grade.user_id, score.to_string());
                }
            }
        }
        let entries = students
            .into_iter()
            .map(|student_id| TaGradeEntry {
                score: grades.remove(&student_id),
                student_id,
                name: None,
            })
            .collect();
        tasks.push(TaGradeTask {
            id: column.id,
            course_id: course_id.to_owned(),
            title: column.name.clone(),
            column: Some(column.name),
            entries,
        });
    }
    Ok(tasks)
}

fn is_assignment(column: &GradebookColumn) -> bool {
    column
        .grading
        .as_ref()
        .is_some_and(|grading| grading.grading_type == "Attempts")
}

fn scope(request: &TaskRequest) -> Result<(&str, &str)> {
    anyhow::ensure!(confirmed(request), "助教操作需要显式确认");
    let course_id = request.course_id.as_deref().context("缺少课程 ID")?;
    let column_id = required_param(request, "column_id")?;
    anyhow::ensure!(
        !course_id.trim().is_empty() && !column_id.trim().is_empty(),
        "课程或作业 ID 为空"
    );
    anyhow::ensure!(
        request
            .target_id
            .as_deref()
            .is_none_or(|id| id == column_id),
        "所选作业与请求目标不一致，请刷新"
    );
    Ok((course_id, column_id))
}

async fn assignment(detail: &CourseDetailHandle, column_id: &str) -> Result<GradebookColumn> {
    let columns = detail.gradebook_columns().await?;
    let mut matching = columns
        .into_iter()
        .filter(|column| is_assignment(column) && column.id == column_id);
    let column = matching.next().context("当前课程中未找到该作业，请刷新")?;
    anyhow::ensure!(matching.next().is_none(), "存在重复作业编号，请刷新后核对");
    Ok(column)
}

fn validate_score(score: f64, column: &GradebookColumn) -> Result<()> {
    let possible = column
        .score
        .as_ref()
        .context("无法确认该作业的满分，未提交")?
        .possible;
    anyhow::ensure!(
        possible.is_finite() && possible > 0.0,
        "该作业的满分无效，未提交"
    );
    anyhow::ensure!(
        score.is_finite() && (0.0..=possible).contains(&score),
        "分数必须在 0 到 {possible} 之间"
    );
    Ok(())
}

fn unique_attempt<'a>(attempts: &'a [ReconcileAttempt], student: &str) -> Result<&'a str> {
    anyhow::ensure!(!student.is_empty(), "请填写学生的教学网内部 ID");
    let mut targets = attempts.iter().filter(|a| a.student_user_id == student);
    let attempt = targets
        .next()
        .context("未找到该学生的提交，请核对教学网内部 ID")?;
    anyhow::ensure!(
        targets.next().is_none(),
        "该学生有多次提交，未登分。请在教学网核对，或使用 pku-tui ta hw grade 交互批改"
    );
    anyhow::ensure!(
        !attempt.attempt_id.trim().is_empty(),
        "提交 ID 为空，未登分"
    );
    Ok(&attempt.attempt_id)
}

pub(super) async fn save_grade(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    let (course_id, column_id) = scope(request)?;
    let student = required_param(request, "student")?.trim();
    let score: f64 = required_param(request, "score")?
        .trim()
        .parse()
        .context("分数格式无效")?;
    check_cancel(cancel)?;
    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let detail = blackboard.course_detail(course_id).await?;
    let column = assignment(&detail, column_id).await?;
    validate_score(score, &column)?;
    let data = blackboard
        .load_reconcile_data(course_id, column_id)
        .await
        .context("获取登分记录失败")?;
    let attempt = unique_attempt(&data.attempts, student)?;
    check_cancel(cancel)?;
    let nonce = blackboard
        .get_reconcile_nonce(course_id, column_id)
        .await
        .context("获取登分 nonce 失败")?;
    check_cancel(cancel)?;
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some(format!("正在保存「{}」成绩", column.name)),
        )),
    );
    blackboard
        .save_grade(attempt, column_id, score, course_id, &nonce, None)
        .await
        .context("保存成绩失败")?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some("成绩已保存".into()),
    ))
}

fn latest_pending(mut attempts: Vec<AttemptRecord>) -> Vec<AttemptRecord> {
    attempts.retain(|a| a.status.as_deref() == Some("NeedsGrading") && !a.exempt);
    attempts.sort_by(|left, right| right.attempt_date.cmp(&left.attempt_date));
    let mut seen = HashSet::new();
    attempts.retain(|attempt| seen.insert(attempt.user_id.clone()));
    attempts
}

pub(super) async fn batch_download(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    let (course_id, column_id) = scope(request)?;
    check_cancel(cancel)?;
    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let detail = blackboard.course_detail(course_id).await?;
    let column = assignment(&detail, column_id).await?;
    let attempts = latest_pending(detail.get_attempts(column_id).await?);
    let membership_map: HashMap<_, _> = blackboard
        .get_course_memberships(course_id)
        .await?
        .into_iter()
        .map(|membership| (membership.user_id, membership.id))
        .collect();

    let hw_dir = outdir(request).join(filename::sanitize(&column.name));
    let mut downloaded = 0_u64;
    let mut skipped = 0_u64;
    for attempt in attempts {
        check_cancel(cancel)?;
        let membership_id = membership_map
            .get(&attempt.user_id)
            .with_context(|| format!("缺少成员关系 {}", attempt.user_id))?;
        let file_ids = blackboard
            .get_attempt_file_ids(&attempt.id, course_id, column_id, membership_id)
            .await
            .context("读取提交文件列表失败")?;
        let dest_dir = hw_dir.join(filename::sanitize(&attempt.user_id));
        for file_id in file_ids {
            check_cancel(cancel)?;
            let file = blackboard
                .get_attempt_file(&file_id, &attempt.id, course_id)
                .await
                .context("获取提交文件信息失败")?;
            let response = blackboard
                .attempt_file_response(&file.download_url)
                .await
                .context("下载提交文件失败")?;
            let report = super::content::file_report(
                progress,
                &request.id,
                downloaded,
                None,
                (downloaded + skipped) as usize,
            );
            report(file.file_name.clone(), 0, response.content_length());
            check_cancel(cancel)?;
            compio::fs::create_dir_all(&dest_dir)
                .await
                .context("创建提交目录失败")?;
            let name = filename::sanitize(&file.file_name);
            if super::content::save_response(response, &dest_dir, &name, cancel, report)
                .await?
                .is_some()
            {
                downloaded += 1;
            } else {
                skipped += 1;
            }
            emit(
                progress,
                TaskEvent::Progress(
                    snapshot(
                        &request.id,
                        TaskStatus::Running,
                        downloaded,
                        None,
                        Some(format!("已下载 {downloaded} 个文件，跳过 {skipped} 个")),
                    )
                    .measured(crate::domain::TransferUnit::Files),
                ),
            );
            compio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        downloaded,
        None,
        Some(format!(
            "下载 {downloaded} 个文件，跳过 {skipped} 个 · {}",
            hw_dir.display()
        )),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TaskKind;

    #[test]
    fn requires_confirmation_and_consistent_assignment_scope() {
        let mut request = TaskRequest {
            id: "task".into(),
            kind: TaskKind::TaDownloadGrades,
            title: "作业".into(),
            course_id: Some("course".into()),
            target_id: Some("column".into()),
            params: vec![],
        };
        assert!(scope(&request).is_err());
        request.params.push(("confirmed".into(), "true".into()));
        assert!(scope(&request).is_err());
        request.params.push(("column_id".into(), "other".into()));
        assert!(scope(&request).is_err());
        request.params[1].1 = "column".into();
        assert_eq!(scope(&request).unwrap(), ("course", "column"));
    }

    #[test]
    fn rejects_missing_or_ambiguous_students_and_invalid_scores() {
        let mut attempts: Vec<ReconcileAttempt> = serde_json::from_value(serde_json::json!([
            {"studentUserId":"a", "attemptId":"first", "status":"NEEDS_GRADING"},
            {"studentUserId":"b", "attemptId":"second", "status":"NEEDS_GRADING"},
            {"studentUserId":"a", "attemptId":"third", "status":"NEEDS_GRADING"}
        ]))
        .unwrap();
        assert_eq!(unique_attempt(&attempts, "b").unwrap(), "second");
        assert!(unique_attempt(&attempts, "a").is_err());
        assert!(unique_attempt(&attempts, "c").is_err());
        attempts[1].attempt_id.clear();
        assert!(unique_attempt(&attempts, "b").is_err());
        let mut column: GradebookColumn = serde_json::from_value(serde_json::json!({
            "id":"test", "name":"test", "score":{"possible":20.0}, "grading":{"type":"Attempts"}
        }))
        .unwrap();
        for invalid in [-0.1, 20.1, f64::INFINITY, f64::NAN] {
            assert!(validate_score(invalid, &column).is_err());
        }
        for valid in [0.0, 17.5, 20.0] {
            assert!(validate_score(valid, &column).is_ok());
        }
        column.score = None;
        assert!(validate_score(1.0, &column).is_err());
    }

    #[test]
    fn downloads_only_latest_pending_non_exempt_attempt_per_student() {
        let attempts: Vec<AttemptRecord> = serde_json::from_value(serde_json::json!([
            {"id":"old", "userId":"a", "status":"NeedsGrading", "attemptDate":"2026-01-01"},
            {"id":"graded", "userId":"b", "status":"Completed"},
            {"id":"new", "userId":"a", "status":"NeedsGrading", "attemptDate":"2026-01-02"},
            {"id":"skip", "userId":"c", "status":"NeedsGrading", "exempt":true}
        ]))
        .unwrap();
        let pending = latest_pending(attempts);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "new");
    }
}

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::campus::api::low_level::iaaa::OAuthLoginError;
use crate::campus::api::syllabus::{
    CaptchaRetriesExhausted, SyllabusBaseCourseData, SyllabusSupplementCourseData,
};
use crate::campus::config::SupplementCourseConfig;
use anyhow::{Context, Result, ensure};
use futures_channel::mpsc::UnboundedSender;

use super::{RealDataSource, check_cancel, confirmed, emit, required_param, snapshot};
use crate::domain::{EnrollmentCourse, TaskEvent, TaskProgress, TaskRequest, TaskStatus};

type CourseKey<'a> = (&'a str, &'a str, &'a str);

fn key(course: &SyllabusBaseCourseData) -> CourseKey<'_> {
    (&course.name, &course.teacher, &course.class_id)
}

fn configured_key(course: &SupplementCourseConfig) -> CourseKey<'_> {
    (&course.name, &course.teacher, &course.class_id)
}

fn validate_key(target: CourseKey<'_>) -> Result<()> {
    ensure!(
        [target.0, target.1, target.2]
            .iter()
            .all(|s| !s.trim().is_empty()),
        "缺少课程名、任课教师或班号，未提交选课"
    );
    Ok(())
}

fn parse_capacity(status: &str) -> (Option<u32>, Option<u32>) {
    let tokens: Vec<&str> = status.split('/').collect();
    match tokens.as_slice() {
        [limit, selected] | [limit, selected, _] => {
            let limit = limit.trim().parse::<u32>().ok();
            let selected = selected.trim().parse::<u32>().ok();
            let remaining = limit
                .zip(selected)
                .map(|(limit, selected)| limit.saturating_sub(selected));
            (limit, remaining)
        }
        _ => (None, None),
    }
}

pub(super) async fn list_enrollment(source: &RealDataSource) -> Result<Vec<EnrollmentCourse>> {
    let cfg = source.cfg.as_ref().context("配置未加载")?;
    let client = source.client.as_ref().context("客户端未初始化")?;
    let syllabus = client
        .syllabus(&cfg.username, &cfg.password, None)
        .await
        .context("选课网加载失败")?;
    let results = syllabus.get_results().await.context("读取选课结果失败")?;
    Ok(results
        .into_iter()
        .map(|course| {
            let (capacity, remaining) = parse_capacity(&course.status);
            EnrollmentCourse {
                id: course.class_id,
                title: course.name,
                teachers: Some(course.teacher),
                capacity,
                remaining,
                selected: course.status.contains("已选") || course.status == "选课成功",
                note: Some(course.status),
            }
        })
        .collect())
}

/// A saved page is only a hint. Before submitting, scan the other pages too:
/// names, teachers and class numbers can be shared by multiple offerings.
async fn find_course<F>(
    target: CourseKey<'_>,
    total: usize,
    hint: Option<usize>,
    scan_all: bool,
    cancel: &AtomicBool,
    fetch: impl Fn(usize) -> F,
) -> Result<Option<SyllabusSupplementCourseData>>
where
    F: Future<Output = Result<Vec<SyllabusSupplementCourseData>>>,
{
    let first = hint.filter(|index| *index < total);
    let pages = first
        .into_iter()
        .chain((0..total).filter(|page| Some(*page) != first));
    let mut found = None;
    for page in pages {
        check_cancel(cancel)?;
        for course in fetch(page)
            .await
            .with_context(|| format!("读取第 {} 页补选列表失败", page + 1))?
        {
            if key(&course) == target {
                ensure!(
                    found.is_none(),
                    "「{}」有多条匹配记录，请在选课网核对，未提交",
                    target.0
                );
                found = Some(course);
            }
        }
        if !scan_all && first == Some(page) {
            match &found {
                None => break,
                Some(course) if course.is_full()? => break,
                _ => {}
            }
        }
    }
    Ok(found)
}

pub(super) async fn select(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    ensure!(confirmed(request), "选课需要显式确认");
    let target = (
        required_param(request, "name")?,
        required_param(request, "teacher")?,
        required_param(request, "class_id")?,
    );
    validate_key(target)?;
    ensure!(
        request.target_id.as_deref().is_none_or(|id| id == target.2),
        "所选班号与请求目标不一致，未提交"
    );
    let cfg = source.cfg.as_ref().context("配置未加载")?;
    let client = source.client.as_ref().context("客户端未初始化")?;
    let ttshitu = cfg.ttshitu.as_ref().context("TT 识图未配置")?;
    check_cancel(cancel)?;
    let syllabus = client
        .syllabus(&cfg.username, &cfg.password, None)
        .await
        .context("选课网加载失败")?;
    let (total, elected) = syllabus
        .get_supplements_total_and_elected()
        .await
        .context("读取补选列表失败")?;
    ensure!(
        !elected.iter().any(|course| key(course) == target),
        "该课程已选，无需重复提交"
    );
    let course = find_course(target, total, None, true, cancel, |page| {
        syllabus.get_supplements(page)
    })
    .await?
    .context("补选列表中未找到该课程，未提交")?;
    check_cancel(cancel)?;
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some(format!("正在提交选课「{}」", target.0)),
        )),
    );
    let sent = syllabus
        .elect(&course, ttshitu.username.clone(), ttshitu.password.clone())
        .await
        .context("选课失败")?;
    ensure!(sent, "未收到选课网确认，请核对选课结果后再操作");
    let verified = syllabus
        .get_supplements_total_and_elected()
        .await
        .is_ok_and(|(_, selected)| selected.iter().any(|course| key(course) == target));
    let message = if verified {
        format!("已选上「{}」", target.0)
    } else {
        format!("已提交「{}」，暂未确认选上，请在选课网核对", target.0)
    };
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(message),
    ))
}

async fn sleep_cancel(duration: Duration, cancel: &AtomicBool) -> Result<()> {
    let mut remaining = duration;
    while remaining > Duration::ZERO {
        check_cancel(cancel)?;
        let step = remaining.min(Duration::from_secs(1));
        compio::time::sleep(step).await;
        remaining = remaining.saturating_sub(step);
    }
    Ok(())
}

fn is_rate_limited(err: &anyhow::Error) -> bool {
    err.chain()
        .filter_map(|cause| cause.downcast_ref::<OAuthLoginError>())
        .any(|err| err.code == "E21")
}

fn is_persistent(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause.is::<OAuthLoginError>()
            || cause.is::<CaptchaRetriesExhausted>()
            || cause.is::<crate::campus::ttshitu::ApiError>()
    })
}

pub(super) async fn auto_enroll(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    ensure!(confirmed(request), "自动选课需要显式确认");
    let cfg = source.cfg.as_ref().context("配置未加载")?;
    let client = source.client.as_ref().context("客户端未初始化")?;
    let ttshitu = cfg.ttshitu.as_ref().context("TT 识图未配置")?;
    let mut items = cfg
        .auto_supplement
        .clone()
        .filter(|items| !items.is_empty())
        .context("未设置自动补选课程")?;
    let mut seen = HashSet::new();
    for item in &items {
        let target = configured_key(item);
        validate_key(target)?;
        ensure!(
            seen.insert(target),
            "自动补选列表中有重复课程「{}」",
            item.name
        );
    }
    let mut failures = 0_u32;
    let interval = Duration::from_secs(30);

    let mut attempts = 0_u64;
    loop {
        check_cancel(cancel)?;
        let scan_all = attempts.is_multiple_of(20);
        attempts += 1;
        emit(
            progress,
            TaskEvent::Progress(snapshot(
                &request.id,
                TaskStatus::Running,
                attempts,
                None,
                Some(format!("第 {attempts} 轮，监控 {} 门课程", items.len())),
            )),
        );
        let result = async {
            let syllabus = client
                .syllabus(&cfg.username, &cfg.password, None)
                .await
                .context("选课网加载失败")?;
            let (total, elected) = syllabus
                .get_supplements_total_and_elected()
                .await
                .context("读取补选列表失败")?;
            let selected: HashSet<_> = elected.iter().map(key).collect();
            items.retain(|item| !selected.contains(&configured_key(item)));
            for item in &mut items {
                let Some(course) = find_course(
                    configured_key(item),
                    total,
                    Some(item.page_id),
                    scan_all,
                    cancel,
                    |page| syllabus.get_supplements(page),
                )
                .await?
                else {
                    continue;
                };
                item.page_id = course.page_id;
                if !course.is_full()? {
                    check_cancel(cancel)?;
                    let sent = syllabus
                        .elect(&course, ttshitu.username.clone(), ttshitu.password.clone())
                        .await?;
                    ensure!(sent, "选课网未确认提交「{}」", item.name);
                }
            }
            anyhow::Ok(())
        }
        .await;
        let delay = match result {
            Ok(()) if items.is_empty() => {
                return Ok(snapshot(
                    &request.id,
                    TaskStatus::Done,
                    attempts,
                    None,
                    Some("所有课程均已选上".into()),
                ));
            }
            Ok(()) => {
                failures = 0;
                interval
            }
            Err(err) => {
                check_cancel(cancel)?;
                let delay = if is_rate_limited(&err) {
                    Duration::from_secs(31 * 60)
                } else {
                    failures = failures.saturating_add(1);
                    if is_persistent(&err) && failures >= 3 {
                        return Err(err.context("连续出错，自动选课已退出"));
                    }
                    (interval * 2_u32.pow((failures - 1).min(4))).min(Duration::from_secs(300))
                };
                emit(
                    progress,
                    TaskEvent::Log {
                        id: Some(request.id.clone()),
                        message: format!("自动选课出错，{} 秒后重试: {err:#}", delay.as_secs()),
                    },
                );
                delay
            }
        };
        sleep_cancel(delay, cancel).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TaskKind;

    fn course(page_id: usize, teacher: &str) -> SyllabusSupplementCourseData {
        SyllabusSupplementCourseData {
            base: SyllabusBaseCourseData {
                name: "高数".into(),
                teacher: teacher.into(),
                class_id: "1".into(),
                category: String::new(),
                department: String::new(),
                status: "30 / 10".into(),
            },
            supplement_url: String::new(),
            page_id,
        }
    }

    #[compio::test]
    async fn selection_scans_all_pages_and_rejects_ambiguous_or_incomplete_matches() {
        let cancel = AtomicBool::new(false);
        let target = ("高数", "张老师", "1");
        let fetch = |page| {
            std::future::ready(Ok(vec![course(
                page,
                if page == 2 { "张老师" } else { "李老师" },
            )]))
        };
        let found = find_course(target, 3, None, true, &cancel, fetch)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.page_id, 2);
        let duplicate = |page| std::future::ready(Ok(vec![course(page, "张老师")]));
        assert!(
            find_course(target, 2, None, true, &cancel, duplicate)
                .await
                .is_err()
        );
        assert!(
            find_course(target, 2, Some(1), false, &cancel, duplicate)
                .await
                .is_err()
        );
        let broken = |page| {
            std::future::ready(if page > 0 {
                Err(anyhow::anyhow!("page unavailable"))
            } else {
                Ok(vec![course(page, "张老师")])
            })
        };
        assert!(
            find_course(target, 2, None, true, &cancel, broken)
                .await
                .is_err()
        );
        assert!(
            find_course(target, 2, None, true, &cancel, fetch)
                .await
                .unwrap()
                .is_none()
        );
        assert!(validate_key(("高数", "", "1")).is_err());
    }

    #[compio::test]
    async fn enrollment_rejects_unconfirmed_requests_before_accessing_account() {
        let source = RealDataSource::new(None, false);
        let mut request = TaskRequest {
            id: "task".into(),
            kind: TaskKind::SelectCourse,
            title: "高数".into(),
            course_id: None,
            target_id: Some("1".into()),
            params: vec![],
        };
        let (tx, _rx) = futures_channel::mpsc::unbounded();
        let cancel = AtomicBool::new(false);
        let err = select(&source, &request, &tx, &cancel).await.unwrap_err();
        assert!(err.to_string().contains("显式确认"));
        request.kind = TaskKind::AutoEnroll;
        let err = auto_enroll(&source, &request, &tx, &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("显式确认"));
    }
}

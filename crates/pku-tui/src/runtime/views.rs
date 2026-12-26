//! Each load produces one page or a single stage of the TA roster.
use crate::app::{App, View};
use crate::data::{DataSource, collect_courses};
use crate::domain::{
    Announcement, Assignment, AutoEnrollStatus, Course, CourseContentItem, CourseTableEntry,
    EnrollmentCourse, Replay, SettingsState, TaCourse, TaGradeTask, ThesisState,
};
use anyhow::{Context, Result};

pub(super) enum ViewData {
    Courses(Vec<Course>),
    Announcements(Vec<Announcement>, usize),
    Assignments {
        rows: Vec<Assignment>,
        incomplete: usize,
        grades_incomplete: usize,
    },
    Contents(Vec<CourseContentItem>),
    Replays(Vec<Replay>),
    Table(Vec<CourseTableEntry>),
    Enrollment(Vec<EnrollmentCourse>, AutoEnrollStatus),
    TaCourses(Vec<TaCourse>),
    TaGrades(Vec<TaGradeTask>),
    Thesis(ThesisState),
    Settings(SettingsState),
    Local,
}

pub(super) async fn load_view<D: DataSource>(
    source: &D,
    view: View,
    course_id: Option<String>,
) -> Result<ViewData> {
    let scoped_course = || course_id.as_deref().context("请先选择课程");
    Ok(match view {
        View::Courses => ViewData::Courses(source.courses().await?),
        View::Announcements => {
            let (items, failed) = collect_courses(source.courses().await?, |id| async move {
                source.announcements(&id).await
            })
            .await?;
            ViewData::Announcements(items.into_iter().flatten().collect(), failed)
        }
        View::Assignments => {
            let (feeds, failed) = collect_courses(source.courses().await?, |id| async move {
                source.assignments(&id).await
            })
            .await?;
            ViewData::Assignments {
                incomplete: failed + feeds.iter().filter(|feed| feed.incomplete).count(),
                grades_incomplete: feeds.iter().filter(|feed| feed.grades_incomplete).count(),
                rows: feeds.into_iter().flat_map(|feed| feed.rows).collect(),
            }
        }
        View::CourseContent => ViewData::Contents(source.course_contents(scoped_course()?).await?),
        View::Downloads => ViewData::Replays(source.replays(scoped_course()?).await?),
        View::CourseTable => ViewData::Table(source.course_table().await?),
        View::Enrollment => ViewData::Enrollment(
            source.enrollment_courses().await?,
            source.auto_enroll_status().await?,
        ),
        View::TaGrading => match course_id.as_deref() {
            Some(id) => ViewData::TaGrades(source.ta_grades(id).await?),
            None => ViewData::TaCourses(source.ta_courses().await?),
        },
        View::Thesis => ViewData::Thesis(source.thesis().await?),
        View::Settings => ViewData::Settings(source.settings().await?),
        View::Tasks | View::Help => ViewData::Local,
    })
}

pub(super) fn apply_view_data<D: DataSource>(
    app: &mut App<D>,
    course_id: Option<String>,
    data: ViewData,
) {
    let mut report = |name: &str, failed: usize| {
        if failed > 0 {
            app.push_status(format!("{name}有 {failed} 门课程加载失败，按 r 重试"));
        }
    };
    match data {
        ViewData::Courses(items) => app.set_courses(items),
        ViewData::Announcements(items, failed) => {
            report("公告", failed);
            app.set_announcements(items);
        }
        ViewData::Assignments {
            rows,
            incomplete,
            grades_incomplete,
        } => {
            let mut errors = Vec::new();
            if incomplete > 0 {
                errors.push(format!("{incomplete} 门课的作业"));
            }
            if grades_incomplete > 0 {
                errors.push(format!("{grades_incomplete} 门课的成绩"));
            }
            if !errors.is_empty() {
                app.push_status(format!("{}可能不完整，按 r 重试", errors.join("、")));
            }
            app.set_assignments(rows);
        }
        ViewData::Contents(items) => app.set_contents_for(course_id, items),
        ViewData::Replays(items) => app.set_replays_for(course_id, items),
        ViewData::Table(items) => app.set_course_table(items),
        ViewData::Enrollment(items, status) => {
            app.set_enrollment(items);
            app.set_auto_enroll(status);
        }
        ViewData::TaCourses(items) => app.set_ta_courses(items),
        ViewData::TaGrades(items) => app.set_ta_grades_for(course_id, items),
        ViewData::Thesis(state) => app.set_thesis(state),
        ViewData::Settings(state) => app.set_settings(state),
        ViewData::Local => {}
    }
}

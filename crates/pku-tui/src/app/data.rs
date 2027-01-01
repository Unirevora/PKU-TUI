use super::{App, View, settings_items};
use crate::data::DataSource;
use crate::domain::{
    Announcement, Assignment, Course, CourseContentItem, CourseTableEntry, EnrollmentCourse,
    Replay, TaGradeTask, TaskProgress, ThesisItem,
};

/// Unfiltered lists borrow the backing slice. A search stores only matching row indices.
pub(crate) struct Rows<'a, T> {
    items: &'a [T],
    indices: Option<&'a [usize]>,
}

impl<'a, T> Rows<'a, T> {
    pub fn len(&self) -> usize {
        self.indices.map_or(self.items.len(), <[usize]>::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&'a T> {
        let raw = match self.indices {
            Some(indices) => *indices.get(index)?,
            None => index,
        };
        self.items.get(raw)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a T> + '_ {
        (0..self.len()).map(|i| self.get(i).expect("valid visible row"))
    }
}

impl<D: DataSource> App<D> {
    fn filtered<'a, T>(
        &'a self,
        view: View,
        items: &'a [T],
        haystack: impl Fn(&T) -> String,
    ) -> Rows<'a, T> {
        self.filtered_by(view, items, haystack, None)
    }

    fn filtered_by<'a, T>(
        &'a self,
        view: View,
        items: &'a [T],
        haystack: impl Fn(&T) -> String,
        include: Option<&dyn Fn(&T) -> bool>,
    ) -> Rows<'a, T> {
        let query = &self.filters[view.index()];
        let indices = (!query.is_empty() || include.is_some()).then(|| {
            self.filtered_indices[view.index()]
                .get_or_init(|| {
                    let query = query.to_lowercase();
                    items
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| {
                            include.is_none_or(|test| test(item))
                                && (query.is_empty()
                                    || haystack(item).to_lowercase().contains(&query))
                        })
                        .map(|(index, _)| index)
                        .collect()
                })
                .as_slice()
        });
        Rows { items, indices }
    }

    pub(crate) fn visible_courses(&self) -> Rows<'_, Course> {
        self.filtered(View::Courses, &self.courses, |course| {
            format!(
                "{} {} {} {}",
                course.title,
                course.id,
                course.teachers.as_deref().unwrap_or_default(),
                course.term.as_deref().unwrap_or_default()
            )
        })
    }

    pub(crate) fn visible_announcements(&self) -> Rows<'_, Announcement> {
        let include =
            |item: &Announcement| Some(&item.course_id) == self.announcements_scope.as_ref();
        self.filtered_by(
            View::Announcements,
            &self.announcements,
            |item| {
                format!(
                    "{} {} {} {}",
                    self.course_name(&item.course_id),
                    item.title,
                    item.time.as_deref().unwrap_or_default(),
                    item.body.join(" ")
                )
            },
            if self.announcements_scope.is_some() {
                Some(&include)
            } else {
                None
            },
        )
    }

    pub(crate) fn visible_assignments(&self) -> Rows<'_, Assignment> {
        let graded_only = self.filters[View::Assignments.index()] == "已评分";
        let include = |item: &Assignment| {
            self.assignments_scope
                .as_ref()
                .is_none_or(|id| id == &item.course_id)
                && self.work_filter.includes(item)
                && (!graded_only || item.grade.is_some())
        };
        self.filtered_by(
            View::Assignments,
            &self.assignments,
            |item| {
                format!(
                    "{} {} {} {} {} {}",
                    self.course_name(&item.course_id),
                    item.title,
                    item.deadline.as_deref().unwrap_or_default(),
                    item.body.join(" "),
                    if item.grade_only() {
                        ""
                    } else if item.submitted {
                        "已提交"
                    } else {
                        "未提交"
                    },
                    item.grade
                        .as_ref()
                        .map(|grade| format!("已评分 成绩 {}", grade.label()))
                        .unwrap_or_default()
                )
            },
            if self.assignments_scope.is_some()
                || graded_only
                || self.work_filter != super::WorkFilter::All
            {
                Some(&include)
            } else {
                None
            },
        )
    }

    pub(crate) fn visible_contents(&self) -> Rows<'_, CourseContentItem> {
        self.filtered(View::CourseContent, &self.contents, |item| {
            format!(
                "{} {} {:?} {}",
                item.title,
                item.summary.as_deref().unwrap_or_default(),
                item.kind,
                item.attachments
                    .iter()
                    .map(|file| file.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
    }

    pub(crate) fn visible_replays(&self) -> Rows<'_, Replay> {
        self.filtered(View::Downloads, &self.replays, |item| {
            format!(
                "{} {} {}",
                item.title,
                item.duration.as_deref().unwrap_or_default(),
                if item.downloaded {
                    "已下载"
                } else {
                    "未下载"
                }
            )
        })
    }

    pub fn change_week(&mut self, delta: i16) {
        let max = self
            .table
            .iter()
            .flat_map(|entry| week_ranges(entry.weeks.as_deref()))
            .map(|(_, end, _)| end)
            .max()
            .unwrap_or(0);
        self.table_week = if delta == 0 {
            0
        } else {
            (i16::from(self.table_week) + delta).rem_euclid(i16::from(max) + 1) as u8
        };
        self.set_filter(self.filter().to_owned());
    }

    pub(crate) fn visible_table(&self) -> Rows<'_, CourseTableEntry> {
        let include =
            |entry: &CourseTableEntry| runs_in_week(entry.weeks.as_deref(), self.table_week);
        self.filtered_by(
            View::CourseTable,
            &self.table,
            |item| {
                format!(
                    "{} {} {} {}",
                    item.title,
                    item.location.as_deref().unwrap_or_default(),
                    item.weeks.as_deref().unwrap_or_default(),
                    item.day
                )
            },
            if self.table_week == 0 {
                None
            } else {
                Some(&include)
            },
        )
    }

    pub(crate) fn visible_enrollment(&self) -> Rows<'_, EnrollmentCourse> {
        self.filtered(View::Enrollment, &self.enrollment, |item| {
            format!(
                "{} {} {} {}",
                item.title,
                item.teachers.as_deref().unwrap_or_default(),
                item.note.as_deref().unwrap_or_default(),
                if item.selected { "已选" } else { "未选" }
            )
        })
    }

    pub(crate) fn visible_ta_grades(&self) -> Rows<'_, TaGradeTask> {
        self.filtered(View::TaGrading, &self.ta_grades, |item| {
            format!(
                "{} {} {}",
                item.title,
                item.column.as_deref().unwrap_or_default(),
                item.course_id
            )
        })
    }

    pub(crate) fn visible_thesis_results(&self) -> Rows<'_, ThesisItem> {
        self.filtered(View::Thesis, &self.thesis_results, |item| {
            format!(
                "{} {} {} {} {} {}",
                item.title,
                item.author,
                item.department,
                item.teacher_name,
                item.degree_type,
                item.degree_year
            )
        })
    }

    pub(crate) fn task_rows(&self) -> Rows<'_, TaskProgress> {
        self.filtered(View::Tasks, &self.tasks, |task| {
            format!(
                "{} {} {}",
                self.task_title(task),
                task.status.label(),
                task.message.as_deref().unwrap_or_default()
            )
        })
    }

    pub(crate) fn task_title<'a>(&'a self, task: &'a TaskProgress) -> &'a str {
        self.task_request(&task.id)
            .map(|r| r.title.as_str())
            .unwrap_or(&task.id)
    }

    pub(crate) fn current_task(&self) -> Option<&TaskProgress> {
        self.task_rows().get(self.selected_index())
    }

    pub(crate) fn visible_tasks(&self) -> Vec<(usize, &TaskProgress)> {
        let query = self.filters[View::Downloads.index()].to_lowercase();
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                query.is_empty()
                    || format!(
                        "{} {} {:?}",
                        self.task_requests
                            .get(&task.id)
                            .map(|request| request.title.as_str())
                            .unwrap_or(task.id.as_str()),
                        task.message.as_deref().unwrap_or_default(),
                        task.status
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .collect()
    }

    pub(crate) fn visible_len(&self, view: View) -> usize {
        match view {
            View::Courses => self.visible_courses().len(),
            View::Announcements => self.visible_announcements().len(),
            View::Assignments => self.visible_assignments().len(),
            View::CourseContent => self.visible_contents().len(),
            View::Downloads => self.visible_replays().len(),
            View::CourseTable => self.visible_table().len(),
            View::Enrollment => self.visible_enrollment().len(),
            View::TaGrading => self.visible_ta_grades().len(),
            View::Thesis => self.visible_thesis_results().len(),
            View::Settings => settings_items().count(),
            View::Tasks => self.task_rows().len(),
            View::Help => 0,
        }
    }
}

pub(crate) fn runs_in_week(weeks: Option<&str>, week: u8) -> bool {
    let mut ranges = week_ranges(weeks).peekable();
    ranges.peek().is_none()
        || ranges.any(|(start, end, parity)| {
            (start..=end).contains(&week) && parity.is_none_or(|n| week % 2 == n)
        })
}

fn week_ranges(weeks: Option<&str>) -> impl Iterator<Item = (u8, u8, Option<u8>)> + '_ {
    weeks
        .unwrap_or_default()
        .split([',', '，', '、'])
        .filter_map(|part| {
            let parity = if part.contains('单') {
                Some(1)
            } else if part.contains('双') {
                Some(0)
            } else {
                None
            };
            let token = part
                .trim()
                .trim_start_matches('第')
                .trim_end_matches(['周', '单', '双', '(', ')', '（', '）', ' ']);
            let (a, b) = token
                .split_once(['-', '~', '至', '–', '－'])
                .unwrap_or((token, token));
            let start = a.trim().parse().ok()?;
            let end = b.trim().parse().ok()?;
            (start > 0 && start <= end).then_some((start, end, parity))
        })
}

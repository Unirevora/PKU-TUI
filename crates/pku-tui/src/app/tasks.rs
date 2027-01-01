use super::{App, StatusLevel, View};
use crate::data::DataSource;
use crate::domain::{
    Attachment, ContentFile, CourseContentKind, TaskId, TaskKind, TaskProgress, TaskRequest,
    TaskStatus,
};

struct AttachmentList<'a> {
    id: &'a str,
    course_id: &'a str,
    title: &'a str,
    files: &'a [Attachment],
}

impl<D: DataSource> App<D> {
    pub(super) fn upsert_progress(&mut self, progress: TaskProgress) {
        let finished = matches!(
            progress.status,
            TaskStatus::Done | TaskStatus::Failed | TaskStatus::Cancelled
        );
        if self
            .task_request(&progress.id)
            .is_some_and(|r| r.kind == TaskKind::AutoEnroll)
        {
            self.auto_enroll.running = !finished;
            self.auto_enroll.task_id = (!finished).then(|| progress.id.clone());
            self.auto_enroll.attempts = progress.completed as u32;
            self.auto_enroll.message = progress.message.clone();
        }
        self.update_meter(&progress);
        let message = progress.message.clone();
        let id = progress.id.clone();
        if let Some(existing) = self.tasks.iter_mut().find(|task| task.id == id) {
            *existing = progress;
        } else {
            self.tasks.push(progress);
        }
        self.rows_changed(View::Tasks);
        if finished {
            let title = self
                .task_requests
                .get(&id)
                .map(|request| request.title.clone())
                .unwrap_or_else(|| id.clone());
            let level = match self
                .tasks
                .iter()
                .find(|task| task.id == id)
                .map(|task| task.status)
            {
                Some(TaskStatus::Done) => StatusLevel::Success,
                Some(TaskStatus::Failed) => StatusLevel::Error,
                _ => StatusLevel::Warning,
            };
            self.push_status_level(
                message.unwrap_or_else(|| format!("任务结束：{title}")),
                level,
            );
        }
    }

    fn attachment_list(&self) -> Option<AttachmentList<'_>> {
        let i = self.selected_index();
        let (id, course_id, title, files) = match self.view {
            View::Announcements => {
                let row = self.visible_announcements().get(i)?;
                (&row.id, &row.course_id, &row.title, &row.attachments)
            }
            View::Assignments => {
                let row = self.visible_assignments().get(i)?;
                (&row.id, &row.course_id, &row.title, &row.attachments)
            }
            View::CourseContent => {
                let row = self.visible_contents().get(i)?;
                (&row.id, &row.course_id, &row.title, &row.attachments)
            }
            _ => return None,
        };
        Some(AttachmentList {
            id,
            course_id,
            title,
            files,
        })
    }

    pub(crate) fn attachments(&self) -> &[Attachment] {
        self.attachment_list().map_or(&[], |list| list.files)
    }

    fn next_task_id(&mut self) -> TaskId {
        self.task_seq = self.task_seq.wrapping_add(1);
        format!("task-{}", self.task_seq)
    }

    pub(super) fn make_request(
        &mut self,
        kind: TaskKind,
        title: impl Into<String>,
        course_id: Option<String>,
        target_id: Option<String>,
        params: Vec<(String, String)>,
    ) -> TaskRequest {
        TaskRequest {
            id: self.next_task_id(),
            kind,
            title: title.into(),
            course_id,
            target_id,
            params,
        }
    }

    pub(super) fn download_replay_request(&mut self) -> Option<TaskRequest> {
        if self.view == View::Downloads {
            let replay = self.visible_replays().get(self.selected_index())?;
            return Some(self.make_request(
                TaskKind::DownloadReplay,
                format!("下载回放：{}", replay.title),
                Some(replay.course_id.clone()),
                Some(replay.id.clone()),
                vec![("url".into(), replay.url.clone())],
            ));
        }
        let content = self.visible_contents().get(self.selected_index())?;
        if content.kind != CourseContentKind::Video {
            return None;
        }
        let url = content.url.clone()?;
        Some(self.make_request(
            TaskKind::DownloadReplay,
            format!("下载回放：{}", content.title),
            Some(content.course_id.clone()),
            Some(content.id.clone()),
            vec![("url".into(), url)],
        ))
    }

    pub(super) fn download_content_request(&mut self) -> Option<TaskRequest> {
        let content = self.visible_contents().get(self.selected_index())?;
        let files = content.download_files();
        if files.is_empty() {
            return None;
        }
        let action = if content.file_count() == 0 {
            "保存正文"
        } else {
            "下载内容"
        };
        Some(self.make_request(
            TaskKind::DownloadContent(files),
            format!("{action}：{}", content.title),
            Some(content.course_id.clone()),
            Some(content.id.clone()),
            Vec::new(),
        ))
    }

    pub(crate) fn content_task(
        &self,
        item: &crate::domain::CourseContentItem,
    ) -> Option<&TaskProgress> {
        self.tasks.iter().rev().find(|task| {
            self.task_request(&task.id).is_some_and(|request| {
                matches!(request.kind, TaskKind::DownloadContent(_))
                    && request.course_id.as_ref() == Some(&item.course_id)
                    && request.target_id.as_ref() == Some(&item.id)
            })
        })
    }

    pub(super) fn download_all_attachments_request(&mut self) -> Option<TaskRequest> {
        let list = self
            .attachment_list()
            .filter(|list| !list.files.is_empty())?;
        // Only a whole course-content download should update its list status.
        let target = if self.view == View::CourseContent {
            list.id.to_owned()
        } else {
            format!("{:?}:{}", self.view, list.id)
        };
        let files = list
            .files
            .iter()
            .cloned()
            .map(ContentFile::Attachment)
            .collect();
        Some(self.make_request(
            TaskKind::DownloadContent(files),
            format!("下载全部附件：{}", list.title),
            Some(list.course_id.to_owned()),
            Some(target),
            Vec::new(),
        ))
    }

    pub(super) fn download_attachment_request(&mut self, index: usize) -> Option<TaskRequest> {
        let list = self.attachment_list()?;
        let attachment = list.files.get(index)?;
        Some(self.make_request(
            TaskKind::DownloadAttachment,
            format!("下载附件：{}", attachment.name),
            Some(list.course_id.to_owned()),
            Some(format!("{:?}:{}:{index}", self.view, list.id)),
            vec![
                ("url".into(), attachment.url.clone()),
                ("name".into(), attachment.name.clone()),
            ],
        ))
    }

    pub(super) fn submit_assignment_request(&mut self) -> Option<TaskRequest> {
        let assignment = self.visible_assignments().get(self.selected_index())?;
        if !assignment.can_submit() {
            return None;
        }
        Some(self.make_request(
            TaskKind::SubmitAssignment,
            assignment.title.clone(),
            Some(assignment.course_id.clone()),
            Some(assignment.id.clone()),
            Vec::new(),
        ))
    }

    pub(super) fn enrollment_request(&mut self) -> Option<TaskRequest> {
        let course = self.visible_enrollment().get(self.selected_index())?;
        if course.selected {
            return None;
        }
        Some(self.make_request(
            TaskKind::SelectCourse,
            format!(
                "{} · {} · {} 班",
                course.title,
                course.teachers.as_deref().unwrap_or_default(),
                course.id
            ),
            None,
            Some(course.id.clone()),
            vec![
                ("name".into(), course.title.clone()),
                (
                    "teacher".into(),
                    course.teachers.clone().unwrap_or_default(),
                ),
                ("class_id".into(), course.id.clone()),
            ],
        ))
    }

    pub(super) fn ta_request(&mut self, upload: bool) -> Option<TaskRequest> {
        let task = self.visible_ta_grades().get(self.selected_index())?;
        let kind = if upload {
            TaskKind::TaUploadGrades
        } else {
            TaskKind::TaDownloadGrades
        };
        Some(self.make_request(
            kind,
            task.title.clone(),
            Some(task.course_id.clone()),
            Some(task.id.clone()),
            vec![("column_id".into(), task.id.clone())],
        ))
    }

    pub(super) fn download_submission_request(&mut self) -> Option<TaskRequest> {
        let assignment = self.visible_assignments().get(self.selected_index())?;
        if !assignment.submitted {
            return None;
        }
        let outdir = if self.settings.cache_dir.is_empty() {
            "downloads".to_string()
        } else {
            self.settings.cache_dir.clone()
        };
        Some(self.make_request(
            TaskKind::DownloadSubmission,
            format!("下载本人提交：{}", assignment.title),
            Some(assignment.course_id.clone()),
            Some(assignment.id.clone()),
            vec![("outdir".into(), outdir)],
        ))
    }

    pub(super) fn thesis_download_request(&mut self) -> Option<TaskRequest> {
        let item = self.visible_thesis_results().get(self.selected_index())?;
        Some(self.make_request(
            TaskKind::ThesisDownload,
            format!("下载论文：{}", item.title),
            None,
            Some(item.keyid.clone()),
            vec![("keyword".into(), self.thesis_query.clone())],
        ))
    }
}

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub term: Option<String>,
    pub teachers: Option<String>,
}

/// Split only a recognized trailing semester. Course variants like (B) (一) are part of the title.
pub(crate) fn split_course_term(name: &str) -> (&str, Option<&str>) {
    let name = name.trim();
    let suffix = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('('))
        .or_else(|| name.strip_suffix('）')?.rsplit_once('（'));
    let Some((title, term)) = suffix else {
        return (name, None);
    };
    let (title, term) = (title.trim_end(), term.trim());
    let is_year = |s: &str| matches!(s.len(), 2 | 4) && s.bytes().all(|b| b.is_ascii_digit());
    let mut fields = term.split('-');
    let numeric = matches!(
        (fields.next(), fields.next(), fields.next(), fields.next()),
        (Some(a), Some(b), Some("1" | "2" | "3"), None) if is_year(a) && is_year(b)
    );
    if !title.is_empty() && (numeric || term.ends_with("学期") || term.ends_with("学年")) {
        (title, Some(term))
    } else {
        (name, None)
    }
}

#[test]
fn course_term_requires_a_recognizable_suffix() {
    for title in [
        "高等数学 (B) (一)",
        "数学（实践）",
        "数学(上) 专题",
        "数学(秋季学期",
    ] {
        assert_eq!(split_course_term(title), (title, None));
    }
    assert_eq!(
        split_course_term("数学（实践） （26-27学年第1学期）"),
        ("数学（实践）", Some("26-27学年第1学期"))
    );
    assert_eq!(
        split_course_term("数学 (2026-2027-1)"),
        ("数学", Some("2026-2027-1"))
    );
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub time: Option<String>,
    pub body: Vec<String>,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub deadline: Option<String>,
    pub submitted: bool,
    pub grade: Option<Grade>,
    pub body: Vec<String>,
    pub attachments: Vec<Attachment>,
}

impl Assignment {
    pub fn grade_only(&self) -> bool {
        self.grade.as_ref().is_some_and(|grade| grade.standalone)
    }

    pub fn can_submit(&self) -> bool {
        !self.submitted && self.grade.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grade {
    pub score: String,
    pub possible: Option<String>,
    /// A gradebook entry with no unambiguous assignment, e.g. a midterm exam.
    pub standalone: bool,
}

impl Grade {
    pub fn label(&self) -> String {
        match &self.possible {
            Some(max) => format!("{} / {max}", self.score),
            None => self.score.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseTableEntry {
    pub day: u8,
    pub start: u8,
    pub end: u8,
    pub title: String,
    pub location: Option<String>,
    pub weeks: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "real"), allow(dead_code))]
pub enum LoginOutcome {
    Success,
    NeedOtp,
    Failed(String),
}

pub type TaskId = String;
impl TaskStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "等待",
            Self::Running => "运行中",
            Self::Done => "完成",
            Self::Failed => "失败",
            Self::Cancelled => "已停止",
        }
    }
    pub fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    DownloadReplay,
    DownloadContent(Vec<ContentFile>),
    DownloadAttachment,
    DownloadSubmission,
    SubmitAssignment,
    TaUploadGrades,
    TaDownloadGrades,
    SelectCourse,
    AutoEnroll,
    ThesisDownload,
    ClearCache,
    BarkTest,
    TtshituTest,
    SettingsInit,
    SettingsSet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRequest {
    pub id: TaskId,
    pub kind: TaskKind,
    pub title: String,
    pub course_id: Option<String>,
    pub target_id: Option<String>,
    pub params: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferUnit {
    Bytes,
    Segments,
    Merge,
    Files,
    Pages,
}

/// A single continuous transfer. A batch keeps its file count in TaskProgress.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferSample {
    pub unit: TransferUnit,
    pub part: usize,
    pub done: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskProgress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferSample>,
    pub id: TaskId,
    pub status: TaskStatus,
    pub completed: u64,
    pub total: Option<u64>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskEvent {
    Started(TaskProgress),
    Progress(TaskProgress),
    Finished(TaskProgress),
    Log { id: Option<TaskId>, message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub request: TaskRequest,
    pub progress: TaskProgress,
    pub logs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CourseContentKind {
    File,
    Folder,
    Document,
    Video,
    Assignment,
    Link,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseContentItem {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub kind: CourseContentKind,
    pub summary: Option<String>,
    pub attachments: Vec<Attachment>,
    pub url: Option<String>,
}

/// Snapshot the selected row before a course switch or refresh can replace it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentFile {
    Main { title: String, url: Option<String> },
    Attachment(Attachment),
    Text { name: String, body: String },
}

pub(crate) fn content_text(summary: &str, link: Option<&str>) -> String {
    [Some(summary), link]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl CourseContentItem {
    pub fn file_count(&self) -> usize {
        usize::from(self.kind == CourseContentKind::File) + self.attachments.len()
    }

    pub fn has_text(&self) -> bool {
        self.summary
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || (self.kind == CourseContentKind::Link && self.url.is_some())
    }

    pub fn download_files(&self) -> Vec<ContentFile> {
        let mut files = Vec::with_capacity(self.file_count());
        if self.kind == CourseContentKind::File {
            files.push(ContentFile::Main {
                title: self.title.clone(),
                url: self.url.clone(),
            });
        }
        files.extend(
            self.attachments
                .iter()
                .cloned()
                .map(ContentFile::Attachment),
        );
        if files.is_empty() && self.has_text() {
            let link = self
                .url
                .as_deref()
                .filter(|_| self.kind == CourseContentKind::Link);
            let body = content_text(self.summary.as_deref().unwrap_or_default(), link);
            files.push(ContentFile::Text {
                name: format!("{}.txt", self.title),
                body,
            });
        }
        files
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub url: String,
    pub duration: Option<String>,
    pub size: Option<u64>,
    pub downloaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollmentCourse {
    pub id: String,
    pub title: String,
    pub teachers: Option<String>,
    pub capacity: Option<u32>,
    pub remaining: Option<u32>,
    pub selected: bool,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoEnrollStatus {
    pub running: bool,
    pub task_id: Option<TaskId>,
    pub message: Option<String>,
    pub attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaCourse {
    pub id: String,
    pub title: String,
    pub role: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaGradeEntry {
    pub student_id: String,
    pub name: Option<String>,
    pub score: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaGradeTask {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub column: Option<String>,
    pub entries: Vec<TaGradeEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisMilestone {
    pub name: String,
    pub deadline: Option<String>,
    pub completed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisState {
    pub title: Option<String>,
    pub stage: Option<String>,
    pub milestones: Vec<ThesisMilestone>,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisItem {
    pub keyid: String,
    pub title: String,
    pub author: String,
    pub department: String,
    pub teacher_name: String,
    pub degree_type: String,
    pub degree_year: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsState {
    pub config_path: String,
    pub cache_dir: String,
    pub cache_size: Option<u64>,
    pub secret_backend: Option<String>,
    pub username: Option<String>,
    pub bark_enabled: bool,
    pub bark_key: Option<String>,
    pub ttshitu_enabled: bool,
    pub ttshitu_key: Option<String>,
    pub ffmpeg_path: Option<String>,
}

/// Academic dates and deadlines use Beijing time, regardless of the terminal's time zone.
pub(crate) fn beijing_now() -> chrono::NaiveDateTime {
    chrono::Utc::now().naive_utc() + chrono::Duration::hours(8)
}

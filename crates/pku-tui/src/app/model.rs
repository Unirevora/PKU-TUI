use crate::domain::{Course, TaskId, TaskRequest, split_course_term};

pub const VIEW_COUNT: usize = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Courses,
    Announcements,
    Assignments,
    CourseContent,
    Downloads,
    Grades,
    CourseTable,
    Enrollment,
    TaGrading,
    Thesis,
    Tasks,
    Settings,
    Help,
}

impl View {
    pub const ALL: [View; VIEW_COUNT] = [
        View::Courses,
        View::Announcements,
        View::Assignments,
        View::CourseContent,
        View::Downloads,
        View::Grades,
        View::CourseTable,
        View::Enrollment,
        View::TaGrading,
        View::Thesis,
        View::Tasks,
        View::Settings,
        View::Help,
    ];

    pub const TAB_VIEWS: [View; VIEW_COUNT - 1] = [
        View::Announcements,
        View::Assignments,
        View::CourseContent,
        View::Downloads,
        View::Grades,
        View::CourseTable,
        View::Enrollment,
        View::TaGrading,
        View::Thesis,
        View::Tasks,
        View::Settings,
        View::Help,
    ];

    pub fn label(self) -> &'static str {
        match self {
            View::Courses => "课程",
            View::Announcements => "公告",
            View::Assignments => "作业",
            View::CourseContent => "课程内容",
            View::Downloads => "回放下载",
            View::Grades => "成绩",
            View::CourseTable => "课表",
            View::Enrollment => "选课",
            View::TaGrading => "TA 登分",
            View::Thesis => "学位论文",
            View::Tasks => "任务",
            View::Settings => "设置",
            View::Help => "帮助",
        }
    }

    pub fn tab_label(self) -> &'static str {
        match self {
            View::Courses => "课程",
            View::Announcements => "公告",
            View::Assignments => "作业",
            View::CourseContent => "内容",
            View::Downloads => "回放",
            View::Grades => "成绩",
            View::CourseTable => "课表",
            View::Enrollment => "选课",
            View::TaGrading => "TA",
            View::Thesis => "论文",
            View::Tasks => "任务",
            View::Settings => "设置",
            View::Help => "帮助",
        }
    }

    pub fn index(self) -> usize {
        match self {
            View::Courses => 0,
            View::Announcements => 1,
            View::Assignments => 2,
            View::CourseContent => 3,
            View::Downloads => 4,
            View::Grades => 5,
            View::CourseTable => 6,
            View::Enrollment => 7,
            View::TaGrading => 8,
            View::Thesis => 9,
            View::Tasks => 10,
            View::Settings => 11,
            View::Help => 12,
        }
    }

    pub fn from_index(index: usize) -> Option<View> {
        View::ALL.get(index).copied()
    }

    pub fn next(self) -> View {
        let tabs = View::TAB_VIEWS;
        let position = tabs.iter().position(|view| *view == self).unwrap_or(0);
        tabs[(position + 1) % tabs.len()]
    }

    pub fn prev(self) -> View {
        let tabs = View::TAB_VIEWS;
        let position = tabs.iter().position(|view| *view == self).unwrap_or(0);
        tabs[(position + tabs.len() - 1) % tabs.len()]
    }

    pub fn has_course_picker(self) -> bool {
        self.is_course_scoped() || self.supports_all_courses() || self == View::TaGrading
    }

    pub fn supports_all_courses(self) -> bool {
        matches!(self, View::Announcements | View::Assignments)
    }

    pub fn is_course_scoped(self) -> bool {
        matches!(self, View::CourseContent | View::Downloads)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsItem {
    ShowCourseTerm,
    Theme,
    SystemPath,
    Username,
    Password,
    TtshituUsername,
    TtshituPassword,
    BarkToken,
    SecretBackend,
    InitConfig,
    BarkTest,
    TtshituTest,
    ClearCache,
    Ffmpeg,
}

impl SettingsItem {
    pub fn label(self) -> &'static str {
        match self {
            Self::ShowCourseTerm => "课程学期",
            Self::Theme => "界面主题",
            Self::SystemPath => "加入用户 PATH",
            Self::Username => "登录学号",
            Self::Password => "登录密码",
            Self::SecretBackend => "密钥保存方式",
            Self::InitConfig => "重新配置登录",
            Self::BarkToken => "Bark 推送密钥",
            Self::BarkTest => "发送测试通知",
            Self::TtshituUsername => "识图账号",
            Self::TtshituPassword => "识图密码",
            Self::TtshituTest => "测试验证码识别",
            Self::ClearCache => "清理缓存",
            Self::Ffmpeg => "FFmpeg",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::ShowCourseTerm => "在课程名后显示学期。",
            Self::Theme => "选择深色或浅色。正常模式下会记住这项偏好。",
            Self::SystemPath => "将程序所在目录加入 Windows 用户 PATH，重开终端后生效。",
            Self::Username => "下次登录教学网时使用这个学号。",
            Self::Password => "输入新密码以更新登录凭据。原密码不会显示。",
            Self::SecretBackend => "选择登录密码和服务密钥的保存位置。",
            Self::InitConfig => "重新填写学号和密码，保留其他设置。",
            Self::TtshituUsername => "填写 ttshitu 账号，用于识别选课验证码。",
            Self::TtshituPassword => "更新验证码识别服务的密码。",
            Self::TtshituTest => "确认后用内置样图测试识别，可能消耗一次额度。",
            Self::BarkToken => "填写 Bark 设备密钥，用于接收推送。密钥不会显示。",
            Self::BarkTest => "向已配置的 Bark 设备发送一条测试通知。",
            Self::ClearCache => "清理课程缓存和未完成的回放分片，保留成片、作业和登录会话。",
            Self::Ffmpeg => {
                "检测到 FFmpeg 时将 HLS 回放转为 MP4，否则合并保存为 TS。MP4 直链无需转换。"
            }
        }
    }

    pub fn action_label(self) -> &'static str {
        match self {
            Self::ShowCourseTerm | Self::Theme | Self::SystemPath | Self::SecretBackend => "选择",
            Self::Username
            | Self::Password
            | Self::TtshituUsername
            | Self::TtshituPassword
            | Self::BarkToken => "编辑",
            Self::BarkTest => "发送",
            Self::TtshituTest => "测试",
            Self::InitConfig => "配置",
            Self::ClearCache => "清理",
            Self::Ffmpeg => "只读",
        }
    }

    pub fn attr(self) -> Option<&'static str> {
        match self {
            SettingsItem::Username => Some("username"),
            SettingsItem::Password => Some("password"),
            SettingsItem::TtshituUsername => Some("ttshitu.username"),
            SettingsItem::TtshituPassword => Some("ttshitu.password"),
            SettingsItem::BarkToken => Some("bark.token"),
            SettingsItem::SecretBackend => Some("secret-backend"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsRow {
    Section(&'static str),
    Item(SettingsItem),
}

pub const SETTINGS_ROWS: &[SettingsRow] = &[
    SettingsRow::Section("界面与系统"),
    SettingsRow::Item(SettingsItem::ShowCourseTerm),
    SettingsRow::Item(SettingsItem::Theme),
    SettingsRow::Item(SettingsItem::SystemPath),
    SettingsRow::Section("账号与安全"),
    SettingsRow::Item(SettingsItem::Username),
    SettingsRow::Item(SettingsItem::Password),
    SettingsRow::Item(SettingsItem::SecretBackend),
    SettingsRow::Item(SettingsItem::InitConfig),
    SettingsRow::Section("扩展服务"),
    SettingsRow::Item(SettingsItem::BarkToken),
    SettingsRow::Item(SettingsItem::BarkTest),
    SettingsRow::Item(SettingsItem::TtshituUsername),
    SettingsRow::Item(SettingsItem::TtshituPassword),
    SettingsRow::Item(SettingsItem::TtshituTest),
    SettingsRow::Section("缓存与回放"),
    SettingsRow::Item(SettingsItem::ClearCache),
    SettingsRow::Item(SettingsItem::Ffmpeg),
];

/// Keyboard navigation follows the same order as rendering and mouse hits.
pub fn settings_items() -> impl Iterator<Item = SettingsItem> {
    SETTINGS_ROWS.iter().filter_map(|row| match row {
        SettingsRow::Item(item) => Some(*item),
        SettingsRow::Section(_) => None,
    })
}

pub fn settings_row_index(item: SettingsItem) -> usize {
    SETTINGS_ROWS
        .iter()
        .position(|row| matches!(row, SettingsRow::Item(candidate) if *candidate == item))
        .unwrap_or(0)
}

pub fn settings_dropdown_options(
    item: SettingsItem,
) -> Option<&'static [(&'static str, &'static str)]> {
    const SHOW_TERM: &[(&str, &str)] = &[("false", "隐藏"), ("true", "显示")];
    const THEME: &[(&str, &str)] = &[("dark", "深色"), ("light", "浅色")];
    const PATH: &[(&str, &str)] = &[("false", "关闭"), ("true", "开启")];
    const SECRET: &[(&str, &str)] = &[("keyring", "系统钥匙串"), ("plaintext", "明文配置文件")];
    match item {
        SettingsItem::ShowCourseTerm => Some(SHOW_TERM),
        SettingsItem::Theme => Some(THEME),
        SettingsItem::SystemPath => Some(PATH),
        SettingsItem::SecretBackend => Some(SECRET),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppAction {
    None,
    Quit,
    Refresh,
    LoadCourse(String),
    SubmitOtp(String),
    RetryLogin,
    RunTask(TaskRequest),
    StopTask(TaskId),
    SearchThesis(String),
    LoadView(View),
    #[cfg(feature = "real")]
    RunCommand(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiButton {
    DownloadReplay,
    DownloadAttachment,
    DownloadSubmission,
    SubmitAssignment,
    SelectCourse,
    DropCourse,
    StartAutoEnroll,
    StopAutoEnroll,
    StopSelectedTask,
    TaUploadGrades,
    TaDownloadGrades,
    ThesisDownload,
    ClearCache,
    BarkTest,
    TtshituTest,
    SearchThesis,
    InitConfig,
    EditConfig,
    ToggleCourseTerm,
    ToggleTheme,
    RetryLogin,
    QuitLogin,
    Confirm,
    Cancel,
    SubmitInput,
    CancelInput,
    RetryView,
}

impl UiButton {
    pub fn label(self) -> &'static str {
        match self {
            UiButton::DownloadReplay => "下载回放",
            UiButton::DownloadAttachment => "下载附件",
            UiButton::DownloadSubmission => "下载本人提交",
            UiButton::SubmitAssignment => "提交作业",
            UiButton::SelectCourse => "选课",
            UiButton::DropCourse => "退选(不支持)",
            UiButton::StartAutoEnroll => "启动自动补退选",
            UiButton::StopSelectedTask => "停止任务",
            UiButton::StopAutoEnroll => "停止自动补退选",
            UiButton::TaUploadGrades => "登分",
            UiButton::TaDownloadGrades => "下载待批提交",
            UiButton::ThesisDownload => "下载论文材料",
            UiButton::ClearCache => "清缓存",
            UiButton::BarkTest => "Bark",
            UiButton::TtshituTest => "ttshitu",
            UiButton::SearchThesis => "检索论文",
            UiButton::InitConfig => "初始化",
            UiButton::EditConfig => "编辑",
            UiButton::ToggleCourseTerm => "显示学期",
            UiButton::ToggleTheme => "主题",
            UiButton::RetryLogin => "重试登录",
            UiButton::QuitLogin => "退出",
            UiButton::Confirm => "确认",
            UiButton::Cancel => "取消",
            UiButton::SubmitInput => "提交",
            UiButton::CancelInput => "取消",
            UiButton::RetryView => "重试加载",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Unknown,
    Authenticated,
    NeedOtp,
    Failed,
}

impl SessionState {
    pub fn label(self) -> &'static str {
        match self {
            SessionState::Unknown => "未连接",
            SessionState::Authenticated => "已登录",
            SessionState::NeedOtp => "待验证码",
            SessionState::Failed => "登录失败",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StatusEntry {
    pub message: String,
    pub level: StatusLevel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OtpModal {
    pub open: bool,
    pub input: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConfirmDialog {
    pub title: String,
    pub message: String,
    pub request: TaskRequest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InputPurpose {
    ThesisSearch,
    AssignmentFiles(TaskRequest),
    TaGrade(TaskRequest),
    ConfigInit,
    ConfigSet(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InputField {
    pub label: String,
    pub value: String,
    pub secret: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InputModal {
    pub title: String,
    pub hint: String,
    pub purpose: InputPurpose,
    pub fields: Vec<InputField>,
    pub active: usize,
}

pub fn course_teacher_label(course: &Course) -> String {
    course
        .teachers
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("未提供")
        .to_string()
}

pub fn course_term_label(course: &Course) -> String {
    course
        .term
        .as_deref()
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .or_else(|| split_course_term(&course.title).1)
        .unwrap_or("未提供")
        .to_owned()
}

pub fn course_display_title(course: &Course, show_term: bool) -> String {
    let (title, embedded_term) = split_course_term(&course.title);
    if !show_term {
        return title.to_owned();
    }
    if let Some(term) = course.term.as_deref().map(str::trim)
        && !term.is_empty()
        && embedded_term != Some(term)
        && !title.contains(term)
    {
        return format!("{title} ({term})");
    }
    course.title.clone()
}

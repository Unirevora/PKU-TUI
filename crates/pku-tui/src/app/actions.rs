use super::{
    App, AppAction, ConfirmDialog, InputField, InputModal, InputPurpose, SettingsItem, UiButton,
    View,
};
use crate::data::DataSource;
use crate::domain::{CourseContentKind, TaskKind, TaskRequest};

struct ConfigEditSpec {
    title: &'static str,
    hint: &'static str,
    label: &'static str,
    secret: bool,
}

fn config_edit_spec(attr: &str) -> ConfigEditSpec {
    match attr {
        "username" => ConfigEditSpec {
            title: "修改登录学号",
            hint: "保存后，下次登录时使用新学号。",
            label: "学号",
            secret: false,
        },
        "password" => ConfigEditSpec {
            title: "修改登录密码",
            hint: "输入新的教学网登录密码。",
            label: "新密码",
            secret: true,
        },
        "ttshitu.username" => ConfigEditSpec {
            title: "修改验证码识图账号",
            hint: "用于自动识别选课验证码的识图平台账号。",
            label: "账号",
            secret: false,
        },
        "ttshitu.password" => ConfigEditSpec {
            title: "修改验证码识图密码",
            hint: "密码将按当前的密钥保存方式保存。",
            label: "密码",
            secret: true,
        },
        "bark.token" => ConfigEditSpec {
            title: "修改 Bark 推送密钥",
            hint: "填写 Bark 设备密钥。输入内容将隐藏。",
            label: "Token",
            secret: true,
        },
        "secret-backend" => ConfigEditSpec {
            title: "设置密钥保存方式",
            hint: "选择密钥保存方式：plaintext 或 keyring。",
            label: "密钥后端",
            secret: false,
        },
        _ => ConfigEditSpec {
            title: "编辑配置",
            hint: "输入新的配置值。",
            label: "值",
            secret: false,
        },
    }
}

fn modal_field_value(fields: &[InputField], index: usize) -> String {
    fields
        .get(index)
        .map(|field| field.value.clone())
        .unwrap_or_default()
}

impl<D: DataSource> App<D> {
    pub fn open_confirm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        request: TaskRequest,
    ) {
        self.confirm = Some(ConfirmDialog {
            title: title.into(),
            message: message.into(),
            request,
        });
    }

    pub fn resolve_confirm(&mut self, button: UiButton) -> AppAction {
        match button {
            UiButton::Confirm => {
                if let Some(dialog) = self.confirm.take() {
                    self.push_status(format!("确认：{}", dialog.title));
                    let mut request = dialog.request;
                    request.params.retain(|(name, _)| name != "confirmed");
                    request.params.push(("confirmed".into(), "true".into()));
                    AppAction::RunTask(request)
                } else {
                    AppAction::None
                }
            }
            UiButton::Cancel => {
                self.confirm = None;
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    pub fn open_thesis_search(&mut self) {
        self.input = Some(InputModal {
            title: "检索学位论文".into(),
            hint: "输入关键词后 Enter 检索；下载选中论文走任务面板。".into(),
            purpose: InputPurpose::ThesisSearch,
            fields: vec![InputField {
                label: "关键词".into(),
                value: self.thesis_query.clone(),
                secret: false,
            }],
            active: 0,
        });
    }

    pub fn open_config_init(&mut self) {
        self.input = Some(InputModal {
            title: "初始化配置".into(),
            hint: "学号/密码将写入配置；默认明文保存，可在设置页切换为 keyring。".into(),
            purpose: InputPurpose::ConfigInit,
            fields: vec![
                InputField {
                    label: "学号".into(),
                    value: self.settings.username.clone().unwrap_or_default(),
                    secret: false,
                },
                InputField {
                    label: "密码".into(),
                    value: String::new(),
                    secret: true,
                },
            ],
            active: 0,
        });
    }

    pub fn open_config_set_with_attr(&mut self, attr: &str) {
        let spec = config_edit_spec(attr);
        let value = match attr {
            "username" => self.settings.username.clone().unwrap_or_default(),
            "ttshitu.username" => self.settings.ttshitu_key.clone().unwrap_or_default(),
            "secret-backend" => self
                .settings
                .secret_backend
                .clone()
                .unwrap_or_else(|| "keyring".into()),
            _ => String::new(),
        };
        self.input = Some(InputModal {
            title: spec.title.into(),
            hint: spec.hint.into(),
            purpose: InputPurpose::ConfigSet(attr.to_owned()),
            fields: vec![InputField {
                label: spec.label.into(),
                value,
                secret: spec.secret,
            }],
            active: 0,
        });
    }

    pub fn submit_input(&mut self) -> AppAction {
        let Some(modal) = self.input.take() else {
            return AppAction::None;
        };
        match modal.purpose.clone() {
            InputPurpose::ThesisSearch => {
                let keyword = modal_field_value(&modal.fields, 0).trim().to_string();
                if keyword.is_empty() {
                    self.push_status("请输入论文检索关键词");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                self.thesis_query = keyword.clone();
                AppAction::SearchThesis(keyword)
            }
            InputPurpose::ConfigInit => {
                let username = modal_field_value(&modal.fields, 0).trim().to_string();
                let password = modal_field_value(&modal.fields, 1);
                if username.is_empty() || password.is_empty() {
                    self.push_status("请输入学号与密码");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                let request = self.make_request(
                    TaskKind::SettingsInit,
                    "初始化配置",
                    None,
                    None,
                    vec![
                        ("username".into(), username),
                        ("password".into(), password),
                        ("confirmed".into(), "true".into()),
                    ],
                );
                AppAction::RunTask(request)
            }
            InputPurpose::AssignmentFiles(mut request) => {
                let paths: Vec<_> = modal.fields[0]
                    .value
                    .split('|')
                    .map(|s| s.trim().trim_matches('"'))
                    .filter(|s| !s.is_empty())
                    .collect();
                if paths.is_empty()
                    || paths
                        .iter()
                        .any(|path| !std::path::Path::new(path).is_file())
                {
                    self.push_status("请检查文件路径，多个文件用 | 分隔");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                request.params.push(("files".into(), paths.join("|")));
                self.open_confirm(
                    "提交作业",
                    format!(
                        "确认向「{}」提交 {} 个文件？\n{}",
                        request.title,
                        paths.len(),
                        paths.join("\n")
                    ),
                    request,
                );
                AppAction::None
            }
            InputPurpose::TaGrade(mut request) => {
                let student = modal.fields[0].value.trim();
                let score = modal.fields[1].value.trim();
                if student.is_empty()
                    || !score
                        .parse::<f64>()
                        .is_ok_and(|n| n.is_finite() && n >= 0.0)
                {
                    self.push_status("请填写学生 ID 和有效分数");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                request.params.extend([
                    ("student".into(), student.into()),
                    ("score".into(), score.into()),
                ]);
                self.open_confirm(
                    "TA 登分",
                    format!(
                        "确认将「{}」中学生 {student} 的成绩登记为 {score} 分？",
                        request.title
                    ),
                    request,
                );
                AppAction::None
            }
            InputPurpose::ConfigSet(attr) => {
                let value = modal_field_value(&modal.fields, 0);
                if value.is_empty() {
                    self.push_status("请输入新的配置值");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                if attr == "secret-backend" && !matches!(value.as_str(), "plaintext" | "keyring") {
                    self.push_status("密钥后端只能是 plaintext 或 keyring");
                    self.input = Some(modal);
                    return AppAction::None;
                }
                let title = config_edit_spec(&attr).title;
                let request = self.make_request(
                    TaskKind::SettingsSet,
                    title,
                    None,
                    None,
                    vec![
                        ("attr".into(), attr),
                        ("value".into(), value),
                        ("confirmed".into(), "true".into()),
                    ],
                );
                AppAction::RunTask(request)
            }
        }
    }

    pub fn primary_button(&self) -> Option<UiButton> {
        if self.view_error(self.view).is_some() {
            return Some(UiButton::RetryView);
        }
        match self.view {
            View::Announcements => {
                (!self.attachments().is_empty()).then_some(UiButton::DownloadAllAttachments)
            }
            View::Assignments => self
                .visible_assignments()
                .get(self.selected_index())
                .filter(|item| item.submitted || item.can_submit())
                .map(|item| {
                    if item.submitted {
                        UiButton::DownloadSubmission
                    } else {
                        UiButton::SubmitAssignment
                    }
                }),
            View::CourseContent => {
                self.visible_contents()
                    .get(self.selected_index())
                    .and_then(|content| {
                        if content.kind == CourseContentKind::Video && content.url.is_some() {
                            Some(UiButton::DownloadReplay)
                        } else if content.kind == CourseContentKind::File {
                            Some(UiButton::DownloadContent)
                        } else if !content.attachments.is_empty() {
                            Some(UiButton::DownloadAllAttachments)
                        } else {
                            content.has_text().then_some(UiButton::SaveContentText)
                        }
                    })
            }
            View::Downloads => self
                .visible_replays()
                .get(self.selected_index())
                .filter(|replay| !replay.downloaded)
                .map(|_| UiButton::DownloadReplay),
            View::Enrollment => {
                if self.auto_enroll.running {
                    Some(UiButton::StopAutoEnroll)
                } else {
                    self.visible_enrollment()
                        .get(self.selected_index())
                        .filter(|course| !course.selected)
                        .map(|_| UiButton::SelectCourse)
                }
            }
            View::TaGrading => self
                .visible_ta_grades()
                .get(self.selected_index())
                .map(|_| UiButton::TaUploadGrades),
            View::Thesis => {
                if self.visible_thesis_results().is_empty() {
                    Some(UiButton::SearchThesis)
                } else {
                    self.visible_thesis_results()
                        .get(self.selected_index())
                        .map(|_| UiButton::ThesisDownload)
                }
            }
            View::Settings => match self.selected_settings_item() {
                SettingsItem::ShowCourseTerm => Some(UiButton::ToggleCourseTerm),
                SettingsItem::Theme => Some(UiButton::ToggleTheme),
                SettingsItem::SystemPath => None, // Only the explicit on/off menu may change PATH.
                SettingsItem::Username
                | SettingsItem::Password
                | SettingsItem::TtshituUsername
                | SettingsItem::TtshituPassword
                | SettingsItem::BarkToken
                | SettingsItem::SecretBackend => Some(UiButton::EditConfig),
                SettingsItem::InitConfig => Some(UiButton::InitConfig),
                SettingsItem::BarkTest => Some(UiButton::BarkTest),
                SettingsItem::TtshituTest => Some(UiButton::TtshituTest),
                SettingsItem::ClearCache => Some(UiButton::ClearCache),
                SettingsItem::Ffmpeg => None,
            },
            _ => None,
        }
    }

    pub(super) fn set_system_path(&mut self, enabled: bool) -> AppAction {
        if self.demo {
            self.push_status("演示模式不会更改用户 PATH");
        } else {
            match self.system_path.set(enabled) {
                Ok(message) => self.push_status(message),
                Err(error) => self.push_status_level(
                    format!("无法更新用户 PATH，{error:#}"),
                    super::StatusLevel::Error,
                ),
            }
        }
        AppAction::None
    }

    pub fn activate_button(&mut self, button: UiButton) -> AppAction {
        match button {
            UiButton::Confirm | UiButton::Cancel => self.resolve_confirm(button),
            UiButton::SubmitInput => self.submit_input(),
            UiButton::CancelInput => {
                self.input = None;
                AppAction::None
            }
            UiButton::RetryView => {
                let view = self.view;
                self.set_view_error(view, None);
                self.set_view_loading(view, true);
                AppAction::LoadView(view)
            }
            UiButton::SearchThesis => {
                self.open_thesis_search();
                AppAction::None
            }
            UiButton::InitConfig => {
                self.open_config_init();
                AppAction::None
            }
            UiButton::EditConfig => {
                if let Some(attr) = self.settings_edit_attr() {
                    self.open_config_set_with_attr(attr);
                } else {
                    self.push_status("当前设置项不可直接编辑");
                }
                AppAction::None
            }
            UiButton::DownloadSubmission => {
                let request = self.download_submission_request();
                self.run_or_status(request, "没有可下载的本人提交")
            }
            UiButton::RetryLogin => AppAction::RetryLogin,
            UiButton::QuitLogin => {
                self.quit = true;
                AppAction::Quit
            }
            UiButton::ToggleCourseTerm => {
                self.toggle_course_term();
                AppAction::None
            }
            UiButton::ToggleTheme => {
                self.toggle_theme();
                AppAction::None
            }
            UiButton::DownloadReplay => {
                let request = self.download_replay_request();
                self.run_or_status(request, "没有可下载的回放")
            }
            UiButton::DownloadContent | UiButton::SaveContentText => {
                let request = self.download_content_request();
                self.run_or_status(request, "这条内容没有可保存的文件或正文")
            }
            UiButton::DownloadAllAttachments => {
                let request = self.download_all_attachments_request();
                self.run_or_status(request, "没有可下载的附件")
            }
            UiButton::SubmitAssignment => {
                if let Some(request) = self.submit_assignment_request() {
                    self.input = Some(InputModal {
                        title: "提交作业".into(),
                        hint: "粘贴文件路径，多个文件用 | 分隔。下一步核对后提交。".into(),
                        purpose: InputPurpose::AssignmentFiles(request),
                        fields: vec![InputField {
                            label: "文件".into(),
                            value: String::new(),
                            secret: false,
                        }],
                        active: 0,
                    });
                } else {
                    self.push_status("没有可提交的作业");
                }
                AppAction::None
            }
            UiButton::SelectCourse => match self.enrollment_request() {
                Some(request) => {
                    self.open_confirm("选课", format!("确认选课「{}」？", request.title), request);
                    AppAction::None
                }
                None => {
                    self.push_status("没有可选课程");
                    AppAction::None
                }
            },
            UiButton::DropCourse => {
                self.push_status("教学网未公开退选 API，暂不支持退选");
                AppAction::None
            }
            UiButton::StartAutoEnroll => {
                let request =
                    self.make_request(TaskKind::AutoEnroll, "自动补退选", None, None, Vec::new());
                self.open_confirm(
                    "启动自动补退选",
                    "确认启动自动补退选？运行期间可随时停止。",
                    request,
                );
                AppAction::None
            }
            UiButton::StopSelectedTask => {
                if let Some(task) = self.current_task().filter(|t| t.status.active()) {
                    self.stop_task(task.id.clone())
                } else {
                    AppAction::None
                }
            }
            UiButton::StopAutoEnroll => {
                if let Some(task_id) = self.auto_enroll.task_id.clone() {
                    self.stop_task(task_id)
                } else {
                    self.push_status("自动补退选未在运行");
                    AppAction::None
                }
            }
            UiButton::TaUploadGrades => {
                if let Some(request) = self.ta_request(true) {
                    self.input = Some(InputModal {
                        title: "TA 登分".into(),
                        hint: "请填写详情列出的学生内部 ID 和分数，下一步核对。".into(),
                        purpose: InputPurpose::TaGrade(request),
                        fields: ["学生 ID", "分数"]
                            .into_iter()
                            .map(|label| InputField {
                                label: label.into(),
                                value: String::new(),
                                secret: false,
                            })
                            .collect(),
                        active: 0,
                    });
                } else {
                    self.push_status("没有可登分项目");
                }
                AppAction::None
            }
            UiButton::TaDownloadGrades => {
                if let Some(request) = self.ta_request(false) {
                    self.open_confirm(
                        "下载待批提交",
                        format!("将「{}」的待批作业下载到当前目录？", request.title),
                        request,
                    );
                } else {
                    self.push_status("没有可下载的提交");
                }
                AppAction::None
            }
            UiButton::ThesisDownload => {
                let request = self.thesis_download_request();
                self.run_or_status(request, "请先检索并选择论文")
            }
            UiButton::ClearCache => {
                let request =
                    self.make_request(TaskKind::ClearCache, "清理缓存", None, None, Vec::new());
                self.open_confirm(
                    "清理缓存",
                    "确认清理课程缓存和未完成的回放分片？已保存的视频、作业和登录会话会保留。",
                    request,
                );
                AppAction::None
            }
            UiButton::BarkTest => {
                let request =
                    self.make_request(TaskKind::BarkTest, "测试 Bark 推送", None, None, Vec::new());
                self.open_confirm("测试推送", "向当前 Bark 设备发送测试通知？", request);
                AppAction::None
            }
            UiButton::TtshituTest => {
                let request = self.make_request(
                    TaskKind::TtshituTest,
                    "测试 ttshitu 识别",
                    None,
                    None,
                    Vec::new(),
                );
                self.open_confirm(
                    "测试识图",
                    "将内置样图发送给 TT 识图，可能消耗一次识别额度。确认继续？",
                    request,
                );
                AppAction::None
            }
        }
    }

    pub(crate) fn download_attachment(&mut self, index: usize) -> AppAction {
        let request = self.download_attachment_request(index);
        self.run_or_status(request, "附件已变更，请重新选择")
    }

    fn run_or_status(&mut self, request: Option<TaskRequest>, missing_message: &str) -> AppAction {
        match request {
            Some(request) => AppAction::RunTask(request),
            None => {
                self.push_status(missing_message);
                AppAction::None
            }
        }
    }
}

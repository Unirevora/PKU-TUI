use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::campus::api::Client;
use crate::campus::api::blackboard::{
    Blackboard, CourseContentKind as UpstreamContentKind, CourseHandle,
};
use crate::campus::config::{self, Config, ConfigAttrs};
use crate::campus::utils;
use anyhow::{Context, Result, bail};
use futures_channel::mpsc::UnboundedSender;

use crate::data::DataSource;
use crate::domain::{
    Announcement, Assignment, Attachment, AutoEnrollStatus, Course, CourseContentItem,
    CourseTableEntry, EnrollmentCourse, Grade, LoginOutcome, Replay, SettingsState, TaCourse,
    TaGradeTask, TaskEvent, TaskKind, TaskProgress, TaskRequest, TaskStatus, ThesisItem,
    ThesisState, split_course_term,
};

mod assignment;
pub(crate) mod cache;
mod content;
mod elective;
mod network;
pub(crate) mod schedule;
mod settings;
mod ta;
pub(crate) mod thesis;
pub(crate) mod video;

#[derive(Debug)]
pub(super) struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("任务已取消")
    }
}

impl std::error::Error for Cancelled {}

pub(super) fn emit(progress: &UnboundedSender<TaskEvent>, event: TaskEvent) {
    let _ = progress.unbounded_send(event);
}

pub(super) fn snapshot(
    id: &str,
    status: TaskStatus,
    completed: u64,
    total: Option<u64>,
    message: Option<String>,
) -> TaskProgress {
    TaskProgress {
        id: id.to_owned(),
        status,
        completed,
        total,
        message,
    }
}

pub(super) fn cancelled_progress(id: &str) -> TaskProgress {
    snapshot(id, TaskStatus::Cancelled, 0, None, Some("已取消".into()))
}

pub(super) fn param<'a>(request: &'a TaskRequest, key: &str) -> Option<&'a str> {
    request
        .params
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

pub(super) fn required_param<'a>(request: &'a TaskRequest, key: &str) -> Result<&'a str> {
    param(request, key).with_context(|| format!("任务缺少参数 {key}"))
}

pub(super) fn outdir(request: &TaskRequest) -> PathBuf {
    param(request, "outdir")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn confirmed(request: &TaskRequest) -> bool {
    matches!(param(request, "confirmed"), Some("true" | "1" | "yes"))
}

pub(super) fn jobs(request: &TaskRequest) -> usize {
    param(request, "jobs")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(1, 64)
}

pub(super) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(Cancelled.into())
    } else {
        Ok(())
    }
}

pub(crate) async fn build_client(enable_cache: bool, username: &str) -> Result<Client> {
    utils::remove_legacy_session_file(&utils::cache_dir());
    let mut builder =
        network::client_builder()?.cookie_restore_path(Some(utils::user_agent_data_path(username)));
    if enable_cache {
        builder = builder
            .cache_ttl(Some(Duration::from_hours(1)))
            .download_artifact_ttl(Some(Duration::from_hours(24)));
    }
    builder.build().await.context("创建校园网络客户端失败")
}

#[derive(Clone)]
pub struct RealDataSource {
    config_path: PathBuf,
    force: bool,
    cfg: Option<Config>,
    client: Option<Client>,
    blackboard: Option<Rc<Blackboard>>,
    thesis_session: thesis::Session,
    courses: Vec<CourseHandle>,
    course_info: HashMap<String, (String, Option<String>)>,
    otp: Option<String>,
    otp_required: Option<bool>,
    session_valid: Option<bool>,
}

impl RealDataSource {
    pub fn new(config: Option<PathBuf>, force: bool) -> Self {
        Self {
            config_path: config.unwrap_or_else(utils::default_config_path),
            force,
            cfg: None,
            client: None,
            blackboard: None,
            thesis_session: Default::default(),
            courses: Vec::new(),
            course_info: HashMap::new(),
            otp: None,
            otp_required: None,
            session_valid: None,
        }
    }

    fn replace_config(&mut self, cfg: Config) {
        if self
            .cfg
            .as_ref()
            .is_none_or(|old| old.username != cfg.username || old.password != cfg.password)
        {
            self.thesis_session = Default::default();
        }
        self.cfg = Some(cfg);
    }

    async fn ensure_client(&mut self) -> Result<()> {
        if self.client.is_some() {
            return Ok(());
        }

        let cfg = config::read_cfg(&self.config_path)
            .await
            .with_context(|| format!("read config {}", self.config_path.display()))?;

        let client = build_client(!self.force, &cfg.username).await?;

        self.replace_config(cfg);
        self.client = Some(client);
        Ok(())
    }

    async fn try_login(&mut self, otp: Option<String>) -> Result<LoginOutcome> {
        if self.blackboard.is_some() {
            return Ok(LoginOutcome::Success);
        }

        self.ensure_client().await?;
        let cfg = self.cfg.as_ref().context("config not loaded")?.clone();
        let client = self.client.as_ref().context("client not built")?.clone();

        let need_login = if self.force {
            true
        } else {
            if self.session_valid.is_none() {
                self.session_valid = Some(client.blackboard_session_valid().await);
            }
            !self.session_valid.unwrap_or(false)
        };

        let blackboard = if need_login {
            if self.otp_required.is_none() {
                self.otp_required = Some(
                    client
                        .bb_login_require_otp(&cfg.username)
                        .await
                        .context("check if OTP is required")?,
                );
            }
            if self.otp_required == Some(true) && otp.is_none() {
                return Ok(LoginOutcome::NeedOtp);
            }

            let code = otp.unwrap_or_default();
            let blackboard = client
                .blackboard(&cfg.username, &cfg.password, &code, true)
                .await
                .context("login to blackboard")?;
            self.otp = if code.is_empty() { None } else { Some(code) };
            self.session_valid = Some(true);
            blackboard
        } else {
            client
                .blackboard(&cfg.username, &cfg.password, "", false)
                .await
                .context("reuse blackboard session")?
        };

        self.courses = blackboard
            .get_courses(true)
            .await
            .context("fetch course handles")?;
        self.course_info = Self::fetch_course_info(&blackboard).await;
        self.blackboard = Some(Rc::new(blackboard));
        Ok(LoginOutcome::Success)
    }

    async fn fetch_course_info(
        blackboard: &Blackboard,
    ) -> HashMap<String, (String, Option<String>)> {
        let mut info = HashMap::new();
        let user_id = match blackboard.user_info_id().await {
            Ok(user_id) => user_id,
            Err(err) => {
                log::warn!("fetch user info for course titles failed: {err:#}");
                return info;
            }
        };
        match blackboard.user_courses(&user_id).await {
            Ok(enrollments) => {
                for enrollment in enrollments {
                    if let Some(course) = enrollment.course {
                        info.insert(
                            enrollment.course_id,
                            (course.name, course.term.map(|term| term.name)),
                        );
                    }
                }
            }
            Err(err) => log::warn!("fetch course titles failed: {err:#}"),
        }
        info
    }

    fn map_course(&self, handle: &CourseHandle) -> Course {
        let (fallback_title, fallback_term) = split_course_term(handle.long_title());
        let (title, term) = match self.course_info.get(handle.id()) {
            Some((title, term)) => (
                title.clone(),
                term.as_deref()
                    .map(str::trim)
                    .filter(|term| !term.is_empty())
                    .or(fallback_term)
                    .map(str::to_owned),
            ),
            None => (fallback_title.to_owned(), fallback_term.map(str::to_owned)),
        };
        Course {
            id: handle.id().to_owned(),
            title,
            term,
            teachers: Some("未提供".into()),
        }
    }

    fn course_handle(&self, course_id: &str) -> Result<&CourseHandle> {
        self.courses
            .iter()
            .find(|course| course.id() == course_id)
            .with_context(|| format!("course not found: {course_id}"))
    }

    fn blackboard(&self) -> Result<&Blackboard> {
        self.blackboard.as_deref().context("not logged in")
    }
}

impl DataSource for RealDataSource {
    fn config_missing(&self) -> bool {
        !self.config_path.exists()
    }

    async fn login(&mut self, otp: Option<String>) -> Result<LoginOutcome> {
        match self.try_login(otp).await {
            Ok(outcome) => Ok(outcome),
            Err(err) => {
                // A user can correct the credentials from Settings before retrying.
                self.client = None;
                self.otp_required = None;
                self.session_valid = None;
                Ok(LoginOutcome::Failed(format!("{err:#}")))
            }
        }
    }

    async fn courses(&self) -> Result<Vec<Course>> {
        self.blackboard()?;
        Ok(self
            .courses
            .iter()
            .map(|handle| self.map_course(handle))
            .collect())
    }

    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>> {
        let course = self.course_handle(course_id)?.get().await?;
        let items = course
            .list_announcements_from_coursepage()
            .await
            .with_context(|| format!("fetch announcements for {course_id}"))?;
        Ok(items
            .iter()
            .map(|item| Announcement {
                id: item.id(),
                course_id: course_id.to_owned(),
                title: item.title().to_owned(),
                time: item.time().map(str::to_owned),
                body: item.descriptions().to_vec(),
                attachments: map_attachments(item.attachments()),
            })
            .collect())
    }

    async fn assignments(&self, course_id: &str) -> Result<Vec<Assignment>> {
        let course = self.course_handle(course_id)?.get().await?;
        let mut stream = course.content_stream();
        let mut contents = Vec::new();
        while let Some(batch) = stream.next_batch().await {
            contents.extend(batch);
        }
        if stream.num_failed() > 0 {
            log::warn!(
                "{} content pages failed for {course_id}; assignments may be incomplete",
                stream.num_failed()
            );
        }

        let mut assignments = Vec::new();
        for data in contents {
            let content = course.build_content(data);
            if !matches!(content.kind(), UpstreamContentKind::Assignment) {
                continue;
            }
            let Some(handle) = content.into_assignment_opt() else {
                continue;
            };
            let id = handle.id();
            let assignment = handle
                .get()
                .await
                .with_context(|| format!("fetch assignment {id}"))?;
            assignments.push(Assignment {
                id,
                course_id: course_id.to_owned(),
                title: assignment.title().to_owned(),
                deadline: assignment
                    .deadline()
                    .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                    .or_else(|| assignment.deadline_raw().map(str::to_owned)),
                submitted: assignment.last_attempt().is_some(),
                body: assignment.descriptions().to_vec(),
                attachments: map_attachments(assignment.attachments()),
            });
        }
        Ok(assignments)
    }

    async fn grades(&self) -> Result<Vec<Grade>> {
        let blackboard = self.blackboard()?;
        let user_id = blackboard.user_info_id().await.context("fetch user info")?;
        let mut enrollments = blackboard
            .user_courses(&user_id)
            .await
            .context("fetch enrollments")?;
        enrollments.retain(|enrollment| enrollment.course_role_id == "Student");

        let mut grades = Vec::new();
        for enrollment in enrollments {
            let detail = match blackboard.course_detail(&enrollment.course_id).await {
                Ok(detail) => detail,
                Err(err) => {
                    log::warn!("skip course {}: {err:#}", enrollment.course_id);
                    continue;
                }
            };
            if !detail.data().is_available() {
                continue;
            }
            for record in detail.all_grades().await? {
                let Some(score) = record.score else {
                    continue;
                };
                let (title, term) = split_course_term(&record.course_name);
                grades.push(Grade {
                    course_title: title.to_owned(),
                    term: term.map(str::to_owned),
                    grade: Some(record.column_name),
                    score: Some(format!("{score:.1}")),
                });
            }
        }
        Ok(grades)
    }

    async fn course_table(&self) -> Result<Vec<CourseTableEntry>> {
        let cfg = self.cfg.as_ref().context("config not loaded")?;
        let client = self.client.as_ref().context("client not built")?;
        let otp = self.otp.as_deref().unwrap_or("");
        let portal = client
            .portal(&cfg.username, &cfg.password, otp)
            .await
            .context("login to portal")?;
        let raw = portal
            .get_my_course_table()
            .await
            .context("fetch course table")?;
        schedule::parse_course_table(&raw)
    }

    async fn refresh(&mut self) -> Result<()> {
        if self.blackboard.is_none() {
            match self.login(None).await? {
                LoginOutcome::Success => {}
                LoginOutcome::NeedOtp => bail!("OTP required; login first"),
                LoginOutcome::Failed(message) => bail!("{message}"),
            }
        }
        match self.blackboard()?.get_courses(true).await {
            Ok(courses) => {
                let info = match self.blackboard.as_deref() {
                    Some(blackboard) => Self::fetch_course_info(blackboard).await,
                    None => HashMap::new(),
                };
                self.courses = courses;
                self.course_info.extend(info);
                Ok(())
            }
            Err(err) => {
                self.blackboard = None;
                self.session_valid = None;
                Err(err).context("refresh course handles")
            }
        }
    }

    async fn course_contents(&self, course_id: &str) -> Result<Vec<CourseContentItem>> {
        content::list_contents(self, course_id).await
    }

    async fn replays(&self, course_id: &str) -> Result<Vec<Replay>> {
        video::list_replays(self, course_id).await
    }

    async fn enrollment_courses(&self) -> Result<Vec<EnrollmentCourse>> {
        elective::list_enrollment(self).await
    }

    async fn auto_enroll_status(&self) -> Result<AutoEnrollStatus> {
        Ok(AutoEnrollStatus {
            running: false,
            task_id: None,
            message: None,
            attempts: 0,
        })
    }

    async fn ta_courses(&self) -> Result<Vec<TaCourse>> {
        ta::list_ta_courses(self).await
    }

    async fn ta_grades(&self, course_id: &str) -> Result<Vec<TaGradeTask>> {
        ta::list_ta_grades(self, course_id).await
    }

    async fn thesis(&self) -> Result<ThesisState> {
        Ok(ThesisState {
            title: None,
            stage: None,
            milestones: Vec::new(),
            attachments: Vec::new(),
        })
    }

    async fn settings(&self) -> Result<SettingsState> {
        let cfg = config::read_cfg(&self.config_path).await.ok();
        let cache_dir = utils::cache_dir();
        // Filesystem walks and PATH probes can block the single-threaded UI runtime.
        let (cache_size, ffmpeg_path) =
            compio::runtime::spawn_blocking(|| (settings::cache_size(), video::ffmpeg_path()))
                .await
                .map_err(|_| anyhow::anyhow!("读取缓存和视频工具信息失败"))?;
        Ok(SettingsState {
            config_path: self.config_path.display().to_string(),
            cache_dir: cache_dir.display().to_string(),
            cache_size,
            secret_backend: cfg.as_ref().map(|cfg| match cfg.secret_backend {
                config::SecretBackend::Plaintext => "plaintext".to_owned(),
                config::SecretBackend::Keyring => "keyring".to_owned(),
            }),
            username: cfg.as_ref().map(|cfg| cfg.username.clone()),
            bark_enabled: cfg.as_ref().is_some_and(|cfg| cfg.bark.is_some()),
            bark_key: None,
            ttshitu_enabled: cfg.as_ref().is_some_and(|cfg| cfg.ttshitu.is_some()),
            ttshitu_key: cfg
                .as_ref()
                .and_then(|cfg| cfg.ttshitu.as_ref().map(|t| t.username.clone())),
            ffmpeg_path: ffmpeg_path.map(|path| path.display().to_string()),
        })
    }

    async fn thesis_search(&self, keyword: &str) -> Result<Vec<ThesisItem>> {
        thesis::search(self, keyword).await
    }

    async fn assignment_submission_files(
        &self,
        course_id: &str,
        assignment_id: &str,
    ) -> Result<Vec<Attachment>> {
        assignment::submission_files(self, course_id, assignment_id).await
    }

    async fn config_init(&mut self, username: String, password: String) -> Result<()> {
        let existing = if self.config_path.exists() {
            Some(
                config::read_cfg(&self.config_path)
                    .await
                    .context("读取现有配置失败，已取消初始化以避免丢失设置")?,
            )
        } else {
            None
        };
        let cfg = config::init_config(existing, username, password);
        config::write_cfg(&self.config_path, &cfg)
            .await
            .context("写入配置失败")?;
        self.replace_config(cfg);
        Ok(())
    }

    async fn config_set(&mut self, attr: String, value: String) -> Result<()> {
        let mut cfg = config::read_cfg(&self.config_path)
            .await
            .context("读取配置失败")?;
        let attr = match attr.as_str() {
            "username" => ConfigAttrs::Username,
            "password" => ConfigAttrs::Password,
            "ttshitu.username" => ConfigAttrs::TTShiTuUsername,
            "ttshitu.password" => ConfigAttrs::TTShiTuPassword,
            "bark.token" => ConfigAttrs::BarkToken,
            "secret-backend" | "secret_backend" => ConfigAttrs::SecretBackend,
            _ => bail!("未知配置项 {attr}"),
        };
        cfg.update(attr, value).context("更新配置失败")?;
        config::write_cfg(&self.config_path, &cfg)
            .await
            .context("写入配置失败")?;
        self.replace_config(cfg);
        Ok(())
    }

    async fn run_task(
        &mut self,
        request: TaskRequest,
        progress: UnboundedSender<TaskEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<TaskProgress> {
        let id = request.id.clone();
        emit(
            &progress,
            TaskEvent::Started(snapshot(
                &id,
                TaskStatus::Running,
                0,
                None,
                Some(request.title.clone()),
            )),
        );

        let result = async {
            check_cancel(&cancel)?;
            if matches!(request.kind, TaskKind::SelectCourse | TaskKind::AutoEnroll) {
                let cfg = config::read_cfg(&self.config_path)
                    .await
                    .context("读取选课设置失败")?;
                anyhow::ensure!(
                    self.cfg
                        .as_ref()
                        .is_some_and(|active| active.username == cfg.username),
                    "账号已更改，请重启并核对课程后操作"
                );
                self.replace_config(cfg);
            }
            match request.kind {
                TaskKind::DownloadReplay => {
                    video::download_replay(self, &request, &progress, &cancel).await
                }
                TaskKind::DownloadAttachment => {
                    content::download_attachment(self, &request, &progress, &cancel).await
                }
                TaskKind::DownloadSubmission => {
                    assignment::download_submission(self, &request, &progress, &cancel).await
                }
                TaskKind::SubmitAssignment => {
                    assignment::submit(self, &request, &progress, &cancel).await
                }
                TaskKind::TaUploadGrades => {
                    ta::save_grade(self, &request, &progress, &cancel).await
                }
                TaskKind::TaDownloadGrades => {
                    ta::batch_download(self, &request, &progress, &cancel).await
                }
                TaskKind::SelectCourse => {
                    elective::select(self, &request, &progress, &cancel).await
                }
                TaskKind::AutoEnroll => {
                    elective::auto_enroll(self, &request, &progress, &cancel).await
                }
                TaskKind::ThesisDownload => {
                    thesis::download(self, &request, &progress, &cancel).await
                }
                TaskKind::ClearCache => {
                    settings::clear_cache(&request, &progress, utils::cache_dir()).await
                }
                TaskKind::BarkTest => settings::bark_test(self, &request, &progress).await,
                TaskKind::TtshituTest => settings::ttshitu_test(self, &request, &progress).await,
                TaskKind::SettingsInit => settings::init(self, &request, &progress).await,
                TaskKind::SettingsSet => settings::set(self, &request, &progress).await,
            }
        }
        .await;

        let final_progress = match result {
            Ok(progress) => progress,
            Err(err) if err.downcast_ref::<Cancelled>().is_some() => cancelled_progress(&id),
            Err(err) => snapshot(&id, TaskStatus::Failed, 0, None, Some(format!("{err:#}"))),
        };
        emit(&progress, TaskEvent::Finished(final_progress.clone()));
        Ok(final_progress)
    }
}

fn map_attachments(items: &[(String, String)]) -> Vec<Attachment> {
    items
        .iter()
        .map(|(name, url)| Attachment {
            name: name.clone(),
            url: url.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[compio::test]
    async fn missing_config_is_initialized_in_place() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pku-tui-config-test-{}-{stamp}",
            std::process::id()
        ));
        let path = dir.join("cfg.toml");
        let mut source = RealDataSource::new(Some(path.clone()), false);

        assert!(source.config_missing());
        source
            .config_init("test-user".into(), "test-pass".into())
            .await
            .expect("initialize config");

        assert!(!source.config_missing());
        let cfg = config::read_cfg(&path).await.expect("read config");
        assert_eq!(cfg.username, "test-user");
        assert_eq!(cfg.password, "test-pass");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

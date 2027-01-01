use anyhow::Result;
use futures_channel::mpsc::UnboundedSender;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::{
    Announcement, Assignment, Attachment, AutoEnrollStatus, Course, CourseContentItem,
    CourseContentKind, CourseTableEntry, EnrollmentCourse, Grade, LoginOutcome, Replay,
    SettingsState, TaCourse, TaGradeEntry, TaGradeTask, TaskEvent, TaskKind, TaskProgress,
    TaskRequest, TaskStatus, ThesisItem, ThesisMilestone, ThesisState,
};

#[derive(Default)]
pub struct AssignmentFeed {
    pub rows: Vec<Assignment>,
    pub incomplete: bool,
    pub grades_incomplete: bool,
}

// Limit concurrent course requests and keep the roster order for tied timestamps.
pub(crate) async fn collect_courses<T, F: std::future::Future<Output = Result<T>>>(
    courses: Vec<Course>,
    fetch: impl Fn(String) -> F,
) -> Result<(Vec<T>, usize)> {
    use futures_util::{StreamExt, stream};
    let total = courses.len();
    let mut requests = stream::iter(courses)
        .map(|course| fetch(course.id))
        .buffered(4);
    let mut rows = Vec::new();
    let mut failed = 0;
    while let Some(result) = requests.next().await {
        match result {
            Ok(items) => rows.push(items),
            Err(error) => {
                failed += 1;
                if failed == total {
                    return Err(error.context("所有课程均加载失败"));
                }
            }
        }
    }
    Ok((rows, failed))
}

pub trait DataSource {
    fn config_missing(&self) -> bool {
        false
    }

    async fn login(&mut self, otp: Option<String>) -> Result<LoginOutcome>;
    async fn courses(&self) -> Result<Vec<Course>>;
    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>>;
    async fn assignments(&self, course_id: &str) -> Result<AssignmentFeed>;
    async fn course_table(&self) -> Result<Vec<CourseTableEntry>>;
    async fn refresh(&mut self) -> Result<()>;
    async fn course_contents(&self, course_id: &str) -> Result<Vec<CourseContentItem>>;
    async fn replays(&self, course_id: &str) -> Result<Vec<Replay>>;
    async fn enrollment_courses(&self) -> Result<Vec<EnrollmentCourse>>;
    async fn auto_enroll_status(&self) -> Result<AutoEnrollStatus>;
    async fn ta_courses(&self) -> Result<Vec<TaCourse>>;
    async fn ta_grades(&self, course_id: &str) -> Result<Vec<TaGradeTask>>;
    async fn thesis(&self) -> Result<ThesisState>;
    async fn settings(&self) -> Result<SettingsState>;
    async fn thesis_search(&self, keyword: &str) -> Result<Vec<ThesisItem>>;
    async fn assignment_submission_files(
        &self,
        course_id: &str,
        assignment_id: &str,
    ) -> Result<Vec<Attachment>>;
    async fn config_init(&mut self, username: String, password: String) -> Result<()>;
    async fn config_set(&mut self, attr: String, value: String) -> Result<()>;
    async fn run_task(
        &mut self,
        request: TaskRequest,
        progress: UnboundedSender<TaskEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<TaskProgress>;
}

#[derive(Clone)]
pub struct MockDataSource {
    courses: Vec<Course>,
    announcements: Vec<Announcement>,
    assignments: Vec<Assignment>,
    table: Vec<CourseTableEntry>,
}

impl MockDataSource {
    pub fn new() -> Self {
        let courses = vec![
            Course {
                id: "course-1".into(),
                title: "数据结构与算法".into(),
                term: Some("2026-2027-1".into()),
                teachers: Some("张老师".into()),
            },
            Course {
                id: "course-2".into(),
                title: "操作系统".into(),
                term: Some("2026-2027-1".into()),
                teachers: Some("李老师".into()),
            },
            Course {
                id: "course-3".into(),
                title: "计算机网络".into(),
                term: Some("2026-2027-1".into()),
                teachers: Some("王老师".into()),
            },
        ];
        let announcements = vec![
            Announcement {
                id: "ann-1".into(),
                course_id: "course-1".into(),
                title: "第一次作业发布".into(),
                time: Some("2026-12-20 10:00".into()),
                body: vec![
                    "请于下周前完成线性表实验。".into(),
                    "附件含实验模板。".into(),
                ],
                attachments: vec![Attachment {
                    name: "lab1-template.zip".into(),
                    url: "https://course.pku.edu.cn/demo/lab1.zip".into(),
                }],
            },
            Announcement {
                id: "ann-office".into(),
                course_id: "course-1".into(),
                title: "本周答疑时间调整".into(),
                time: Some("2026-12-18 16:30".into()),
                body: vec!["本周答疑改到周五下午三点，地点仍在理教 101。".into()],
                attachments: vec![],
            },
            Announcement {
                id: "ann-lab".into(),
                course_id: "course-1".into(),
                title: "实验环境与提交说明".into(),
                time: Some("2026-12-15 09:00".into()),
                body: vec![
                    "第一次上机前，请确认编译器可以运行示例程序。".into(),
                    "本次实验在理教机房进行，也可以使用自己的电脑。机房已装好所需工具，自带电脑的同学请提前按下面的步骤检查环境。".into(),
                    String::new(),
                    "一、准备环境".into(),
                    "从「内容」页下载实验模板，解压到一个新目录。打开终端，进入该目录后运行示例，检查输出是否与讲义一致。".into(),
                    String::new(),
                    "二、记录测试结果".into(),
                    "分别用空表、只有一个元素的表和包含重复值的表测试插入与删除。报告里挑一个你觉得最容易出错的例子，写明预期结果和实际结果。".into(),
                    String::new(),
                    "三、提交前检查".into(),
                    "把源代码、实验报告和必要的测试数据放在同一个文件夹中。请先在另一处解压并试运行一次，确认文件齐全，再到「作业」页上传压缩包。".into(),
                    String::new(),
                    "如有问题，请在答疑时带上出错的输入、完整报错和你已经尝试过的解决办法。".into(),
                ],
                attachments: vec![],
            },
            Announcement {
                id: "ann-intro".into(),
                course_id: "course-1".into(),
                title: "课程大纲与参考书目".into(),
                time: Some("2026-12-10 14:00".into()),
                body: vec!["课程大纲已放在「内容」页，课前请先阅读第一章。".into()],
                attachments: vec![],
            },
            Announcement {
                id: "ann-2".into(),
                course_id: "course-2".into(),
                title: "实验环境说明".into(),
                time: Some("2026-12-21 14:30".into()),
                body: vec!["使用 xv6 实验环境，详见课程主页。".into()],
                attachments: vec![],
            },
        ];
        let assignments = vec![
            Assignment {
                id: "asg-1".into(),
                course_id: "course-1".into(),
                title: "线性表实验".into(),
                deadline: Some(
                    crate::domain::beijing_now()
                        .format("%Y-%m-%d 23:59")
                        .to_string(),
                ),
                submitted: false,
                grade: None,
                body: vec![
                    "实现顺序表与链表，提交源码与报告。".into(),
                    String::new(),
                    "1. 比较两种存储结构在表头插入和删除时的耗时。".into(),
                    "2. 记录测试规模，结合实验数据解释差异。".into(),
                ],
                attachments: ["lab1.pdf", "实验报告模板.docx"]
                    .into_iter()
                    .map(|name| Attachment {
                        name: name.into(),
                        url: format!("https://course.pku.edu.cn/demo/{name}"),
                    })
                    .collect(),
            },
            Assignment {
                id: "asg-2".into(),
                course_id: "course-2".into(),
                title: "进程调度实验".into(),
                deadline: Some("2026-12-30 23:59".into()),
                submitted: true,
                grade: Some(Grade {
                    score: "92".into(),
                    possible: Some("100".into()),
                    standalone: false,
                }),
                body: vec!["完成 xv6 调度器修改。".into()],
                attachments: vec![],
            },
            Assignment {
                id: "asg-3".into(),
                course_id: "course-3".into(),
                title: "网络抓包实验".into(),
                deadline: Some("2027-01-03 23:59".into()),
                submitted: true,
                grade: None,
                body: vec!["分析 TCP 连接的建立过程，提交实验报告。".into()],
                attachments: vec![],
            },
        ];
        let table = vec![
            CourseTableEntry {
                day: 1,
                start: 1,
                end: 2,
                title: "数据结构与算法".into(),
                location: Some("理教 101".into()),
                weeks: Some("1-16".into()),
            },
            CourseTableEntry {
                day: 3,
                start: 3,
                end: 4,
                title: "操作系统".into(),
                location: Some("二教 203".into()),
                weeks: Some("1-16".into()),
            },
            CourseTableEntry {
                day: 5,
                start: 5,
                end: 6,
                title: "计算机网络".into(),
                location: Some("三教 305".into()),
                weeks: Some("1-12".into()),
            },
        ];
        Self {
            courses,
            announcements,
            assignments,
            table,
        }
    }
}

impl Default for MockDataSource {
    fn default() -> Self {
        Self::new()
    }
}

impl DataSource for MockDataSource {
    async fn login(&mut self, _otp: Option<String>) -> Result<LoginOutcome> {
        Ok(LoginOutcome::Success)
    }

    async fn courses(&self) -> Result<Vec<Course>> {
        Ok(self.courses.clone())
    }

    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>> {
        Ok(self
            .announcements
            .iter()
            .filter(|item| item.course_id == course_id)
            .cloned()
            .collect())
    }

    async fn assignments(&self, course_id: &str) -> Result<AssignmentFeed> {
        Ok(AssignmentFeed {
            rows: self
                .assignments
                .iter()
                .filter(|item| item.course_id == course_id)
                .cloned()
                .collect(),
            ..Default::default()
        })
    }

    async fn course_table(&self) -> Result<Vec<CourseTableEntry>> {
        Ok(self.table.clone())
    }

    async fn refresh(&mut self) -> Result<()> {
        Ok(())
    }

    async fn course_contents(&self, course_id: &str) -> Result<Vec<CourseContentItem>> {
        Ok(vec![
            CourseContentItem {
                id: format!("{course_id}:content-1"),
                course_id: course_id.to_owned(),
                title: "课程大纲".into(),
                kind: CourseContentKind::Document,
                summary: Some("教学安排与考核方式。".into()),
                attachments: vec![Attachment {
                    name: "syllabus.pdf".into(),
                    url: "https://course.pku.edu.cn/demo/syllabus.pdf".into(),
                }],
                url: None,
            },
            CourseContentItem {
                id: format!("{course_id}:content-2"),
                course_id: course_id.to_owned(),
                title: "第一周回放".into(),
                kind: CourseContentKind::Video,
                summary: None,
                attachments: vec![],
                url: Some("https://course.pku.edu.cn/demo/replay".into()),
            },
            CourseContentItem {
                id: format!("{course_id}:content-3"),
                course_id: course_id.to_owned(),
                title: "第一讲 · 课件与练习".into(),
                kind: CourseContentKind::Document,
                summary: Some("请在下次课前完成讲义末尾的练习。".into()),
                attachments: ["第一讲讲义.pdf", "课后练习.docx"]
                    .into_iter()
                    .map(|name| Attachment {
                        name: name.into(),
                        url: format!("https://course.pku.edu.cn/demo/{name}"),
                    })
                    .collect(),
                url: None,
            },
            CourseContentItem {
                id: format!("{course_id}:content-4"),
                course_id: course_id.to_owned(),
                title: "课前阅读".into(),
                kind: CourseContentKind::Document,
                summary: Some("阅读教材第一章，准备一个想在课堂讨论的问题。".into()),
                attachments: vec![],
                url: None,
            },
        ])
    }

    async fn replays(&self, course_id: &str) -> Result<Vec<Replay>> {
        Ok(vec![Replay {
            id: "replay-1".into(),
            course_id: course_id.to_owned(),
            title: "第一周回放".into(),
            url: "https://course.pku.edu.cn/demo/replay.m3u8".into(),
            duration: Some("90:00".into()),
            size: Some(512 * 1024 * 1024),
            downloaded: false,
        }])
    }

    async fn enrollment_courses(&self) -> Result<Vec<EnrollmentCourse>> {
        Ok(vec![
            EnrollmentCourse {
                id: "elective-1".into(),
                title: "机器学习导论".into(),
                teachers: Some("赵老师".into()),
                capacity: Some(120),
                remaining: Some(3),
                selected: false,
                note: Some("补退选".into()),
            },
            EnrollmentCourse {
                id: "elective-2".into(),
                title: "数据库系统".into(),
                teachers: Some("钱老师".into()),
                capacity: Some(80),
                remaining: Some(0),
                selected: true,
                note: None,
            },
        ])
    }

    async fn auto_enroll_status(&self) -> Result<AutoEnrollStatus> {
        Ok(AutoEnrollStatus {
            running: false,
            task_id: None,
            message: Some("未启动".into()),
            attempts: 0,
        })
    }

    async fn ta_courses(&self) -> Result<Vec<TaCourse>> {
        Ok(vec![TaCourse {
            id: "course-1".into(),
            title: "数据结构与算法".into(),
            role: Some("TeachingAssistant".into()),
        }])
    }

    async fn ta_grades(&self, course_id: &str) -> Result<Vec<TaGradeTask>> {
        Ok(vec![TaGradeTask {
            id: "column-1".into(),
            course_id: course_id.to_owned(),
            title: "实验一".into(),
            column: Some("实验一".into()),
            entries: vec![
                TaGradeEntry {
                    student_id: "student-1".into(),
                    name: Some("张三".into()),
                    score: None,
                },
                TaGradeEntry {
                    student_id: "student-2".into(),
                    name: Some("李四".into()),
                    score: Some("88".into()),
                },
            ],
        }])
    }

    async fn thesis(&self) -> Result<ThesisState> {
        Ok(ThesisState {
            title: Some("学位论文进度".into()),
            stage: Some("开题".into()),
            milestones: vec![ThesisMilestone {
                name: "开题报告".into(),
                deadline: Some("2026-12-31".into()),
                completed: false,
            }],
            attachments: vec![],
        })
    }

    async fn settings(&self) -> Result<SettingsState> {
        Ok(SettingsState {
            config_path: "demo/cfg.toml".into(),
            cache_dir: "demo/cache".into(),
            cache_size: Some(1024 * 1024),
            secret_backend: Some("plaintext".into()),
            username: Some("demo".into()),
            bark_enabled: false,
            bark_key: None,
            ttshitu_enabled: false,
            ttshitu_key: None,
            ffmpeg_path: Some("ffmpeg (demo)".into()),
        })
    }

    async fn thesis_search(&self, _keyword: &str) -> Result<Vec<ThesisItem>> {
        Ok(vec![ThesisItem {
            keyid: "demo-keyid".into(),
            title: "示例学位论文".into(),
            author: "作者".into(),
            department: "院系".into(),
            teacher_name: "导师".into(),
            degree_type: "硕士".into(),
            degree_year: "2026".into(),
        }])
    }

    async fn assignment_submission_files(
        &self,
        _course_id: &str,
        _assignment_id: &str,
    ) -> Result<Vec<Attachment>> {
        Ok(vec![Attachment {
            name: "submission.pdf".into(),
            url: "https://course.pku.edu.cn/demo/submission.pdf".into(),
        }])
    }

    async fn config_init(&mut self, _username: String, _password: String) -> Result<()> {
        Ok(())
    }

    async fn config_set(&mut self, _attr: String, _value: String) -> Result<()> {
        Ok(())
    }

    async fn run_task(
        &mut self,
        request: TaskRequest,
        progress: UnboundedSender<TaskEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<TaskProgress> {
        let demo_replay = matches!(request.kind, TaskKind::DownloadReplay);
        let total = if demo_replay { 30 } else { 3 };
        let mut current = TaskProgress {
            transfer: demo_replay.then_some(crate::domain::TransferSample {
                unit: crate::domain::TransferUnit::Bytes,
                part: 0,
                done: 0,
                total: Some(total * 1048576),
            }),
            id: request.id.clone(),
            status: TaskStatus::Running,
            completed: 0,
            total: Some(total),
            message: Some(request.title.clone()),
        };
        let _ = progress.unbounded_send(TaskEvent::Started(current.clone()));

        let param = |key: &str| {
            request
                .params
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        match request.kind {
            TaskKind::DownloadSubmission => {
                let course_id = request.course_id.clone().unwrap_or_default();
                let assignment_id = request.target_id.clone().unwrap_or_default();
                let _ = self
                    .assignment_submission_files(&course_id, &assignment_id)
                    .await?;
            }
            TaskKind::SettingsInit => {
                self.config_init(param("username"), param("password"))
                    .await?;
            }
            TaskKind::SettingsSet => {
                self.config_set(param("attr"), param("value")).await?;
            }
            _ => {}
        }

        for step in 1..=total {
            if let Some(sample) = &mut current.transfer {
                compio::time::sleep(std::time::Duration::from_millis(100)).await;
                sample.done = step * 1048576;
                current.message = Some(format!("模拟下载 · {step} / {total} MiB"));
            }
            if cancel.load(Ordering::Relaxed) {
                current.status = TaskStatus::Cancelled;
                current.message = Some("已取消".into());
                let _ = progress.unbounded_send(TaskEvent::Finished(current.clone()));
                return Ok(current);
            }
            current.completed = step;
            let _ = progress.unbounded_send(TaskEvent::Progress(current.clone()));
        }

        current.status = TaskStatus::Done;
        current.transfer = None;
        current.message = Some(if let TaskKind::DownloadContent(files) = &request.kind {
            format!("演示完成 · {} 个文件，未写入磁盘", files.len())
        } else if request.kind == TaskKind::DownloadAttachment {
            let name = param("name");
            format!("演示完成 · {name}，未写入磁盘")
        } else {
            "完成".into()
        });
        let _ = progress.unbounded_send(TaskEvent::Finished(current.clone()));
        Ok(current)
    }
}

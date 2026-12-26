mod cmd_announcement;
mod cmd_assignment;
mod cmd_bark;
mod cmd_course_content;
mod cmd_course_table;
mod cmd_grades;
mod cmd_syllabus;
mod cmd_ta;
mod cmd_thesis_lib;
mod cmd_ttshitu;
mod cmd_video;
mod pbar;

/// Shared CLI context (global progress group from [`main`]).
pub struct CommandCtx<'a> {
    pub multi: &'a MultiProgress,
    pub config_path: std::path::PathBuf,
}

impl CommandCtx<'_> {
    pub fn spinner(&self) -> AsyncSpinner {
        pbar::new_spinner_on(self.multi)
    }
    pub fn remove_spinner(&self, sp: AsyncSpinner) {
        self.multi.remove(&sp);
    }
}

use crate::campus::api::{blackboard::*, syllabus::*};
use crate::campus::{config, utils};
use crate::commands::pbar::AsyncSpinner;
use anyhow::Context as _;
use clap::{
    Subcommand,
    builder::styling::{AnsiColor, Style},
};
use compio::{buf::buf_try, fs, io::AsyncWriteExt};
use futures_util::future::try_join_all;
use indicatif::MultiProgress;
use std::io::Write as _;
use utils::style::*;

#[derive(Subcommand)]
pub enum Commands {
    /// 获取课程作业信息/下载附件/提交作业
    #[command(visible_alias("a"), arg_required_else_help(true))]
    Assignment(cmd_assignment::CommandAssignment),

    /// 获取课程内容
    #[command(visible_alias("cc"))]
    CourseContent(cmd_course_content::CommandCourseContent),

    /// 获取个人课表
    #[command(name = "coursetable", visible_alias("ct"))]
    CourseTable(cmd_course_table::CommandCourseTable),

    /// 获取课程公告
    #[command(
        name = "announcement",
        visible_alias("ann"),
        arg_required_else_help(true)
    )]
    Announcement(cmd_announcement::CommandAnnouncement),

    /// 获取课程回放/下载课程回放
    #[command(visible_alias("v"), arg_required_else_help(true))]
    Video(cmd_video::CommandVideo),

    /// 选课操作
    #[command(visible_alias("s"), arg_required_else_help(true))]
    Syllabus(cmd_syllabus::CommandSyllabus),

    /// 助教功能：查看批改组、下载作业提交、交互式登分
    #[command(name = "ta", arg_required_else_help(true))]
    Ta(cmd_ta::CommandTa),

    /// 图形验证码识别
    #[command(visible_alias("tt"), arg_required_else_help(true))]
    Ttshitu(cmd_ttshitu::CommandTtshitu),

    /// Bark通知设置
    #[command(visible_alias("b"), arg_required_else_help(true))]
    Bark(cmd_bark::CommandBark),

    /// 查询课程成绩
    #[command(visible_alias("g"))]
    Grades(cmd_grades::CommandGrades),

    /// 学位论文检索
    #[command(visible_alias("th"), arg_required_else_help(true))]
    ThesisLib(cmd_thesis_lib::CommandThesisLib),

    /// (重新) 初始化用户名/密码
    Init,

    /// 显示或修改配置项
    Config {
        // 属性名称
        attr: Option<config::ConfigAttrs>,
        /// 属性值
        value: Option<String>,
    },

    /// 查看缓存大小/清除缓存
    Cache {
        #[command(subcommand)]
        command: Option<CacheCommands>,
    },
}

#[derive(Subcommand)]
pub enum CacheCommands {
    /// 查看缓存大小
    Show,
    /// 清除缓存
    Clean,
}

impl clap::ValueEnum for DualDegree {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::Major, Self::Minor]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self {
            Self::Major => Some(clap::builder::PossibleValue::new("major")),
            Self::Minor => Some(clap::builder::PossibleValue::new("minor")),
        }
    }
}

use crate::service::build_client;

async fn load_blackboard(
    ctx: &CommandCtx<'_>,
    otp_code: String,
    force: bool,
) -> anyhow::Result<(Blackboard, AsyncSpinner)> {
    let sp = ctx.spinner();

    sp.set_message("reading config...");
    let cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;

    let enable_cache = !force;
    let client = build_client(enable_cache, &cfg.username).await?;

    // 会话有效时不会登录，也就不必向 IAAA 查询是否需要 OTP：
    // IAAA 按 IP 限频（E21），每条命令多一次查询都会累积
    let need_login = force || !client.blackboard_session_valid().await;
    let otp_code = if need_login
        && client
            .bb_login_require_otp(&cfg.username)
            .await
            .context("check if OTP is required")?
        && otp_code.is_empty()
    {
        inquire::Text::new("请输入手机令牌（OTP）码: ").prompt()?
    } else {
        otp_code
    };

    sp.set_message("logging in to blackboard...");
    let blackboard = client
        .blackboard(&cfg.username, &cfg.password, &otp_code, need_login)
        .await
        .context("login to blackboard")?;

    Ok((blackboard, sp))
}

/// Blackboard, courses and spinner are returned. Spinner hasn't stopped.
async fn load_client_courses(
    ctx: &CommandCtx<'_>,
    force: bool,
    only_current: bool,
    otp_code: String,
) -> anyhow::Result<(Blackboard, Vec<CourseHandle>, AsyncSpinner)> {
    let (b, sp) = load_blackboard(ctx, otp_code, force).await?;

    sp.set_message("fetching courses...");
    let courses = b
        .get_courses(only_current)
        .await
        .context("fetch course handles")?;

    Ok((b, courses, sp))
}

async fn load_courses(
    ctx: &CommandCtx<'_>,
    force: bool,
    only_current: bool,
    otp_code: String,
) -> anyhow::Result<Vec<CourseHandle>> {
    let (_, r, _) = load_client_courses(ctx, force, only_current, otp_code).await?;
    Ok(r)
}

async fn command_config(
    ctx: &CommandCtx<'_>,
    attr: Option<config::ConfigAttrs>,
    value: Option<String>,
) -> anyhow::Result<()> {
    log::info!("Config path: '{}'", ctx.config_path.display());
    let mut cfg = match config::read_cfg(&ctx.config_path).await {
        Ok(r) => r,
        Err(e) => {
            anyhow::bail!("fail to read config: {e} (hint: run `pku-tui init` to initialize it)")
        }
    };

    let Some(attr) = attr else {
        let s = toml::to_string_pretty(&cfg.redacted())?;
        println!("{s}");
        return Ok(());
    };

    if let Some(value) = value {
        cfg.update(attr, value)?;
        config::write_cfg(&ctx.config_path, &cfg).await?;
    } else {
        let mut buf = Vec::new();
        cfg.display(attr, &mut buf)?;
        buf_try!(@try fs::stdout().write_all(buf).await);
    }
    Ok(())
}

async fn command_init(ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let existing = if ctx.config_path.exists() {
        match config::read_cfg(&ctx.config_path).await {
            Ok(cfg) => Some(cfg),
            Err(e) => {
                // 例如 keyring 未解锁或条目丢失：继续会丢掉 TT 识图、Bark、补选列表等配置
                use std::io::IsTerminal as _;
                let msg = format!("读取现有配置失败（{e:#}），继续将重置全部配置");
                anyhow::ensure!(std::io::stdin().is_terminal(), "{msg}");
                let confirmed = inquire::Confirm::new(&format!("{msg}，是否继续？"))
                    .with_default(false)
                    .prompt()?;
                if !confirmed {
                    return Ok(());
                }
                None
            }
        }
    } else {
        None
    };

    let username = inquire::Text::new("输入 PKU IAAA 学号:").prompt()?;
    let password = inquire::Password::new("输入 PKU IAAA 密码:")
        .with_custom_confirmation_message("再次输入密码:")
        .with_custom_confirmation_error_message("两次输入的密码不一致")
        .prompt()?;

    let cfg = config::init_config(existing, username, password);
    config::write_cfg(&ctx.config_path, &cfg).await?;

    println!("Configuration initialized.");
    Ok(())
}

fn cache_command(command: Option<CacheCommands>) -> anyhow::Result<()> {
    let clean = matches!(command, Some(CacheCommands::Clean));
    let bytes = crate::service::cache::scan(&utils::cache_dir(), clean)?;
    let label = if clean {
        "已清理缓存"
    } else {
        "可清理缓存"
    };
    println!("{label}  {:.2} MiB", bytes as f64 / 1048576.0);
    Ok(())
}

pub async fn run(command: Commands, config: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    let multi = MultiProgress::new();
    let logger = env_logger::Builder::new()
        .filter_level(log::LevelFilter::Warn)
        .parse_default_env()
        .filter_module("html5ever::tree_builder", log::LevelFilter::Error)
        .build();
    let level = logger.filter();
    if indicatif_log_bridge::LogWrapper::new(multi.clone(), logger)
        .try_init()
        .is_ok()
    {
        log::set_max_level(level);
    }
    let ctx = CommandCtx {
        multi: &multi,
        config_path: config.unwrap_or_else(utils::default_config_path),
    };
    match command {
        Commands::Config { attr, value } => command_config(&ctx, attr, value).await?,
        Commands::Init => command_init(&ctx).await?,
        Commands::Cache { command } => cache_command(command)?,
        Commands::Assignment(cmd) => cmd_assignment::run(cmd, &ctx).await?,
        Commands::CourseContent(cmd) => cmd_course_content::run(cmd, &ctx).await?,
        Commands::CourseTable(cmd) => cmd_course_table::run(cmd, &ctx).await?,
        Commands::Announcement(cmd) => cmd_announcement::run(cmd, &ctx).await?,
        Commands::Video(cmd) => cmd_video::run(cmd, &ctx).await?,
        Commands::Grades(cmd) => cmd_grades::run(cmd, &ctx).await?,
        Commands::Syllabus(cmd) => cmd_syllabus::run(cmd, &ctx).await?,
        Commands::Ta(cmd) => cmd_ta::run(cmd, &ctx).await?,

        Commands::Ttshitu(cmd) => cmd_ttshitu::run(cmd, &ctx).await?,

        Commands::Bark(cmd) => cmd_bark::run(cmd, &ctx).await?,

        Commands::ThesisLib(cmd) => cmd_thesis_lib::run(cmd, &ctx).await?,
    }
    Ok(())
}

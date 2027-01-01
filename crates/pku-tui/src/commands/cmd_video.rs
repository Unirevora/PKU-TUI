use crate::service::video::Transfer;
use anyhow::Context;
use std::sync::atomic::AtomicBool;

use super::*;

#[derive(clap::Args)]
pub struct CommandVideo {
    /// 强制刷新
    #[arg(short, long, default_value = "false")]
    force: bool,

    #[command(subcommand)]
    command: VideoCommands,

    /// 手机令牌码。当需要使用 OTP 登录，但未提供此参数时，将会从命令行交互式读取 OTP 码。
    #[arg(long, default_value = "", env = "PKU_TUI_COMMAND_OTP", hide_env = true)]
    otp_code: String,
}

#[derive(Subcommand)]
enum VideoCommands {
    /// 获取课程回放列表
    #[command(visible_alias("ls"))]
    List {
        /// 显示所有学期的课程回放
        #[arg(long, default_value = "false")]
        all_term: bool,
    },

    /// 下载课程回放，HLS 支持断点续传。无 FFmpeg 时保存为 TS，直链 MP4 不受影响
    #[command(visible_alias("down"))]
    Download {
        /// 课程回放 ID (形如 `e780808c9eb81f61`, 可通过 `pku-tui video list` 查看)
        id: String,

        /// 在所有学期的课程回放范围中查找
        #[arg(long, default_value = "false")]
        all_term: bool,

        /// 文件下载目录 (支持相对路径)
        #[arg(short = 'o', long)]
        outdir: Option<std::path::PathBuf>,

        /// HLS 分片并行下载数
        #[arg(short = 'j', long, default_value_t = 4, value_parser = clap::value_parser!(u64).range(1..=64))]
        jobs: u64,
    },
}

pub async fn run(cmd: CommandVideo, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    match cmd.command {
        VideoCommands::List { all_term } => list(ctx, cmd.force, !all_term, cmd.otp_code).await?,
        VideoCommands::Download {
            outdir,
            id,
            all_term,
            jobs,
        } => {
            download(
                ctx,
                outdir.as_deref(),
                cmd.force,
                id,
                !all_term,
                cmd.otp_code,
                jobs as usize,
            )
            .await?
        }
    }
    Ok(())
}

pub async fn list(
    ctx: &CommandCtx<'_>,
    force: bool,
    cur_term: bool,
    otp_code: String,
) -> anyhow::Result<()> {
    let courses = load_courses(ctx, force, cur_term, otp_code).await?;

    let pb = ctx
        .multi
        .add(pbar::new(courses.len() as u64))
        .with_prefix("All");
    let futs = courses.into_iter().map(async |c| -> anyhow::Result<_> {
        let c = c.get().await.context("fetch course")?;
        let vs = c.get_video_list().await.context("fetch video list")?;
        pb.inc(1);
        Ok((c, vs))
    });
    let courses = try_join_all(futs).await?;
    pb.finish_and_clear();
    ctx.multi.remove(&pb);

    let mut outbuf = Vec::new();
    let title = "课程回放";

    writeln!(outbuf, "{D}>{D:#} {B}{title}{B:#} {D}<{D:#}\n")?;

    for (c, vs) in courses {
        if vs.is_empty() {
            continue;
        }

        writeln!(outbuf, "{BL}{H1}[{}]{H1:#}{BL:#}\n", c.meta().title())?;

        for v in vs {
            writeln!(
                outbuf,
                "{D}•{D:#} {} ({}) {D}{}{D:#}",
                v.meta().title(),
                v.meta().time(),
                v.id()
            )?;
        }

        writeln!(outbuf)?;
    }

    buf_try!(@try fs::stdout().write_all(outbuf).await);
    Ok(())
}

pub async fn download(
    ctx: &CommandCtx<'_>,
    outdir: Option<&std::path::Path>,
    force: bool,
    id: String,
    cur_term: bool,
    otp_code: String,
    jobs: usize,
) -> anyhow::Result<()> {
    let outdir = outdir.unwrap_or(std::path::Path::new("."));
    if !outdir.is_dir() {
        anyhow::bail!("output directory {:?} not exists", outdir.display());
    }

    let (_, courses, sp) = load_client_courses(ctx, force, cur_term, otp_code).await?;
    sp.set_message("正在查找回放…");
    let transfer = Transfer {
        cancel: &AtomicBool::new(false),
        report: &|_, _, message, _| sp.set_message(message),
    };
    let result = transfer.download(courses, &id, outdir, jobs).await;
    ctx.remove_spinner(sp);
    let (_, message) = result?;
    println!("{GR}{H2}{message}{H2:#}{GR:#}");
    Ok(())
}

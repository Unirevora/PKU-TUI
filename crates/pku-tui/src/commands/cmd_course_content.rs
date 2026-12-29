use anyhow::Context;

use super::*;

#[derive(clap::Args)]
pub struct CommandCourseContent {
    /// 强制刷新
    #[arg(short, long, default_value = "false")]
    force: bool,

    /// 手机令牌码。当需要使用 OTP 登录，但未提供此参数时，将会从命令行交互式读取 OTP 码。
    #[arg(long, default_value = "", env = "PKU_TUI_COMMAND_OTP", hide_env = true)]
    otp_code: String,

    #[command(subcommand)]
    command: CourseContentCommands,
}

#[derive(Subcommand)]
enum CourseContentCommands {
    /// 查看每个课程的课程内容列表
    #[command(visible_alias("ls"))]
    List(ListOptions),

    /// 下载指定课程内容
    ///
    /// 使用 `list` 输出每行末尾的 `course_id:content_id` 定位条目（仅在该课程内查找）。
    /// 下载该条目下的主文件和全部附件。
    /// 没有文件时自动保存正文或网页链接。可用 `--output-desc` 指定正文文件名。
    /// 未指定 `-o` 时保存到当前目录。
    #[command(visible_alias("down"))]
    Download(DownloadOptions),
}

#[derive(clap::Args)]
pub struct ListOptions {
    /// 将课程查询范围扩大到所有学期
    #[arg(long, default_value = "false")]
    all_term: bool,
    /// 指定课程标题的子串
    #[arg(long)]
    course_title: Option<String>,
}

pub async fn run(cmd: CommandCourseContent, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    match cmd.command {
        CourseContentCommands::List(opts) => list(ctx, cmd.force, cmd.otp_code, opts).await?,
        CourseContentCommands::Download(opts) => {
            download(ctx, cmd.force, cmd.otp_code, opts).await?
        }
    }
    Ok(())
}

async fn get_contents(
    c: &Course,
    pb: indicatif::ProgressBar,
) -> anyhow::Result<Vec<CourseContent>> {
    let fut = async {
        let mut s = c.content_stream();

        // let pb = pbar::new(s.len() as u64).with_message("search contents");
        pb.set_length(s.len() as u64);
        pb.tick();

        let mut contents = Vec::new();
        while let Some(batch) = s.next_batch().await {
            contents.extend(batch);

            pb.set_length(s.len() as u64);
            pb.set_position(s.num_finished() as u64);
            pb.tick();
        }

        pb.finish_with_message("done.");
        if s.num_failed() > 0 {
            // 不完整的结果不写入缓存
            return Err(IncompleteContents {
                contents,
                num_failed: s.num_failed(),
            }
            .into());
        }
        Ok(contents)
    };

    let data = match utils::with_cache(
        &c.client()
            .scoped_cache_key(&format!("course_contents_of_{}", c.meta().id())),
        c.client().cache_ttl(),
        fut,
    )
    .await
    {
        Ok(data) => data,
        Err(e) => {
            let r = e.downcast::<IncompleteContents>()?;
            log::warn!("{}: {r}", c.meta().title());
            r.contents
        }
    };

    Ok(data.into_iter().map(|data| c.build_content(data)).collect())
}

async fn get_courses_contents(
    ctx: &CommandCtx<'_>,
    force: bool,
    otp_code: String,
    all_term: bool,
    course_title: Option<&str>,
    course_id: Option<&str>,
) -> anyhow::Result<Vec<(Course, Vec<CourseContent>)>> {
    let mut courses = load_courses(ctx, force, !all_term, otp_code).await?;

    if let Some(course_title) = course_title {
        log::debug!("filtering courses by title: {course_title}");
        courses.retain(|c| c.long_title().contains(course_title));
    }

    if let Some(course_id) = course_id {
        log::debug!("filtering courses by id: {course_id}");
        courses.retain(|c| c.id() == course_id);
    }

    // fetch each course concurrently
    let pb = ctx
        .multi
        .add(pbar::new(courses.len() as u64))
        .with_prefix("All");
    let futs = courses.into_iter().map(async |c| -> anyhow::Result<_> {
        let c = c.get().await.context("fetch course")?;
        let _pb = ctx
            .multi
            .add(pbar::new(0).with_prefix(c.meta().name().to_owned()));
        let contents = get_contents(&c, _pb)
            .await
            .with_context(|| format!("fetch assignment handles of {}", c.meta().title()))?;

        pb.inc(1);
        Ok((c, contents))
    });
    let courses = try_join_all(futs).await?;
    pb.finish_and_clear();
    ctx.multi.remove(&pb);

    Ok(courses)
}

pub async fn list(
    ctx: &CommandCtx<'_>,
    force: bool,
    otp_code: String,
    opts: ListOptions,
) -> anyhow::Result<()> {
    let courses = get_courses_contents(
        ctx,
        force,
        otp_code,
        opts.all_term,
        opts.course_title.as_deref(),
        None,
    )
    .await?;

    let mut outbuf = Vec::new();
    for (c, contents) in courses {
        writeln!(outbuf, "{BL}{B}{}{B:#}{BL:#}", c.meta().title())?;

        for ct in &contents {
            write!(
                outbuf,
                "{D}•{D:#} {MG}({:?}){MG:#} {}",
                ct.kind(),
                ct.title(),
            )?;
            if !ct.attachments().is_empty() {
                write!(outbuf, " [{B}{}{B:#} 附件]", ct.attachments().len())?;
            }
            writeln!(outbuf, " {D}{}{D:#}", ct.ccid())?;
        }
    }

    // write to stdout
    buf_try!(@try fs::stdout().write_all(outbuf).await);

    Ok(())
}

#[derive(clap::Args)]
pub struct DownloadOptions {
    /// 课程内容 ID（`course_id:content_id`，见 `pku-tui cc list` 每行末尾）
    ccid: CourseContentID,
    /// 文件下载目录 (支持相对路径)
    #[arg(short = 'o', long)]
    outdir: Option<std::path::PathBuf>,
    /// 另存正文的文件名。条目只有正文或网页链接时默认使用「标题.txt」
    #[arg(long)]
    output_desc: Option<String>,
    /// 将课程查询范围扩大到所有学期
    #[arg(long, default_value = "false")]
    all_term: bool,
    /// 指定课程标题的子串
    #[arg(long)]
    course_title: Option<String>,
}

pub async fn download(
    ctx: &CommandCtx<'_>,
    force: bool,
    otp_code: String,
    opts: DownloadOptions,
) -> anyhow::Result<()> {
    let courses = get_courses_contents(
        ctx,
        force,
        otp_code,
        opts.all_term,
        opts.course_title.as_deref(),
        Some(opts.ccid.course_id()),
    )
    .await?;

    let Some((c, ct)) = courses.into_iter().find_map(|(c, contents)| {
        contents
            .into_iter()
            .find(|ct| ct.ccid() == opts.ccid)
            .map(|ct| (c, ct))
    }) else {
        anyhow::bail!("course content with id {} not found", opts.ccid);
    };

    let outdir = opts.outdir.unwrap_or_else(|| std::path::PathBuf::from("."));
    fs::create_dir_all(&outdir).await?;

    println!("Content kind: {:?}", ct.kind());

    let has_files = matches!(ct.kind(), CourseContentKind::File) || !ct.attachments().is_empty();
    if opts.output_desc.is_some() || !has_files {
        let link = ct
            .url()
            .filter(|_| matches!(ct.kind(), CourseContentKind::WebLink));
        let body = crate::domain::content_text(&ct.descriptions().join("\n"), link);
        if let Some(output_desc) = &opts.output_desc {
            let dest = outdir.join(output_desc);
            println!("Writing description to {}", dest.display());
            buf_try!(@try fs::write(dest, body).await);
        } else {
            anyhow::ensure!(!body.is_empty(), "这条内容没有可保存的文件或正文");
            let name = crate::campus::filename::sanitize(&format!("{}.txt", ct.title()));
            match crate::campus::filename::save_new(&outdir, &name, body.as_bytes())? {
                Some(path) => println!("已保存 {}", path.display()),
                None => println!("相同文件已跳过 · {name}"),
            }
        }
    }

    if matches!(ct.kind(), CourseContentKind::File) {
        let response = match ct.url() {
            Some(uri) => c.client().course_attachment_response(uri).await?,
            None => {
                c.client()
                    .bb_course_content_file(ct.ccid().course_id(), ct.ccid().content_id())
                    .await?
            }
        };
        let filename = crate::campus::filename::response_name(&response, ct.title());
        let dest = outdir.join(&filename);
        println!("Downloading file {filename} to {}", dest.display());
        crate::campus::api::Client::save_attachment(response, &dest)
            .await
            .with_context(|| format!("download attachment '{filename}'"))?;
    }

    let atts = ct.attachments();
    let tot = atts.len();
    if !atts.is_empty() {
        println!("Downloading {} attachments to {}", tot, outdir.display());

        let pb = ctx
            .multi
            .add(pbar::new(tot as u64))
            .with_prefix("download")
            .with_message(format!("[0/{tot}]"));
        pb.tick();

        for (i, (name, uri)) in atts.iter().enumerate() {
            let response = c
                .client()
                .course_attachment_response(uri)
                .await
                .with_context(|| format!("download attachment '{name}'"))?;
            let dest = outdir.join(crate::campus::filename::response_name(&response, name));
            pb.set_message(format!("[{}/{tot}] downloading '{name}'...", i + 1));
            log::info!("downloading attachment {name} to {}", dest.display());
            crate::campus::api::Client::save_attachment(response, &dest)
                .await
                .with_context(|| format!("download attachment '{name}'"))?;
            pb.inc(1);
        }

        pb.finish_with_message("done.");
        ctx.multi.remove(&pb);
    }

    Ok(())
}

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::service::thesis;

#[derive(clap::Args)]
pub struct CommandThesisLib {
    #[command(subcommand)]
    command: ThesisLibCommands,
}

#[derive(Subcommand)]
enum ThesisLibCommands {
    /// 搜索学位论文
    Search { keyword: String },
    /// 下载学位论文并转换为 PDF 文件
    #[command(visible_alias("down"))]
    Download {
        /// 学位论文 ID (形如 `hU5a4no4tbM1zJIlMBTdy8YGcsX5YalOoY3wPzTosgs%3D`, 可通过 `pku-tui th search [keyword]` 查看)
        keyid: String,
        /// 文件下载目录 (支持相对路径)
        #[arg(short = 'o', long)]
        outdir: Option<std::path::PathBuf>,
        /// 并发下载页数（最多 5 页）
        #[arg(short = 'j', long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..))]
        job: u32,
        /// 是否保存每一页的图片
        #[arg(long)]
        save_image: bool,
    },
}

pub async fn run(cmd: CommandThesisLib, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let sp = ctx.spinner();
    sp.set_message("读取配置…");
    let cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("读取配置失败")?;
    sp.set_message("登录学位论文库…");
    let library = thesis::login(&cfg).await?;
    match cmd.command {
        ThesisLibCommands::Search { keyword } => {
            sp.set_message("检索论文…");
            let data = library.search(&keyword).await?;
            sp.finish_and_clear();
            ctx.remove_spinner(sp);
            let mut buf = Vec::new();
            for item in data.items() {
                writeln!(
                    buf,
                    "{B}{}{B:#}  {} {} {} {} {}  {D}{}{D:#}",
                    item.title,
                    item.author,
                    item.department,
                    item.teacher_name,
                    item.degree_type,
                    item.degree_year,
                    item.keyid
                )?;
            }
            buf_try!(@try fs::stdout().write_all(buf).await);
        }
        ThesisLibCommands::Download {
            keyid,
            outdir,
            job,
            save_image,
        } => {
            sp.set_message("读取论文目录…");
            let download = thesis::Download {
                outdir: outdir.as_deref().unwrap_or(Path::new(".")),
                title: None,
                jobs: job as usize,
                save_image,
            };
            let (_, path) = download
                .save(&library, &keyid, &AtomicBool::new(false), |done, total| {
                    if done == total {
                        sp.set_message("正在校验页面并生成 PDF…");
                    } else {
                        sp.set_message(format!("页面 {done}/{total}"));
                    }
                })
                .await?;
            sp.finish_and_clear();
            ctx.remove_spinner(sp);
            println!("已保存 {}", path.display());
        }
    }
    Ok(())
}

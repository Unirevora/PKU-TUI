use super::*;
use crate::campus::send_bark_notification;
use anyhow::Context;

#[derive(clap::Args)]
pub struct CommandBark {
    #[command(subcommand)]
    command: BarkCommands,
}

#[derive(Subcommand)]
enum BarkCommands {
    /// 初始化 Bark 通知令牌
    Init,
    /// 测试 Bark 通知
    Test,
}

pub async fn run(cmd: CommandBark, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    match cmd.command {
        BarkCommands::Init => init(ctx).await?,
        BarkCommands::Test => test(ctx).await?,
    }
    Ok(())
}

async fn init(ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let mut cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;

    let token = inquire::Password::new("输入 Bark 通知令牌:")
        .without_confirmation()
        .prompt()?;

    cfg.bark = Some(config::BarkConfig { token });

    config::write_cfg(&ctx.config_path, &cfg).await?;

    println!("{GR}{B}Bark 通知令牌已更新{B:#}{GR:#}");
    Ok(())
}

async fn test(ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;

    let Some(bark_cfg) = cfg.bark.as_ref() else {
        anyhow::bail!("Bark 通知未配置，请先运行 'pku-tui bark init'");
    };

    send_bark_notification(&bark_cfg.token, "PKU-TUI 测试", "Bark 通知功能正常").await?;

    println!("{GR}{B}Bark 通知发送成功{B:#}{GR:#}");
    Ok(())
}

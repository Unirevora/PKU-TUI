use super::*;
use anyhow::Context;

#[derive(clap::Args)]
pub struct CommandTtshitu {
    #[command(subcommand)]
    command: TtshituCommands,
}

#[derive(Subcommand)]
enum TtshituCommands {
    /// 初始化图形验证码识别账户
    Init,
    /// 测试图形验证码识别
    Test { image_path: Option<String> },
}

pub async fn run(cmd: CommandTtshitu, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    match cmd.command {
        TtshituCommands::Init => init(ctx).await?,
        TtshituCommands::Test { image_path } => test(ctx, image_path).await?,
    }
    Ok(())
}

async fn init(ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let mut cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;

    let username = inquire::Text::new("输入 TT 识图用户名:").prompt()?;
    let password = inquire::Password::new("输入 TT 识图密码:")
        .with_custom_confirmation_message("再次输入密码:")
        .with_custom_confirmation_error_message("两次输入的密码不一致")
        .prompt()?;

    cfg.ttshitu = Some(config::TTShiTuConfig { username, password });

    config::write_cfg(&ctx.config_path, &cfg).await?;

    println!("TT 识图配置已更新");
    Ok(())
}

async fn test(ctx: &CommandCtx<'_>, image_path: Option<String>) -> anyhow::Result<()> {
    let c = crate::campus::http::Client::from_cyper(cyper::Client::new()?);

    let cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;
    let ttshitu_cfg = cfg.ttshitu.as_ref().context("ttshitu not configured")?;

    let b64_image = if let Some(path) = &image_path {
        let data = fs::read(path).await.context("read image file")?;
        crate::campus::ttshitu::jpeg_to_b64(&data)?
    } else {
        crate::campus::ttshitu::TEST_IMAGE.to_string()
    };

    let res = crate::campus::ttshitu::recognize(
        &c,
        ttshitu_cfg.username.clone(),
        ttshitu_cfg.password.clone(),
        b64_image,
    )
    .await
    .context("recognize image")?;

    if image_path.is_none() {
        anyhow::ensure!(res == "vfg8", "unexpected recognition result: {res}");
        println!("TT 识图功能正常");
    } else {
        println!("TT 识图识别结果为 {res}");
    }

    Ok(())
}

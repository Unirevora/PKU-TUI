mod app;
mod cli;
mod data;
mod domain;
mod preferences;
mod runtime;
mod system_path;
mod theme;
mod ui;

#[cfg(feature = "real")]
mod campus;
#[cfg(feature = "real")]
mod commands;
#[cfg(feature = "real")]
mod service;

use anyhow::Result;

#[compio::main]
async fn main() -> Result<()> {
    let args = cli::parse();
    if args.licenses {
        println!("{}", include_str!("../../../THIRD_PARTY_LICENSES.md"));
        return Ok(());
    }
    if args.demo {
        let mut app = app::App::new();
        app.demo = true;
        app.load_preferences();
        return runtime::run(app, data::MockDataSource::new(), args.otp_code).await;
    }

    #[cfg(feature = "real")]
    {
        if let Some(dir) = args.cache_dir {
            campus::utils::set_cache_dir(dir);
        }
        if let Some(command) = args.command {
            return commands::run(command, args.config).await;
        }
        let mut app = app::App::new();
        let config = args
            .config
            .unwrap_or_else(campus::utils::default_config_path);
        app.settings.config_path = config.display().to_string();
        let source = service::RealDataSource::new(Some(config), args.force);
        app.load_preferences();
        runtime::run(app, source, args.otp_code).await
    }

    #[cfg(not(feature = "real"))]
    anyhow::bail!("此构建仅提供演示界面，请使用 --demo")
}

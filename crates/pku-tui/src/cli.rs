//! One clap grammar for the executable and the in-app command palette.
use std::ffi::OsString;
use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(
    name = "pku-tui",
    version,
    about,
    subcommand_negates_reqs = true,
    after_help = "不带命令启动交互界面。按 Ctrl+P 或 : 打开命令面板。\n示例  pku-tui a ls -a    pku-tui ann ls    pku-tui v --help"
)]
pub struct Cli {
    /// 显示内置组件的版权和许可
    #[arg(long)]
    pub licenses: bool,

    /// 只使用演示数据，不访问网络
    #[arg(long)]
    pub demo: bool,

    /// 指定配置文件
    #[arg(
        long,
        global = true,
        env = "PKU3B_CONFIG",
        hide_env_values = true,
        value_name = "PATH"
    )]
    pub config: Option<PathBuf>,

    /// 指定缓存及登录会话目录
    #[arg(
        long,
        global = true,
        env = "PKU3B_CACHE_DIR",
        hide_env_values = true,
        value_name = "PATH"
    )]
    pub cache_dir: Option<PathBuf>,

    /// 界面登录所用的手机令牌
    #[arg(long, value_name = "CODE")]
    pub otp_code: Option<String>,

    /// 界面启动时强制登录并刷新缓存
    #[arg(short, long)]
    pub force: bool,

    #[cfg(feature = "real")]
    #[command(subcommand)]
    pub command: Option<crate::commands::Commands>,
}

pub fn is_prefix(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "pku3b" | "pku3b.exe" | "pku-tui" | "pku-tui.exe" | "pku"
    )
}

// Pass an optional OTP only to this child process, keeping the code out of the
// visible command line. A literal argument following -- is never interpreted.
#[cfg(feature = "real")]
pub fn forward_args(command: &mut std::process::Command, args: &[String]) {
    let mut tokens = args.iter();
    while let Some(arg) = tokens.next() {
        if arg == "--" {
            command.arg(arg).args(tokens);
            break;
        }
        let otp = if arg == "--otp-code" {
            tokens.next().map(String::as_str)
        } else {
            arg.strip_prefix("--otp-code=")
        };
        if let Some(value) = otp {
            command.env("PKU_TUI_COMMAND_OTP", value);
        } else {
            command.arg(arg);
        }
    }
}

pub fn parse() -> Cli {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().and_then(|s| s.to_str()).is_some_and(is_prefix) {
        args.next();
    }
    let cli = Cli::parse_from(std::iter::once(OsString::from("pku-tui")).chain(args));
    #[cfg(feature = "real")]
    if cli.command.is_some() && (cli.demo || cli.otp_code.is_some() || cli.force) {
        use clap::CommandFactory;
        Cli::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "--demo、--force 和 --otp-code 是界面启动参数。命令参数请放在对应的命令名后。",
            )
            .exit();
    }
    cli
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, error::ErrorKind};

    #[cfg(feature = "real")]
    #[test]
    fn tokens_do_not_appear_in_child_arguments() {
        for flags in [vec!["--otp-code", "123456"], vec!["--otp-code=123456"]] {
            let mut cmd = std::process::Command::new("unused");
            let args: Vec<_> = std::iter::once("a")
                .chain(flags)
                .chain(["ls"])
                .map(str::to_owned)
                .collect();
            forward_args(&mut cmd, &args);
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["a", "ls"]);
            assert_eq!(cmd.get_envs().count(), 1);
        }
    }

    #[test]
    fn startup_options_and_help() {
        Cli::command().debug_assert();
        let cli = Cli::try_parse_from([
            "pku-tui",
            "--demo",
            "--config",
            "cfg.toml",
            "--cache-dir",
            "cache",
            "--otp-code",
            "123456",
            "--force",
        ])
        .unwrap();
        assert!(cli.demo && cli.force);
        assert_eq!(cli.config, Some(PathBuf::from("cfg.toml")));
        assert_eq!(cli.cache_dir, Some(PathBuf::from("cache")));
        assert_eq!(cli.otp_code.as_deref(), Some("123456"));
        assert!(!Cli::try_parse_from(["pku-tui"]).unwrap().demo);
        for (flag, kind) in [
            ("--version", ErrorKind::DisplayVersion),
            ("-h", ErrorKind::DisplayHelp),
        ] {
            assert_eq!(
                Cli::try_parse_from(["pku-tui", flag]).err().unwrap().kind(),
                kind
            );
        }
        for flag in ["--config", "--otp-code", "--nope"] {
            assert!(Cli::try_parse_from(["pku-tui", flag]).is_err());
        }
    }

    #[cfg(feature = "real")]
    #[test]
    fn compatible_commands_and_nested_aliases() {
        for input in [
            "a -f ls -a",
            "assignment list",
            "ann ls",
            "announcement list",
            "ct",
            "coursetable",
            "g",
            "grades",
            "cc list",
            "v list",
            "s -d major show",
            "ta group show 1",
            "th search 史学",
            "b init",
            "tt init",
            "config secret-backend",
            "cache",
            "cache clean",
            "init",
        ] {
            let parsed =
                Cli::try_parse_from(std::iter::once("pku-tui").chain(input.split_whitespace()))
                    .unwrap_or_else(|e| panic!("{input}: {e}"));
            assert!(parsed.command.is_some(), "{input}");
        }
    }
}

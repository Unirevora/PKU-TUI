use super::*;
use crate::campus::config;
use crate::service::schedule;
use anyhow::Context;
use compio::buf::buf_try;
use compio::fs;
use compio::io::AsyncWriteExt;
use std::io::Write;

#[derive(clap::Args)]
pub struct CommandCourseTable {
    /// 强制刷新
    #[arg(short, long, default_value = "false")]
    force: bool,

    /// 显示原始 JSON 数据（用于调试）
    #[arg(short, long, default_value = "false")]
    raw: bool,

    /// 手机令牌码。当需要使用 OTP 登录，但未提供此参数时，将会从命令行交互式读取 OTP 码。
    #[arg(long, default_value = "", env = "PKU_TUI_COMMAND_OTP", hide_env = true)]
    otp_code: String,
}

/// 获取个人课表
pub async fn run(cmd: CommandCourseTable, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let CommandCourseTable {
        force,
        raw,
        otp_code,
    } = cmd;

    let sp = ctx.spinner();
    sp.set_message("reading config...");
    let cfg = config::read_cfg(&ctx.config_path)
        .await
        .context("read config file")?;

    let client = build_client(!force, &cfg.username).await?;

    sp.set_message("logging in to portal...");

    let otp_code = if client
        .portal_login_require_otp(&cfg.username)
        .await
        .context("check if OTP is required")?
        && otp_code.is_empty()
    {
        inquire::Text::new("请输入手机令牌（OTP）码: ").prompt()?
    } else {
        otp_code
    };

    let portal = client
        .portal(&cfg.username, &cfg.password, &otp_code)
        .await
        .context("login to portal")?;

    sp.set_message("fetching course table...");

    let raw_data = portal.get_my_course_table().await?;

    sp.finish_and_clear();

    // 输出结果
    let mut outbuf = Vec::new();
    if raw {
        writeln!(outbuf, "{}", raw_data)?;
    } else {
        let json: serde_json::Value = serde_json::from_str(&raw_data)?;
        if let Some(courses) = json.get("course").and_then(|c| c.as_array()) {
            if courses.is_empty() {
                writeln!(outbuf, "暂无课表数据")?;
            } else {
                writeln!(outbuf, "个人课表\n")?;

                let blocks = schedule::blocks(courses)?;
                let days = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
                for group in blocks.chunk_by(|a, b| a.day == b.day) {
                    writeln!(outbuf, "[{}]", days[usize::from(group[0].day) - 1])?;
                    for block in group {
                        let info = format_course_info(block.info);
                        if block.start == block.end {
                            writeln!(outbuf, "  第{}节: {}", block.start, info)?;
                        } else {
                            writeln!(outbuf, "  第{}-{}节: {}", block.start, block.end, info)?;
                        }
                    }
                    writeln!(outbuf)?;
                }
            }
        } else {
            writeln!(outbuf, "{}", raw_data)?;
        }
    }
    buf_try!(@try fs::stdout().write_all(outbuf).await);

    Ok(())
}

fn format_course_info(info: &str) -> String {
    let info = schedule::parse_info(info);
    let mut result = info.title.to_owned();
    for (label, value) in [
        ("", info.class),
        ("教师：", info.teacher),
        ("考试：", info.exam),
    ] {
        if !value.is_empty() {
            result.push_str(" | ");
            result.push_str(label);
            result.push_str(value);
        }
    }
    result
}

#[test]
fn course_table_keeps_teacher_and_exam_metadata() {
    assert_eq!(
        format_course_info(
            "物理 (B)(主)上课信息：理教 201 1-16周 教师：张老师 考试信息：闭卷<br/>"
        ),
        "物理 (B) | 理教 201 1-16周 | 教师：张老师 | 考试：闭卷"
    );
}

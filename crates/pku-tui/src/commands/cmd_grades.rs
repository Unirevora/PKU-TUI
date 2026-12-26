use super::*;

#[derive(clap::Args)]
pub struct CommandGrades {
    #[arg(short, long, default_value = "false")]
    force: bool,
    #[arg(long, default_value = "false")]
    all_term: bool,
    #[arg(long, default_value = "", env = "PKU_TUI_COMMAND_OTP", hide_env = true)]
    otp_code: String,
}

fn extract_term(name: &str) -> &str {
    crate::domain::split_course_term(name).1.unwrap_or_default()
}

pub async fn run(cmd: CommandGrades, ctx: &CommandCtx<'_>) -> anyhow::Result<()> {
    let (b, sp) = load_blackboard(ctx, cmd.otp_code, cmd.force).await?;

    sp.set_message("fetching user info...");
    let user_id = b.user_info_id().await?;

    sp.set_message("fetching courses...");
    let mut enrollments = b.user_courses(&user_id).await?;
    enrollments.retain(|e| e.course_role_id == "Student");

    let mut all_grades = Vec::new();
    let mut latest_term = String::new();
    let mut failures = 0;
    let total = enrollments.len();

    for (i, enrollment) in enrollments.iter().enumerate() {
        sp.set_message(format!("fetching grades {}/{}...", i + 1, total));

        let detail = match b.course_detail(&enrollment.course_id).await {
            Ok(d) => d,
            Err(e) => {
                failures += 1;
                log::error!("error fetching course detail: {e}");
                continue;
            }
        };

        if !detail.data().is_available() {
            continue;
        }

        let term = extract_term(detail.data().name());
        if term > latest_term.as_str() {
            latest_term = term.to_owned();
        }
        match detail.all_grades(&user_id).await {
            Ok((grades, failed)) => {
                failures += usize::from(failed > 0);
                all_grades.extend(grades);
            }
            Err(err) => {
                failures += 1;
                log::warn!("gradebook unavailable: {err:#}");
            }
        }
    }

    sp.finish_and_clear();
    all_grades.retain(|g| {
        g.score.is_some() && (cmd.all_term || extract_term(&g.course_name) == latest_term)
    });
    if failures > 0 {
        anyhow::ensure!(
            !all_grades.is_empty(),
            "{failures} 门课的成绩未能完整读取，请稍后重试"
        );
        eprintln!("{failures} 门课的成绩可能不完整，请稍后重试");
    }
    print_grades(&all_grades).await
}

async fn print_grades(grades: &[GradeRecord]) -> anyhow::Result<()> {
    if grades.is_empty() {
        println!("暂无成绩数据");
        return Ok(());
    }

    let mut courses: Vec<&str> = Vec::new();
    let mut course_map: std::collections::HashMap<&str, Vec<&GradeRecord>> =
        std::collections::HashMap::new();
    for g in grades {
        if !course_map.contains_key(g.course_name.as_str()) {
            courses.push(&g.course_name);
        }
        course_map
            .entry(g.course_name.as_str())
            .or_default()
            .push(g);
    }

    let mut outbuf = Vec::new();
    let mut displayed = 0usize;

    for course_name in &courses {
        let items = &course_map[*course_name];
        if items.iter().all(|item| item.score.is_none()) {
            continue;
        }
        if displayed == 0 {
            writeln!(outbuf, "{D}>{D:#} {B}成绩查询{B:#} {D}<{D:#}\n")?;
        }
        displayed += 1;
        writeln!(outbuf, "{BL}{B}{course_name}{B:#}{BL:#}")?;
        for item in items {
            let Some(score) = item.score else {
                continue;
            };
            write!(outbuf, "{D}*{D:#} {} {GR}{score}{GR:#}", item.column.name)?;
            if let Some(max) = &item.column.score
                && max.possible > 0.0
            {
                write!(outbuf, "{D} / {}{D:#}", max.possible)?;
            }
            writeln!(outbuf)?;
        }
        writeln!(outbuf)?;
    }

    if displayed == 0 {
        println!("暂无成绩数据");
    } else {
        buf_try!(@try fs::stdout().write_all(outbuf).await);
    }
    Ok(())
}

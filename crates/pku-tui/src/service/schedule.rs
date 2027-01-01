use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::Value;

use crate::domain::CourseTableEntry;

pub(crate) struct Block<'a> {
    pub day: u8,
    pub start: u8,
    pub end: u8,
    pub info: &'a str,
}

/// Portal rows are periods. Empty periods separate even identically named classes.
pub(crate) fn blocks(slots: &[Value]) -> Result<Vec<Block<'_>>> {
    ensure!(slots.len() <= u8::MAX as usize, "课表节次数超出范围");
    let mut blocks: Vec<Block<'_>> = Vec::new();
    let days = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    for (day_index, key) in days.into_iter().enumerate() {
        let day = (day_index + 1) as u8;
        for (index, slot) in slots.iter().enumerate() {
            let Some(info) = slot[key]["courseName"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let period = (index + 1) as u8;
            if let Some(last) = blocks.last_mut()
                && last.day == day
                && last.end == period - 1
                && last.info == info
            {
                last.end = period;
            } else {
                blocks.push(Block {
                    day,
                    start: period,
                    end: period,
                    info,
                });
            }
        }
    }
    Ok(blocks)
}

pub(crate) struct Info<'a> {
    pub title: &'a str,
    pub class: &'a str,
    pub teacher: &'a str,
    pub exam: &'a str,
}

/// Accept both punctuation styles and keep byte offsets out of multibyte characters.
pub(crate) fn parse_info(info: &str) -> Info<'_> {
    fn split_field<'a>(info: &'a str, name: &str) -> (&'a str, &'a str) {
        for (pos, _) in info.match_indices(name) {
            let rest = info[pos + name.len()..].trim_start();
            if let Some(value) = rest.strip_prefix([':', '：']) {
                return (info[..pos].trim(), value.trim());
            }
        }
        (info.trim(), "")
    }
    let (before_exam, exam) = split_field(info, "考试信息");
    let (before_teacher, teacher) = split_field(before_exam, "教师");
    let (title, class) = split_field(before_teacher, "上课信息");
    let title = title
        .split("(主)")
        .next()
        .unwrap_or_default()
        .split("（主）")
        .next()
        .unwrap_or_default();
    fn plain(s: &str) -> &str {
        s.split('<').next().unwrap_or_default().trim()
    }
    Info {
        title: plain(title),
        class: plain(class),
        teacher: plain(teacher).split_whitespace().next().unwrap_or_default(),
        exam: plain(exam),
    }
}

fn split_class_info(class: &str) -> (Option<String>, Option<String>) {
    // A weekday such as 周一 does not specify which weeks this class runs.
    static WEEKS: LazyLock<Regex> = LazyLock::new(|| {
        let range = r"第?\s*[0-9]{1,2}(?:\s*[-~至–－]\s*[0-9]{1,2})?";
        let suffix = r"(?:[单双]周|周(?:\s*(?:[（(][单双]周?[）)]|[单双]周))?)";
        Regex::new(&format!(
            r"(?:^|[\s|：:])(?:周次\s*[:：]\s*)?(?<weeks>{range}(?:{suffix}?\s*[,，、]\s*{range})*\s*{suffix})"
        ))
        .expect("valid week expression")
    });
    let Some(captures) = WEEKS.captures(class) else {
        return ((!class.is_empty()).then(|| class.to_owned()), None);
    };
    let matched = captures.get(0).unwrap();
    let before = class[..matched.start()].trim_end_matches([' ', '|', '：', ':']);
    let after = class[matched.end()..].trim_start_matches([' ', '|', '：', ':']);
    let location = [before.trim(), after.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let weeks: String = captures["weeks"].split_whitespace().collect();
    ((!location.is_empty()).then_some(location), Some(weeks))
}

pub(super) fn parse_course_table(raw: &str) -> Result<Vec<CourseTableEntry>> {
    let json: Value = serde_json::from_str(raw).context("解析课表 JSON 失败")?;
    let slots = json["course"].as_array().context("课表缺少 course 数组")?;
    Ok(blocks(slots)?
        .into_iter()
        .map(|block| {
            let info = parse_info(block.info);
            let (location, weeks) = split_class_info(info.class);
            CourseTableEntry {
                day: block.day,
                start: block.start,
                end: block.end,
                title: info.title.to_owned(),
                location,
                weeks,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_adjacent_periods_on_the_same_day_merge() {
        let raw = r#"{"course":[
            {"mon":{"courseName":"数学 (B)"}, "tue":{"courseName":"数学 (B)"}},
            {"mon":{"courseName":" 数学 (B) "}},
            {"mon":{"courseName":" "}},
            {"mon":{"courseName":"数学 (B)"}},
            {},
            {"sun":{"courseName":"数学 (B)"}}
        ]}"#;
        let entries = parse_course_table(raw).unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.day, entry.start, entry.end))
                .collect::<Vec<_>>(),
            [(1, 1, 2), (1, 4, 4), (2, 1, 1), (7, 6, 6)]
        );
        assert!(blocks(&vec![Value::Null; 256]).is_err());
        assert!(parse_course_table("{}").is_err());
    }

    #[test]
    fn odd_even_week_markers_are_not_mistaken_for_the_room() {
        for (class, first) in [
            ("二教 201 1-16周（单）", 1),
            ("二教 201 1-16双周", 2),
            ("二教 201 1-16周 (双周)", 2),
        ] {
            let (room, weeks) = split_class_info(class);
            assert_eq!(room.as_deref(), Some("二教 201"));
            assert!(crate::app::runs_in_week(weeks.as_deref(), first));
            assert!(!crate::app::runs_in_week(weeks.as_deref(), first + 1));
        }
    }

    #[test]
    fn full_width_punctuation_and_mixed_week_ranges() {
        let info = parse_info(
            "建筑史（主）上课信息：理教 201：第1-8周、10-12周 教师: 张老师 考试信息：闭卷<br>",
        );
        assert_eq!(
            (info.title, info.teacher, info.exam),
            ("建筑史", "张老师", "闭卷")
        );
        assert_eq!(
            split_class_info(info.class),
            (Some("理教 201".into()), Some("第1-8周、10-12周".into()))
        );
        let info = parse_info("高等数学 (B) 上课信息: 周次：1 - 16 周 二教");
        assert_eq!(info.title, "高等数学 (B)");
        assert_eq!(
            split_class_info(info.class),
            (Some("二教".into()), Some("1-16周".into()))
        );
        assert_eq!(
            split_class_info("周一 理教 201"),
            (Some("周一 理教 201".into()), None)
        );
        assert_eq!(split_class_info("第2周"), (None, Some("第2周".into())));
    }
}

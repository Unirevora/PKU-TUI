use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::borrow::Cow;

use crate::app::{App, View, course_teacher_label, course_term_label};
use crate::data::DataSource;
use crate::domain::{CourseContentKind, TaskStatus};
use crate::theme::Theme;

use super::layout::{self, UiLayout};

pub fn render<D: DataSource>(
    frame: &mut Frame,
    area: Rect,
    app: &App<D>,
    theme: &Theme,
    layout: &UiLayout,
) {
    let view = app.view();
    let len = app.visible_len(view);
    let loading = len == 0
        && (app.is_view_loading(view)
            || (app.is_loading() && app.session() != crate::app::SessionState::Authenticated));
    let inner = layout::block_inner(area);
    let focused = !app.detail_open() || layout.detail.is_none();
    let count = if loading {
        "加载中".into()
    } else if len > 0 {
        format!("{} / {len}", app.selected_index() + 1)
    } else {
        format!("{len} 项")
    };
    let label = format!(" {} ", view.label());
    let available = inner
        .width
        .saturating_sub(layout::text_width(&label) + layout::text_width(&count) + 3);
    let context = if !app.filter().is_empty() {
        format!("/ {}", app.filter())
    } else {
        String::new()
    };
    let context = if !context.is_empty() && available >= 6 {
        format!("· {} ", layout::fit(&context, available - 2))
    } else {
        String::new()
    };
    let block = super::panels::pane(theme)
        .style(theme.panel_style())
        .title(Line::from(vec![
            Span::styled(label, theme.title_style()),
            Span::styled(context, theme.accent_soft_style()),
        ]))
        .title(Line::from(Span::styled(format!(" {count} "), theme.muted_style())).right_aligned());
    frame.render_widget(block, area);
    if inner.is_empty() || inner.width <= 3 {
        return;
    }
    if len == 0 {
        let (message, hint) = if loading {
            (
                format!("{} {}", super::spinner(app.tick), super::loading_label(app)),
                "",
            )
        } else if !app.filter().is_empty() {
            ("没有匹配的结果".into(), "按 / 修改或清空筛选")
        } else if view == View::Tasks {
            ("暂无任务".into(), "下载和其他后台操作会显示在这里")
        } else if view == View::Thesis {
            ("暂无检索结果".into(), "按 Space 检索论文")
        } else if view == View::TaGrading && app.picker_courses().is_empty() {
            ("暂无助教课程".into(), "按 r 刷新")
        } else if view.supports_all_courses() && app.picker_course().is_none() {
            (format!("暂无{}", view.label()), "按 r 刷新")
        } else if view.has_course_picker() {
            (
                format!("当前课程暂无{}", view.label()),
                "按 F2 选择其他课程",
            )
        } else {
            (format!("暂无{}", view.label()), "按 r 刷新")
        };
        let height = inner.height.min(2);
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(message, theme.accent_style()),
                Line::styled(hint, theme.muted_style()),
            ])
            .alignment(Alignment::Center),
            Rect {
                y: inner.y + (inner.height - height) / 2,
                height,
                ..inner
            },
        );
        return;
    }

    let offset = layout.list_offset;
    let end = len.min(offset + layout.list_visible_count);
    for index in offset..end {
        let row = Rect {
            y: inner.y + layout.list_stride * (index - offset) as u16,
            height: 2.min(inner.height),
            ..inner
        };
        let selected = index == app.selected_index();
        let width = row.width.saturating_sub(3);
        let (title, subtitle, status) = row_text(app, index, theme, width);
        let buf = frame.buffer_mut();
        if selected {
            buf.set_style(row, Style::default().bg(theme.selection_bg));
            for y in row.y..row.bottom() {
                buf.set_string(
                    row.x,
                    y,
                    "▌",
                    if focused {
                        theme.accent_style()
                    } else {
                        theme.muted_style()
                    },
                );
            }
        }
        let x = row.x + 2;
        let title_style = if selected {
            theme.selected_style()
        } else {
            theme.foreground_style()
        };
        let course_id = match view {
            View::Announcements => app
                .visible_announcements()
                .get(index)
                .map(|row| &row.course_id),
            View::Assignments => app
                .visible_assignments()
                .get(index)
                .map(|row| &row.course_id),
            _ => None,
        };
        let mut title_width = width;
        if let Some(id) = course_id
            && app.picker_course().is_none()
            && width >= 14
        {
            let course = app.course_name(id);
            let cells = (width / 3)
                .max(8)
                .max(width.saturating_sub(layout::text_width(title).max(8) + 2));
            let label = layout::fit(&course, cells);
            let used = layout::text_width(&label);
            title_width = width.saturating_sub(used + 2);
            buf.set_string(x + width - used, row.y, label, theme.accent_soft_style());
        }
        buf.set_stringn(
            x,
            row.y,
            layout::fit(title, title_width),
            title_width as usize,
            title_style,
        );
        if row.height < 2 {
            continue;
        }
        let mut space = width;
        if let Some((label, style)) = status {
            let cells = layout::text_width(&label);
            if cells <= width {
                space = width.saturating_sub(cells + 2);
                buf.set_string(
                    x + width - cells,
                    row.y + 1,
                    label,
                    style.add_modifier(Modifier::BOLD),
                );
            }
        }
        buf.set_stringn(
            x,
            row.y + 1,
            layout::fit(&subtitle, space),
            space as usize,
            if selected {
                theme.accent_style()
            } else {
                theme.muted_style()
            },
        );
    }
    super::scrollbar::render(frame, area, len, layout.list_visible_count, offset, theme);
}

type RowText<'a> = (&'a str, String, Option<(Cow<'static, str>, Style)>);

fn row_text<'a, D: DataSource>(
    app: &'a App<D>,
    index: usize,
    theme: &Theme,
    width: u16,
) -> RowText<'a> {
    match app.view() {
        View::Courses => {
            let item = app.visible_courses().get(index).unwrap();
            (
                &item.title,
                format!(
                    "{} · {}",
                    course_teacher_label(item),
                    course_term_label(item)
                ),
                None,
            )
        }
        View::Announcements => {
            let item = app.visible_announcements().get(index).unwrap();
            (
                &item.title,
                item.time.as_deref().unwrap_or("未知时间").into(),
                (!item.attachments.is_empty())
                    .then_some(("附件".into(), theme.accent_soft_style())),
            )
        }
        View::Assignments => {
            let item = app.visible_assignments().get(index).unwrap();
            let subtitle = if item.grade_only() {
                "课程成绩"
            } else {
                item.deadline.as_deref().unwrap_or("无截止时间")
            };
            let status = if let Some(grade) = &item.grade {
                let full = format!("已评分 {}", grade.label());
                let short = format!("已评分 {}", grade.score);
                let label = if layout::text_width(subtitle) + 2 + layout::text_width(&full) <= width
                {
                    full.into()
                } else if layout::text_width(&short) <= width {
                    short.into()
                } else {
                    "已评分".into()
                };
                (label, theme.grade_style())
            } else if item.submitted {
                ("已提交".into(), theme.accent_soft_style())
            } else {
                ("未提交".into(), theme.warning_style())
            };
            (&item.title, subtitle.into(), Some(status))
        }
        View::CourseContent => {
            let item = app.visible_contents().get(index).unwrap();
            let label = content_kind_label(item.kind);
            let files = item.file_count();
            let status = match app.content_task(item).map(|task| task.status) {
                Some(TaskStatus::Done) => (
                    if files == 0 { "已保存" } else { "已下载" }.into(),
                    theme.success_style(),
                ),
                Some(TaskStatus::Failed) => ("下载失败".into(), theme.error_style()),
                Some(TaskStatus::Cancelled) => ("已停止".into(), theme.warning_style()),
                Some(_) => ("下载中".into(), theme.warning_style()),
                None if files > 0 => (format!("{files} 个文件").into(), theme.accent_soft_style()),
                None if item.kind == CourseContentKind::Document && item.has_text() => {
                    ("正文".into(), theme.accent_soft_style())
                }
                None => (label.into(), theme.muted_style()),
            };
            let subtitle = item
                .summary
                .as_deref()
                .and_then(|s| s.lines().next())
                .or_else(|| item.attachments.first().map(|a| a.name.as_str()))
                .unwrap_or(if item.kind == CourseContentKind::File {
                    "教学网文件"
                } else {
                    ""
                });
            (&item.title, subtitle.into(), Some(status))
        }
        View::Downloads => {
            let item = app.visible_replays().get(index).unwrap();
            (
                &item.title,
                item.duration.as_deref().unwrap_or("未知时长").into(),
                Some(if item.downloaded {
                    ("已下载".into(), theme.success_style())
                } else {
                    ("未下载".into(), theme.muted_style())
                }),
            )
        }
        View::Enrollment => {
            let item = app.visible_enrollment().get(index).unwrap();
            (
                &item.title,
                format!(
                    "{} · 余量 {}",
                    item.teachers.as_deref().unwrap_or("未知教师"),
                    item.remaining
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "—".into())
                ),
                Some(if item.selected {
                    ("已选".into(), theme.success_style())
                } else {
                    ("未选".into(), theme.muted_style())
                }),
            )
        }
        View::TaGrading => {
            let item = app.visible_ta_grades().get(index).unwrap();
            (
                &item.title,
                format!(
                    "{} · {} 条记录",
                    item.column.as_deref().unwrap_or("未命名成绩列"),
                    item.entries.len()
                ),
                None,
            )
        }
        View::Tasks => {
            use crate::domain::TaskStatus;
            let task = app.task_rows().get(index).unwrap();
            let style = match task.status {
                TaskStatus::Done => theme.success_style(),
                TaskStatus::Failed => theme.error_style(),
                TaskStatus::Cancelled => theme.muted_style(),
                _ => theme.accent_style(),
            };
            let summary = match task.total {
                Some(n) if n > 0 && task.status.active() => format!(
                    "{:.0}% · {} / {}",
                    100.0 * task.completed as f64 / n as f64,
                    task.completed,
                    n
                ),
                _ => task.message.clone().unwrap_or_default(),
            };
            (
                app.task_title(task),
                summary,
                Some((task.status.label().into(), style)),
            )
        }
        View::Thesis => {
            let item = app.visible_thesis_results().get(index).unwrap();
            (
                &item.title,
                format!(
                    "{} · {} · {} {}",
                    item.author, item.department, item.degree_type, item.degree_year
                ),
                None,
            )
        }
        _ => unreachable!("only list views have rows"),
    }
}

pub fn content_kind_label(kind: CourseContentKind) -> &'static str {
    match kind {
        CourseContentKind::File => "文件",
        CourseContentKind::Folder => "文件夹",
        CourseContentKind::Document => "文档",
        CourseContentKind::Video => "视频",
        CourseContentKind::Assignment => "作业",
        CourseContentKind::Link => "链接",
        CourseContentKind::Other => "其他",
    }
}

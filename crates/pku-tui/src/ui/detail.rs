use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::{App, View};
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout::{self, UiLayout};
use super::tasks;

pub fn render<D: DataSource>(
    frame: &mut Frame,
    area: Rect,
    app: &App<D>,
    theme: &Theme,
    layout: &UiLayout,
) -> (u16, u16) {
    let view = app.view();
    let error = app.view_error(view);
    let mut block = super::panels::pane(theme);
    block = if error.is_some() {
        block.border_style(theme.error_style()).title(Span::styled(
            format!(" {} · 加载失败 ", view.label()),
            theme.error_style(),
        ))
    } else if app.attachment_cursor.is_some() {
        block.border_style(theme.focus_border_style())
    } else if view == View::Help {
        block.title(Span::styled(" 快捷键 ", theme.heading_style()))
    } else {
        block
    };
    frame.render_widget(block, area);
    let inner = layout::detail_inner(area, app);
    let gutter = if inner.width >= 54 { 2 } else { 1 };
    let content = Rect {
        x: inner.x + gutter,
        y: inner.y,
        width: inner.width.saturating_sub(2 * gutter),
        height: inner.height.saturating_sub(u16::from(
            !layout.buttons.is_empty() || view == View::Downloads,
        )),
    };
    if inner.is_empty() || content.width == 0 {
        return (0, 1);
    }
    let limits = if error.is_none() && view == View::Downloads {
        render_downloads(frame, content, app, theme, layout);
        let count = layout.task_count;
        let visible = layout.task_rows.len();
        let offset = layout.task_offset;
        super::scrollbar::render(frame, area, count, visible, offset, theme);
        (
            layout.task_max_scroll.min(u16::MAX as usize) as u16,
            visible as u16,
        )
    } else {
        let mut lines = if let Some(error) = error {
            error_lines(view, error, theme)
        } else if view == View::Help {
            super::panels::help_lines(app, theme)
        } else {
            build_lines(app, theme, content.width)
        };
        if lines.is_empty()
            && !app.is_view_loading(view)
            && (!app.is_loading() || app.session() == crate::app::SessionState::Authenticated)
        {
            let hint = if !app.filter().is_empty() {
                "按 / 修改筛选条件"
            } else if view.has_course_picker() && !app.picker_courses().is_empty() {
                "按 [ 或 ] 切换课程"
            } else {
                "选择条目后在这里查看详情"
            };
            lines.push(Line::styled(hint, theme.muted_style()));
        }
        if error.is_none() && view != View::Help {
            let (count, max, offset) = app.text_pane.borrow_mut().render(
                frame,
                &lines,
                (app.attachments(), app.attachment_cursor),
                content,
                app.detail_scroll(),
                theme,
            );
            super::scrollbar::render(
                frame,
                area,
                count,
                content.height as usize,
                offset as usize,
                theme,
            );
            (max, content.height.saturating_sub(1))
        } else {
            let paragraph = Paragraph::new(lines)
                .style(theme.foreground_style())
                .wrap(Wrap { trim: true });
            let count = paragraph.line_count(content.width);
            let max = count
                .saturating_sub(content.height as usize)
                .min(u16::MAX as usize) as u16;
            let offset = app.detail_scroll().min(max);
            frame.render_widget(paragraph.scroll((offset, 0)), content);
            super::scrollbar::render(
                frame,
                area,
                count,
                content.height as usize,
                offset as usize,
                theme,
            );
            (max, content.height.saturating_sub(1))
        }
    };
    if layout.modal.is_none() {
        render_buttons(frame, layout, area, theme, app.primary_button());
    }
    limits
}

fn error_lines<'a>(view: View, error: &'a str, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines: Vec<_> = error
        .lines()
        .map(|line| Line::styled(line, theme.error_style()))
        .collect();
    if view == View::Enrollment {
        lines.push(Line::from(""));
        let hint = if error.contains("不在选课时间")
            || error.contains("无选课权限")
            || error.contains("选课网系统提示")
        {
            "选课网暂未开放或账号没有权限，开放或授权后可重试。"
        } else {
            "选课网页面可能已更新，请检查网络或稍后重试。"
        };
        lines.push(Line::styled(hint, theme.warning_style()));
        lines.push(Line::styled(
            "点击重试加载，或按 r 刷新。",
            theme.muted_style(),
        ));
    }
    lines
}

fn render_downloads<D: DataSource>(
    frame: &mut Frame,
    content: Rect,
    app: &App<D>,
    theme: &Theme,
    layout: &UiLayout,
) {
    let mut lines = Vec::new();
    if let Some(replay) = app.visible_replays().get(app.selected_index()) {
        lines.push(Line::styled(
            layout::fit(&replay.title, content.width),
            theme.heading_style(),
        ));
        let mut info = replay.duration.as_deref().unwrap_or("未知时长").to_string();
        if let Some(size) = replay.size {
            info.push_str(&format!("  ·  {:.1} MiB", size as f64 / 1048576.0));
        }
        lines.push(Line::styled(info, theme.muted_style()));
    } else {
        lines.push(Line::styled("暂无回放", theme.muted_style()));
    }
    lines.push(if app.settings().ffmpeg_path.is_some() {
        Line::styled("ffmpeg 已就绪  ·  分片回放转为 MP4", theme.success_style())
    } else {
        Line::styled("内置合并为 TS  ·  可选 ffmpeg 转 MP4", theme.muted_style())
    });
    if !app.tasks().is_empty() {
        lines.push(Line::styled("下载与后台任务", theme.title_style()));
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            height: content.height.min(layout::REPLAY_HEADER),
            ..content
        },
    );
    tasks::render(frame, layout, app, theme);
}

fn render_buttons(
    frame: &mut Frame,
    layout: &UiLayout,
    area: Rect,
    theme: &Theme,
    primary: Option<crate::app::UiButton>,
) {
    for (index, (button, rect)) in layout.buttons.iter().enumerate() {
        if layout::contains(area, rect.x, rect.y) {
            let prefix = if layout.button_keys {
                layout::button_key(*button, primary)
            } else {
                ""
            };
            let label = format!("{prefix}{}", button.label());
            let style = if *button == crate::app::UiButton::DropCourse {
                theme.button_disabled_style()
            } else if index == 0 {
                theme.active_tab_style()
            } else {
                theme.button_style()
            };
            frame.render_widget(Paragraph::new(label).centered().style(style), *rect);
        }
    }
}

fn build_lines<'a, D: DataSource>(app: &'a App<D>, theme: &Theme, width: u16) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    match app.view() {
        View::Courses => {
            let highlighted = app.visible_courses().get(app.selected_index());
            if let Some(course) = highlighted {
                lines.push(Line::styled(course.title.as_str(), theme.heading_style()));
                push_field(&mut lines, "编号", &course.id, theme);
                push_field(
                    &mut lines,
                    "学期",
                    crate::app::course_term_label(course),
                    theme,
                );
                push_field(
                    &mut lines,
                    "教师",
                    crate::app::course_teacher_label(course),
                    theme,
                );
            }
        }
        View::Announcements => {
            if let Some(item) = app.visible_announcements().get(app.selected_index()) {
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                let course = app.course_name(&item.course_id);
                let when = item.time.as_deref().unwrap_or("时间未知");
                lines.push(Line::styled(
                    format!("{course}  ·  {when}"),
                    theme.muted_style(),
                ));
                lines.push(Line::from(""));
                for paragraph in &item.body {
                    lines.extend(paragraph.split('\n').map(Line::from));
                }
            }
        }
        View::Assignments => {
            if let Some(item) = app.visible_assignments().get(app.selected_index()) {
                let (label, style) = if let Some(grade) = &item.grade {
                    (format!("已评分  ·  {}", grade.label()), theme.grade_style())
                } else if item.submitted {
                    ("已提交".into(), theme.success_style())
                } else {
                    ("未提交".into(), theme.warning_style())
                };
                push_meta(
                    &mut lines,
                    app.course_name(&item.course_id),
                    label,
                    style,
                    width,
                    theme,
                );
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                if !item.grade_only() {
                    let info = if !item.submitted && item.grade.is_some() {
                        "  ·  未查到提交记录"
                    } else if item.can_submit() {
                        "  ·  仅支持文件提交"
                    } else if item.grade.is_some() {
                        "  ·  已提交"
                    } else {
                        ""
                    };
                    lines.push(Line::styled(
                        format!("截止  {}{info}", item.deadline.as_deref().unwrap_or("—")),
                        theme.muted_style(),
                    ));
                }
                lines.push(Line::from(""));
                for paragraph in &item.body {
                    lines.extend(paragraph.split('\n').map(Line::from));
                }
            }
        }
        View::CourseContent => {
            if let Some(item) = app.visible_contents().get(app.selected_index()) {
                let course = app.course_name(&item.course_id);
                push_meta(
                    &mut lines,
                    course,
                    super::list::content_kind_label(item.kind).to_owned(),
                    theme.accent_soft_style(),
                    width,
                    theme,
                );
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                if let Some(task) = app.content_task(item) {
                    let style = match task.status {
                        crate::domain::TaskStatus::Done => theme.success_style(),
                        crate::domain::TaskStatus::Failed => theme.error_style(),
                        _ => theme.warning_style(),
                    };
                    lines.push(Line::styled(
                        task.message.as_deref().unwrap_or(task.status.label()),
                        style,
                    ));
                    if task.status.active() {
                        lines.push(tasks::progress_line(app, task, width, theme));
                    }
                } else if item.file_count() > 1 {
                    lines.push(Line::styled(
                        format!("将下载全部 {} 个文件", item.file_count()),
                        theme.accent_soft_style(),
                    ));
                } else if item.file_count() == 0 && item.has_text() {
                    lines.push(Line::styled("正文将保存为 TXT 文件", theme.muted_style()));
                } else if item.kind == crate::domain::CourseContentKind::Folder {
                    lines.push(Line::styled(
                        "请在列表中选择文件夹内的具体资料",
                        theme.muted_style(),
                    ));
                }
                if let Some(summary) = &item.summary {
                    lines.push(Line::from(""));
                    lines.extend(summary.split('\n').map(Line::from));
                }
                if item.kind != crate::domain::CourseContentKind::File
                    && let Some(url) = &item.url
                {
                    push_field(&mut lines, "链接", url, theme);
                }
            }
        }
        View::Enrollment => {
            if let Some(item) = app.visible_enrollment().get(app.selected_index()) {
                let (label, style) = if item.selected {
                    ("已选", theme.success_style())
                } else {
                    ("未选", theme.muted_style())
                };
                push_meta(
                    &mut lines,
                    item.teachers.as_deref().unwrap_or("未知教师").into(),
                    label.into(),
                    style,
                    width,
                    theme,
                );
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                let seats = item
                    .remaining
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into());
                let capacity = item
                    .capacity
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into());
                lines.push(Line::from(vec![
                    Span::styled("余量  ", theme.muted_style()),
                    Span::styled(
                        seats,
                        match item.remaining {
                            Some(0) => theme.warning_style(),
                            Some(_) => theme.success_style(),
                            None => theme.muted_style(),
                        },
                    ),
                    Span::styled(format!("  ·  容量  {capacity}"), theme.muted_style()),
                ]));
                if item.selected {
                    lines.push(Line::from(Span::styled(
                        "未公开退选接口，请到选课网办理。",
                        theme.warning_style(),
                    )));
                }
                if let Some(note) = &item.note {
                    push_field(&mut lines, "备注", note, theme);
                }
            }
            lines.push(Line::from(""));
            let status = app.auto_enroll();
            lines.push(Line::styled("自动补退选", theme.title_style()));
            push_field(&mut lines, "尝试次数", status.attempts.to_string(), theme);
            if let Some(message) = &status.message {
                push_field(&mut lines, "消息", message, theme);
            }
        }
        View::TaGrading => {
            if let Some(item) = app.visible_ta_grades().get(app.selected_index()) {
                let course = app
                    .picker_course()
                    .filter(|c| c.id == item.course_id)
                    .map(|c| crate::app::course_display_title(c, app.show_course_term()))
                    .unwrap_or_else(|| item.course_id.clone());
                push_meta(
                    &mut lines,
                    course,
                    format!("{} 条记录", item.entries.len()),
                    theme.accent_soft_style(),
                    width,
                    theme,
                );
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                if let Some(column) = item.column.as_deref().filter(|s| *s != item.title) {
                    push_field(&mut lines, "成绩列", column, theme);
                }
                lines.push(Line::from(""));
                let id_width = item
                    .entries
                    .iter()
                    .map(|e| layout::text_width(&e.student_id))
                    .max()
                    .unwrap_or(0)
                    .max(4)
                    + 2;
                let score_width = item
                    .entries
                    .iter()
                    .filter_map(|e| e.score.as_deref())
                    .map(layout::text_width)
                    .max()
                    .unwrap_or(0)
                    .max(4);
                let mut record = |id: &str, name: &str, score: &str, style: Style| {
                    let name_at = layout::text_width(id);
                    let id_pad = if id_width + score_width + 8 <= width {
                        id_width.saturating_sub(name_at)
                    } else {
                        2
                    };
                    let used = name_at + id_pad + layout::text_width(name);
                    let gap = width
                        .min(54)
                        .saturating_sub(used + layout::text_width(score))
                        .max(2);
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("{id}{}", " ".repeat(id_pad.into())),
                            theme.muted_style(),
                        ),
                        Span::raw(format!("{name}{}", " ".repeat(gap.into()))),
                        Span::styled(score.to_owned(), style),
                    ]));
                };
                if !item.entries.is_empty() {
                    record("学号", "姓名", "成绩", theme.muted_style());
                }
                for entry in &item.entries {
                    record(
                        &entry.student_id,
                        entry.name.as_deref().unwrap_or("—"),
                        entry.score.as_deref().unwrap_or("—"),
                        if entry.score.is_some() {
                            theme.success_style()
                        } else {
                            theme.muted_style()
                        },
                    );
                }
            }
        }
        View::Tasks => {
            if let Some(task) = app.current_task() {
                lines.push(Line::styled(app.task_title(task), theme.heading_style()));
                push_field(&mut lines, "状态", task.status.label(), theme);
                if task.status.active() {
                    lines.push(tasks::progress_line(app, task, width, theme));
                } else if let Some(total) = task.total {
                    push_field(
                        &mut lines,
                        "进度",
                        format!("{} / {}", task.completed, total),
                        theme,
                    );
                }
                if let Some(msg) = &task.message
                    && msg != app.task_title(task)
                {
                    lines.push(Line::from(""));
                    lines.push(Line::from(msg.as_str()));
                }
                if let Some(logs) = app.task_logs(&task.id)
                    && !logs.is_empty()
                {
                    lines.push(Line::from(""));
                    lines.extend(logs.iter().map(|msg| Line::from(msg.as_str())));
                }
            }
        }
        View::Thesis => {
            if !app.thesis_query().is_empty() {
                lines.push(Line::styled(
                    format!("检索  ·  {}", app.thesis_query()),
                    theme.muted_style(),
                ));
            }
            if let Some(item) = app.visible_thesis_results().get(app.selected_index()) {
                lines.push(Line::styled(item.title.as_str(), theme.heading_style()));
                push_field(&mut lines, "作者", &item.author, theme);
                push_field(&mut lines, "院系", &item.department, theme);
                push_field(&mut lines, "导师", &item.teacher_name, theme);
                push_field(
                    &mut lines,
                    "学位",
                    format!("{} {}", item.degree_type, item.degree_year),
                    theme,
                );
                push_field(&mut lines, "keyid", &item.keyid, theme);
            } else {
                lines.push(Line::styled("论文检索", theme.heading_style()));
                lines.push(Line::styled("按 Space 输入检索词", theme.muted_style()));
            }
            lines.push(Line::from(""));
            let thesis = app.thesis();
            lines.push(Line::styled(
                format!("学位进度  ·  {}", thesis.stage.as_deref().unwrap_or("—")),
                theme.title_style(),
            ));
            for milestone in &thesis.milestones {
                let (symbol, style) = if milestone.completed {
                    ("✓ 完成", theme.success_style())
                } else {
                    ("○ 待办", theme.warning_style())
                };
                lines.push(Line::from(vec![
                    Span::styled(symbol, style),
                    Span::raw(format!("  {}", milestone.name)),
                ]));
            }
        }
        _ => {}
    }
    lines
}

/// Preserve the entire course name on small screens by moving the status to its own line.
fn push_meta(
    lines: &mut Vec<Line<'_>>,
    course: String,
    label: String,
    status: Style,
    width: u16,
    theme: &Theme,
) {
    let space = width
        .saturating_sub(layout::text_width(&course).saturating_add(layout::text_width(&label)));
    if space >= 2 {
        lines.push(Line::from(vec![
            Span::styled(course, theme.muted_style()),
            Span::raw(" ".repeat(space.into())),
            Span::styled(label, status),
        ]));
    } else {
        lines.push(Line::styled(course, theme.muted_style()));
        lines.push(Line::styled(label, status));
    }
}

fn push_field<'a>(lines: &mut Vec<Line<'a>>, label: &str, value: impl Into<String>, theme: &Theme) {
    lines.push(Line::from(vec![
        Span::styled(format!("{label}："), theme.muted_style()),
        Span::raw(value.into()),
    ]));
}

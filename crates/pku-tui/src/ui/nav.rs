use super::layout::{self, UiLayout};
use crate::{
    app::{App, View, course_display_title},
    data::DataSource,
    theme::Theme,
};
use ratatui::{Frame, style::Modifier, widgets::Paragraph};

pub fn context_title<D: DataSource>(app: &App<D>) -> String {
    match app.view() {
        View::CourseTable if app.table_week == 0 => "本学期 · 全部周次".into(),
        View::CourseTable => format!("本学期 · 第 {} 周", app.table_week),
        View::Enrollment => if app.auto_enroll().running {
            "自动补退选 · 运行中"
        } else {
            "自动补退选 · 未运行"
        }
        .into(),
        view if view.supports_all_courses() && app.picker_course().is_none() => "全部课程".into(),
        _ => {
            let title = app
                .picker_course()
                .map(|c| course_display_title(c, app.show_course_term()))
                .unwrap_or_else(|| "未选择".into());
            if app.view() == View::TaGrading {
                format!("助教课程 · {title}")
            } else {
                title
            }
        }
    }
}

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    if layout.context.height == 0 {
        return;
    }
    frame.render_widget(
        ratatui::widgets::Block::default().style(theme.panel_style()),
        layout.context,
    );
    if !layout.back.is_empty() {
        frame.render_widget(
            Paragraph::new(" ‹ Esc 返回").style(theme.accent_style()),
            layout.back,
        );
        if layout.context.width >= 38 {
            let count = app.visible_announcements().len();
            let position = format!(
                "阅读  ·  {} / {count}",
                (app.selected_index() + 1).min(count)
            );
            frame.render_widget(
                Paragraph::new(position)
                    .style(theme.muted_style())
                    .centered(),
                layout.context,
            );
        }
        return;
    }
    for (scope, label, r) in &layout.work_filters {
        let style = if *scope == app.work_filter {
            theme.title_style().add_modifier(Modifier::UNDERLINED)
        } else {
            theme.muted_style()
        };
        frame.render_widget(Paragraph::new(label.as_str()).style(style), *r);
    }
    let title = context_title(app);
    if app.view() == View::TaGrading && app.picker_courses().is_empty() {
        frame.render_widget(
            Paragraph::new(" 助教课程").style(theme.muted_style()),
            layout.context,
        );
    } else if app.view() == View::Enrollment {
        frame.render_widget(
            Paragraph::new(format!(" {title}")).style(theme.muted_style()),
            layout.context,
        );
    } else {
        let rect = if app.view() == View::CourseTable {
            layout.week_reset
        } else {
            layout.course_dropdown
        };
        let suffix = if app.view() == View::CourseTable {
            "   "
        } else if app.course_dropdown_open() {
            " ▲ "
        } else {
            " ▼ "
        };
        let label = format!(
            "{}{suffix}",
            layout::fit(&title, rect.width.saturating_sub(3))
        );
        let style = if app.course_dropdown_open() {
            theme.active_tab_style()
        } else {
            theme.foreground_style().add_modifier(Modifier::BOLD)
        };
        frame.render_widget(Paragraph::new(label).style(style), rect);
        if !layout.context_shortcut.is_empty() {
            let label = if app.view() == View::CourseTable {
                " Home 重置"
            } else {
                " F2 "
            };
            frame.render_widget(
                Paragraph::new(label).style(theme.muted_style()),
                layout.context_shortcut,
            );
        }
    }
    for (r, label) in [
        (
            layout.filter,
            if app.view() == View::Enrollment {
                "搜索"
            } else {
                "筛选"
            },
        ),
        (layout.refresh, "刷新"),
    ] {
        let style = if r == layout.filter && !app.filter().is_empty() {
            theme.selected_style()
        } else {
            theme.muted_style()
        };
        let key = if r == layout.filter { "/" } else { "r" };
        frame.render_widget(
            Paragraph::new(format!("{key} {label}"))
                .centered()
                .style(style),
            r,
        );
    }
}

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
            " ↺ "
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
                " 全部周次 "
            } else {
                " 选择课程 "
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
        frame.render_widget(Paragraph::new(label).centered().style(style), r);
    }
}

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, SessionState, StatusLevel, View};
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout::{self, UiLayout};

type Hints<'a> = &'a [(&'static str, &'static str)];

const PALETTE: &str = " Ctrl+P 命令 ";
const PALETTE_SMALL: &str = " : 命令 ";

fn palette_label(width: u16) -> &'static str {
    if width >= 48 { PALETTE } else { PALETTE_SMALL }
}

pub(super) fn place_actions<D: DataSource>(layout: &mut UiLayout, app: &App<D>) {
    let footer = layout.footer;
    if footer.is_empty() {
        return;
    }
    if footer.height == 2 {
        layout.running_tasks = app
            .tasks()
            .iter()
            .filter(|task| task.status.active())
            .count();
        let width = layout::text_width(&task_badge(footer.width, layout.running_tasks));
        layout.tasks_trigger = Rect::new(footer.right() - width, footer.y + 1, width, 1);
    }
    if footer.width >= 22
        && (app.attachment_cursor.is_none() || footer.width >= 40)
        && !app.is_filter_editing()
        && !app.input_open()
        && !app.otp_modal_open()
        && !app.confirm_open()
        && !app.login_error_open()
        && !app.course_dropdown_open()
        && app.settings_dropdown_item().is_none()
    {
        let width = layout::text_width(palette_label(footer.width));
        layout.palette_trigger = Rect::new(footer.right() - width, footer.y, width, 1);
    }
}

fn hints<'a, D: DataSource>(app: &App<D>, settings: Hints<'a>) -> Hints<'a> {
    if app.login_error_open() {
        &[("Enter/r", "重试"), ("q/Esc", "退出")]
    } else if app.otp_modal_open() {
        &[("Enter", "提交验证码"), ("Esc", "取消")]
    } else if app.confirm_open() {
        &[("Enter/y", "确认"), ("Esc/n", "取消")]
    } else if app.input_open() {
        match (app.view(), app.input_fields().map_or(0, <[_]>::len)) {
            (View::Settings, 1) => &[("Enter", "保存"), ("Esc", "取消")],
            (View::Settings, _) => &[("Tab", "下一项"), ("Enter", "保存"), ("Esc", "取消")],
            (View::Thesis, 1) => &[("Enter", "检索"), ("Esc", "取消")],
            (_, 1) => &[("Enter", "继续"), ("Esc", "取消")],
            _ => &[("Tab", "下一项"), ("Enter", "继续"), ("Esc", "取消")],
        }
    } else if app.course_dropdown_open() || app.settings_dropdown_item().is_some() {
        &[("↑↓", "选择"), ("Enter", "确定"), ("Esc", "关闭")]
    } else if app.view_error(app.view()).is_some() {
        &[
            ("r", "刷新"),
            ("↑↓", "滚动"),
            ("Tab", "切页"),
            ("q", "退出"),
        ]
    } else if app.attachment_cursor.is_some() {
        &[("↑↓", "选择"), ("Enter", "下载"), ("Esc", "返回")]
    } else if app.view() == View::Settings {
        settings
    } else if app.view() == View::Help {
        &[
            ("Esc", "返回"),
            ("↑↓", "滚动"),
            ("PgUp/Dn", "翻页"),
            ("q", "退出"),
        ]
    } else if app.view() == View::CourseTable {
        &[
            ("←→", "换周"),
            ("Home", "全部"),
            ("↑↓", "选择"),
            ("/", "筛选"),
            ("r", "刷新"),
            ("Tab", "切页"),
            ("?", "帮助"),
            ("q", "退出"),
        ]
    } else if app.view() == View::Announcements && app.detail_open() {
        &[
            ("Esc", "返回"),
            ("↑↓", "滚动"),
            ("j/k", "换篇"),
            ("Y", "复制正文"),
            ("PgUp/Dn", "翻页"),
        ]
    } else if app.detail_open() && matches!(app.view(), View::Assignments | View::CourseContent) {
        &[
            ("Esc", "返回"),
            ("Y", "复制正文"),
            ("PgUp/Dn", "翻页"),
            ("j/k", "换条目"),
            ("?", "帮助"),
            ("q", "退出"),
        ]
    } else if app.detail_open() {
        &[
            ("Esc", "返回"),
            ("PgUp/Dn", "翻页"),
            ("j/k", "换条目"),
            ("?", "帮助"),
            ("q", "退出"),
        ]
    } else if app.view() == View::Assignments {
        &[
            ("↑↓", "选择"),
            ("Enter", "详情"),
            ("←→", "状态"),
            ("/", "筛选"),
            ("?", "帮助"),
        ]
    } else if app.view() == View::Announcements {
        &[
            ("↑↓", "选择"),
            ("Enter", "阅读"),
            ("/", "筛选"),
            ("?", "帮助"),
            ("q", "退出"),
        ]
    } else {
        &[
            ("j/k", "选择"),
            ("Enter", "详情"),
            ("/", "筛选"),
            ("?", "帮助"),
            ("q", "退出"),
        ]
    }
}

fn key_line<D: DataSource>(
    app: &App<D>,
    layout: &UiLayout,
    pairs: Hints<'_>,
    width: u16,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    let mut remaining = width;
    let primary = if layout.modal.is_none()
        && app.attachment_cursor.is_none()
        && (!layout.button_keys || layout.buttons.is_empty())
        && !app.course_dropdown_open()
        && app.settings_dropdown_item().is_none()
        && app.view() != View::Settings
        && app.view_error(app.view()).is_none()
    {
        if app.view() == View::Tasks {
            app.current_task()
                .filter(|task| task.status.active())
                .map(|_| ("x", "停止"))
        } else if matches!(app.view(), View::CourseContent | View::Announcements) {
            app.primary_button().map(|button| ("d", button.label()))
        } else {
            app.primary_button().map(|button| ("Space", button.label()))
        }
    } else {
        None
    };
    let before_action = if app.view() == View::CourseContent {
        0
    } else {
        2
    };
    let pick_file = (app.attachment_cursor.is_none()
        && app.view_error(app.view()).is_none()
        && layout.modal.is_none()
        && !app.course_dropdown_open()
        && !app.attachments().is_empty()
        && !app.text_pane.borrow().has_visible_files())
    .then_some(("a", "选附件"));
    for (key, label) in pairs
        .iter()
        .take(before_action)
        .copied()
        .chain(primary)
        .chain(pick_file)
        .chain(pairs.iter().skip(before_action).copied())
    {
        let used = layout::text_width(key) + layout::text_width(label) + 3;
        if used > remaining.saturating_add(1) {
            continue;
        }
        remaining = remaining.saturating_sub(used);
        spans.push(Span::styled(format!(" {key} "), theme.title_style()));
        spans.push(Span::styled(label, theme.foreground_style()));
        spans.push(Span::raw(" "));
    }
    Line::from(spans)
}

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    let area = layout.footer;
    if area.is_empty() {
        return;
    }
    let top = Rect { height: 1, ..area };
    if app.is_filter_editing() {
        let help = if area.width >= 38 {
            "  Enter 应用  Esc 取消 "
        } else {
            ""
        };
        let space = area.width.saturating_sub(layout::text_width(help) + 4);
        let tail = layout::input_tail(&app.filter_draft, space);
        let field = Line::from(vec![
            Span::styled(" / ", theme.title_style()),
            Span::raw(tail),
            Span::styled("▌", theme.accent_style()),
            Span::styled(help, theme.muted_style()),
        ]);
        frame.render_widget(Paragraph::new(field).style(theme.panel_style()), top);
    } else {
        let action = app.selected_settings_item();
        let enter = if action == crate::app::SettingsItem::Ffmpeg {
            ("r", "刷新")
        } else {
            ("Enter", action.action_label())
        };
        let settings = [
            ("↑↓", "移动"),
            ("←→", "切组"),
            enter,
            ("M", "学期"),
            ("t", "主题"),
            ("?", "帮助"),
            ("q", "退出"),
        ];
        frame.render_widget(
            Paragraph::new(key_line(
                app,
                layout,
                hints(app, &settings),
                area.width.saturating_sub(layout.palette_trigger.width),
                theme,
            )),
            top,
        );
        if !layout.palette_trigger.is_empty() {
            frame.render_widget(
                Paragraph::new(palette_label(area.width)).style(theme.accent_soft_style()),
                layout.palette_trigger,
            );
        }
    }
    if area.height < 2 {
        return;
    }

    let running = layout.running_tasks;
    let badge = task_badge(area.width, running);
    let row = Rect {
        y: area.y + 1,
        height: 1,
        width: area.width - layout.tasks_trigger.width,
        ..area
    };
    let (session, session_style) = match app.session() {
        _ if app.demo => ("演示", theme.accent_soft_style()),
        SessionState::Authenticated => (app.session().label(), theme.success_style()),
        SessionState::NeedOtp => (app.session().label(), theme.warning_style()),
        SessionState::Failed => (app.session().label(), theme.error_style()),
        SessionState::Unknown => (app.session().label(), theme.muted_style()),
    };
    let mut spans = Vec::new();
    let mut space = row.width;
    if row.width >= 24 {
        let session = format!(" ● {session}   ");
        space = space.saturating_sub(layout::text_width(&session));
        spans.push(Span::styled(session, session_style));
    }
    let status = app.status();
    let style = match status.map(|entry| entry.level) {
        Some(StatusLevel::Success) => theme.success_style(),
        Some(StatusLevel::Warning) => theme.warning_style(),
        Some(StatusLevel::Error) => theme.error_style(),
        _ => theme.muted_style(),
    };
    let (message, style) = if app.is_view_loading(app.view()) || app.is_loading() {
        let message = if running > 0 && !app.is_view_loading(app.view()) {
            "后台任务进行中".into()
        } else {
            super::loading_label(app)
        };
        (
            format!("{} {message}", super::spinner(app.tick)),
            theme.warning_style(),
        )
    } else if let Some(status) = status.filter(|s| s.message != "登录成功") {
        (status.message.clone(), style)
    } else if app.view() == View::Announcements && app.detail_open() {
        ("Ctrl + 单击打开链接".into(), theme.muted_style())
    } else if app.view().has_course_picker() && !app.picker_courses().is_empty() {
        ("［ ］切换课程".into(), theme.muted_style())
    } else {
        ("就绪".into(), theme.muted_style())
    };
    spans.push(Span::styled(layout::fit(&message, space), style));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(theme.panel_style()),
        row,
    );
    frame.render_widget(
        Paragraph::new(badge).style(if running > 0 {
            theme
                .accent_style()
                .bg(theme.selection_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            theme.muted_style().bg(theme.panel)
        }),
        layout.tasks_trigger,
    );
}

fn task_badge(width: u16, running: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let full = format!(" 任务：{running} ");
    if layout::text_width(&full) <= width {
        return full;
    }
    let compact = format!("任务：{running}");
    if layout::text_width(&compact) <= width {
        return compact;
    }
    let minimal = running.to_string();
    if layout::text_width(&minimal) <= width {
        return minimal;
    }
    minimal.chars().take(width as usize).collect()
}

#[cfg(test)]
mod tests {
    use super::task_badge;

    #[test]
    fn task_badge_keeps_the_count_visible_in_narrow_rows() {
        assert_eq!(task_badge(20, 3), " 任务：3 ");
        assert_eq!(task_badge(7, 3), "任务：3");
        assert_eq!(task_badge(1, 3), "3");
        assert_eq!(task_badge(0, 3), "");
    }
}

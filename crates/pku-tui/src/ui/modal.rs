use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::app::{App, UiButton, View};
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout::{self, UiLayout};

fn popup_inner(popup: Rect) -> Rect {
    let mut inner = layout::block_inner(popup);
    if inner.width >= 28 {
        inner.x += 2;
        inner.width -= 4;
    }
    inner
}

/// Use the same wrapping policy for measurement and paint, including long
/// paths and Chinese text, leaving room for borders, actions and a prompt.
fn message_popup(area: Rect, message: &str) -> Rect {
    let width = area.width.min(64);
    let available = popup_inner(Rect::new(0, 0, width, 1)).width.max(1);
    let lines = Paragraph::new(message)
        .wrap(Wrap { trim: true })
        .line_count(available);
    let height = (lines.min(area.height as usize) as u16)
        .saturating_add(6)
        .max(8);
    layout::centered_rect(width, height, area)
}

pub(super) fn place<D: DataSource>(area: Rect, app: &App<D>, layout: &mut UiLayout) {
    let mut inline = false;
    let (popup, actions): (_, &[UiButton]) = if app.login_error_open() {
        (
            message_popup(area, app.login_error_message().unwrap_or("未知错误")),
            &[UiButton::RetryLogin, UiButton::QuitLogin],
        )
    } else if app.otp_modal_open() {
        (layout::centered_rect(52, 9, area), &[])
    } else if let Some(fields) = app.input_fields() {
        let editor = if app.view() == View::Settings && app.view_error(View::Settings).is_none() {
            super::settings::editor_area(layout.main)
        } else {
            None
        };
        inline = editor.is_some();
        let height = fields.len() as u16 * 3 + 7;
        (
            editor.unwrap_or_else(|| layout::centered_rect(64, height, area)),
            &[UiButton::SubmitInput, UiButton::CancelInput],
        )
    } else if app.confirm_open() {
        (
            message_popup(area, app.confirm_message().unwrap_or_default()),
            &[UiButton::Confirm, UiButton::Cancel],
        )
    } else {
        return;
    };
    layout.modal = Some(popup);
    layout.task_rows.clear();
    layout.buttons.clear();
    let inner = if inline {
        super::settings::pane_inner(popup)
    } else {
        popup_inner(popup)
    };
    if inner.is_empty() {
        return;
    }
    let row = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    layout.buttons = layout::place_buttons(row, actions);
    if actions.first() != Some(&UiButton::SubmitInput) {
        return;
    }
    let fields = app.input_fields().unwrap_or_default();
    let spaced = inner.height >= 3 * fields.len() as u16 + 4;
    let margin = if inline { 2 } else { u16::from(spaced) };
    let stride = if spaced { 3 } else { 2 };
    let capacity = inner.height.saturating_sub(margin + 1) / stride;
    // The terminal can shrink while editing. Keep the active field on screen,
    // and map mouse clicks back to the original field index.
    let first = (app.input_active() + 1).saturating_sub(capacity as usize);
    for (row, i) in (first..fields.len()).take(capacity as usize).enumerate() {
        let y = inner.y + margin + row as u16 * stride;
        layout
            .input_fields
            .push((i, Rect::new(inner.x, y, inner.width, 2)));
    }
}

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    let Some(popup) = layout.modal else {
        return;
    };
    if app.input_open()
        && app.view() == View::Settings
        && !app.login_error_open()
        && !app.otp_modal_open()
        && super::settings::editor_area(layout.main) == Some(popup)
    {
        render_input(frame, popup, layout, app, theme, true);
        return;
    }
    frame
        .buffer_mut()
        .set_style(layout.main, theme.backdrop_style());
    layout::clear_popup(frame, popup);
    if app.login_error_open() {
        render_login_error(frame, popup, layout, app, theme);
    } else if app.otp_modal_open() {
        render_otp(frame, popup, app, theme);
    } else if app.input_open() {
        render_input(frame, popup, layout, app, theme, false);
    } else if app.confirm_open() {
        render_confirm(frame, popup, layout, app, theme);
    }
}

fn render_login_error<D: DataSource>(
    frame: &mut Frame,
    popup: Rect,
    layout: &UiLayout,
    app: &App<D>,
    theme: &Theme,
) {
    let block = Block::bordered()
        .style(theme.panel_style())
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(theme.error_style())
        .title(Span::styled(
            " 登录失败 ",
            theme.error_style().add_modifier(Modifier::BOLD),
        ));
    let inner = popup_inner(popup);
    frame.render_widget(block, popup);
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(inner);
    let prompt = if app.is_loading() {
        "正在重试登录…"
    } else {
        "按 0 打开设置，检查账号和密码"
    };
    frame.render_widget(
        Paragraph::new(prompt).style(theme.warning_style()),
        areas[0],
    );
    frame.render_widget(
        Paragraph::new(app.login_error_message().unwrap_or("未知错误"))
            .style(theme.error_style())
            .wrap(Wrap { trim: true }),
        areas[1],
    );
    render_modal_buttons(frame, layout, popup, theme, app.view());
}

fn render_otp<D: DataSource>(frame: &mut Frame, popup: Rect, app: &App<D>, theme: &Theme) {
    let block = Block::bordered()
        .style(theme.panel_style())
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(theme.focus_border_style())
        .title(Span::styled(" 动态验证码 ", theme.title_style()));
    let inner = popup_inner(popup);
    frame.render_widget(block, popup);
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(inner);
    frame.render_widget(
        Paragraph::new("请输入登录所需的动态验证码（数字）。").style(theme.foreground_style()),
        areas[0],
    );
    let masked = "•".repeat(app.otp_input().chars().count());
    let input_text = if app.is_loading() {
        "提交中…".to_string()
    } else if masked.is_empty() {
        "______".to_string()
    } else {
        format!("{masked}▌")
    };
    frame.render_widget(
        Paragraph::new(format!("验证码：{input_text}")).style(theme.selected_style()),
        areas[1],
    );
    if let Some(error) = app.otp_error() {
        frame.render_widget(Paragraph::new(error).style(theme.error_style()), areas[2]);
    }
    frame.render_widget(
        Paragraph::new("Enter 提交 · Esc 取消 · Backspace 删除").style(theme.muted_style()),
        areas[4],
    );
}

fn render_confirm<D: DataSource>(
    frame: &mut Frame,
    popup: Rect,
    layout: &UiLayout,
    app: &App<D>,
    theme: &Theme,
) {
    let title = app.confirm_title().unwrap_or("确认操作");
    let block = Block::bordered()
        .style(theme.panel_style())
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(theme.warning_style())
        .title(Span::styled(
            format!(" {title} "),
            theme.warning_style().add_modifier(Modifier::BOLD),
        ));
    let inner = popup_inner(popup);
    frame.render_widget(block, popup);
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(inner);
    frame.render_widget(
        Paragraph::new(app.confirm_message().unwrap_or("确认执行该操作？"))
            .style(theme.foreground_style())
            .wrap(Wrap { trim: true }),
        areas[0],
    );
    render_modal_buttons(frame, layout, popup, theme, app.view());
}

fn render_input<D: DataSource>(
    frame: &mut Frame,
    popup: Rect,
    layout: &UiLayout,
    app: &App<D>,
    theme: &Theme,
    inline: bool,
) {
    let title = app.input_title().unwrap_or("输入");
    let inner = if inline {
        let inner = super::settings::pane_inner(popup);
        frame.render_widget(Block::default().style(theme.panel_style()), popup);
        frame.render_widget(
            Span::styled(title, theme.title_style()),
            Rect { height: 1, ..inner },
        );
        inner
    } else {
        let block = Block::bordered()
            .style(theme.panel_style())
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(theme.focus_border_style())
            .title(Span::styled(format!(" {title} "), theme.title_style()));
        frame.render_widget(block, popup);
        popup_inner(popup)
    };

    let fields = app.input_fields().unwrap_or(&[]);
    for &(index, rect) in &layout.input_fields {
        let Some(field) = fields.get(index) else {
            continue;
        };
        let active = index == app.input_active();
        let label_style = if active {
            theme.title_style()
        } else {
            theme.muted_style()
        };
        let value_style = if active {
            theme.selected_style()
        } else {
            theme.base_style()
        };
        let label = Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: 1,
        };
        let value = Rect {
            x: rect.x,
            y: rect.y + 1,
            width: rect.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(field.label.as_str()).style(label_style),
            label,
        );
        let display = if field.secret {
            "•".repeat(field.value.chars().count())
        } else {
            field.value.clone()
        };
        let cursor = if active { "▌" } else { "" };
        let display =
            layout::input_tail(&display, value.width.saturating_sub(u16::from(active) + 1));
        frame.render_widget(
            Paragraph::new(format!(" {display}{cursor}")).style(value_style),
            value,
        );
    }

    let end = layout
        .input_fields
        .last()
        .map_or(inner.y, |(_, rect)| rect.bottom());
    let hint_y = end + u16::from(inner.bottom().saturating_sub(end) >= 4);
    if hint_y < inner.bottom().saturating_sub(1) {
        let hint = Rect {
            x: inner.x,
            y: hint_y,
            width: inner.width,
            height: inner.bottom().saturating_sub(hint_y + 1),
        };
        frame.render_widget(
            Paragraph::new(app.input_hint().unwrap_or("Enter 提交 · Esc 取消"))
                .wrap(Wrap { trim: true })
                .style(theme.muted_style()),
            hint,
        );
    }
    render_modal_buttons(frame, layout, popup, theme, app.view());
}

fn render_modal_buttons(
    frame: &mut Frame,
    layout: &UiLayout,
    popup: Rect,
    theme: &Theme,
    view: View,
) {
    for (button, rect) in &layout.buttons {
        if layout::contains(popup, rect.x, rect.y) {
            let style = match button {
                UiButton::Confirm => theme
                    .warning_style()
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD),
                UiButton::SubmitInput | UiButton::RetryLogin => theme.active_tab_style(),
                _ => theme.button_style(),
            };
            let label = if *button == UiButton::SubmitInput {
                match view {
                    View::Settings => "保存",
                    View::Thesis => "检索",
                    _ => "继续",
                }
            } else {
                button.label()
            };
            frame.render_widget(Paragraph::new(format!(" {label} ")).style(style), *rect);
        }
    }
}

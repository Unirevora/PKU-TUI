use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

use super::layout::{block_inner, centered_rect, contains, fit, input_tail, text_width};
use crate::app::{
    App, AppAction,
    palette::{Action, Palette},
};
use crate::data::DataSource;

struct Layout {
    outer: Rect,
    input: Rect,
    rows: Rect,
    footer: Rect,
    first: usize,
}

fn layout(area: Rect, state: &Palette) -> Layout {
    let height = if state.confirm {
        8
    } else if state.help.is_some() {
        23
    } else {
        15
    };
    let outer = centered_rect(76, height, area);
    let mut inner = block_inner(outer);
    if inner.width > 18 {
        inner.x += 1;
        inner.width -= 2;
    }
    let input = Rect {
        height: inner.height.min(1),
        ..inner
    };
    let footer = Rect {
        y: inner.bottom().saturating_sub(1),
        height: u16::from(inner.height >= 2),
        ..inner
    };
    let gap = u16::from(inner.height >= 6);
    let rows = Rect {
        y: input.bottom() + gap,
        height: inner.height.saturating_sub(2 + gap * 2),
        ..inner
    };
    let first = (state.index + 1).saturating_sub(rows.height as usize);
    Layout {
        outer,
        input,
        rows,
        footer,
        first,
    }
}

pub fn render<D: DataSource>(frame: &mut Frame, app: &App<D>) {
    let Some(state) = app.palette.as_ref() else {
        return;
    };
    let theme = app.theme();
    let Layout {
        outer,
        input,
        rows,
        footer,
        first,
    } = layout(frame.area(), state);
    let title = if state.confirm {
        " 确认执行 "
    } else if state.help.is_some() {
        " 命令用法 "
    } else {
        " 命令面板 "
    };
    let area = frame.area();
    frame.buffer_mut().set_style(area, theme.backdrop_style());
    super::layout::clear_popup(frame, outer);
    frame.render_widget(
        Block::bordered()
            .border_type(BorderType::Rounded)
            .title(Span::styled(title, theme.title_style()))
            .border_style(theme.focus_border_style())
            .style(theme.panel_style()),
        outer,
    );
    if input.is_empty() {
        return;
    }
    let mut line = vec![Span::styled(" › ", theme.title_style())];
    if state.line.is_empty() {
        line.push(Span::styled("▌", theme.accent_style()));
        line.push(Span::styled(
            " 查找页面或输入命令，如 a ls -a",
            theme.muted_style(),
        ));
    } else if state.sensitive() {
        line.push(Span::styled(state.masked_line(), theme.accent_soft_style()));
    } else {
        let left = input_tail(&state.line[..state.cursor], input.width.saturating_sub(5));
        line.push(Span::raw(left));
        line.push(Span::styled("▌", theme.accent_style()));
        line.push(Span::raw(&state.line[state.cursor..]));
    }
    frame.render_widget(
        Paragraph::new(Line::from(line)).style(theme.base_style()),
        input,
    );
    let hint = if let Some(err) = &state.error {
        Span::styled(err.as_str(), theme.error_style())
    } else if state.help.is_some() {
        Span::styled("↑↓ 滚动    Enter / Esc 返回编辑", theme.muted_style())
    } else if state.confirm {
        Span::styled("Enter 确认执行    Esc 返回编辑", theme.warning_style())
    } else if footer.width < 46 {
        Span::styled("↑↓ 选择  Tab 补全  Esc 关闭", theme.muted_style())
    } else {
        Span::styled(
            "↑↓ 选择    Tab 补全    Enter 打开或执行    Esc 关闭",
            theme.muted_style(),
        )
    };
    frame.render_widget(Line::from(hint), footer);
    if rows.is_empty() {
        return;
    }
    if let Some(help) = state.help.as_deref() {
        let paragraph = Paragraph::new(help).wrap(Wrap { trim: false });
        let max = paragraph
            .line_count(rows.width)
            .saturating_sub(rows.height as usize) as u16;
        state.max_scroll.set(max);
        super::scrollbar::render(
            frame,
            outer,
            usize::from(max) + usize::from(rows.height),
            usize::from(rows.height),
            usize::from(state.scroll),
            &theme,
        );
        frame.render_widget(paragraph.scroll((state.scroll.min(max), 0)), rows);
    } else if state.confirm {
        frame.render_widget(
            Paragraph::new("将在当前终端执行以上命令。提交、登分、选课或修改配置会真实生效。")
                .style(theme.warning_style())
                .wrap(Wrap { trim: true }),
            rows,
        );
    } else if state.entries.is_empty() {
        frame.render_widget(
            Paragraph::new("按 Enter 校验命令及参数，或追加 --help 查看用法。")
                .style(theme.muted_style())
                .wrap(Wrap { trim: true }),
            rows,
        );
    } else {
        super::scrollbar::render(
            frame,
            outer,
            state.entries.len(),
            rows.height as usize,
            first,
            &theme,
        );
        for (i, item) in state
            .entries
            .iter()
            .skip(first)
            .take(rows.height as usize)
            .enumerate()
        {
            let selected = i + first == state.index;
            let style = if selected {
                theme.selected_style()
            } else {
                theme.panel_style()
            };
            let tag = match item.action {
                Action::View(_) => "页面",
                Action::Command => "命令",
                _ => "操作",
            };
            let row = Rect {
                y: rows.y + i as u16,
                height: 1,
                ..rows
            };
            let tag_width = if rows.width >= 30 { 7 } else { 0 };
            let space = rows.width.saturating_sub(tag_width + 3);
            let title = fit(&item.text, space);
            let padding = space.saturating_sub(text_width(&title));
            let desc = fit(&item.hint, padding.saturating_sub(2));
            let mut spans = vec![Span::styled(
                if selected { " › " } else { "   " },
                theme.accent_style(),
            )];
            if tag_width > 0 {
                spans.push(Span::styled(
                    format!("{tag}   "),
                    if matches!(item.action, Action::Command) {
                        theme.accent_soft_style()
                    } else {
                        theme.accent_style()
                    },
                ));
            }
            spans.push(Span::raw(title));
            spans.push(Span::raw(
                " ".repeat(padding.saturating_sub(text_width(&desc)) as usize),
            ));
            spans.push(Span::styled(desc, theme.muted_style()));
            frame.render_widget(Paragraph::new(Line::from(spans)).style(style), row);
        }
    }
}

pub fn mouse<D: DataSource>(area: Rect, app: &mut App<D>, event: MouseEvent) -> AppAction {
    let Some(state) = app.palette.as_mut() else {
        return AppAction::None;
    };
    let l = layout(area, state);
    let (x, y) = (event.column, event.row);
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) if !contains(l.outer, x, y) => app.palette = None,
        MouseEventKind::Down(MouseButton::Left)
            if contains(l.rows, x, y) && !state.confirm && state.help.is_none() =>
        {
            let index = l.first + usize::from(y - l.rows.y);
            if index < state.entries.len() {
                state.select(index);
                return app.submit_palette();
            }
        }
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            let code = if event.kind == MouseEventKind::ScrollDown {
                KeyCode::Down
            } else {
                KeyCode::Up
            };
            return app.palette_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        _ => {}
    }
    AppAction::None
}

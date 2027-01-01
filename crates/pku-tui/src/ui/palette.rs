use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

use super::layout::{block_inner, centered_rect, contains, fit, input_tail, text_width};
use crate::app::{
    App, AppAction, View,
    palette::{Action, Palette},
};
use crate::data::DataSource;

struct Layout {
    outer: Rect,
    input: Rect,
    rows: Rect,
    footer: Rect,
    lines: Vec<ResultLine>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ResultLine {
    Group(&'static str),
    Entry(usize),
}

fn group(action: Action) -> &'static str {
    match action {
        Action::View(_) => "页面跳转",
        Action::Command => "原生命令",
        _ => "常用操作",
    }
}

fn shortcut(action: Action) -> &'static str {
    match action {
        Action::View(view) => match view {
            View::Announcements => "1",
            View::Assignments => "2",
            View::CourseContent => "3",
            View::Downloads => "4",
            View::CourseTable => "5",
            View::Enrollment => "6",
            View::TaGrading => "7",
            View::Thesis => "8",
            View::Tasks => "F3",
            View::Settings => "0",
            View::Help => "?",
            View::Courses => "",
        },
        Action::Theme => "t",
        Action::Refresh => "r",
        Action::Command => "Tab",
    }
}

// Each section label uses one visual row but never consumes a selection index.
fn window(state: &Palette, height: usize) -> Vec<ResultLine> {
    if height == 0 || state.entries.is_empty() || state.confirm || state.help.is_some() {
        return vec![];
    }
    let headers = height >= 3;
    let mut first = state.index;
    let mut used = 1 + usize::from(headers);
    while first > 0 {
        let change = group(state.entries[first].action) != group(state.entries[first - 1].action);
        let size = 1 + usize::from(headers && change);
        if used + size > height {
            break;
        }
        used += size;
        first -= 1;
    }
    let mut lines = Vec::new();
    let mut previous = "";
    for (i, entry) in state.entries.iter().enumerate().skip(first) {
        let name = group(entry.action);
        if headers && name != previous {
            if lines.len() + 2 > height {
                break;
            }
            lines.push(ResultLine::Group(name));
            previous = name;
        }
        if lines.len() == height {
            break;
        }
        lines.push(ResultLine::Entry(i));
    }
    lines
}

fn layout(area: Rect, state: &Palette) -> Layout {
    let height = if state.confirm {
        8
    } else if state.help.is_some() {
        23
    } else {
        let groups = state
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| *i == 0 || group(e.action) != group(state.entries[*i - 1].action))
            .count();
        (state.entries.len() + groups + 5).clamp(9, 25) as u16
    };
    let outer = centered_rect(82, height, area);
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
    let gap = u16::from(
        inner.height >= 8 && (state.help.is_some() || state.confirm || state.entries.is_empty()),
    );
    let rows = Rect {
        y: input.bottom() + gap,
        height: inner.height.saturating_sub(2 + gap * 2),
        ..inner
    };
    let lines = window(state, rows.height as usize);
    Layout {
        outer,
        input,
        rows,
        footer,
        lines,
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
        lines,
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
            if cfg!(feature = "real") {
                " 查找页面或输入命令，如 a ls -a"
            } else {
                " 查找页面或常用操作"
            },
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
        let count = lines
            .iter()
            .filter(|l| matches!(l, ResultLine::Entry(_)))
            .count();
        let first = lines
            .iter()
            .find_map(|l| {
                if let ResultLine::Entry(i) = l {
                    Some(*i)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        super::scrollbar::render(frame, outer, state.entries.len(), count, first, &theme);
        for (y, result) in lines.iter().enumerate() {
            let row = Rect {
                y: rows.y + y as u16,
                height: 1,
                ..rows
            };
            match *result {
                ResultLine::Group(label) => {
                    let rest = rows.width.saturating_sub(text_width(label) + 3);
                    frame.render_widget(
                        Line::from(vec![
                            Span::styled(format!(" {label}  "), theme.accent_style()),
                            Span::styled("─".repeat(rest as usize), theme.border_style()),
                        ]),
                        row,
                    );
                }
                ResultLine::Entry(index) => {
                    let entry = state.entries[index];
                    let selected = index == state.index;
                    let style = if selected {
                        theme.selected_style()
                    } else {
                        theme.panel_style()
                    };
                    let (alias, desc) = if matches!(entry.action, Action::Command) {
                        entry
                            .hint
                            .split_once(" · ")
                            .unwrap_or(("", entry.hint.as_str()))
                    } else {
                        ("", entry.hint.as_str())
                    };
                    let key = shortcut(entry.action);
                    let trailing = if rows.width < 18 || key.is_empty() {
                        String::new()
                    } else if !alias.is_empty() && rows.width >= 45 {
                        format!("{}   {key} ", fit(alias, 10))
                    } else {
                        format!("{key} ")
                    };
                    let room = rows.width.saturating_sub(text_width(&trailing) + 3);
                    let name = fit(&entry.text, room.saturating_sub(1));
                    let gap = room.saturating_sub(text_width(&name));
                    let column = if matches!(entry.action, Action::Command) {
                        24
                    } else {
                        15
                    };
                    let indent = if room >= column + 12 {
                        column.saturating_sub(text_width(&name)).max(3)
                    } else {
                        3
                    };
                    let hint = if gap >= indent + 4 {
                        fit(desc, gap - indent - 1)
                    } else {
                        "".into()
                    };
                    let padding = gap.saturating_sub(text_width(&hint));
                    let lead = padding.min(indent);
                    let line = Line::from(vec![
                        Span::styled(if selected { " › " } else { "   " }, theme.accent_style()),
                        Span::raw(name),
                        Span::raw(" ".repeat(lead as usize)),
                        Span::styled(
                            hint,
                            theme
                                .muted_style()
                                .remove_modifier(ratatui::style::Modifier::BOLD),
                        ),
                        Span::raw(" ".repeat((padding - lead) as usize)),
                        Span::styled(
                            trailing,
                            if selected {
                                theme.title_style()
                            } else {
                                theme.accent_soft_style()
                            },
                        ),
                    ]);
                    frame.render_widget(Paragraph::new(line).style(style), row);
                }
            }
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
            if let Some(ResultLine::Entry(index)) = l.lines.get(usize::from(y - l.rows.y)) {
                state.select(*index);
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

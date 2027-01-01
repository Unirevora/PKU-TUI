use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};

use crate::app::{
    App, SETTINGS_ROWS, SettingsItem, SettingsRow, settings_dropdown_options, settings_items,
    settings_row_index,
};
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout;

mod preview;

struct Sheet {
    list: Rect,
    info: Rect,
    side_by_side: bool,
    section_gap: u16,
    item_gap: u16,
}

impl Sheet {
    fn new(area: Rect) -> Self {
        let side_by_side = area.width >= 80 && area.height >= 12;
        let inset = if area.width >= 72 {
            2
        } else {
            u16::from(area.width >= 30)
        };
        let width = area.width.saturating_sub(inset * 2).min(114);
        let x = area.x + (area.width - width) / 2;
        let list_width = if side_by_side {
            width * 54 / 100
        } else {
            width
        };
        let hint = if side_by_side || area.height < 7 {
            0
        } else {
            2
        };
        let available = area.height - hint;
        let rows = SETTINGS_ROWS.len() as u16;
        let groups = SETTINGS_ROWS
            .iter()
            .filter(|r| matches!(r, SettingsRow::Section(_)))
            .count() as u16;
        // Spacers are only added if every setting fits. Scroll positions always
        // refer to logical rows, even when resizing across a breakpoint.
        let section_spaces = groups.saturating_sub(1);
        let item_spaces = rows.saturating_sub(groups * 2);
        let section_gap = u16::from(available >= rows + section_spaces);
        let item_gap = u16::from(available >= rows + section_spaces + item_spaces);
        let height = available.min(rows + section_spaces * section_gap + item_spaces * item_gap);
        let y = area.y + (available - height).div_ceil(3);
        let list = Rect::new(x, y, list_width, height);
        let info = if side_by_side {
            Rect::new(list.right() + 3, y, width - list_width - 3, height)
        } else {
            Rect::new(x, area.bottom() - hint, width, hint)
        };
        Self {
            list,
            info,
            side_by_side,
            section_gap,
            item_gap,
        }
    }

    fn rows(&self, offset: usize) -> impl Iterator<Item = (SettingsRow, Rect)> + '_ {
        let mut y = self.list.y;
        let mut previous_item = false;
        SETTINGS_ROWS
            .iter()
            .copied()
            .skip(offset)
            .enumerate()
            .map(move |(index, row)| {
                let is_item = matches!(row, SettingsRow::Item(_));
                if !is_item && index != 0 {
                    y += self.section_gap;
                }
                if is_item && previous_item {
                    y += self.item_gap;
                }
                previous_item = is_item;
                let rect = Rect {
                    y,
                    height: 1,
                    ..self.list
                };
                y += 1;
                (row, rect)
            })
            .take_while(|(_, rect)| rect.y < self.list.bottom())
    }

    fn action(&self, item: SettingsItem) -> Option<(Rect, String)> {
        if !self.side_by_side || self.info.height < 16 || item == SettingsItem::Ffmpeg {
            return None;
        }
        let label = match item {
            SettingsItem::ShowCourseTerm => "选择显示方式",
            SettingsItem::Theme => "选择主题",
            SettingsItem::SystemPath => "设置用户 PATH",
            SettingsItem::Username => "修改学号",
            SettingsItem::Password => "修改密码",
            SettingsItem::SecretBackend => "选择保存方式",
            SettingsItem::BarkToken => "编辑推送密钥",
            SettingsItem::TtshituUsername => "编辑识图账号",
            SettingsItem::TtshituPassword => "编辑识图密码",
            _ => item.label(),
        };
        let label = format!("  {label}  ");
        let inner = pane_inner(self.info);
        Some((
            Rect::new(inner.x, inner.bottom() - 1, layout::text_width(&label), 1),
            label,
        ))
    }

    fn menu<D: DataSource>(&self, app: &App<D>) -> Option<Rect> {
        let item = app.settings_dropdown_item()?;
        let options = settings_dropdown_options(item)?;
        let (_, anchor) = self
            .rows(app.detail_scroll() as usize)
            .find(|(row, _)| *row == SettingsRow::Item(item))?;
        let width = self
            .list
            .width
            .min(if item == SettingsItem::Theme { 26 } else { 22 });
        let height = self.list.height.min(options.len() as u16 + 2);
        if width < 3 || height < 3 {
            return None;
        }
        let y = if anchor.bottom() + height <= self.list.bottom() {
            anchor.bottom()
        } else {
            anchor.y.saturating_sub(height).max(self.list.y)
        };
        Some(Rect::new(anchor.right() - width, y, width, height))
    }
}

pub fn content_area(area: Rect) -> Rect {
    Sheet::new(area).list
}

pub fn pane_inner(area: Rect) -> Rect {
    area.inner(ratatui::layout::Margin {
        horizontal: if area.width >= 40 { 3 } else { 2 },
        vertical: 1,
    })
}

pub fn editor_area(area: Rect) -> Option<Rect> {
    let sheet = Sheet::new(area);
    (sheet.side_by_side && sheet.info.height >= 14).then_some(sheet.info)
}

pub fn render<D: DataSource>(frame: &mut Frame, area: Rect, app: &App<D>, theme: &Theme) {
    let sheet = Sheet::new(area);
    if sheet.list.is_empty() {
        return;
    }
    let offset = app.detail_scroll() as usize;
    let item = app.selected_settings_item();
    let current_section = SETTINGS_ROWS[..=settings_row_index(item)]
        .iter()
        .rev()
        .find_map(|row| match row {
            SettingsRow::Section(name) => Some(*name),
            _ => None,
        });
    let mut last_item = None;
    for (row, rect) in sheet.rows(offset) {
        match row {
            SettingsRow::Section(label) => {
                last_item = None;
                let rule =
                    "─".repeat(rect.width.saturating_sub(layout::text_width(label) + 3) as usize);
                frame.render_widget(
                    Line::from(vec![
                        Span::styled(
                            format!(" {label}  "),
                            if current_section == Some(label) {
                                theme.accent_soft_style().add_modifier(Modifier::BOLD)
                            } else {
                                theme.muted_style()
                            },
                        ),
                        Span::styled(rule, theme.border_style()),
                    ]),
                    rect,
                );
            }
            SettingsRow::Item(item) => {
                if let Some(y) = last_item
                    && y < rect.y
                {
                    frame.render_widget(
                        Block::default().style(theme.panel_style()),
                        Rect { y, ..rect },
                    );
                }
                last_item = Some(rect.bottom());
                render_row(frame, rect, app, theme, item);
            }
        }
    }
    if sheet.side_by_side {
        if app.input_open() && editor_area(area).is_some() {
            return;
        }
        let action = sheet.action(item);
        let mut body = sheet.info;
        frame.render_widget(Block::default().style(theme.panel_style()), sheet.info);
        if let Some((rect, label)) = action {
            body.height -= 2;
            if app.settings_dropdown_item().is_some() {
                frame.render_widget(
                    Line::styled(
                        format!("当前使用  {}", app.settings_item_value(item)),
                        theme.muted_style(),
                    ),
                    Rect {
                        width: pane_inner(sheet.info).width,
                        ..rect
                    },
                );
            } else {
                let style = if item == SettingsItem::ClearCache {
                    theme
                        .warning_style()
                        .bg(theme.background)
                        .add_modifier(Modifier::BOLD)
                } else {
                    theme.active_tab_style()
                };
                frame.render_widget(Paragraph::new(label).style(style), rect);
            }
        }
        preview::render(frame, body, app, theme);
    } else if !sheet.info.is_empty() {
        let path_hint;
        let hint = match item {
            SettingsItem::Ffmpeg => app.settings().ffmpeg_path.as_deref().unwrap_or(item.hint()),
            SettingsItem::SystemPath => {
                let directory = app.system_path.directory();
                let message = if app.demo {
                    "演示模式不会更改用户 PATH。"
                } else {
                    "重开终端后生效，只移除程序添加的目录。"
                };
                let path = layout::input_tail(directory, sheet.info.width.saturating_sub(1));
                path_hint = format!(
                    "{}{path}\n{message}",
                    if path == directory { "" } else { "…" }
                );
                &path_hint
            }
            _ => item.hint(),
        };
        frame.render_widget(
            Paragraph::new(hint)
                .style(theme.muted_style())
                .wrap(Wrap { trim: true }),
            sheet.info,
        );
    }
    let track = Rect {
        width: sheet.list.width + u16::from(sheet.list.right() < area.right()),
        ..sheet.list
    };
    super::scrollbar::render(
        frame,
        track,
        SETTINGS_ROWS.len(),
        sheet.list.height as usize,
        offset,
        theme,
    );
    if let Some(menu) = sheet.menu(app) {
        render_menu(frame, menu, app, theme);
    }
}

fn render_row<D: DataSource>(
    frame: &mut Frame,
    rect: Rect,
    app: &App<D>,
    theme: &Theme,
    item: SettingsItem,
) {
    let selected = item == app.selected_settings_item();
    let dropdown = settings_dropdown_options(item).is_some();
    let value = app.settings_item_value(item);
    let color = match item {
        SettingsItem::Ffmpeg if app.settings().ffmpeg_path.is_some() => theme.success,
        SettingsItem::Ffmpeg => theme.muted,
        SettingsItem::ClearCache => theme.foreground,
        SettingsItem::SecretBackend
            if app.settings().secret_backend.as_deref() == Some("plaintext") =>
        {
            theme.warning
        }
        _ if value == "未配置" => theme.muted,
        _ if dropdown || item.attr().is_none() => theme.accent,
        _ => theme.foreground,
    };
    let mark = match item {
        SettingsItem::Ffmpeg => " ",
        _ if app.settings_dropdown_item() == Some(item) => "▲",
        _ if dropdown => "▼",
        _ => "›",
    };
    let indent = if rect.width >= 30 { 3 } else { 1 };
    if rect.width < 12 {
        frame.render_widget(
            Paragraph::new(layout::fit(item.label(), rect.width)).style(if selected {
                theme.selected_style()
            } else {
                theme.panel_style()
            }),
            rect,
        );
        return;
    }
    let remaining = rect.width.saturating_sub(indent + 4);
    let label_width = layout::text_width(item.label()).min(remaining.saturating_sub(4).max(2));
    let label = layout::fit(item.label(), label_width);
    let value = layout::fit(&value, remaining.saturating_sub(label_width));
    let gap = rect
        .width
        .saturating_sub(indent + 3 + layout::text_width(&label) + layout::text_width(&value));
    let row_style = if selected {
        theme.selected_style()
    } else {
        theme.panel_style()
    };
    let label = Line::from(vec![
        Span::styled(if selected { "▌" } else { " " }, theme.accent_style()),
        Span::raw(" ".repeat(indent.saturating_sub(1) as usize)),
        Span::raw(label),
        Span::raw(" ".repeat(gap as usize)),
        Span::styled(value, Style::default().fg(color)),
        Span::styled(
            format!(" {mark} "),
            if selected || dropdown {
                theme.accent_style()
            } else {
                theme.muted_style()
            },
        ),
    ]);
    frame.render_widget(Paragraph::new(label).style(row_style), rect);
}

fn render_menu<D: DataSource>(frame: &mut Frame, menu: Rect, app: &App<D>, theme: &Theme) {
    let Some(item) = app.settings_dropdown_item() else {
        return;
    };
    let Some(options) = settings_dropdown_options(item) else {
        return;
    };
    let current = app.current_settings_option_index(item);
    let cursor = app.settings_dropdown_index();
    layout::clear_popup(frame, menu);
    frame.render_widget(
        Block::bordered()
            .border_type(BorderType::Rounded)
            .style(theme.panel_style())
            .border_style(theme.focus_border_style()),
        menu,
    );
    let inner = layout::block_inner(menu);
    let offset = (cursor + 1).saturating_sub(inner.height as usize);
    for (i, (_, label)) in options
        .iter()
        .enumerate()
        .skip(offset)
        .take(inner.height as usize)
    {
        let rect = Rect {
            y: inner.y + (i - offset) as u16,
            height: 1,
            ..inner
        };
        let style = if i == cursor {
            theme.selected_style()
        } else {
            theme.panel_style()
        };
        let mark = if i == current { "✓" } else { " " };
        let mut line = vec![Span::raw(format!(" {mark} {label}"))];
        if item == SettingsItem::Theme && inner.width >= 21 {
            let option = Theme::for_mode(crate::theme::ThemeMode::ALL[i]);
            line.push(Span::raw("  "));
            line.push(Span::styled(" ▌ ", option.base_style().fg(option.accent)));
            line.push(Span::styled("文", option.selected_style()));
        }
        frame.render_widget(Paragraph::new(Line::from(line)).style(style), rect);
    }
}

pub fn item_at<D: DataSource>(area: Rect, app: &App<D>, x: u16, y: u16) -> Option<usize> {
    let sheet = Sheet::new(area);
    if let Some((rect, _)) = sheet.action(app.selected_settings_item())
        && layout::contains(rect, x, y)
    {
        return Some(app.selected_index());
    }
    let (row, _) = sheet
        .rows(app.detail_scroll() as usize)
        .find(|(_, rect)| layout::contains(*rect, x, y))?;
    let SettingsRow::Item(item) = row else {
        return None;
    };
    settings_items().position(|candidate| candidate == item)
}

pub fn dropdown_menu_rect<D: DataSource>(area: Rect, app: &App<D>) -> Option<Rect> {
    Sheet::new(area).menu(app)
}

pub fn dropdown_option_at<D: DataSource>(
    area: Rect,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<usize> {
    let menu = dropdown_menu_rect(area, app)?;
    let inner = layout::block_inner(menu);
    if !layout::contains(inner, x, y) {
        return None;
    }
    let offset = (app.settings_dropdown_index() + 1).saturating_sub(inner.height as usize);
    Some(offset + (y - inner.y) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AppAction, UiButton, View};
    use crate::data::MockDataSource;
    use crate::ui;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::{Terminal, backend::TestBackend};

    fn setup() -> App<MockDataSource> {
        let mut app = App::new();
        app.set_view(View::Settings);
        app
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    fn click(rect: Rect) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn row_order_and_mouse_hits_stay_in_sync_across_resizes() {
        let mut app = setup();
        for (w, h) in [
            (140, 42),
            (120, 32),
            (96, 24),
            (80, 24),
            (79, 14),
            (42, 12),
            (32, 10),
            (88, 22),
        ] {
            let area = Rect::new(0, 0, w, h);
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            app.select_index(0);
            for (i, item) in settings_items().enumerate() {
                terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
                assert_eq!(app.selected_settings_item(), item);
                let main = ui::layout::compute(area, &app).main;
                let sheet = Sheet::new(main);
                let rect = sheet
                    .rows(app.detail_scroll() as usize)
                    .find_map(|(row, rect)| (row == SettingsRow::Item(item)).then_some(rect))
                    .expect("selection in view");
                assert_eq!(item_at(main, &app, rect.right() - 1, rect.y), Some(i));
                assert_eq!(terminal.backend().buffer()[(rect.x, rect.y)].symbol(), "▌");
                if let Some((control, _)) = sheet.action(item) {
                    assert_eq!(item_at(main, &app, control.x, control.y), Some(i));
                }
                app.handle_key(press(KeyCode::Down));
            }
        }
    }

    #[test]
    fn group_jumps_wrap_in_visual_order() {
        let mut app = setup();
        app.handle_key(press(KeyCode::Down));
        for item in [
            SettingsItem::Username,
            SettingsItem::BarkToken,
            SettingsItem::ClearCache,
            SettingsItem::ShowCourseTerm,
        ] {
            app.handle_key(press(KeyCode::Right));
            assert_eq!(app.selected_settings_item(), item);
        }
        app.handle_key(press(KeyCode::Left));
        assert_eq!(app.selected_settings_item(), SettingsItem::ClearCache);
    }

    #[test]
    fn theme_preview_does_not_commit_on_cancel() {
        let mut app = setup();
        app.select_index(1);
        let theme = app.theme_mode();
        app.handle_key(press(KeyCode::Enter));
        app.handle_key(press(KeyCode::Down));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        let symbols: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .split_whitespace()
            .collect();
        assert!(symbols.contains("浅色预览"));
        assert_eq!(app.theme_mode(), theme);
        app.handle_key(press(KeyCode::Esc));
        assert!(app.settings_dropdown_item().is_none());
        assert_eq!(app.theme_mode(), theme);
    }

    #[test]
    fn editor_follows_layout_and_can_be_cancelled_without_writing() {
        let mut app = setup();
        app.handle_key(press(KeyCode::Right));
        let area = Rect::new(0, 0, 110, 28);
        let panel = ui::layout::compute(area, &app).main;
        let (button, _) = Sheet::new(panel)
            .action(app.selected_settings_item())
            .unwrap();
        assert_eq!(
            ui::handle_mouse(area, &mut app, click(button)),
            AppAction::None
        );
        assert!(app.input_open());
        let wide = ui::layout::compute(area, &app);
        assert_eq!(wide.modal, editor_area(panel));
        let narrow = Rect::new(0, 0, 55, 18);
        let compact = ui::layout::compute(narrow, &app);
        assert!(editor_area(compact.main).is_none());
        let cancel = compact
            .buttons
            .iter()
            .find(|(b, _)| *b == UiButton::CancelInput)
            .unwrap()
            .1;
        assert_eq!(
            ui::handle_mouse(narrow, &mut app, click(cancel)),
            AppAction::None
        );
        assert!(!app.input_open());
        assert_eq!(app.selected_settings_item(), SettingsItem::Username);
    }

    #[test]
    fn clear_cache_action_still_requires_confirmation() {
        let mut app = setup();
        app.handle_key(press(KeyCode::Left));
        let area = Rect::new(0, 0, 90, 24);
        let main = ui::layout::compute(area, &app).main;
        let (button, _) = Sheet::new(main)
            .action(app.selected_settings_item())
            .unwrap();
        assert_eq!(
            ui::handle_mouse(area, &mut app, click(button)),
            AppAction::None
        );
        assert!(app.confirm_open());
        assert_eq!(app.handle_key(press(KeyCode::Esc)), AppAction::None);
    }
}

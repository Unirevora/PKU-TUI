use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph};

use crate::app::App;
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout::{self, UiLayout};

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    let Some(menu) = layout.course_dropdown_menu else {
        return;
    };
    let block = Block::bordered()
        .style(theme.panel_style())
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(theme.focus_border_style())
        .title(Span::styled(
            format!(" 选择课程 · {} 项 ", app.picker_len()),
            theme.title_style(),
        ));
    let inner = layout::block_inner(menu);
    let visible = inner.height as usize;
    let offset = app.course_dropdown_offset();
    let selected = app.course_dropdown_index();
    layout::clear_popup(frame, menu);
    frame.render_widget(block, menu);
    let current = app.picker_course();
    let skip = usize::from(app.view().supports_all_courses());
    for index in offset..app.picker_len().min(offset + visible) {
        let item = index
            .checked_sub(skip)
            .and_then(|i| app.picker_courses().get(i));
        let mark = if item == current { "✓" } else { " " };
        let title = app.picker_title(index);
        let text = format!(
            " {mark} {}",
            layout::fit(&title, inner.width.saturating_sub(4))
        );
        let row = Rect {
            y: inner.y + (index - offset) as u16,
            height: 1,
            ..inner
        };
        let style = if index == selected {
            theme.selected_style()
        } else {
            theme.panel_style()
        };
        frame.render_widget(Paragraph::new(text).style(style), row);
    }
    super::scrollbar::render(frame, menu, app.picker_len(), visible, offset, theme);
}

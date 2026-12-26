use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState};

use crate::theme::Theme;

pub fn render(
    frame: &mut Frame,
    area: Rect,
    content_len: usize,
    viewport_len: usize,
    offset: usize,
    theme: &Theme,
) {
    if content_len <= viewport_len || viewport_len == 0 || area.height < 3 || area.width == 0 {
        return;
    }
    let track = Rect {
        x: area.right().saturating_sub(1),
        y: area.y.saturating_add(1),
        width: 1,
        height: area.height.saturating_sub(2),
    };
    if track.height == 0 {
        return;
    }
    let max_offset = content_len.saturating_sub(viewport_len);
    let scroll_positions = max_offset.saturating_add(1);
    let mut state = ScrollbarState::new(scroll_positions)
        .position(offset.min(max_offset))
        .viewport_content_length(viewport_len);
    let scrollbar = Scrollbar::default()
        .orientation(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .thumb_symbol("┃")
        .track_style(theme.border_style())
        .thumb_style(theme.accent_style());
    frame.render_stateful_widget(scrollbar, track, &mut state);
}

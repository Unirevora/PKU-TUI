use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph};

use crate::app::{App, View};
use crate::data::DataSource;
use crate::theme::Theme;

use super::layout::{self, UiLayout};

const BRAND: &str = "PKU-TUI";

/// Mouse targets follow the labels, including when the tabs wrap.
pub(super) fn positions(area: Rect) -> (u16, Vec<(View, Rect)>) {
    let mut items = Vec::with_capacity(View::TAB_VIEWS.len());
    let start = layout::text_width(BRAND) + 3;
    let widths = View::TAB_VIEWS.map(|v| layout::text_width(v.tab_label()));
    let base = start + widths.iter().sum::<u16>() + 1;
    let gaps = widths.len() as u16 - 1;
    let free = area.width.saturating_sub(base);
    let wrap_groups = (30..base + gaps).contains(&area.width);
    let gap = if wrap_groups {
        (area.width.saturating_sub(32) / 7).clamp(1, 3)
    } else {
        (free / gaps).clamp(1, 3)
    };
    let separator = free.saturating_sub(gap * gaps).min(2);
    let mut x = start;
    let mut y = 0;
    for (i, view) in View::TAB_VIEWS.into_iter().enumerate() {
        let width = widths[i].min(area.width);
        if width == 0 {
            break;
        }
        if view == View::CourseTable && wrap_groups {
            x = 1;
            y += 1;
        } else if view == View::CourseTable {
            x += separator;
        }
        if view == View::Tasks {
            let group = widths[i..].iter().sum::<u16>() + gap * 2;
            let right = area.width.saturating_sub(group + 1);
            if right >= x {
                x = right;
            } else if group <= area.width && x + group > area.width {
                y += 1;
                x = right;
            }
        }
        if x.saturating_add(width) > area.width {
            y += 1;
            x = u16::from(area.width > width);
        }
        items.push((view, Rect::new(area.x + x, area.y + y, width, 1)));
        x = x.saturating_add(width + gap);
    }
    (y + 1, items)
}

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    if layout.tabs.is_empty() {
        return;
    }
    frame.render_widget(Block::default().style(theme.panel_style()), layout.tabs);
    frame.render_widget(
        Paragraph::new(format!(" {BRAND}")).style(theme.title_style()),
        Rect {
            height: 1,
            ..layout.tabs
        },
    );
    for (i, &(view, rect)) in layout.tab_items.iter().enumerate() {
        if view == View::CourseTable && rect.x >= layout.tab_items[i - 1].1.right() + 3 {
            frame.render_widget(
                Span::styled("│", theme.border_style()),
                Rect::new(rect.x - 2, rect.y, 1, 1),
            );
        }
        let style = if view == app.view() {
            theme.active_tab_style()
        } else {
            theme.foreground_style()
        };
        frame.render_widget(Span::styled(view.tab_label(), style), rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_width_labels_fit_terminal_cells() {
        assert_eq!(layout::text_width("课程 · TA ▼"), 11);
        assert_eq!(layout::fit("数据结构", 5), "数据…");
        assert_eq!(layout::fit("e\u{301}中文", 2), "e\u{301}…");
        assert_eq!(layout::fit("中", 0), "");
        assert_eq!(layout::input_tail("数据结构", 4), "结构");
    }

    #[test]
    fn tabs_fit_and_never_overlap_at_breakpoints() {
        for width in 4..=160 {
            let (rows, items) = positions(Rect::new(1, 2, width, 24));
            if width >= 70 {
                assert_eq!(rows, 1, "{width}");
            }
            for (i, &(view, rect)) in items.iter().enumerate() {
                assert!(rect.right() <= width + 1);
                assert_eq!(rect.width, layout::text_width(view.tab_label()));
                if i > 0 {
                    let previous = items[i - 1].1;
                    assert!(previous.y < rect.y || previous.right() < rect.x);
                }
            }
        }
    }
}

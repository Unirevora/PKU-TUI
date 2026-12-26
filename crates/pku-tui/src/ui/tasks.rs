use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Gauge, Paragraph};

use crate::app::App;
use crate::data::DataSource;

use crate::theme::Theme;

use super::layout::UiLayout;

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    for row in &layout.task_rows {
        let Some(task) = app.tasks().get(row.index) else {
            continue;
        };
        let title = app.task_title(task);
        let selected = app.selected_task() == Some(&task.id);
        let style = if selected {
            theme.selected_style()
        } else {
            theme.foreground_style()
        };
        let line = format!(
            "{}  ·  {}  {}",
            task.status.label(),
            title,
            task.message.as_deref().unwrap_or("")
        );
        let title_rect = Rect {
            x: row.rect.x,
            y: row.rect.y,
            width: row
                .rect
                .width
                .saturating_sub(row.stop.map_or(0, |r| r.width + 1)),
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(super::layout::fit(&line, title_rect.width)).style(style),
            title_rect,
        );

        let ratio = match task.total {
            Some(total) if total > 0 => task.completed as f64 / total as f64,
            _ => 0.0,
        };
        let label = match task.total {
            Some(total) => format!("{}/{}", task.completed, total),
            None => format!("{}", task.completed),
        };
        let gauge_rect = Rect {
            x: row.rect.x,
            y: row.rect.y + 1,
            width: row.rect.width,
            height: 1,
        };
        let gauge = Gauge::default()
            .ratio(ratio.clamp(0.0, 1.0))
            .label(label)
            .gauge_style(Style::default().fg(theme.accent).bg(theme.selection_bg));
        frame.render_widget(gauge, gauge_rect);

        if let Some(stop) = row.stop {
            frame.render_widget(
                Paragraph::new(" 停止 ").style(theme.warning_style().bg(theme.panel)),
                stop,
            );
        }
    }
}

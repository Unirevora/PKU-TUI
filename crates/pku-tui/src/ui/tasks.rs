use super::layout::{self, TaskRow, UiLayout};
use crate::{
    app::App,
    data::DataSource,
    domain::{TaskProgress, TaskStatus, TransferUnit},
    theme::Theme,
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

fn amount(value: f64, unit: TransferUnit) -> String {
    match unit {
        TransferUnit::Bytes => {
            let mut v = value;
            for suffix in ["B", "KiB", "MiB", "GiB", "TiB"] {
                if v < 1024.0 || suffix == "TiB" {
                    return format!("{v:.1} {suffix}");
                }
                v /= 1024.0;
            }
            unreachable!()
        }
        TransferUnit::Segments | TransferUnit::Merge => format!("{value:.1} 片"),
        TransferUnit::Pages => format!("{value:.1} 页"),
        TransferUnit::Files => format!("{value:.1} 个"),
    }
}

fn duration(seconds: f64) -> String {
    let s = seconds.ceil() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn bar(
    width: u16,
    done: u64,
    total: Option<u64>,
    tick: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let width = width as usize;
    let track = |n: usize| Span::styled("─".repeat(n), theme.border_style());
    if width == 0 {
        return vec![];
    }
    if let Some(total) = total.filter(|&n| n > 0) {
        let steps = (done.min(total) as u128 * width as u128 * 8 / total as u128) as usize;
        let mut parts = vec![Span::styled("━".repeat(steps / 8), theme.accent_style())];
        if !steps.is_multiple_of(8) {
            parts.push(Span::styled(
                "━",
                theme.progress_tip((steps % 8) as f32 / 8.0),
            ));
        }
        parts.push(track(width - steps.div_ceil(8)));
        parts
    } else {
        let range = width.saturating_sub(1);
        let pos = range.abs_diff(tick % (range * 2).max(1));
        vec![
            track(pos),
            Span::styled("━", theme.accent_style()),
            track(range - pos),
        ]
    }
}

pub(super) fn progress_line<D: DataSource>(
    app: &App<D>,
    task: &TaskProgress,
    width: u16,
    theme: &Theme,
) -> Line<'static> {
    progress(task, width, app.transfer_rate(&task.id), app.tick, theme)
}

fn progress(
    task: &TaskProgress,
    width: u16,
    rate: Option<f64>,
    tick: usize,
    theme: &Theme,
) -> Line<'static> {
    let (done, total) = task
        .transfer
        .map_or((task.completed, task.total), |s| (s.done, s.total));
    let total = total.filter(|&n| n > 0);
    let mut summary = if let Some(n) = total {
        format!("{}%", (100u128 * done.min(n) as u128) / n as u128)
    } else if let Some(t) = task.transfer.filter(|s| s.unit == TransferUnit::Bytes) {
        amount(t.done as f64, t.unit)
    } else if done > 0 {
        format!("已完成 {done}")
    } else {
        "等待数据".into()
    };
    if let (Some(t), Some(speed)) = (task.transfer, rate.filter(|&s| s > 0.0)) {
        let rate = format!("  {}/s", amount(speed, t.unit));
        if layout::text_width(&summary) + layout::text_width(&rate) + 6 <= width {
            summary.push_str(&rate);
        }
        if let Some(total) = total.filter(|&n| n > done) {
            let eta = duration((total - done) as f64 / speed);
            for label in [format!("  剩余 {eta}"), format!("  {eta}")] {
                if layout::text_width(&summary) + layout::text_width(&label) + 6 <= width {
                    summary.push_str(&label);
                    break;
                }
            }
        }
    }
    let len = width.saturating_sub(layout::text_width(&summary) + 2);
    let mut spans = bar(len, done, total, tick, theme);
    if len > 0 {
        spans.push(Span::raw("  "));
    }
    spans.push(Span::styled(
        layout::fit(&summary, width).into_owned(),
        theme.muted_style(),
    ));
    Line::from(spans)
}

pub(super) fn render_row<D: DataSource>(
    frame: &mut Frame,
    row: &TaskRow,
    app: &App<D>,
    task: &TaskProgress,
    theme: &Theme,
    selected: bool,
) {
    let style = if selected {
        theme.selected_style()
    } else {
        theme.foreground_style()
    };
    frame.render_widget(Block::default().style(style), row.rect);
    let status = match task.status {
        TaskStatus::Done => theme.success_style(),
        TaskStatus::Failed => theme.error_style(),
        TaskStatus::Cancelled => theme.muted_style(),
        _ => theme.accent_style(),
    };
    let label = match task.status {
        TaskStatus::Done => "✓ 完成",
        s => s.label(),
    };
    let space = row
        .rect
        .width
        .saturating_sub(row.stop.map_or(0, |r| r.width + 1));
    let title = app.task_title(task);
    let left = space.saturating_sub(layout::text_width(label) + 3);
    let mut header = vec![
        Span::styled(format!(" {label}  "), status),
        Span::raw(layout::fit(title, left)),
    ];
    let spare = left.saturating_sub(layout::text_width(title));
    if row.stop.is_some()
        && spare > 10
        && let Some(msg) = task.message.as_deref().filter(|s| *s != title)
    {
        header.push(Span::styled(
            format!("  {}", layout::fit(msg, spare - 2)),
            theme.muted_style(),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(header)),
        Rect {
            width: space,
            height: 1,
            ..row.rect
        },
    );
    if row.rect.height >= 2 {
        let area = Rect::new(
            row.rect.x + 1,
            row.rect.y + 1,
            row.rect.width.saturating_sub(2),
            1,
        );
        frame.render_widget(
            Paragraph::new(progress_line(app, task, area.width, theme)),
            area,
        );
    }
    if let Some(stop) = row.stop {
        frame.render_widget(
            Paragraph::new(" 停止 ").style(theme.warning_style().bg(theme.panel)),
            stop,
        );
    }
}

pub fn render<D: DataSource>(frame: &mut Frame, layout: &UiLayout, app: &App<D>, theme: &Theme) {
    for row in &layout.task_rows {
        if let Some(task) = app.tasks().get(row.index) {
            render_row(
                frame,
                row,
                app,
                task,
                theme,
                app.selected_task() == Some(&task.id),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TransferSample;
    #[test]
    fn transfer_line_uses_native_units_and_only_predicts_known_sizes() {
        let mut task = TaskProgress {
            id: "download".into(),
            status: TaskStatus::Running,
            completed: 1,
            total: Some(3),
            message: None,
            transfer: Some(TransferSample {
                unit: TransferUnit::Bytes,
                part: 1,
                done: 1048576,
                total: Some(53477376),
            }),
        };
        let render =
            |t: &TaskProgress, w, rate| progress(t, w, rate, 3, &Theme::dark()).to_string();
        let line = render(&task, 60, Some(1048576.0));
        assert!(line.contains("1%  1.0 MiB/s  剩余 00:50"), "{line}");
        assert!(!render(&task, 60, None).contains("剩余"));
        task.transfer.as_mut().unwrap().total = None;
        let line = render(&task, 60, Some(1048576.0));
        assert!(!line.contains('%') && !line.contains("剩余") && line.contains("MiB/s"));
        for w in 0..95 {
            assert!(layout::text_width(&render(&task, w, Some(300.0))) <= w);
        }
        task.transfer = Some(TransferSample {
            unit: TransferUnit::Segments,
            part: 0,
            done: 3,
            total: Some(20),
        });
        assert!(render(&task, 40, Some(2.0)).contains("2.0 片/s  剩余 00:09"));
        assert_eq!(duration(3600.1), "1:00:01");
    }
}

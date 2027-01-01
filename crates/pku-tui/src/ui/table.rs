use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::{App, View};
use crate::data::DataSource;
use crate::theme::Theme;

use super::{
    layout,
    timetable::{Clock, hours},
};

const DAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const PERIOD_WIDTH: u16 = 4;

// A seven-column grid needs room for at least three Chinese characters per day.
// Smaller windows show the same entries in chronological order, two lines each.
fn agenda_window(area: Rect, selected: usize, count: usize) -> Option<(usize, usize)> {
    let inner = layout::block_inner(area);
    if inner.width >= PERIOD_WIDTH + 6 + 7 * 6 && inner.height >= 5 {
        return None;
    }
    let capacity = usize::from((inner.height / 2).max(1));
    let first = selected
        .saturating_sub(capacity / 2)
        .min(count.saturating_sub(capacity));
    Some((first, capacity))
}

fn empty_hint<D: DataSource>(app: &App<D>) -> &'static str {
    if app.is_view_loading(View::CourseTable) {
        " 正在加载课表…"
    } else if app.filter().is_empty() {
        " 暂无课表数据"
    } else {
        " 没有匹配的课程，按 / 修改筛选"
    }
}

fn render_agenda<D: DataSource>(
    frame: &mut Frame,
    area: Rect,
    app: &App<D>,
    theme: &Theme,
    first: usize,
    capacity: usize,
    clock: &Clock,
) {
    let inner = layout::block_inner(area);
    if inner.is_empty() {
        return;
    }
    let entries = app.visible_table();
    if entries.is_empty() {
        frame.render_widget(
            Paragraph::new(empty_hint(app)).style(theme.muted_style()),
            inner,
        );
        return;
    }
    for (row, entry) in entries.iter().skip(first).take(capacity).enumerate() {
        let rect = Rect {
            y: inner.y + 2 * row as u16,
            height: inner.height.min(2),
            ..inner
        };
        let day = DAYS[(entry.day.saturating_sub(1) as usize).min(6)];
        let live = clock.live(entry);
        let mark = if live {
            "上课中 "
        } else if entry.day == clock.day {
            "今天 "
        } else {
            ""
        };
        let slot = format!(" {mark}{day} {}–{} 节  ", entry.start, entry.end);
        let width = rect.width.saturating_sub(layout::text_width(&slot));
        let label = Line::from(vec![
            Span::raw(slot),
            Span::raw(layout::fit(&entry.title, width)),
        ]);
        let info = format!(
            " {}  ·  {}",
            entry.location.as_deref().unwrap_or("地点未提供"),
            entry.weeks.as_deref().unwrap_or("周次未提供")
        );
        let meta = Line::from(layout::fit(&info, rect.width));
        let selected = row + first == app.selected_index();
        let style = course_style(theme, &entry.title, selected, live);
        frame.render_widget(Paragraph::new(vec![label, meta]).style(style), rect);
    }
    super::scrollbar::render(frame, area, entries.len(), capacity, first, theme);
}

fn course_style(theme: &Theme, name: &str, selected: bool, live: bool) -> ratatui::style::Style {
    if live {
        let style = theme.active_tab_style();
        if selected {
            style.add_modifier(ratatui::style::Modifier::UNDERLINED)
        } else {
            style
        }
    } else {
        theme.course_block_style(name, selected)
    }
}

struct Grid {
    inner: Rect,
    days: [Rect; 7],
    first: u16,
    periods: u16,
    row_offsets: Vec<u16>,
    cells: Vec<[Option<usize>; 7]>,
    hint: Rect,
}

impl Grid {
    fn new<D: DataSource>(area: Rect, app: &App<D>) -> Self {
        let inner = layout::block_inner(area);
        let entries = app.visible_table();
        let max_period = u16::from(
            entries
                .iter()
                .map(|entry| entry.end)
                .max()
                .unwrap_or(12)
                .max(12),
        );
        let hints = if inner.height >= 5 { 2 } else { 0 };
        let available = inner.height.saturating_sub(hints + 1);
        let body_height = available.min(2 * max_period);
        let periods = max_period.min(available);
        let row_offsets = (0..=periods)
            .map(|i| (u32::from(i) * u32::from(body_height) / u32::from(periods.max(1))) as u16)
            .collect();
        // Keep a late class in view when the terminal cannot show all periods.
        let first = entries.get(app.selected_index()).map_or(1, |entry| {
            (u16::from(entry.end) + 1)
                .saturating_sub(periods)
                .min(u16::from(entry.start))
                .max(1)
        });
        let gap = u16::from(inner.width >= 50);
        let width = inner.width.saturating_sub(PERIOD_WIDTH + 6 * gap);
        let mut x = inner.x + PERIOD_WIDTH;
        let days = std::array::from_fn(|i| {
            let w = width / 7 + u16::from((i as u16) < width % 7);
            let day = Rect::new(x, inner.y + 1, w, body_height);
            x += w + gap;
            day
        });
        let mut cells = vec![[None; 7]; periods as usize];
        for (index, entry) in entries.iter().enumerate() {
            if !(1..=7).contains(&entry.day) {
                continue;
            }
            let day = (entry.day - 1) as usize;
            let start = first.max(u16::from(entry.start));
            let end = (first + periods).min(u16::from(entry.end) + 1);
            for period in start..end {
                let cell = &mut cells[(period - first) as usize][day];
                if cell.is_none() || index == app.selected_index() {
                    *cell = Some(index);
                }
            }
        }
        let hint = Rect::new(inner.x, inner.bottom() - hints, inner.width, hints);
        Self {
            inner,
            days,
            first,
            periods,
            row_offsets,
            cells,
            hint,
        }
    }
}

pub fn render<D: DataSource>(frame: &mut Frame, area: Rect, app: &App<D>, theme: &Theme) {
    render_at(frame, area, app, theme, &Clock::now(app.table_week));
}

fn render_at<D: DataSource>(
    frame: &mut Frame,
    area: Rect,
    app: &App<D>,
    theme: &Theme,
    clock: &Clock,
) {
    let entries = app.visible_table();
    let mut block = super::panels::pane(theme).title(Span::styled(" 课表 ", theme.title_style()));
    if !app.filter().is_empty() {
        block = block.title(
            Line::styled(
                format!(
                    " / {} ",
                    layout::fit(app.filter(), area.width.saturating_sub(15))
                ),
                theme.accent_soft_style(),
            )
            .right_aligned(),
        );
    }
    if let Some(live) = entries.iter().find(|e| clock.live(e))
        && app.filter().is_empty()
        && area.width >= 26
    {
        block = block.title(
            Line::styled(
                format!(
                    " ● 上课中  {} ",
                    layout::fit(&live.title, area.width.saturating_sub(22))
                ),
                theme.title_style(),
            )
            .right_aligned(),
        );
    }
    frame.render_widget(block, area);
    if let Some((first, capacity)) = agenda_window(area, app.selected_index(), entries.len()) {
        render_agenda(frame, area, app, theme, first, capacity, clock);
        return;
    }
    let grid = Grid::new(area, app);
    if grid.inner.is_empty() {
        return;
    }
    let period_label = Rect::new(
        grid.inner.x,
        grid.inner.y,
        PERIOD_WIDTH.min(grid.inner.width),
        1,
    );
    frame.render_widget(
        Paragraph::new("节").style(theme.muted_style()).centered(),
        period_label,
    );
    for (day, &column) in grid.days.iter().enumerate() {
        let today = day + 1 == usize::from(clock.day);
        let style = if today {
            theme.active_tab_style()
        } else if day < 5 {
            theme.heading_style()
        } else {
            theme.accent_soft_style()
        };
        frame.render_widget(
            Paragraph::new(if today && column.width >= 9 {
                format!("{} 今天", DAYS[day])
            } else if today {
                "今天".to_owned()
            } else {
                DAYS[day].to_owned()
            })
            .style(style)
            .centered(),
            Rect {
                y: grid.inner.y,
                height: 1,
                ..column
            },
        );
    }
    for row in 0..grid.periods {
        let offset = grid.row_offsets[row as usize];
        let height = grid.row_offsets[row as usize + 1] - offset;
        let y = grid.inner.y + 1 + offset;
        let period = grid.first + row;
        frame.render_widget(
            Paragraph::new(period.to_string())
                .style(if clock.period.map(u16::from) == Some(period) {
                    theme.button_style()
                } else {
                    theme.muted_style()
                })
                .centered(),
            Rect { y, ..period_label },
        );
        for (day, &column) in grid.days.iter().enumerate() {
            let cell = Rect {
                y,
                height,
                ..column
            };
            if cell.is_empty() {
                continue;
            }
            let Some(index) = grid.cells[row as usize][day] else {
                if day + 1 == usize::from(clock.day) {
                    frame.render_widget(
                        Block::default().style(theme.base_style().bg(theme.selection_bg)),
                        cell,
                    );
                } else if ((period - 1) / 2).is_multiple_of(2) {
                    frame.render_widget(Block::default().style(theme.panel_style()), cell);
                }
                continue;
            };
            let entry = entries.get(index).unwrap();
            let selected = index == app.selected_index();
            let live = clock.live(entry);
            let style = course_style(theme, &entry.title, selected, live);
            let first = row == 0 || grid.cells[row as usize - 1][day] != Some(index);
            let mut lines = Vec::new();
            if first {
                let title = if live {
                    format!("● {}", entry.title)
                } else {
                    entry.title.clone()
                };
                lines.push(Line::from(layout::fit(&title, column.width).into_owned()));
            }
            let start_row = u16::from(entry.start).saturating_sub(grid.first) as usize;
            let line_number = offset - grid.row_offsets[start_row];
            if (line_number == 1 || (first && height == 2))
                && let Some(location) = entry.location.as_deref()
            {
                lines.push(Line::from(layout::fit(location, column.width)));
            }
            frame.render_widget(Paragraph::new(lines).style(style).centered(), cell);
        }
    }
    if grid.hint.is_empty() {
        return;
    }
    let lines = if let Some(entry) = entries.get(app.selected_index()) {
        let slot = format!(
            " {}  {}–{} 节  ",
            DAYS[(entry.day.saturating_sub(1) as usize).min(6)],
            entry.start,
            entry.end
        );
        let width = grid.hint.width.saturating_sub(layout::text_width(&slot));
        let info = format!(
            " {}{}  ·  周次  {}",
            hours(entry)
                .map(|time| format!("{time}  ·  "))
                .unwrap_or_default(),
            entry.location.as_deref().unwrap_or("地点未提供"),
            entry.weeks.as_deref().unwrap_or("周次未提供")
        );
        vec![
            Line::from(vec![
                Span::styled(slot, theme.accent_soft_style()),
                Span::styled(layout::fit(&entry.title, width), theme.title_style()),
            ]),
            Line::styled(
                layout::fit(&info, grid.hint.width).into_owned(),
                theme.muted_style(),
            ),
        ]
    } else {
        vec![Line::styled(empty_hint(app), theme.muted_style())]
    };
    frame.render_widget(Paragraph::new(lines).style(theme.panel_style()), grid.hint);
}

pub fn entry_at<D: DataSource>(area: Rect, app: &App<D>, x: u16, y: u16) -> Option<usize> {
    if app.view() != View::CourseTable {
        return None;
    }
    let count = app.visible_table().len();
    if let Some((first, capacity)) = agenda_window(area, app.selected_index(), count) {
        let inner = layout::block_inner(area);
        if !layout::contains(inner, x, y) {
            return None;
        }
        let row = usize::from((y - inner.y) / 2);
        return (row < capacity && row + first < count).then_some(row + first);
    }
    let grid = Grid::new(area, app);
    let day = grid
        .days
        .iter()
        .position(|rect| layout::contains(*rect, x, y))?;
    let row = grid
        .row_offsets
        .partition_point(|&offset| offset <= y - grid.days[day].y)
        - 1;
    grid.cells[row][day]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::MockDataSource;
    use ratatui::{Terminal, backend::TestBackend};

    #[compio::test]
    async fn current_class_and_today_are_visible_in_both_layouts_and_all_themes() {
        let mut app = App::<MockDataSource>::new();
        app.load_all(&MockDataSource::new()).await.unwrap();
        app.set_view(View::CourseTable);
        app.select_index(1);
        let time = chrono::NaiveDate::from_ymd_opt(2026, 9, 7)
            .unwrap()
            .and_hms_opt(8, 30, 0)
            .unwrap();
        let clock = Clock::at(time, 0, None);
        for mode in crate::theme::ThemeMode::ALL {
            let theme = Theme::for_mode(mode);
            for w in [48, 120] {
                let mut term = Terminal::new(TestBackend::new(w, 26)).unwrap();
                term.draw(|f| render_at(f, f.area(), &app, &theme, &clock))
                    .unwrap();
                let buf = term.backend().buffer();
                let text = buf
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect::<String>()
                    .replace(' ', "");
                assert!(text.contains("上课中数据结构与算法"));
                if w >= 100 {
                    assert!(text.contains("周一今天"));
                }
                assert!(
                    buf.content
                        .iter()
                        .any(|c| c.bg == theme.accent && c.symbol() == "数")
                );
            }
        }
    }

    #[compio::test]
    async fn narrow_agenda_follows_the_selected_class_and_preserves_click_targets() {
        let mut app = App::<MockDataSource>::new();
        app.load_all(&MockDataSource::new()).await.unwrap();
        app.set_view(View::CourseTable);
        app.select_index(2);
        let area = Rect::new(0, 0, 42, 7);
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal
            .draw(|f| render(f, area, &app, &app.theme()))
            .unwrap();
        let text = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .replace(' ', "");
        assert!(text.contains("三教305"));
        assert_eq!(entry_at(area, &app, 10, 2), Some(1));
        assert_eq!(entry_at(area, &app, 10, 3), Some(2));
        assert_eq!(entry_at(area, &app, 10, 5), None);
    }
}

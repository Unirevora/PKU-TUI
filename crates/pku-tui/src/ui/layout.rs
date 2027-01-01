use ratatui::layout::Rect;
use ratatui::{Frame, widgets::Clear};
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::{App, SETTINGS_ROWS, UiButton, View};
use crate::data::DataSource;
use crate::domain::{TaskId, TaskProgress};

pub const REPLAY_HEADER: u16 = 5;

#[derive(Clone, Debug, Default)]
pub struct TaskRow {
    pub id: TaskId,
    pub index: usize,
    pub rect: Rect,
    pub stop: Option<Rect>,
}

#[derive(Clone, Debug, Default)]
pub struct UiLayout {
    pub tabs: Rect,
    pub context: Rect,
    pub context_shortcut: Rect,
    pub work_filters: Vec<(crate::app::WorkFilter, String, Rect)>,
    pub back: Rect,
    pub work_break: Option<usize>,
    pub filter: Rect,
    pub refresh: Rect,
    pub week_reset: Rect,
    pub course_dropdown: Rect,
    pub course_dropdown_menu: Option<Rect>,
    pub tab_items: Vec<(View, Rect)>,
    pub main: Rect,
    pub list: Option<Rect>,
    pub detail: Option<Rect>,
    pub list_visible_count: usize,
    pub list_stride: u16,
    pub list_offset: usize,
    pub footer: Rect,
    pub palette_trigger: Rect,
    pub tasks_trigger: Rect,
    pub running_tasks: usize,
    pub buttons: Vec<(UiButton, Rect)>,
    pub button_keys: bool,
    pub task_list: Vec<TaskRow>,
    pub task_max_scroll: usize,
    pub task_offset: usize,
    pub task_count: usize,
    pub task_rows: Vec<TaskRow>,
    pub modal: Option<Rect>,
    pub input_fields: Vec<(usize, Rect)>,
}

pub fn compute<D: DataSource>(area: Rect, app: &App<D>) -> UiLayout {
    let mut layout = UiLayout::default();
    let (rows, mut tabs) = super::tabs::positions(area);
    let tab_rows = rows
        .min(area.height.saturating_sub(3).max(1))
        .min(area.height);
    layout.tabs = Rect {
        height: tab_rows,
        ..area
    };
    tabs.retain(|(_, rect)| rect.y < layout.tabs.bottom());
    layout.tab_items = tabs;
    let footer_height = area.height.saturating_sub(tab_rows).min(2);
    layout.footer = Rect {
        y: area.bottom() - footer_height,
        height: footer_height,
        ..area
    };
    super::footer::place_actions(&mut layout, app);
    let reading = app.view() == View::Announcements
        && app.detail_open()
        && app.view_error(app.view()).is_none();
    let mut body = Rect {
        y: layout.tabs.bottom(),
        height: area.height - tab_rows - footer_height,
        ..area
    };
    if reading && body.height >= 4 {
        layout.context = Rect { height: 1, ..body };
        layout.back = Rect::new(body.x, body.y, body.width.min(12), 1);
        body.y += 1;
        body.height -= 1;
    } else if body.height >= 4
        && (app.view().has_course_picker()
            || matches!(app.view(), View::CourseTable | View::Enrollment))
    {
        let row = Rect { height: 1, ..body };
        layout.context = row;
        body.y += 1;
        body.height -= 1;
        let mut available = row.width;
        let centered = app.view().has_course_picker() || app.view() == View::CourseTable;
        if available >= if centered { 62 } else { 42 } {
            layout.refresh = Rect::new(row.right() - 7, row.y, 6, 1);
            layout.filter = Rect::new(row.right() - 16, row.y, 6, 1);
            available -= if centered { 32 } else { 17 };
        }
        if centered && (app.view() != View::TaGrading || !app.picker_courses().is_empty()) {
            if !layout.filter.is_empty() {
                layout.context_shortcut = Rect { width: 10, ..row };
            }
            // Center the text independently of the reset or dropdown indicator.
            let title = super::nav::context_title(app);
            let title_width = text_width(&fit(&title, available.saturating_sub(6)));
            let x = row.x + (row.width - title_width) / 2;
            let label = Rect::new(x, row.y, (title_width + 3).min(row.right() - x), 1);
            if app.view() == View::CourseTable {
                layout.week_reset = label;
            } else {
                let offset = if row.width >= 32 { 5 } else { 1 };
                let right = if layout.filter.is_empty() {
                    row.right()
                } else {
                    layout.filter.x
                };
                let mut limit = right.saturating_sub(row.x + offset + 1);
                if app.view() == View::Assignments {
                    let counts = app.work_counts();
                    for compact in [false, true] {
                        let labels = crate::app::WorkFilter::ALL
                            .into_iter()
                            .zip(counts)
                            .map(|(f, count)| {
                                let label = if compact {
                                    f.label().to_string()
                                } else {
                                    format!("{} {count}", f.label())
                                };
                                (f, label)
                            })
                            .collect::<Vec<_>>();
                        let required = labels.iter().map(|(_, s)| text_width(s) + 2).sum::<u16>();
                        if limit >= required + 14 {
                            limit -= required + 2;
                            let mut pos = row.x + offset + (title_width + 3).min(limit) + 2;
                            for (f, s) in labels {
                                let w = text_width(&s);
                                layout
                                    .work_filters
                                    .push((f, s, Rect::new(pos, row.y, w, 1)));
                                pos += w + 2;
                            }
                            break;
                        }
                    }
                }
                layout.context_shortcut = if offset == 5 {
                    Rect::new(row.x, row.y, 3, 1)
                } else {
                    Rect::default()
                };
                layout.course_dropdown =
                    Rect::new(row.x + offset, row.y, (title_width + 3).min(limit), 1);
            }
        }
    }
    if app.course_dropdown_open() && !app.picker_courses().is_empty() {
        let longest_title = app
            .picker_courses()
            .iter()
            .map(|course| {
                text_width(&crate::app::course_display_title(
                    course,
                    app.show_course_term(),
                ))
            })
            .max()
            .unwrap_or(0);
        let width = longest_title
            .saturating_add(7)
            .max(layout.course_dropdown.width)
            .max(22)
            .min(area.width.saturating_sub(2))
            .max(1);
        let height = (app.picker_len().min(usize::from(area.height)) as u16)
            .saturating_add(2)
            .min(body.height + footer_height);
        let x = layout
            .course_dropdown
            .x
            .saturating_sub(1)
            .max(area.x)
            .min(area.right().saturating_sub(width));
        let mut y = body.y;
        if y.saturating_add(height) > area.bottom() {
            y = area.bottom().saturating_sub(height);
        }
        layout.course_dropdown_menu = Some(Rect {
            x,
            y,
            width,
            height,
        });
    }
    let main = body;
    layout.main = main;

    let full_panel = matches!(app.view(), View::CourseTable | View::Settings | View::Help);
    if full_panel || reading {
        layout.detail = Some(main);
    } else if main.width >= 70 {
        let width = (main.width / 5 * 2).clamp(30, 60);
        layout.list = Some(Rect { width, ..main });
        layout.detail = Some(Rect {
            x: main.x + width,
            width: main.width - width,
            ..main
        });
    } else if app.attachment_cursor.is_some() || (app.detail_open() && main.width >= 30) {
        layout.detail = Some(main);
    } else {
        layout.list = Some(main);
    }

    if let Some(list) = layout.list {
        let inner = block_inner(list);
        if app.view() == View::Assignments && inner.height >= 5 {
            let rows = app.visible_assignments();
            let pending = rows.iter().take_while(|a| a.can_submit()).count();
            layout.work_break = (pending > 0 && pending < rows.len()).then_some(pending);
        }
        let available = inner
            .height
            .saturating_sub(u16::from(layout.work_break.is_some()));
        layout.list_visible_count = list_visible_count(available);
        // Spend spare lines on spacing only when the whole list fits.
        layout.list_stride = if app.visible_len(app.view()) <= (available as usize + 1) / 3 {
            3
        } else {
            2
        };
        layout.list_offset = list_offset(app, available);
        if app.view() == View::Tasks {
            let tasks = app.task_rows().iter().enumerate().collect::<Vec<_>>();
            let follow = app.list_follow[View::Tasks.index()].then(|| app.selected_index());
            (layout.task_list, layout.list_offset, _) =
                task_window(inner, &tasks, app.list_offset(View::Tasks), follow, false);
            layout.list_visible_count = layout.task_list.len();
        }
    }

    if let Some(detail) = layout.detail {
        let inner = detail_inner(detail, app);
        if inner.width > 0 && inner.height > 0 {
            let button_row = Rect {
                x: inner.x,
                y: inner.bottom().saturating_sub(1),
                width: inner.width,
                height: 1,
            };
            let buttons = detail_buttons(app);
            let gutter = if inner.width >= 54 { 2 } else { 1 };
            let padded = Rect {
                x: button_row.x + gutter,
                width: button_row.width.saturating_sub(gutter * 2),
                ..button_row
            };
            let primary = app.primary_button();
            let mut placed =
                place_with_keys(padded, &buttons, 2, |button| button_key(button, primary));
            if placed.len() == buttons.len() {
                layout.button_keys = true;
            } else {
                placed = place_buttons(padded, &buttons);
            }
            if placed.len() < buttons.len() {
                placed = place_buttons(button_row, &buttons);
            }
            // Preserve both actions on 30-column screens, even for submitted work.
            if placed.len() < buttons.len() {
                placed = place_with_keys(padded, &buttons, 0, |_| "");
            }
            layout.buttons.extend(placed);
            if app.view() == View::Downloads {
                let tasks = app.visible_tasks();
                layout.task_count = tasks.len();
                let y = inner.y.saturating_add(REPLAY_HEADER);
                let slot = Rect {
                    y,
                    height: button_row.y.saturating_sub(y),
                    ..padded
                };
                (layout.task_rows, layout.task_offset, layout.task_max_scroll) =
                    task_window(slot, &tasks, app.detail_scroll() as usize, None, true);
            }
        }
    }

    super::modal::place(area, app, &mut layout);
    layout
}

pub fn contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}

pub fn tab_at(layout: &UiLayout, x: u16, y: u16) -> Option<View> {
    layout
        .tab_items
        .iter()
        .find(|(_, rect)| contains(*rect, x, y))
        .map(|(view, _)| *view)
}

pub fn course_dropdown_at(layout: &UiLayout, x: u16, y: u16) -> bool {
    contains(layout.course_dropdown, x, y)
        || (!layout.course_dropdown.is_empty() && contains(layout.context_shortcut, x, y))
}

pub fn week_reset_at(layout: &UiLayout, x: u16, y: u16) -> bool {
    contains(layout.week_reset, x, y)
        || (!layout.week_reset.is_empty() && contains(layout.context_shortcut, x, y))
}

pub fn course_dropdown_item_at<D: DataSource>(
    layout: &UiLayout,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<usize> {
    let menu = layout.course_dropdown_menu?;
    let inner = block_inner(menu);
    if !contains(inner, x, y) {
        return None;
    }
    let index = app
        .course_dropdown_offset()
        .saturating_add((y - inner.y) as usize);
    (index < app.picker_len()).then_some(index)
}

pub fn button_at(layout: &UiLayout, x: u16, y: u16) -> Option<UiButton> {
    layout
        .buttons
        .iter()
        .find(|(_, rect)| contains(*rect, x, y))
        .map(|(button, _)| *button)
}

pub fn task_stop_at(layout: &UiLayout, x: u16, y: u16) -> Option<TaskId> {
    layout.task_rows.iter().find_map(|row| {
        row.stop
            .filter(|rect| contains(*rect, x, y))
            .map(|_| row.id.clone())
    })
}

pub fn task_row_at(layout: &UiLayout, x: u16, y: u16) -> Option<TaskId> {
    layout
        .task_rows
        .iter()
        .find(|row| contains(row.rect, x, y))
        .map(|row| row.id.clone())
}

pub fn input_field_at(layout: &UiLayout, x: u16, y: u16) -> Option<usize> {
    layout
        .input_fields
        .iter()
        .find(|(_, rect)| contains(*rect, x, y))
        .map(|(index, _)| *index)
}

pub fn detail_at(layout: &UiLayout, x: u16, y: u16) -> bool {
    layout
        .detail
        .map(|rect| contains(rect, x, y))
        .unwrap_or(false)
}

pub fn list_index_at<D: DataSource>(
    layout: &UiLayout,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<usize> {
    let list = layout.list?;
    let inner = block_inner(list);
    if !contains(inner, x, y) {
        return None;
    }
    if app.view() == View::Tasks {
        return layout
            .task_list
            .iter()
            .find(|r| contains(r.rect, x, y))
            .map(|r| r.index);
    }
    let mut dy = y - inner.y;
    if let Some(boundary) = work_divider(layout) {
        if dy == boundary {
            return None;
        }
        if dy > boundary {
            dy -= 1;
        }
    }
    if dy % layout.list_stride >= 2 {
        return None;
    }
    let visible_count = layout.list_visible_count;
    let offset = layout.list_offset;
    let row = (dy / layout.list_stride) as usize;
    if row >= visible_count {
        return None;
    }
    let index = offset.saturating_add(row);
    if index < app.visible_len(app.view()) {
        Some(index)
    } else {
        None
    }
}

pub fn list_visible_count(inner_height: u16) -> usize {
    (inner_height / 2).max(1) as usize
}

pub fn list_offset<D: DataSource>(app: &App<D>, inner_height: u16) -> usize {
    let visible_count = list_visible_count(inner_height);
    app.list_offset(app.view())
        .min(app.visible_len(app.view()).saturating_sub(visible_count))
}

#[cfg(test)]
fn sync_list_viewport<D: DataSource>(app: &mut App<D>, area: Rect) {
    sync_viewport(app, &mut compute(area, app));
}

pub fn sync_viewport<D: DataSource>(app: &mut App<D>, layout: &mut UiLayout) {
    if let Some(menu) = layout.course_dropdown_menu {
        app.set_course_dropdown_viewport(block_inner(menu).height as usize);
    }
    if app.view_error(app.view()).is_some() {
        return;
    }
    if app.view() == View::Settings {
        let panel = layout.detail.unwrap_or(layout.main);
        let content = super::settings::content_area(panel);
        let viewport = content.height as usize;
        let resized = app.settings_viewport() != viewport;
        app.set_settings_viewport(viewport);
        let max_scroll = SETTINGS_ROWS.len().saturating_sub(viewport) as u16;
        app.set_detail_max_scroll(max_scroll);
        if resized {
            app.follow_settings_selection();
        }
        return;
    }
    let Some(list) = layout.list else {
        return;
    };
    let inner = block_inner(list);
    let view = app.view();
    let visible_count = layout.list_visible_count;
    let previous_viewport = app.list_viewport(view);
    app.set_list_viewport(view, visible_count);
    if view == View::Tasks {
        app.set_list_offset(view, layout.list_offset);
        return;
    }
    if previous_viewport != visible_count {
        app.follow_list_selection(view);
        app.adjust_list_offset(view, app.selected_index(), visible_count);
    }
    let offset = list_offset(
        app,
        inner
            .height
            .saturating_sub(u16::from(layout.work_break.is_some())),
    );
    app.set_list_offset(view, offset);
    layout.list_offset = offset;
}

pub fn work_divider(layout: &UiLayout) -> Option<u16> {
    let index = layout.work_break?;
    let row = index.checked_sub(layout.list_offset)?;
    (row > 0 && row < layout.list_visible_count).then(|| row as u16 * layout.list_stride)
}

pub fn detail_inner<D: DataSource>(area: Rect, app: &App<D>) -> Rect {
    let mut r = block_inner(area);
    if app.view() == View::Announcements && app.detail_open() && r.width > 84 {
        r.x += (r.width - 84) / 2;
        r.width = 84;
    }
    r
}

pub fn block_inner(area: Rect) -> Rect {
    Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    }
}

/// Ratatui skips the continuation cell of a wide glyph when diffing frames.
/// If the popup cuts a Chinese character in half, erase its leading cell too
/// so the left border is emitted to the terminal.
pub(super) fn clear_popup(frame: &mut Frame, popup: Rect) {
    let rect = popup.intersection(frame.area());
    if rect.is_empty() {
        return;
    }
    if rect.x > frame.area().x {
        let buf = frame.buffer_mut();
        for y in rect.y..rect.bottom() {
            let previous = &mut buf[(rect.x - 1, y)];
            if text_width(previous.symbol()) > 1 {
                previous.set_symbol(" ");
            }
        }
    }
    frame.render_widget(Clear, rect);
}

pub fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

pub fn text_width(text: &str) -> u16 {
    text.width().min(u16::MAX as usize) as u16
}

/// Clip to terminal cells without splitting combining marks or emoji sequences.
pub fn fit(text: &str, width: u16) -> Cow<'_, str> {
    if width == 0 {
        return Cow::Borrowed("");
    }
    if text.width() <= width as usize {
        return Cow::Borrowed(text);
    }
    let mut remaining = width as usize - 1;
    let mut end = 0;
    for grapheme in text.graphemes(true) {
        let Some(rest) = remaining.checked_sub(grapheme.width()) else {
            break;
        };
        remaining = rest;
        end += grapheme.len();
    }
    Cow::Owned(format!("{}…", &text[..end]))
}

pub fn input_tail(text: &str, width: u16) -> &str {
    let mut remaining = width as usize;
    let mut start = text.len();
    for grapheme in text.graphemes(true).rev() {
        let Some(rest) = remaining.checked_sub(grapheme.width()) else {
            break;
        };
        remaining = rest;
        start -= grapheme.len();
    }
    &text[start..]
}

fn detail_buttons<D: DataSource>(app: &App<D>) -> Vec<UiButton> {
    if matches!(app.view(), View::Settings | View::CourseTable | View::Help) {
        return Vec::new();
    }
    let mut buttons = Vec::with_capacity(3);
    buttons.extend(app.primary_button());
    match app.view() {
        View::Assignments | View::CourseContent
            if app.view_error(app.view()).is_none()
                && (app.view() == View::Assignments
                    || buttons.contains(&UiButton::DownloadReplay))
                && !app.attachments().is_empty() =>
        {
            buttons.push(UiButton::DownloadAllAttachments);
        }
        View::Tasks if app.current_task().is_some_and(|task| task.status.active()) => {
            buttons.push(UiButton::StopSelectedTask)
        }
        View::Downloads if buttons.is_empty() && !app.visible_replays().is_empty() => {
            buttons.push(UiButton::DownloadReplay);
        }
        View::Enrollment => {
            if app
                .visible_enrollment()
                .get(app.selected_index())
                .map(|course| course.selected)
                .unwrap_or(false)
            {
                buttons.push(UiButton::DropCourse);
            }
            if !app.auto_enroll().running {
                buttons.push(UiButton::StartAutoEnroll);
            }
        }
        View::TaGrading if !app.visible_ta_grades().is_empty() => {
            buttons.push(UiButton::TaDownloadGrades);
        }
        View::Thesis if !buttons.contains(&UiButton::SearchThesis) => {
            buttons.push(UiButton::SearchThesis);
        }
        _ => {}
    }
    buttons
}

pub(super) fn place_buttons(row: Rect, buttons: &[UiButton]) -> Vec<(UiButton, Rect)> {
    place_with_keys(row, buttons, 2, |_| "")
}

pub(super) fn button_key(button: UiButton, primary: Option<UiButton>) -> &'static str {
    match button {
        UiButton::StopSelectedTask | UiButton::StopAutoEnroll => "x ",
        UiButton::TaUploadGrades => "u ",
        UiButton::DownloadAllAttachments if primary == Some(UiButton::DownloadReplay) => "",
        UiButton::DownloadAllAttachments
        | UiButton::TaDownloadGrades
        | UiButton::ThesisDownload => "d ",
        UiButton::DownloadContent | UiButton::SaveContentText | UiButton::DownloadReplay
            if primary == Some(button) =>
        {
            "d "
        }
        _ if primary == Some(button) => "Space ",
        _ => "",
    }
}

fn place_with_keys(
    row: Rect,
    buttons: &[UiButton],
    padding: u16,
    key: impl Fn(UiButton) -> &'static str,
) -> Vec<(UiButton, Rect)> {
    let mut placed = Vec::new();
    if row.width == 0 || row.height == 0 {
        return placed;
    }
    let right = row.x.saturating_add(row.width);
    let mut x = row.x;
    for button in buttons {
        let width = text_width(button.label()) + padding + text_width(key(*button));
        if width == 0 || x.saturating_add(width) > right {
            break;
        }
        placed.push((
            *button,
            Rect {
                x,
                y: row.y,
                width,
                height: 1,
            },
        ));
        x = x.saturating_add(width).saturating_add(2);
    }
    placed
}

/// Both task panes use these exact row bounds for painting and mouse hit testing.
/// Scroll offsets count tasks so that a completed row above the viewport does not shift its contents.
fn task_window(
    area: Rect,
    tasks: &[(usize, &TaskProgress)],
    requested: usize,
    follow: Option<usize>,
    buttons: bool,
) -> (Vec<TaskRow>, usize, usize) {
    if area.is_empty() || tasks.is_empty() {
        return (vec![], 0, 0);
    }
    let height = |task: &TaskProgress| (1 + u16::from(task.status.active())).min(area.height);
    let first_for_end = |mut end: usize| {
        let mut left = area.height;
        while end > 0 && height(tasks[end - 1].1) <= left {
            left -= height(tasks[end - 1].1);
            end -= 1;
        }
        end
    };
    let max = first_for_end(tasks.len());
    let mut offset = requested.min(max);
    if let Some(index) = follow.filter(|i| *i < tasks.len()) {
        offset = offset.clamp(first_for_end(index + 1), index);
    }
    let mut rows = Vec::new();
    let mut y = area.y;
    for &(index, task) in &tasks[offset..] {
        let height = height(task);
        if height > area.bottom() - y {
            break;
        }
        let rect = Rect { y, height, ..area };
        let w = text_width(" 停止 ");
        let stop = (buttons && task.status.active() && area.width > w + 5)
            .then(|| Rect::new(area.right() - w, y, w, 1));
        rows.push(TaskRow {
            index,
            id: task.id.clone(),
            rect,
            stop,
        });
        y += height;
    }
    (rows, offset, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, View};
    use crate::data::MockDataSource;
    use crate::domain::Course;

    fn app_with_courses(count: usize) -> App<MockDataSource> {
        let mut app = App::new();
        let courses = (0..count)
            .map(|index| Course {
                id: format!("course-{index}"),
                title: format!("课程 {index}"),
                term: Some("2026-2027-1".into()),
                teachers: Some("教师".into()),
            })
            .collect();
        app.set_courses(courses);
        app.set_view(View::Courses);
        app
    }

    fn area(width: u16, height: u16) -> Rect {
        Rect::new(0, 0, width, height)
    }

    #[test]
    fn overlays_clear_partial_wide_characters_without_touching_neighbours() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(10, 2)).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(ratatui::widgets::Paragraph::new("学号\nabc"), frame.area());
                clear_popup(frame, Rect::new(1, 0, 4, 2));
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), " ");
        assert_eq!(buffer[(0, 1)].symbol(), "a");
    }

    #[test]
    fn extra_spacing_is_not_a_list_item() {
        let app = app_with_courses(3);
        let layout = compute(area(96, 24), &app);
        let inner = block_inner(layout.list.unwrap());
        assert_eq!(layout.list_stride, 3);
        for (dy, expected) in [(0, Some(0)), (1, Some(0)), (2, None), (3, Some(1))] {
            assert_eq!(
                list_index_at(&layout, &app, inner.x, inner.y + dy),
                expected
            );
        }
    }

    #[test]
    fn shortcuts_fit_the_footer_and_hide_when_editing() {
        let mut app = app_with_courses(1);
        for width in [22, 40, 48, 100] {
            let layout = compute(area(width, 17), &app);
            assert!(!layout.palette_trigger.is_empty());
            assert_eq!(layout.palette_trigger.right(), width);
            assert_eq!(layout.palette_trigger.bottom(), layout.tasks_trigger.top());
            assert_eq!(layout.tasks_trigger.right(), width);
        }
        app.open_config_init();
        assert!(compute(area(100, 24), &app).palette_trigger.is_empty());
    }

    #[test]
    fn palette_dismissal_does_not_click_the_task_badge_underneath() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let click = |rect: Rect| MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.right() - 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        };
        let mut app = app_with_courses(1);
        let area = area(94, 24);
        let layout = compute(area, &app);
        crate::ui::handle_mouse(area, &mut app, click(layout.palette_trigger));
        assert!(app.palette.is_some());
        crate::ui::handle_mouse(area, &mut app, click(layout.tasks_trigger));
        assert!(app.palette.is_none());
        assert_eq!(app.view(), View::Courses);
        crate::ui::handle_mouse(area, &mut app, click(layout.tasks_trigger));
        assert_eq!(app.view(), View::Tasks);
    }

    #[test]
    fn compact_form_reveals_and_hits_the_active_field() {
        let mut app = app_with_courses(1);
        app.open_config_init();
        for i in [0, 1, 0] {
            app.set_input_active(i);
            let layout = compute(area(48, 5), &app);
            let &(index, rect) = layout.input_fields.first().unwrap();
            assert_eq!(index, i);
            assert_eq!(input_field_at(&layout, rect.x, rect.y + 1), Some(i));
            assert!(
                layout
                    .buttons
                    .iter()
                    .all(|(_, button)| button.y >= rect.bottom())
            );
        }
    }

    #[test]
    fn contextual_actions_do_not_steal_each_others_clicks() {
        let mut app = app_with_courses(1);
        for view in [View::Announcements, View::CourseTable] {
            app.set_view(view);
            let layout = compute(area(90, 24), &app);
            let hint = layout.context_shortcut;
            assert_eq!(
                course_dropdown_at(&layout, hint.x, hint.y),
                view == View::Announcements
            );
            assert_eq!(
                week_reset_at(&layout, hint.x, hint.y),
                view == View::CourseTable
            );
        }
    }

    #[test]
    fn sidebar_is_removed_at_every_width() {
        let app = app_with_courses(3);
        for width in [0u16, 1, 20, 69, 70, 110, 200] {
            for height in [0u16, 1, 6, 24] {
                let layout = compute(area(width, height), &app);
                assert_eq!(layout.main.width, width);
            }
        }
    }

    #[test]
    fn tabs_start_at_the_top_without_a_header() {
        let app = app_with_courses(3);
        let layout = compute(area(120, 24), &app);
        assert_eq!(layout.tabs, Rect::new(0, 0, 120, 1));
        assert_eq!(layout.main.y, layout.tabs.bottom());
        assert_eq!(layout.footer.bottom(), 24);
    }

    #[test]
    fn compact_tabs_stay_on_one_row_at_100_columns() {
        let mut app = App::<MockDataSource>::new();
        app.set_courses(vec![Course {
            id: "course-1".into(),
            title: "数据结构与算法".into(),
            term: None,
            teachers: None,
        }]);
        let layout = compute(area(100, 24), &app);
        assert_eq!(layout.tabs.height, 1);
        assert_eq!(layout.tab_items.len(), View::TAB_VIEWS.len());
        assert!(
            layout
                .tab_items
                .iter()
                .all(|(_, rect)| rect.y == layout.tabs.y)
        );
    }

    #[test]
    fn one_row_keeps_the_complete_course_name_at_eighty_columns() {
        let mut app = app_with_courses(1);
        app.set_view(View::CourseContent);
        app.selected_course.as_mut().unwrap().title = "数据结构与算法".to_string();
        let layout = compute(area(80, 24), &app);
        assert_eq!(layout.tabs.height, 1);
        assert_eq!(layout.tab_items.len(), View::TAB_VIEWS.len());
        assert_eq!(
            layout.course_dropdown.width,
            text_width("数据结构与算法 ▼ ")
        );
    }

    #[test]
    fn default_tabs_stay_on_one_row_at_80_columns() {
        let mut app = App::<MockDataSource>::new();
        app.set_courses(vec![Course {
            id: "course-1".into(),
            title: "课程".into(),
            term: None,
            teachers: None,
        }]);
        let layout = compute(area(80, 24), &app);
        assert_eq!(layout.tabs.height, 1);
        assert_eq!(layout.tab_items.len(), View::TAB_VIEWS.len());
        assert!(
            layout
                .tab_items
                .iter()
                .all(|(_, rect)| rect.y == layout.tabs.y)
        );
    }

    #[test]
    fn wide_splits_list_and_detail_narrow_collapses() {
        let app = app_with_courses(5);
        let wide = compute(area(120, 24), &app);
        let list = wide.list.expect("wide list");
        let detail = wide.detail.expect("wide detail");
        assert_eq!(list.width + detail.width, wide.main.width);

        let narrow = compute(area(60, 24), &app);
        assert!(narrow.list.is_some());
        assert!(narrow.detail.is_none());

        let mut opened = app_with_courses(5);
        opened.open_detail();
        let narrow_open = compute(area(60, 24), &opened);
        assert!(narrow_open.detail.is_some());
        assert!(narrow_open.list.is_none());

        let tiny_open = compute(area(20, 24), &opened);
        assert!(tiny_open.list.is_some());
        assert!(tiny_open.detail.is_none());

        let mut settings = app_with_courses(0);
        settings.set_view(View::Settings);
        let panel = compute(area(120, 24), &settings);
        assert!(panel.detail.is_some());
        assert!(panel.list.is_none());
    }

    #[test]
    fn tiny_areas_do_not_panic() {
        let app = app_with_courses(3);
        for width in 0u16..6 {
            for height in 0u16..6 {
                let layout = compute(area(width, height), &app);
                let _ = list_index_at(&layout, &app, 0, 0);
                let _ = tab_at(&layout, 0, 0);
                let _ = button_at(&layout, 0, 0);
                let _ = detail_at(&layout, 0, 0);
            }
        }
    }

    #[test]
    fn selection_adjustment_uses_minimal_follow() {
        let mut app = app_with_courses(20);
        let view = app.view();
        app.set_list_viewport(view, 3);
        app.set_list_offset(view, 5);
        app.adjust_list_offset(view, 2, 3);
        assert_eq!(app.list_offset(view), 2);
        app.set_list_offset(view, 5);
        app.adjust_list_offset(view, 8, 3);
        assert_eq!(app.list_offset(view), 6);
        app.set_list_offset(view, 5);
        app.adjust_list_offset(view, 6, 3);
        assert_eq!(app.list_offset(view), 5);
        app.set_list_offset(view, 18);
        app.adjust_list_offset(view, 19, 3);
        assert_eq!(app.list_offset(view), 17);
    }

    #[test]
    fn list_render_and_hit_test_share_offset() {
        let mut app = app_with_courses(20);
        let rect = area(120, 24);
        let layout = compute(rect, &app);
        let list = layout.list.expect("list");
        let inner = block_inner(list);
        let visible = list_visible_count(inner.height);
        app.set_list_viewport(app.view(), visible);
        app.set_list_offset(app.view(), 5);
        app.select_index(6);

        let layout = compute(rect, &app);
        assert_eq!(layout.list_offset, 5);
        assert_eq!(list_offset(&app, inner.height), 5);
        assert_eq!(list_index_at(&layout, &app, inner.x, inner.y), Some(5));
        assert_eq!(list_index_at(&layout, &app, inner.x, inner.y + 2), Some(6));
        assert_eq!(
            list_index_at(&layout, &app, inner.x, inner.y + 2 * visible as u16),
            None
        );
    }

    #[test]
    fn wheel_scroll_offset_is_not_pulled_back_to_selection() {
        let mut app = app_with_courses(20);
        let rect = area(120, 24);
        sync_list_viewport(&mut app, rect);
        app.set_list_offset(app.view(), 5);
        app.select_index(6);
        app.scroll_list(3);

        let layout = compute(rect, &app);
        let list = layout.list.expect("list");
        let inner = block_inner(list);
        assert_eq!(layout.list_offset, 8);
        assert_eq!(list_offset(&app, inner.height), 8);
        assert_eq!(list_index_at(&layout, &app, inner.x, inner.y), Some(8));
        sync_list_viewport(&mut app, rect);
        assert_eq!(app.list_offset(app.view()), 8);
    }

    #[test]
    fn tabs_are_fixed_and_never_scroll() {
        let app = app_with_courses(0);
        let wide = compute(area(120, 24), &app);
        assert_eq!(wide.tab_items.len(), View::TAB_VIEWS.len());
        assert_eq!(wide.tabs.height, 1);

        let narrow = compute(area(40, 24), &app);
        assert_eq!(narrow.tab_items.len(), View::TAB_VIEWS.len());
        assert!(narrow.tabs.height >= 2);
        for (_, rect) in &narrow.tab_items {
            assert!(rect.x >= narrow.tabs.x);
            assert!(
                rect.x.saturating_add(rect.width)
                    <= narrow.tabs.x.saturating_add(narrow.tabs.width)
            );
        }

        let mut selected = app_with_courses(0);
        let before = compute(area(120, 24), &selected).tab_items;
        selected.set_view(View::Settings);
        let after = compute(area(120, 24), &selected).tab_items;
        assert_eq!(before, after);
    }

    #[test]
    fn course_dropdown_below_tabs_opens_menu() {
        let mut app = app_with_courses(5);
        app.set_view(View::Announcements);
        let layout = compute(area(120, 24), &app);
        assert_eq!(layout.tab_items.len(), View::TAB_VIEWS.len());
        assert!(
            layout
                .tab_items
                .iter()
                .all(|(view, _)| *view != View::Courses)
        );
        assert!(layout.course_dropdown.width > 0);
        assert_eq!(layout.course_dropdown.y, layout.tabs.bottom());
        assert_eq!(layout.main.y, layout.context.bottom());
        assert!(layout.course_dropdown_menu.is_none());

        app.open_course_dropdown();
        let layout = compute(area(120, 24), &app);
        let menu = layout.course_dropdown_menu.expect("menu");
        let inner = block_inner(menu);
        assert_eq!(
            course_dropdown_item_at(&layout, &app, inner.x, inner.y),
            Some(app.course_dropdown_index())
        );
    }

    #[test]
    fn sync_list_viewport_writes_visible_count_and_clamps_offset() {
        let mut app = app_with_courses(20);
        let rect = area(120, 24);
        sync_list_viewport(&mut app, rect);
        let list = compute(rect, &app).list.expect("list");
        let visible = list_visible_count(block_inner(list).height);
        assert_eq!(app.list_viewport(app.view()), visible);

        app.select_index(19);
        sync_list_viewport(&mut app, rect);
        assert_eq!(app.list_offset(app.view()), 20 - visible);
    }
}

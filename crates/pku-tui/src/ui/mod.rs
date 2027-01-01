pub mod detail;
pub mod dropdown;
pub mod footer;
pub mod layout;
pub mod list;
pub mod modal;
pub mod nav;
mod palette;
pub mod panels;
pub mod scrollbar;
pub mod settings;
pub mod table;
pub mod tabs;
pub mod tasks;
pub(crate) mod text;
mod timetable;

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Block;

#[cfg(test)]
use crate::app::UiButton;
use crate::app::{App, AppAction, View};
use crate::data::DataSource;
#[cfg(test)]
use crate::domain::TaskId;

fn spinner(tick: usize) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[tick % FRAMES.len()]
}

fn loading_label<D: DataSource>(app: &App<D>) -> String {
    if app.is_view_loading(app.view())
        && (app.session() == crate::app::SessionState::Authenticated
            || app.loading_message() == "就绪")
    {
        format!("加载{}…", app.view().label())
    } else {
        app.loading_message().to_owned()
    }
}

pub fn draw<D: DataSource>(frame: &mut Frame, app: &mut App<D>) {
    let mut layout = hit_layout(frame.area(), app);
    layout::sync_viewport(app, &mut layout);
    if let Some((max, page)) = paint(frame, app, &layout) {
        app.set_detail_max_scroll(max);
        app.detail_page = page.max(1);
    }
}

#[cfg(test)]
pub fn render<D: DataSource>(frame: &mut Frame, app: &App<D>) {
    paint(frame, app, &hit_layout(frame.area(), app));
}

fn paint<D: DataSource>(
    frame: &mut Frame,
    app: &App<D>,
    layout: &layout::UiLayout,
) -> Option<(u16, u16)> {
    let theme = app.theme();
    let area = frame.area();
    frame.render_widget(Block::default().style(theme.base_style()), area);
    tabs::render(frame, layout, app, &theme);
    nav::render(frame, layout, app, &theme);
    let mut scroll = None;
    if layout.detail.is_none()
        || matches!(
            app.view(),
            View::Settings | View::CourseTable | View::Downloads | View::Help
        )
        || app.view_error(app.view()).is_some()
    {
        *app.text_pane.borrow_mut() = Default::default();
    }
    match app.view() {
        View::CourseTable if app.view_error(app.view()).is_none() => {
            table::render(frame, layout.main, app, &theme)
        }
        View::Settings if app.view_error(app.view()).is_none() => {
            settings::render(frame, layout.main, app, &theme)
        }
        _ => {
            if let Some(list) = layout.list {
                list::render(frame, list, app, &theme, layout);
            }
            if let Some(detail) = layout.detail {
                scroll = Some(detail::render(frame, detail, app, &theme, layout));
            }
        }
    }
    footer::render(frame, layout, app, &theme);
    dropdown::render(frame, layout, app, &theme);
    if layout.modal.is_some() {
        modal::render(frame, layout, app, &theme);
    }
    palette::render(frame, app);
    scroll
}

pub fn handle_mouse<D: DataSource>(area: Rect, app: &mut App<D>, event: MouseEvent) -> AppAction {
    if app.palette.is_some() {
        return palette::mouse(area, app, event);
    }
    let layout = hit_layout(area, app);
    let x = event.column;
    let y = event.row;
    if layout.modal.is_none()
        && !app.course_dropdown_open()
        && app.settings_dropdown_item().is_none()
        && text::mouse(app, event)
    {
        return AppAction::None;
    }
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if layout.modal.is_some() {
                if let Some(index) = layout::input_field_at(&layout, x, y) {
                    app.set_input_active(index);
                } else if let Some(button) = layout::button_at(&layout, x, y) {
                    return app.activate_button(button);
                }
                return AppAction::None;
            }
            if app.settings_dropdown_item().is_some() {
                if let Some(index) = settings::dropdown_option_at(layout.main, app, x, y) {
                    return app.select_settings_dropdown(index);
                }
                app.close_settings_dropdown();
                return AppAction::None;
            }
            if app.course_dropdown_open() {
                if let Some(index) = layout::course_dropdown_item_at(&layout, app, x, y) {
                    return app.select_course_index(index);
                }
                if layout::course_dropdown_at(&layout, x, y) {
                    app.close_course_dropdown();
                    return AppAction::None;
                }
                if let Some(menu) = layout.course_dropdown_menu
                    && layout::contains(menu, x, y)
                {
                    return AppAction::None;
                }
                app.close_course_dropdown();
                if layout::tab_at(&layout, x, y).is_none() {
                    return AppAction::None;
                }
            }
            if layout::detail_at(&layout, x, y) && app.view_error(app.view()).is_none() {
                let index = app.text_pane.borrow().download_at(x, y, app.attachments());
                if let Some(index) = index {
                    if app.attachment_cursor.is_some() {
                        app.attachment_cursor = Some(index);
                    }
                    return app.download_attachment(index);
                }
                // Keep the document still while dragging across a focused file.
                if app.attachment_cursor.is_some() && layout::button_at(&layout, x, y).is_none() {
                    return AppAction::None;
                }
            }
            app.attachment_cursor = None;
            if layout::contains(layout.palette_trigger, x, y) {
                return app.open_palette();
            }
            if layout::contains(layout.tasks_trigger, x, y) {
                return app.navigate(View::Tasks);
            }
            if layout::contains(layout.back, x, y) {
                app.detail_open = false;
                app.detail_scroll = 0;
                return AppAction::None;
            }
            if let Some((scope, _, _)) = layout
                .work_filters
                .iter()
                .find(|(_, _, r)| layout::contains(*r, x, y))
            {
                app.set_work_filter(*scope);
                return AppAction::None;
            }
            if layout::contains(layout.refresh, x, y) {
                return AppAction::Refresh;
            }
            if layout::contains(layout.filter, x, y) {
                if !app.is_filter_editing() {
                    app.filter_editing = true;
                    app.filter_draft = app.filter().to_owned();
                }
                return AppAction::None;
            }
            if layout::week_reset_at(&layout, x, y) {
                app.change_week(0);
                return AppAction::None;
            }
            if layout::course_dropdown_at(&layout, x, y) {
                app.open_course_dropdown();
                return AppAction::None;
            }
            if let Some(button) = layout::button_at(&layout, x, y) {
                return app.activate_button(button);
            }
            if let Some(task_id) = layout::task_stop_at(&layout, x, y) {
                return app.stop_task(task_id);
            }
            if let Some(view) = layout::tab_at(&layout, x, y) {
                return app.navigate(view);
            }
            if app.view_error(app.view()).is_some() {
                return AppAction::None;
            }
            if app.view() == View::Settings
                && let Some(index) = settings::item_at(layout.main, app, x, y)
            {
                app.select_index(index);
                let item = app.selected_settings_item();
                if crate::app::settings_dropdown_options(item).is_some() {
                    app.open_settings_dropdown(item);
                    return AppAction::None;
                }
                return match app.primary_button() {
                    Some(button) => app.activate_button(button),
                    None => AppAction::None,
                };
            }
            if app.view() == View::CourseTable
                && let Some(index) = table::entry_at(layout.main, app, x, y)
            {
                app.select_index(index);
                return AppAction::None;
            }
            if let Some(index) = layout::list_index_at(&layout, app, x, y) {
                let preview = app.view() == View::Announcements
                    && layout.detail.is_some()
                    && app.selected_index() != index;
                app.select_index(index);
                if !preview {
                    app.open_detail();
                }
                if app.view() == View::Courses
                    && let Some(course) = app.selected_course()
                {
                    return AppAction::LoadCourse(course.id.clone());
                }
                return AppAction::None;
            }
            if let Some(task_id) = layout::task_row_at(&layout, x, y) {
                app.select_task(task_id);
                return AppAction::None;
            }
            if layout::detail_at(&layout, x, y)
                && !matches!(
                    app.view(),
                    View::Settings | View::CourseTable | View::Announcements
                )
                && !app.detail_open()
            {
                app.open_detail();
            }
            AppAction::None
        }
        MouseEventKind::ScrollUp => handle_scroll(app, &layout, x, y, -3),
        MouseEventKind::ScrollDown => handle_scroll(app, &layout, x, y, 3),
        _ => AppAction::None,
    }
}

#[cfg(test)]
pub fn tab_hit_test<D: DataSource>(area: Rect, app: &App<D>, x: u16, y: u16) -> Option<View> {
    let layout = hit_layout(area, app);
    layout::tab_at(&layout, x, y)
}

#[cfg(test)]
pub fn list_hit_test<D: DataSource>(area: Rect, app: &App<D>, x: u16, y: u16) -> Option<usize> {
    let layout = hit_layout(area, app);
    layout::list_index_at(&layout, app, x, y)
}

#[cfg(test)]
pub fn button_hit_test<D: DataSource>(
    area: Rect,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<UiButton> {
    let layout = hit_layout(area, app);
    layout::button_at(&layout, x, y)
}

#[cfg(test)]
pub fn confirm_hit_test<D: DataSource>(
    area: Rect,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<UiButton> {
    button_hit_test(area, app, x, y)
        .filter(|button| matches!(button, UiButton::Confirm | UiButton::Cancel))
}

#[cfg(test)]
pub fn task_stop_hit_test<D: DataSource>(
    area: Rect,
    app: &App<D>,
    x: u16,
    y: u16,
) -> Option<TaskId> {
    let layout = hit_layout(area, app);
    layout::task_stop_at(&layout, x, y)
}

fn hit_layout<D: DataSource>(area: Rect, app: &App<D>) -> layout::UiLayout {
    let mut layout = layout::compute(area, app);
    apply_error_panel(&mut layout, app);
    layout
}

#[cfg(test)]
pub fn sync_list_viewport<D: DataSource>(app: &mut App<D>, area: Rect) {
    let backend = ratatui::backend::TestBackend::new(area.width, area.height);
    ratatui::Terminal::new(backend)
        .unwrap()
        .draw(|frame| draw(frame, app))
        .unwrap();
}

fn apply_error_panel<D: DataSource>(layout: &mut layout::UiLayout, app: &App<D>) {
    if app.view_error(app.view()).is_none() {
        return;
    }
    layout.list = None;
    layout.detail = Some(layout.main);
    if layout.modal.is_some() {
        return;
    }
    layout.task_rows.clear();
    layout.buttons.clear();
    let inner = layout::block_inner(layout.main);
    let label = "[重试加载]";
    let width = layout::text_width(label);
    if inner.width >= width && inner.height > 0 {
        layout.buttons.push((
            crate::app::UiButton::RetryView,
            Rect {
                x: inner.x,
                y: inner.bottom().saturating_sub(1),
                width,
                height: 1,
            },
        ));
    }
}

fn handle_scroll<D: DataSource>(
    app: &mut App<D>,
    layout: &layout::UiLayout,
    x: u16,
    y: u16,
    delta: i32,
) -> AppAction {
    if layout.modal.is_some() {
        return AppAction::None;
    }
    if app.course_dropdown_open() {
        if let Some(menu) = layout.course_dropdown_menu
            && layout::contains(menu, x, y)
        {
            app.scroll_course_dropdown(if delta > 0 { 1 } else { -1 });
        }
        return AppAction::None;
    }
    if app.settings_dropdown_item().is_some() {
        app.move_settings_dropdown(delta.signum() as isize);
        return AppAction::None;
    }
    if layout::detail_at(layout, x, y) {
        if let Some(index) = app.attachment_cursor {
            let max = app.attachments().len().saturating_sub(1);
            app.attachment_cursor = Some(
                index
                    .saturating_add_signed(delta.signum() as isize)
                    .min(max),
            );
        } else if app.view() == View::Settings && app.view_error(app.view()).is_none() {
            let index = app
                .selected_index()
                .saturating_add_signed(delta.signum() as isize);
            app.select_index(index);
        } else if app.view() == View::CourseTable && app.view_error(app.view()).is_none() {
            if delta > 0 {
                app.select_next();
            } else {
                app.select_prev();
            }
        } else {
            app.scroll_detail(delta);
        }
        return AppAction::None;
    }
    if let Some(list) = layout.list
        && layout::contains(list, x, y)
    {
        app.scroll_list(delta);
        return AppAction::None;
    }
    if layout::contains(layout.tabs, x, y) {
        return AppAction::None;
    }
    AppAction::None
}

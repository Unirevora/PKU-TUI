use super::*;
use crate::data::MockDataSource;
use crate::domain::{TaskKind, TaskStatus};
use crate::ui;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

fn area(width: u16, height: u16) -> Rect {
    Rect {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn render_buffer(app: &App<MockDataSource>, width: u16, height: u16) -> Buffer {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("terminal");
    terminal.draw(|frame| ui::render(frame, app)).expect("draw");
    terminal.backend().buffer().clone()
}

#[test]
#[ignore = "manual release-mode frame timing"]
fn benchmark_navigation() {
    use std::time::Instant;

    let rect = area(120, 32);
    for (count, query) in [(50, ""), (10_000, ""), (10_000, "lecture")] {
        let mut app = App::<MockDataSource>::new();
        app.set_announcements(
            (0..count)
                .map(|i| Announcement {
                    id: i.to_string(),
                    course_id: "CS101".into(),
                    title: format!("第 {i} 讲 · 课程资料与习题"),
                    time: Some("2026-09-01".into()),
                    body: vec![format!("Lecture {i} · 课前请阅读教材并完成练习。")],
                    attachments: vec![],
                })
                .collect(),
        );
        app.set_filter(query);
        let mut terminal = Terminal::new(TestBackend::new(rect.width, rect.height)).unwrap();
        let mut samples = Vec::new();
        for i in 0..105 {
            let start = Instant::now();
            app.select_next();
            terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
            if i >= 5 {
                samples.push(start.elapsed());
            }
        }
        samples.sort();
        println!(
            "rows={count} filter={query:?} median={:?} p95={:?}",
            samples[50], samples[94]
        );
    }
}

fn render_to_string(app: &App<MockDataSource>, width: u16, height: u16) -> String {
    render_buffer(app, width, height)
        .content
        .iter()
        .flat_map(|cell| cell.symbol().chars())
        .filter(|character| !character.is_whitespace())
        .collect()
}

fn render_row(app: &App<MockDataSource>, width: u16, height: u16, row: usize) -> String {
    let buffer = render_buffer(app, width, height);
    let start = row * width as usize;
    buffer.content[start..start + width as usize]
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn click(x: u16, y: u16) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }
}

fn sample_task(id: &str, status: TaskStatus) -> TaskRecord {
    TaskRecord {
        request: TaskRequest {
            id: id.into(),
            kind: TaskKind::DownloadReplay,
            title: format!("下载任务 {id}"),
            course_id: Some("course-1".into()),
            target_id: Some("replay-1".into()),
            params: Vec::new(),
        },
        progress: TaskProgress {
            transfer: None,
            id: id.into(),
            status,
            completed: 50,
            total: Some(100),
            message: Some("下载中".into()),
        },
        logs: vec!["开始下载".into()],
    }
}

#[compio::test]
async fn feed_titles_are_left_aligned_and_actions_use_the_row_course() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    for width in [30, 45, 62, 80, 121] {
        let layout = ui::layout::compute(area(width, 24), &app);
        let rect = layout.course_dropdown;
        assert_eq!(rect.x, if width >= 32 { 5 } else { 1 });
        let buffer = render_buffer(&app, width, 24);
        assert_eq!(buffer[(rect.x, rect.y)].symbol(), "全");
        let row = render_row(&app, width, 24, layout.main.y as usize + 2).replace(' ', "");
        assert!(row.contains("操作系统"), "{row}");
    }
    let attachment = app
        .announcements
        .iter()
        .find_map(|a| a.attachments.first().cloned())
        .unwrap();
    app.announcements[0].attachments.push(attachment);
    assert_eq!(
        app.download_all_attachments_request()
            .unwrap()
            .course_id
            .as_deref(),
        Some("course-2")
    );
    app.set_view(View::Assignments);
    let mut items = app.assignments.clone();
    items.truncate(2);
    items[0].deadline = None;
    items[1].submitted = false;
    items[1].grade = None;
    app.set_assignments(items);
    assert_eq!(
        app.visible_assignments().get(0).unwrap().course_id,
        "course-2"
    );
    // The deadline sort moved the selected assignment. Submission follows its identity.
    assert_eq!(app.selected_index(), 1);
    assert_eq!(
        app.submit_assignment_request()
            .unwrap()
            .course_id
            .as_deref(),
        Some("course-1")
    );
    app.select_index(0);
    assert_eq!(
        app.submit_assignment_request()
            .unwrap()
            .course_id
            .as_deref(),
        Some("course-2")
    );
    let mut items = app.assignments.clone();
    items[1].deadline = Some("2026-2-8 09:00".into());
    app.set_assignments(items);
    assert_eq!(
        app.visible_assignments().get(0).unwrap().course_id,
        "course-1"
    );
}

#[compio::test]
async fn navigation_keeps_student_and_ta_courses_separate() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    let rect = area(80, 24);
    let layout = ui::layout::compute(rect, &app);
    let picker = layout.course_dropdown;
    for x in [picker.x - 2, picker.right() + 1] {
        ui::handle_mouse(rect, &mut app, click(x, picker.y));
        assert!(app.picker_course().is_none());
        assert!(!app.course_dropdown_open());
    }
    app.handle_key(press(KeyCode::Char(']')));
    let student = app.selected_course().unwrap().id.clone();
    for view in [
        View::CourseTable,
        View::Enrollment,
        View::Thesis,
        View::Settings,
        View::Help,
    ] {
        app.set_view(view);
        assert_eq!(ui::layout::compute(rect, &app).course_dropdown.width, 0);
        for key in [KeyCode::F(2), KeyCode::Char(']'), KeyCode::Char('[')] {
            assert_eq!(app.handle_key(press(key)), AppAction::None);
            assert!(!app.course_dropdown_open());
        }
    }
    app.set_view(View::TaGrading);
    app.set_ta_courses(
        ["ta1", "ta2"]
            .map(|id| TaCourse {
                id: id.into(),
                title: id.into(),
                role: None,
            })
            .into(),
    );
    app.handle_key(press(KeyCode::F(2)));
    let menu = ui::layout::compute(rect, &app)
        .course_dropdown_menu
        .unwrap();
    assert_eq!(
        ui::handle_mouse(rect, &mut app, click(menu.x + 1, menu.y + 2)),
        AppAction::LoadView(View::TaGrading)
    );
    assert_eq!(app.picker_course().unwrap().id, "ta2");
    app.set_view(View::Announcements);
    assert_eq!(app.picker_course().unwrap().id, student);
    app.cycle_course(1);
    app.set_view(View::TaGrading);
    assert_eq!(app.picker_course().unwrap().id, "ta2");
}

#[compio::test]
async fn context_rows_render_and_week_filter_combines_with_search() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    for width in [30, 42, 61, 62, 64, 70, 80, 121] {
        for view in View::TAB_VIEWS {
            app.set_view(view);
            let layout = ui::layout::compute(area(width, 24), &app);
            assert!(render_row(&app, width, 24, 0).contains("PKU-TUI"));
            if view == View::CourseTable {
                let rect = layout.week_reset;
                let row = render_row(&app, width, 24, rect.y.into());
                assert!(!row.contains(['◀', '▶']));
                assert_eq!(
                    rect.x,
                    (width - ui::layout::text_width("本学期 · 全部周次")) / 2
                );
                assert_eq!(
                    render_buffer(&app, width, 24)[(rect.x, rect.y)].symbol(),
                    "本"
                );
                app.handle_key(press(KeyCode::Right));
                assert_eq!(app.table_week, 1);
                let week = ui::layout::compute(area(width, 24), &app).week_reset;
                assert_eq!(
                    week.x,
                    (width - ui::layout::text_width("本学期 · 第 1 周")) / 2
                );
                ui::handle_mouse(area(width, 24), &mut app, click(week.x, week.y));
                assert_eq!(app.table_week, 0);
            }
            if view.has_course_picker() {
                let row = render_row(&app, width, 24, layout.tabs.height.into());
                assert!(row.contains('▼'));
                assert!(!row.contains(['◀', '▶']));
                assert_eq!(layout.main.y, layout.tabs.height + 1);
            }
        }
    }
    app.set_view(View::CourseTable);
    app.handle_key(press(KeyCode::Left));
    assert_eq!(app.table_week, 16);
    assert_eq!(app.visible_table().len(), 2);
    app.set_filter(
        app.table
            .iter()
            .find(|e| e.weeks.as_deref() == Some("1-12"))
            .unwrap()
            .title
            .clone(),
    );
    assert_eq!(app.visible_table().len(), 0);
    app.handle_key(press(KeyCode::Home));
    assert_eq!(app.visible_table().len(), 1);
}

#[compio::test]
async fn course_cycle_reloads_course_scoped_view() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.load_all(&source).await.expect("load all");
    app.set_view(View::CourseContent);
    let first = app.selected_course().expect("course").id.clone();

    let action = app.cycle_course(1);
    assert_eq!(action, AppAction::LoadView(View::CourseContent));
    assert_ne!(app.selected_course().expect("course").id, first);

    let action = app.cycle_course(-1);
    assert_eq!(action, AppAction::LoadView(View::CourseContent));
    assert_eq!(app.selected_course().expect("course").id, first);
}

#[compio::test]
async fn course_dropdown_selects_without_course_page() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.load_all(&source).await.expect("load all");
    assert_eq!(app.view(), View::Announcements);
    let first = app.selected_course().expect("course").id.clone();
    app.set_view(View::CourseContent);
    let screen = render_to_string(&app, 120, 24);
    assert!(screen.contains("▼"));
    assert_eq!(screen.matches("数据结构与算法").count(), 2);
    app.open_course_dropdown();
    assert!(app.course_dropdown_open());
    app.move_course_dropdown(1);
    let action = app.handle_key(press(KeyCode::Enter));
    assert_eq!(action, AppAction::LoadView(View::CourseContent));
    assert!(!app.course_dropdown_open());
    assert_ne!(app.selected_course().expect("course").id, first);
    assert_eq!(app.view(), View::CourseContent);
}

#[test]
fn loading_view_renders_spinner_instead_of_blank_list() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::CourseContent);
    app.set_view_loading(View::CourseContent, true);
    app.set_loading_message("加载课程内容…");
    let text = render_to_string(&app, 80, 24);
    assert!(text.contains("加载中"));
    assert!(text.contains("加载课程内容"));
}

#[test]
fn panel_view_scrolls_with_wheel_like_lists() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Help);
    let rect = area(80, 12);
    ui::sync_list_viewport(&mut app, rect);
    assert_eq!(app.detail_scroll(), 0);
    let event = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 10,
        row: 6,
        modifiers: KeyModifiers::NONE,
    };
    ui::handle_mouse(rect, &mut app, event);
    assert!(app.detail_scroll() > 0);
}

#[compio::test]
async fn course_table_click_selects_entry() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.load_all(&source).await.expect("load all");
    app.set_view(View::CourseTable);
    let rect = area(100, 30);
    ui::sync_list_viewport(&mut app, rect);
    app.select_index(2);
    let layout = ui::layout::compute(rect, &app);
    let mut clicked = false;
    'outer: for y in layout.main.y..layout.main.bottom() {
        for x in layout.main.x..layout.main.right() {
            if ui::table::entry_at(layout.main, &app, x, y) == Some(0) {
                ui::handle_mouse(rect, &mut app, click(x, y));
                clicked = true;
                break 'outer;
            }
        }
    }
    assert!(clicked);
    assert_eq!(app.selected_index(), 0);
}

#[compio::test]
async fn mock_views_render_at_multiple_widths() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.load_all(&source).await.expect("load all");
    for width in [60u16, 80, 120, 200] {
        for view in View::ALL {
            app.set_view(view);
            app.open_detail();
            let text = render_to_string(&app, width, 24);
            assert!(!text.trim().is_empty(), "width {width} view {view:?}");
        }
    }
    for view in View::ALL {
        app.set_view(view);
        render_to_string(&app, 20, 8);
    }
}

#[compio::test]
async fn navigation_hit_test_and_mouse_click() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.set_courses(source.courses().await.unwrap());
    let rect = area(120, 24);

    let layout = ui::layout::compute(rect, &app);
    let (_, tab_rect) = layout
        .tab_items
        .iter()
        .find(|(view, _)| *view == View::Announcements)
        .expect("tab");
    let x = tab_rect.x;
    let y = tab_rect.y;
    assert_eq!(
        ui::tab_hit_test(rect, &app, x, y),
        Some(View::Announcements)
    );
    let action = ui::handle_mouse(rect, &mut app, click(x, y));
    assert_eq!(app.view(), View::Announcements);
    assert!(matches!(
        action,
        AppAction::None | AppAction::LoadCourse(_) | AppAction::LoadView(_)
    ));

    app.set_view(View::Courses);
    let layout = ui::layout::compute(rect, &app);
    let (_, assignments_tab) = layout
        .tab_items
        .iter()
        .find(|(view, _)| *view == View::Assignments)
        .expect("assignments tab");
    let (x, y) = (assignments_tab.x, assignments_tab.y);
    assert_eq!(ui::tab_hit_test(rect, &app, x, y), Some(View::Assignments));
    let action = ui::handle_mouse(rect, &mut app, click(x, y));
    assert_eq!(action, AppAction::LoadView(View::Assignments));
    assert_eq!(app.view(), View::Assignments);

    app.set_view(View::Courses);
    let layout = ui::layout::compute(rect, &app);
    let list = layout.list.expect("list");
    let inner = ui::layout::block_inner(list);
    let index = ui::list_hit_test(rect, &app, inner.x, inner.y).expect("item");
    assert_eq!(index, 0);
}

#[test]
fn theme_highlight_and_toggle() {
    let mut app = App::<MockDataSource>::new();
    app.set_courses(vec![Course {
        id: "course-1".into(),
        title: "数据结构与算法".into(),
        term: None,
        teachers: None,
    }]);
    let theme = app.theme();
    assert_ne!(theme.accent, ratatui::style::Color::Rgb(148, 7, 10));
    let buffer = render_buffer(&app, 100, 24);
    assert!(
        buffer
            .content
            .iter()
            .any(|cell| cell.style().bg == Some(theme.accent))
    );
    app.toggle_theme();
    assert_eq!(app.theme_mode(), crate::theme::ThemeMode::Light);
    let light = app.theme();
    let buffer = render_buffer(&app, 100, 24);
    assert!(
        buffer
            .content
            .iter()
            .any(|cell| cell.style().bg == Some(light.accent))
    );
}

#[test]
fn task_tab_filters_details_and_stops_only_active_tasks() {
    let mut app = App::<MockDataSource>::new();
    app.set_tasks(vec![
        sample_task("a", TaskStatus::Done),
        sample_task("b", TaskStatus::Running),
    ]);
    app.handle_key(press(KeyCode::F(3)));
    assert_eq!(app.view(), View::Tasks);
    assert_eq!(app.view().next(), View::Settings);
    assert_eq!(app.handle_key(press(KeyCode::Char('x'))), AppAction::None);
    app.set_filter("运行中");
    assert_eq!(app.visible_len(View::Tasks), 1);
    assert_eq!(
        app.handle_key(press(KeyCode::Char('x'))),
        AppAction::StopTask("b".into())
    );
    let screen = render_to_string(&app, 100, 24).replace(' ', "");
    assert!(screen.contains("停止任务") && screen.contains("开始下载"));
    for width in 70..=130 {
        let layout = ui::layout::compute(area(width, 24), &app);
        for pair in layout.tab_items.windows(2) {
            assert!(pair[0].1.right() < pair[1].1.x);
        }
    }
}

#[test]
fn tabs_are_topmost_and_task_count_sits_at_the_bottom_right() {
    let mut app = App::<MockDataSource>::new();
    app.set_tasks(vec![
        sample_task("task-1", TaskStatus::Running),
        sample_task("task-2", TaskStatus::Pending),
        sample_task("task-3", TaskStatus::Done),
    ]);

    let layout = ui::layout::compute(area(100, 24), &app);
    assert_eq!(layout.tabs.y, 0);
    assert_eq!(layout.tabs.height, 1);

    let top: String = render_row(&app, 100, 24, 0)
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    assert!(top.contains("公告"));
    assert!(!top.contains("成绩"));
    assert!(!top.contains("PKU3B"));
    assert!(top.starts_with("PKU-TUI"));

    let bottom: String = render_row(&app, 100, 24, 23)
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    assert!(bottom.ends_with("任务：2"));
}

#[test]
fn label_only_tabs_keep_their_keyboard_and_mouse_targets() {
    let mut app = App::<MockDataSource>::new();
    for width in [40, 70, 80, 100, 120, 200] {
        let screen = area(width, 24);
        let layout = ui::layout::compute(screen, &app);
        for row in 0..layout.tabs.height {
            let line = render_row(&app, width, 24, row.into());
            assert!(
                !line.contains(|c: char| c.is_ascii_digit() || c == '?'),
                "{line}"
            );
        }
        for (view, rect) in layout.tab_items {
            assert_eq!(rect.width, ui::layout::text_width(view.tab_label()));
            assert_eq!(
                ui::tab_hit_test(screen, &app, rect.right() - 1, rect.y),
                Some(view)
            );
            assert_eq!(ui::tab_hit_test(screen, &app, rect.right(), rect.y), None);
        }
    }
    for (key, target) in [
        (KeyCode::Char('1'), View::Announcements),
        (KeyCode::Char('2'), View::Assignments),
        (KeyCode::Char('3'), View::CourseContent),
        (KeyCode::Char('4'), View::Downloads),
        (KeyCode::Tab, View::CourseTable),
        (KeyCode::BackTab, View::Downloads),
        (KeyCode::Char('5'), View::CourseTable),
        (KeyCode::Char('6'), View::Enrollment),
        (KeyCode::Char('7'), View::TaGrading),
        (KeyCode::Char('8'), View::Thesis),
        (KeyCode::F(3), View::Tasks),
        (KeyCode::Char('0'), View::Settings),
        (KeyCode::Char('?'), View::Help),
    ] {
        app.handle_key(press(key));
        assert_eq!(app.view(), target);
    }
    assert_eq!(app.handle_key(press(KeyCode::Char('9'))), AppAction::None);
    assert_eq!(app.view(), View::Help);
    for (index, view) in View::ALL.into_iter().enumerate() {
        assert_eq!(view.index(), index);
        assert_eq!(View::from_index(index), Some(view));
    }
}

#[compio::test]
async fn rounded_panes_survive_focus_resize_and_theme_changes() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    for mode in ThemeMode::ALL {
        app.set_theme_mode(mode);
        for view in [
            View::Announcements,
            View::Assignments,
            View::CourseContent,
            View::Downloads,
            View::CourseTable,
            View::Help,
        ] {
            app.set_view(view);
            for width in [43, 80, 132] {
                for focus_detail in [false, true] {
                    app.detail_open = focus_detail;
                    let layout = ui::layout::compute(area(width, 22), &app);
                    let buf = render_buffer(&app, width, 22);
                    for pane in layout.list.into_iter().chain(layout.detail) {
                        let (x, y) = (pane.right() - 1, pane.bottom() - 1);
                        assert_eq!(buf[(pane.x, pane.y)].symbol(), "╭", "{view:?} {width}");
                        assert_eq!(buf[(x, pane.y)].symbol(), "╮", "{view:?} {width}");
                        assert_eq!(buf[(pane.x, y)].symbol(), "╰", "{view:?} {width}");
                        assert_eq!(buf[(x, y)].symbol(), "╯", "{view:?} {width}");
                        assert_eq!(buf[(pane.x, pane.y + 1)].symbol(), "│", "{view:?} {width}");
                    }
                    if view == View::Announcements && focus_detail {
                        assert!(layout.list.is_none());
                        assert!(layout.detail.is_some());
                    }
                }
            }
        }
    }
}

#[test]
fn active_tab_highlight_only_covers_text_with_relaxed_spacing() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Settings);
    let theme = app.theme();
    let width = 100usize;
    let buffer = render_buffer(&app, width as u16, 24);
    let layout = ui::layout::compute(area(width as u16, 24), &app);
    let (_, label) = layout
        .tab_items
        .iter()
        .find(|(view, _)| *view == View::Settings)
        .expect("settings tab");
    assert!(label.x > 1);

    let cell = |x: u16, y: u16| &buffer.content[y as usize * width + x as usize];
    let mut highlighted_glyphs = 0;
    for x in label.x..label.right() {
        let cell = cell(x, label.y);
        if !cell.symbol().trim().is_empty() {
            highlighted_glyphs += 1;
            assert_eq!(cell.style().bg, Some(theme.accent));
        }
    }
    assert!(highlighted_glyphs >= 2);
    assert_ne!(cell(label.x - 1, label.y).style().bg, Some(theme.accent));
    assert_ne!(cell(label.right(), label.y).style().bg, Some(theme.accent));
    assert_eq!(cell(label.x, label.y).style().fg, Some(theme.background));

    for pair in layout.tab_items.windows(2) {
        let (_, left) = pair[0];
        let (_, right) = pair[1];
        if left.y == right.y {
            assert!(right.x.saturating_sub(left.right()) >= 2);
        }
    }
}

#[test]
fn task_progress_stop_and_confirm_modal() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Downloads);
    app.set_replays(vec![Replay {
        id: "replay-1".into(),
        course_id: "course-1".into(),
        title: "第一讲回放".into(),
        url: "https://example.com/replay".into(),
        duration: Some("45:00".into()),
        size: Some(1024),
        downloaded: false,
    }]);
    app.set_tasks(vec![sample_task("task-1", TaskStatus::Running)]);
    app.open_detail();
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("下载任务task-1"));
    assert!(text.contains("运行"));

    let rect = area(120, 24);
    let layout = ui::layout::compute(rect, &app);
    let stop = layout
        .task_rows
        .iter()
        .find_map(|row| row.stop)
        .expect("stop button");
    assert_eq!(
        ui::task_stop_hit_test(rect, &app, stop.x, stop.y),
        Some("task-1".into())
    );
    let action = ui::handle_mouse(rect, &mut app, click(stop.x, stop.y));
    assert_eq!(action, AppAction::StopTask("task-1".into()));

    let mut request = TaskRequest {
        id: "task-2".into(),
        kind: TaskKind::ClearCache,
        title: "清理缓存".into(),
        course_id: None,
        target_id: None,
        params: Vec::new(),
    };
    app.open_confirm("清理缓存", "确认清理缓存？", request.clone());
    assert!(app.confirm_open());
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("确认清理缓存"));
    let layout = ui::layout::compute(rect, &app);
    let (_, confirm_rect) = layout
        .buttons
        .iter()
        .find(|(button, _)| *button == UiButton::Confirm)
        .expect("confirm button");
    assert_eq!(
        ui::confirm_hit_test(rect, &app, confirm_rect.x, confirm_rect.y),
        Some(UiButton::Confirm)
    );
    let action = ui::handle_mouse(rect, &mut app, click(confirm_rect.x, confirm_rect.y));
    request.params.push(("confirmed".into(), "true".into()));
    assert_eq!(action, AppAction::RunTask(request));
    assert!(!app.confirm_open());
}

#[test]
fn clear_cache_requires_an_actual_confirmation() {
    let mut app = App::<MockDataSource>::new();
    for key in [KeyCode::Esc, KeyCode::Char('n')] {
        assert_eq!(app.handle_key(press(KeyCode::Char('c'))), AppAction::None);
        assert!(app.confirm_open());
        assert_eq!(app.handle_key(press(key)), AppAction::None);
        assert_eq!(app.resolve_confirm(UiButton::Confirm), AppAction::None);
    }
    for key in [KeyCode::Enter, KeyCode::Char('y')] {
        assert_eq!(app.activate_button(UiButton::ClearCache), AppAction::None);
        let AppAction::RunTask(request) = app.handle_key(press(key)) else {
            panic!("expected task")
        };
        assert_eq!(request.kind, TaskKind::ClearCache);
        assert_eq!(request.params, vec![("confirmed".into(), "true".into())]);
        assert!(!app.confirm_open());
    }
}

#[test]
fn login_error_and_otp_modals() {
    let mut app = App::<MockDataSource>::new();
    app.set_login_outcome(LoginOutcome::Failed("keyring 读取失败".into()));
    assert!(app.login_error_open());
    assert!(!app.otp_modal_open());
    let text = render_to_string(&app, 100, 24);
    assert!(text.contains("登录失败"));
    assert!(text.contains("keyring读取失败"));
    assert!(text.contains("重试登录"));
    assert_eq!(app.handle_key(press(KeyCode::Enter)), AppAction::RetryLogin);
    assert_eq!(
        app.handle_key(press(KeyCode::Char('r'))),
        AppAction::RetryLogin
    );
    assert_eq!(app.handle_key(press(KeyCode::Esc)), AppAction::Quit);
    assert!(app.should_quit());

    let mut app = App::<MockDataSource>::new();
    app.set_login_outcome(LoginOutcome::NeedOtp);
    assert!(app.otp_modal_open());
    assert!(!app.login_error_open());
    app.set_login_outcome(LoginOutcome::Failed("boom".into()));
    assert!(app.login_error_open());
    assert!(!app.otp_modal_open());
    app.set_login_outcome(LoginOutcome::Success);
    assert!(!app.login_error_open());
    assert!(!app.otp_modal_open());
}

#[test]
fn confirm_keyboard_and_filter() {
    let mut app = App::<MockDataSource>::new();
    let request = TaskRequest {
        id: "task-1".into(),
        kind: TaskKind::SubmitAssignment,
        title: "线性表实验".into(),
        course_id: Some("course-1".into()),
        target_id: Some("asg-1".into()),
        params: Vec::new(),
    };
    app.open_confirm("提交作业", "确认提交？", request.clone());
    assert_eq!(app.handle_key(press(KeyCode::Char('n'))), AppAction::None);
    assert!(!app.confirm_open());
    app.open_confirm("提交作业", "确认提交？", request.clone());
    let mut request = request;
    request.params.push(("confirmed".into(), "true".into()));
    assert_eq!(
        app.handle_key(press(KeyCode::Enter)),
        AppAction::RunTask(request)
    );

    app.set_courses(vec![
        Course {
            id: "course-1".into(),
            title: "数据结构与算法".into(),
            term: None,
            teachers: None,
        },
        Course {
            id: "course-2".into(),
            title: "操作系统".into(),
            term: None,
            teachers: None,
        },
    ]);
    app.set_view(View::Courses);
    app.handle_key(press(KeyCode::Char('/')));
    app.handle_key(press(KeyCode::Char('操')));
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.filter(), "操");
    assert_eq!(app.visible_courses().len(), 1);
}

#[compio::test]
async fn thesis_search_input_and_download() {
    let source = MockDataSource::new();
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Thesis);
    app.activate_button(UiButton::SearchThesis);
    assert!(app.input_open());
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("检索学位论文"));

    app.handle_key(press(KeyCode::Char('论')));
    app.handle_key(press(KeyCode::Char('文')));
    let action = app.handle_key(press(KeyCode::Enter));
    assert_eq!(action, AppAction::SearchThesis("论文".into()));
    assert!(!app.input_open());

    app.set_thesis_results(source.thesis_search("论文").await.unwrap());
    assert_eq!(app.thesis_results().len(), 1);
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("示例学位论文"));

    let action = app.activate_button(UiButton::ThesisDownload);
    match action {
        AppAction::RunTask(request) => {
            assert_eq!(request.kind, TaskKind::ThesisDownload);
            assert_eq!(request.target_id.as_deref(), Some("demo-keyid"));
        }
        other => panic!("expected RunTask, got {other:?}"),
    }
}

#[compio::test]
async fn attachment_rows_and_batch_buttons_target_the_displayed_files() {
    use crate::domain::ContentFile;
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.announcements[0].attachments = app.assignments[0].attachments.clone();
    for (view, filter, course) in [
        (View::Announcements, "实验环境说明", "course-2"),
        (View::Assignments, "线性表实验", "course-1"),
        (View::CourseContent, "课后练习.docx", "course-1"),
    ] {
        app.set_view(view);
        app.set_filter(filter);
        let files = app.attachments().to_vec();
        assert_eq!(files.len(), 2);
        let rect = area(104, 25);
        let layout = ui::layout::compute(rect, &app);
        let detail = layout.detail.unwrap();
        let frame = render_buffer(&app, rect.width, rect.height);
        let arrows = (detail.y..detail.bottom())
            .flat_map(|y| (detail.x..detail.right()).map(move |x| (x, y)))
            .filter(|&pos| frame[pos].symbol() == "↓")
            .collect::<Vec<_>>();
        assert_eq!(arrows.len(), files.len());
        assert_eq!(arrows[0].0, arrows[1].0);
        let mut targets = Vec::new();
        for (&(x, y), file) in arrows.iter().zip(&files) {
            let AppAction::RunTask(request) = ui::handle_mouse(rect, &mut app, click(x + 2, y))
            else {
                panic!("missing individual download for {view:?}")
            };
            assert_eq!(request.kind, TaskKind::DownloadAttachment);
            assert_eq!(request.course_id.as_deref(), Some(course));
            assert_eq!(
                request.params,
                [
                    ("url".into(), file.url.clone()),
                    ("name".into(), file.name.clone())
                ]
            );
            targets.push(request.target_id);
        }
        assert_ne!(targets[0], targets[1]);
        let (_, button) = layout
            .buttons
            .iter()
            .find(|(b, _)| *b == UiButton::DownloadAllAttachments)
            .unwrap();
        for action in [
            ui::handle_mouse(rect, &mut app, click(button.x, button.y)),
            app.handle_key(press(KeyCode::Char('d'))),
        ] {
            let AppAction::RunTask(request) = action else {
                panic!("missing batch download")
            };
            assert_eq!(request.course_id.as_deref(), Some(course));
            assert_eq!(
                request.kind,
                TaskKind::DownloadContent(
                    files.iter().cloned().map(ContentFile::Attachment).collect()
                )
            );
        }
    }
}

#[compio::test]
async fn keyboard_attachments_scroll_into_view_and_restore_the_reading_position() {
    use crate::domain::Attachment;
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.announcements[0].body = vec!["长公告".into(); 50];
    app.announcements[0].attachments = (0..12)
        .map(|i| Attachment {
            name: "第一单元期末实验报告模板.docx".into(),
            url: format!("https://example.org/{i}"),
        })
        .collect();
    app.open_detail();
    app.detail_scroll = 4;
    let rect = area(30, 15);
    let initial = render_buffer(&app, rect.width, rect.height);
    app.handle_key(press(KeyCode::Char('a')));
    app.handle_key(press(KeyCode::Up));
    assert_eq!(app.attachment_cursor, Some(11));
    let text = render_to_string(&app, rect.width, rect.height);
    assert!(
        text.contains(".docx") && text.contains("Enter下载") && text.contains("Esc返回"),
        "{text}"
    );
    let AppAction::RunTask(expected) = app.handle_key(press(KeyCode::Enter)) else {
        panic!("no download")
    };
    assert!(
        expected
            .params
            .contains(&("url".into(), "https://example.org/11".into()))
    );
    let frame = render_buffer(&app, rect.width, rect.height);
    let (x, y) = (0..rect.height)
        .flat_map(|y| (0..rect.width).map(move |x| (x, y)))
        .find(|&pos| frame[pos].symbol() == "↓" && frame[pos].bg == app.theme().accent)
        .unwrap();
    let AppAction::RunTask(clicked) = ui::handle_mouse(rect, &mut app, click(x, y)) else {
        panic!("missing button")
    };
    assert_eq!(clicked.params, expected.params);
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(app.attachment_cursor, None);
    assert_eq!(render_buffer(&app, rect.width, rect.height), initial);
    assert_eq!(app.detail_scroll(), 4);
    app.handle_key(press(KeyCode::Char('a')));
    app.handle_key(press(KeyCode::Up));
    render_buffer(&app, rect.width, rect.height);
    let mut updated = app.announcements.clone();
    updated[0].attachments[11].url.push_str("-changed");
    app.set_announcements(updated);
    assert_eq!(app.attachment_cursor, None);
    assert_eq!(
        ui::handle_mouse(rect, &mut app, click(x, y)),
        AppAction::None
    );
}

#[compio::test]
async fn submitted_work_has_both_download_buttons_even_at_thirty_columns() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::Assignments);
    app.assignments[0].submitted = true;
    app.open_detail();
    for width in [30, 31, 32, 42, 70, 120] {
        let text = render_to_string(&app, width, 25);
        assert!(
            text.contains("下载本人提交") && text.contains("下载全部附件"),
            "{text}"
        );
    }
    app.set_filter("没有结果");
    app.handle_key(press(KeyCode::Char('a')));
    assert_eq!(app.attachment_cursor, None);
    assert_eq!(app.handle_key(press(KeyCode::Char('d'))), AppAction::None);
}

#[compio::test]
async fn content_download_targets_the_filtered_row_with_every_file() {
    use crate::domain::{ContentFile, CourseContentKind};
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::CourseContent);
    app.set_filter("课后练习.docx");
    assert_eq!(app.visible_contents().len(), 1);
    let item = app.visible_contents().get(0).unwrap().clone();
    assert_eq!(item.file_count(), 2);
    for width in [32, 80, 120] {
        let screen = render_to_string(&app, width, 26);
        assert!(screen.contains("d下载全部附件"), "{screen}");
        assert!(screen.contains("2个文件"), "{screen}");
    }
    app.open_detail();
    let rect = area(42, 24);
    let layout = ui::layout::compute(rect, &app);
    let (_, button) = layout
        .buttons
        .iter()
        .find(|(button, _)| *button == UiButton::DownloadAllAttachments)
        .unwrap();
    let click_action = ui::handle_mouse(rect, &mut app, click(button.x, button.y));
    for action in [
        click_action,
        app.handle_key(press(KeyCode::Char('d'))),
        app.handle_key(press(KeyCode::Char(' '))),
    ] {
        let AppAction::RunTask(request) = action else {
            panic!("expected a download")
        };
        assert_eq!(request.course_id.as_ref(), Some(&item.course_id));
        assert_eq!(request.target_id.as_ref(), Some(&item.id));
        assert_eq!(
            request.kind,
            TaskKind::DownloadContent(item.download_files())
        );
    }
    let mut file = item.clone();
    file.kind = CourseContentKind::File;
    assert!(matches!(
        file.download_files().as_slice(),
        [
            ContentFile::Main { url: None, .. },
            ContentFile::Attachment(_),
            ContentFile::Attachment(_)
        ]
    ));
    let mut task = sample_task("task-9", TaskStatus::Running);
    task.request.kind = TaskKind::DownloadContent(item.download_files());
    task.request.course_id = Some(item.course_id.clone());
    task.request.target_id = Some(item.id.clone());
    app.upsert_task(task.clone());
    assert_eq!(
        app.task_request("task-9").unwrap().kind,
        TaskKind::DownloadContent(vec![])
    );
    assert_eq!(app.content_task(&item).unwrap().status, TaskStatus::Running);
    file.course_id.push_str("-other");
    assert!(app.content_task(&file).is_none());
    task.progress.status = TaskStatus::Done;
    app.push_task_event(TaskEvent::Finished(task.progress));
    assert!(render_to_string(&app, 120, 26).contains("已下载"));
}

#[compio::test]
async fn text_links_folders_and_replays_keep_distinct_content_actions() {
    use crate::domain::{ContentFile, CourseContentKind};
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::CourseContent);
    app.set_filter("第一周回放");
    assert_eq!(app.primary_button(), Some(UiButton::DownloadReplay));
    app.set_filter("课前阅读");
    assert_eq!(app.primary_button(), Some(UiButton::SaveContentText));
    let mut item = app.visible_contents().get(0).unwrap().clone();
    item.kind = CourseContentKind::Link;
    item.url = Some("https://example.org/course".into());
    app.set_contents_for(Some(item.course_id.clone()), vec![item.clone()]);
    let AppAction::RunTask(request) = app.handle_key(press(KeyCode::Char('d'))) else {
        panic!("expected text")
    };
    let TaskKind::DownloadContent(files) = request.kind else {
        panic!("expected download")
    };
    assert_eq!(
        files,
        [ContentFile::Text {
            name: "课前阅读.txt".into(),
            body: format!("{}\n\nhttps://example.org/course", item.summary.unwrap()),
        }]
    );
    item.kind = CourseContentKind::Folder;
    item.url = None;
    item.summary = Some(" \n".into());
    app.set_contents_for(Some(item.course_id.clone()), vec![item]);
    assert_eq!(app.primary_button(), None);
    assert_eq!(app.handle_key(press(KeyCode::Char('d'))), AppAction::None);
}

#[test]
fn assignment_submission_download_button() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Assignments);
    app.set_assignments(vec![Assignment {
        id: "asg-1".into(),
        course_id: "course-1".into(),
        title: "线性表实验".into(),
        deadline: None,
        submitted: true,
        grade: None,
        body: Vec::new(),
        attachments: Vec::new(),
    }]);
    app.open_detail();
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("下载本人提交"));
    let action = app.activate_button(UiButton::DownloadSubmission);
    match action {
        AppAction::RunTask(request) => {
            assert_eq!(request.kind, TaskKind::DownloadSubmission);
            assert_eq!(request.course_id.as_deref(), Some("course-1"));
            assert_eq!(request.target_id.as_deref(), Some("asg-1"));
        }
        other => panic!("expected RunTask, got {other:?}"),
    }
}

#[compio::test]
async fn grades_are_highlighted_in_both_themes_and_filter_without_changing_submission_actions() {
    use ratatui::style::Modifier;
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::Assignments);
    app.assignments[0].body.push("已评分后会公布答案".into());
    app.set_filter("已评分");
    assert_eq!(app.visible_assignments().len(), 1);
    assert_eq!(app.primary_button(), Some(UiButton::DownloadSubmission));
    assert!(app.submit_assignment_request().is_none());
    assert_eq!(
        app.download_submission_request()
            .unwrap()
            .target_id
            .as_deref(),
        Some("asg-2")
    );
    for mode in ThemeMode::ALL {
        app.set_theme_mode(mode);
        let text = render_to_string(&app, 108, 24);
        assert!(text.contains("已评分·92/100"), "{text}");
        assert!(text.contains("·已提交"));
        let buf = render_buffer(&app, 108, 24);
        let highlights = buf
            .content
            .iter()
            .filter(|cell| cell.symbol() == "评" && cell.fg == app.theme().success)
            .collect::<Vec<_>>();
        assert_eq!(highlights.len(), 2);
        assert_eq!(
            highlights
                .iter()
                .filter(|c| c.modifier.contains(Modifier::BOLD))
                .count(),
            1
        );
        assert!(render_to_string(&app, 26, 20).contains("已评分92"));
    }
    app.set_filter("92");
    assert_eq!(app.visible_assignments().len(), 1);
    app.set_filter("已提交");
    assert_eq!(app.visible_assignments().len(), 2);
    app.set_filter("未提交");
    assert_eq!(app.primary_button(), Some(UiButton::SubmitAssignment));
}

#[test]
fn standalone_grades_are_read_only_and_never_claim_a_submission() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Assignments);
    app.set_assignments(vec![Assignment {
        id: "grade:1".into(),
        course_id: "c".into(),
        title: "期中测验".into(),
        deadline: None,
        submitted: false,
        grade: Some(crate::domain::Grade {
            score: "0".into(),
            possible: None,
            standalone: true,
        }),
        body: Vec::new(),
        attachments: Vec::new(),
    }]);
    let text = render_to_string(&app, 108, 24);
    assert!(text.contains("已评分·0"));
    assert!(!text.contains("提交") && !text.contains("截止"));
    assert!(app.primary_button().is_none());
    assert!(app.submit_assignment_request().is_none());
    assert!(app.download_submission_request().is_none());
    for key in [' ', 'd', 's'] {
        assert_eq!(app.handle_key(press(KeyCode::Char(key))), AppAction::None);
        assert!(!app.input_open());
    }
}

#[test]
fn settings_init_and_edit_input() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Settings);
    app.activate_button(UiButton::InitConfig);
    assert!(app.input_open());
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("初始化配置"));
    assert!(text.contains("keyring"));

    app.handle_key(press(KeyCode::Char('2')));
    app.handle_key(press(KeyCode::Char('6')));
    app.handle_key(press(KeyCode::Tab));
    app.handle_key(press(KeyCode::Char('p')));
    let action = app.handle_key(press(KeyCode::Enter));
    match action {
        AppAction::RunTask(request) => {
            assert_eq!(request.kind, TaskKind::SettingsInit);
            assert!(request.params.contains(&("username".into(), "26".into())));
            assert!(request.params.contains(&("password".into(), "p".into())));
            assert!(
                request
                    .params
                    .contains(&("confirmed".into(), "true".into()))
            );
        }
        other => panic!("expected RunTask, got {other:?}"),
    }

    app.select_index(
        settings_items()
            .position(|item| item == SettingsItem::Username)
            .unwrap(),
    );
    app.activate_button(UiButton::EditConfig);
    assert!(app.input_open());
    app.handle_key(press(KeyCode::Char('x')));
    let action = app.handle_key(press(KeyCode::Enter));
    match action {
        AppAction::RunTask(request) => {
            assert_eq!(request.kind, TaskKind::SettingsSet);
            assert!(request.params.contains(&("attr".into(), "username".into())));
            assert!(request.params.contains(&("value".into(), "x".into())));
        }
        other => panic!("expected RunTask, got {other:?}"),
    }
}

#[test]
fn settings_rows_respond_to_mouse_directly() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Settings);
    let rect = area(120, 24);
    ui::sync_list_viewport(&mut app, rect);
    let layout = ui::layout::compute(rect, &app);
    let content = ui::settings::content_area(layout.main);
    let before = app.theme_mode();
    let row = settings_row_index(SettingsItem::Theme) as u16;
    ui::handle_mouse(rect, &mut app, click(content.x + 1, content.y + row));
    assert_eq!(app.selected_settings_item(), SettingsItem::Theme);
    assert_eq!(app.settings_dropdown_item(), Some(SettingsItem::Theme));

    let panel = ui::layout::compute(rect, &app).main;
    let menu = ui::settings::dropdown_menu_rect(panel, &app).expect("menu");
    let inner = ui::layout::block_inner(menu);
    ui::handle_mouse(rect, &mut app, click(inner.x, inner.y + 1));
    assert_ne!(app.theme_mode(), before);
    assert!(app.settings_dropdown_item().is_none());
}

#[test]
fn narrow_settings_rows_respond_to_mouse() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Settings);
    let rect = area(60, 24);
    ui::sync_list_viewport(&mut app, rect);
    let layout = ui::layout::compute(rect, &app);
    let content = ui::settings::content_area(layout.main);
    let before = app.show_course_term();
    let row = settings_row_index(SettingsItem::ShowCourseTerm) as u16;
    ui::handle_mouse(rect, &mut app, click(content.x, content.y + row));
    assert_eq!(app.selected_settings_item(), SettingsItem::ShowCourseTerm);
    assert_eq!(
        app.settings_dropdown_item(),
        Some(SettingsItem::ShowCourseTerm)
    );

    let panel = ui::layout::compute(rect, &app).main;
    let menu = ui::settings::dropdown_menu_rect(panel, &app).expect("menu");
    let inner = ui::layout::block_inner(menu);
    ui::handle_mouse(rect, &mut app, click(inner.x, inner.y + 1));
    assert_ne!(app.show_course_term(), before);
}

#[test]
fn drop_course_disabled_and_backend_notes() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Enrollment);
    app.set_enrollment(vec![EnrollmentCourse {
        id: "elective-1".into(),
        title: "机器学习导论".into(),
        teachers: None,
        capacity: None,
        remaining: None,
        selected: true,
        note: None,
    }]);
    app.open_detail();
    let action = app.activate_button(UiButton::DropCourse);
    assert_eq!(action, AppAction::None);
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("未公开退选"));
    assert!(text.contains("退选(不支持)"));

    app.set_view(View::Assignments);
    app.set_assignments(vec![Assignment {
        id: "asg-1".into(),
        course_id: "course-1".into(),
        title: "线性表实验".into(),
        deadline: None,
        submitted: false,
        grade: None,
        body: Vec::new(),
        attachments: Vec::new(),
    }]);
    app.open_detail();
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("仅支持文件"));

    app.set_view(View::Downloads);
    app.set_replays(vec![Replay {
        id: "replay-1".into(),
        course_id: "course-1".into(),
        title: "第一周回放".into(),
        url: "https://example.com/replay.m3u8".into(),
        duration: None,
        size: None,
        downloaded: false,
    }]);
    app.open_detail();
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("ffmpeg"));
}

#[test]
fn view_level_loading_error_and_load_view() {
    let mut app = App::<MockDataSource>::new();
    let action = app.navigate(View::Enrollment);
    assert_eq!(action, AppAction::LoadView(View::Enrollment));

    app.set_view_loading(View::Enrollment, true);
    assert!(app.is_view_loading(View::Enrollment));
    assert!(!app.is_view_loaded(View::Enrollment));
    app.set_view_error(View::Enrollment, Some("上游解析失败".into()));
    assert!(!app.is_view_loading(View::Enrollment));
    assert_eq!(app.view_error(View::Enrollment), Some("上游解析失败"));
    app.set_view_loaded(View::Enrollment, true);
    assert!(app.is_view_loaded(View::Enrollment));
    assert!(app.view_error(View::Enrollment).is_none());

    app.set_view_loading(View::Courses, true);
    let action = app.handle_key(press(KeyCode::Char('q')));
    assert_eq!(action, AppAction::Quit);
    assert!(app.should_quit());
}

#[test]
fn error_chain_wraps_and_enrollment_retry_button() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Enrollment);
    let chain = "选课网解析失败\ncaused by: 上游 pku3b 返回页面结构变更\ncaused by: 字段 courseName 缺失\n请重试或检查页面是否更新".to_string();
    app.set_view_error(View::Enrollment, Some(chain));
    let text = render_to_string(&app, 120, 24);
    assert!(text.contains("加载失败"));
    assert!(text.contains("选课网解析失败"));
    assert!(text.contains("页面结构变更"));
    assert!(text.contains("字段courseName缺失"));
    assert!(text.contains("重试加载"));
    assert!(text.contains("页面可能已更新"));

    let rect = area(120, 24);
    let layout = ui::layout::compute(rect, &app);
    let inner = ui::layout::block_inner(layout.main);
    let button = ui::button_hit_test(rect, &app, inner.x, inner.bottom() - 1);
    assert_eq!(button, Some(UiButton::RetryView));
    let action = ui::handle_mouse(rect, &mut app, click(inner.x, inner.bottom() - 1));
    assert_eq!(action, AppAction::LoadView(View::Enrollment));
}

#[test]
fn course_term_and_teacher_fallback_labels() {
    let course = Course {
        id: "course-1".into(),
        title: "操作系统(2026-2027-1)".into(),
        term: None,
        teachers: None,
    };
    assert_eq!(course_term_label(&course), "2026-2027-1");
    assert_eq!(course_teacher_label(&course), "未提供");
    let course = Course {
        term: Some("".into()),
        teachers: Some("".into()),
        ..course
    };
    assert_eq!(course_term_label(&course), "2026-2027-1");
    assert_eq!(course_teacher_label(&course), "未提供");
}

#[test]
fn course_display_title_hides_or_shows_term_by_setting() {
    let course = Course {
        id: "course-1".into(),
        title: "高等数学 (B) (一)(26-27学年第1学期)".into(),
        term: Some("26-27学年第1学期".into()),
        teachers: None,
    };
    assert_eq!(course_display_title(&course, false), "高等数学 (B) (一)");
    assert_eq!(
        course_display_title(&course, true),
        "高等数学 (B) (一)(26-27学年第1学期)"
    );
    let mut app = App::<MockDataSource>::new();
    assert!(!app.show_course_term());
    app.activate_button(UiButton::ToggleCourseTerm);
    assert!(app.show_course_term());
    app.activate_button(UiButton::ToggleCourseTerm);
    assert!(!app.show_course_term());
}

#[test]
fn list_offset_minimal_follow_and_wheel_scroll() {
    let mut app = App::<MockDataSource>::new();
    let courses = (0..30)
        .map(|index| Course {
            id: format!("course-{index}"),
            title: format!("课程 {index}"),
            term: None,
            teachers: None,
        })
        .collect();
    app.set_courses(courses);
    app.set_view(View::Courses);
    let rect = area(100, 24);
    ui::sync_list_viewport(&mut app, rect);
    let viewport = app.list_viewport(View::Courses);
    assert!(viewport >= 1);

    for _ in 0..10 {
        app.handle_key(press(KeyCode::Char('j')));
    }
    let selected = app.selected_index();
    let offset = app.list_offset(View::Courses);
    assert_eq!(selected, 10);
    assert!(offset <= selected);
    assert!(selected < offset + viewport);
    assert_ne!(offset, selected.saturating_sub(viewport / 2));

    let layout = ui::layout::compute(rect, &app);
    let list = layout.list.expect("list");
    let inner = ui::layout::block_inner(list);
    let wheel = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: inner.x,
        row: inner.y,
        modifiers: KeyModifiers::NONE,
    };
    ui::handle_mouse(rect, &mut app, wheel);
    assert_eq!(app.selected_index(), selected);
    assert!(app.list_offset(View::Courses) > offset);

    let index = ui::list_hit_test(rect, &app, inner.x, inner.y);
    assert_eq!(index, Some(app.list_offset(View::Courses)));
}

#[compio::test]
async fn resizing_full_frames_keeps_all_views_and_popups_in_bounds() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    for (width, height) in [
        (1, 1),
        (4, 5),
        (12, 6),
        (20, 8),
        (39, 11),
        (69, 20),
        (70, 21),
        (80, 24),
        (140, 40),
    ] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        for view in View::ALL {
            app.set_view(view);
            terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        }
        app.open_course_dropdown();
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        app.close_course_dropdown();
        app.open_config_init();
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        app.handle_key(press(KeyCode::Esc));
    }
}

#[test]
fn filtered_navigation_and_actions_share_the_same_rows_after_reload() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Assignments);
    let assignment = |id: &str, title: &str| Assignment {
        id: id.into(),
        course_id: "math".into(),
        title: title.into(),
        deadline: None,
        submitted: false,
        grade: None,
        body: vec![],
        attachments: vec![],
    };
    app.set_assignments(vec![
        assignment("a", "测验"),
        assignment("b", "Lab 2"),
        assignment("c", "LAB 3"),
    ]);
    for ch in "/lab".chars() {
        app.handle_key(press(KeyCode::Char(ch)));
    }
    assert!(render_to_string(&app, 80, 18).contains("lab▌"));
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.visible_len(View::Assignments), 2);
    app.select_next();
    assert_eq!(
        app.submit_assignment_request()
            .unwrap()
            .target_id
            .as_deref(),
        Some("c")
    );
    app.set_assignments(vec![assignment("d", "Lab 4")]);
    assert_eq!(app.selected_index(), 0);
    assert_eq!(
        app.submit_assignment_request()
            .unwrap()
            .target_id
            .as_deref(),
        Some("d")
    );
    app.set_filter("none");
    assert!(render_to_string(&app, 80, 18).contains("没有匹配"));
    assert!(app.submit_assignment_request().is_none());
    app.set_filter("");
    assert_eq!(app.visible_len(View::Assignments), 1);
}

#[test]
fn wrapped_detail_can_reach_last_line_and_clamps_after_resize() {
    let mut app = App::<MockDataSource>::new();
    app.set_announcements(vec![Announcement {
        id: "a".into(),
        course_id: "math".into(),
        title: "课程公告".into(),
        time: None,
        body: vec![format!("{}\n末行", "中文排版".repeat(120))],
        attachments: vec![],
    }]);
    app.open_detail();
    ui::sync_list_viewport(&mut app, area(48, 14));
    assert!(app.detail_max_scroll > 5);
    app.handle_key(press(KeyCode::PageDown));
    assert!(app.detail_scroll() > 0);
    app.scroll_detail(10000);
    assert!(render_to_string(&app, 48, 14).contains("末行"));
    ui::sync_list_viewport(&mut app, area(150, 50));
    assert_eq!(app.detail_scroll(), 0);
}

#[test]
fn task_scroll_moves_stop_hit_targets_and_modal_blocks_clicks() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Downloads);
    app.set_tasks(
        (0..20)
            .map(|i| sample_task(&i.to_string(), TaskStatus::Running))
            .collect(),
    );
    let rect = area(86, 18);
    ui::sync_list_viewport(&mut app, rect);
    app.scroll_detail(3);
    let layout = ui::layout::compute(rect, &app);
    let stop = layout.task_rows[0].stop.unwrap();
    assert_eq!(
        ui::task_stop_hit_test(rect, &app, stop.x, stop.y).as_deref(),
        Some("3")
    );
    app.open_config_init();
    assert!(ui::task_stop_hit_test(rect, &app, stop.x, stop.y).is_none());
    assert_eq!(
        ui::handle_mouse(rect, &mut app, click(stop.x, stop.y)),
        AppAction::None
    );
    assert!(app.input_open());
}

#[test]
fn late_course_is_visible_and_clickable_in_a_short_grid() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::CourseTable);
    app.set_course_table(vec![CourseTableEntry {
        day: 5,
        start: 11,
        end: 12,
        title: "夜课".into(),
        location: Some("三教".into()),
        weeks: None,
    }]);
    let area = area(84, 14);
    let grid = ui::layout::compute(area, &app).main;
    assert!(render_to_string(&app, 84, 14).contains("三教"));
    assert!(
        (0..grid.width).any(|x| ui::table::entry_at(grid, &app, x, grid.bottom() - 4) == Some(0))
    );
}

#[test]
fn dropdown_stays_in_view_when_terminal_shrinks() {
    let mut app = App::<MockDataSource>::new();
    app.set_courses(
        (0..30)
            .map(|i| Course {
                id: i.to_string(),
                title: format!("课程{i}"),
                term: None,
                teachers: None,
            })
            .collect(),
    );
    app.open_course_dropdown();
    app.move_course_dropdown(-1);
    let rect = area(58, 11);
    ui::sync_list_viewport(&mut app, rect);
    let layout = ui::layout::compute(rect, &app);
    let menu = layout.course_dropdown_menu.unwrap();
    assert_eq!(
        ui::layout::course_dropdown_item_at(&layout, &app, menu.x + 1, menu.bottom() - 2),
        Some(30)
    );
    app.scroll_course_dropdown(3);
    assert_eq!(
        app.course_dropdown_offset() + ui::layout::block_inner(menu).height as usize,
        31
    );
}

#[test]
fn settings_do_not_echo_notification_tokens() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Settings);
    app.settings.bark_enabled = true;
    app.settings.bark_key = Some("fake-private-token".into());
    assert!(!render_to_string(&app, 100, 30).contains("fake-private-token"));
    app.open_config_set_with_attr("bark.token");
    for ch in "another-token".chars() {
        app.handle_key(press(KeyCode::Char(ch)));
    }
    assert!(!render_to_string(&app, 100, 30).contains("another-token"));
}

#[test]
fn detail_scroll_clamped_to_content() {
    let mut app = App::<MockDataSource>::new();
    app.set_view(View::Thesis);
    let long_error = (0..80)
        .map(|index| format!("错误行 {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.set_view_error(View::Thesis, Some(long_error));
    let rect = area(100, 24);
    ui::sync_list_viewport(&mut app, rect);
    let max = app.detail_max_scroll;
    assert!(max > 0);
    app.scroll_detail(1000);
    assert_eq!(app.detail_scroll(), max);
    app.scroll_detail(-1000);
    assert_eq!(app.detail_scroll(), 0);
}

#[compio::test]
async fn input_and_confirm_keep_the_original_assignment_target() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::Assignments);
    let target = app.visible_assignments().get(0).unwrap().id.clone();
    app.activate_button(UiButton::SubmitAssignment);
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().display().to_string();
    app.input.as_mut().unwrap().fields[0].value = format!("\"{path}\"");
    app.select_next();
    assert_eq!(app.submit_input(), AppAction::None);
    assert!(app.confirm_open());
    let AppAction::RunTask(task) = app.handle_key(press(KeyCode::Enter)) else {
        panic!("not confirmed")
    };
    assert_eq!(task.target_id, Some(target));
    assert!(task.params.contains(&("files".into(), path)));
    assert!(task.params.contains(&("confirmed".into(), "true".into())));
}

#[compio::test]
async fn writes_are_scoped_to_the_current_view_and_require_confirmation() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::CourseTable);
    for c in "duxb i".chars() {
        assert_eq!(app.handle_key(press(KeyCode::Char(c))), AppAction::None);
        assert!(!app.input_open() && !app.confirm_open());
    }
    app.set_view(View::TaGrading);
    app.handle_key(press(KeyCode::Char('u')));
    let fields = &mut app.input.as_mut().unwrap().fields;
    fields[0].value = "student-1".into();
    fields[1].value = "NaN".into();
    app.submit_input();
    assert!(!app.confirm_open());
    app.input.as_mut().unwrap().fields[1].value = "95".into();
    app.submit_input();
    let AppAction::RunTask(task) = app.handle_key(press(KeyCode::Enter)) else {
        panic!("missing TA task")
    };
    for (key, value) in [
        ("score", "95"),
        ("student", "student-1"),
        ("confirmed", "true"),
        ("column_id", task.target_id.as_deref().unwrap()),
    ] {
        assert!(task.params.contains(&(key.into(), value.into())));
    }
    app.set_view(View::Enrollment);
    app.set_enrollment(vec![EnrollmentCourse {
        id: "03".into(),
        title: "机器学习".into(),
        teachers: Some("王老师".into()),
        capacity: None,
        remaining: None,
        selected: false,
        note: None,
    }]);
    app.activate_button(UiButton::SelectCourse);
    let AppAction::RunTask(task) = app.resolve_confirm(UiButton::Confirm) else {
        panic!("missing elective task")
    };
    for (key, value) in [
        ("name", "机器学习"),
        ("teacher", "王老师"),
        ("class_id", "03"),
        ("confirmed", "true"),
    ] {
        assert!(task.params.contains(&(key.into(), value.into())));
    }
}

#[test]
fn history_does_not_retain_private_task_arguments() {
    let mut app = App::<MockDataSource>::new();
    let mut task = sample_task("config", TaskStatus::Running);
    task.request.kind = TaskKind::SettingsInit;
    task.request
        .params
        .push(("password".into(), "private".into()));
    app.upsert_task(task);
    assert!(app.task_request("config").unwrap().params.is_empty());
}

#[test]
fn palette_clicks_block_background_and_fit_small_windows() {
    let mut app = App::<MockDataSource>::new();
    let rect = area(110, 27);
    let trigger = ui::layout::compute(rect, &app).palette_trigger;
    ui::handle_mouse(rect, &mut app, click(trigger.x, trigger.y));
    assert!(app.palette.is_some());
    for (w, h) in [(1, 1), (5, 4), (30, 8), (60, 18), (110, 27)] {
        ui::sync_list_viewport(&mut app, area(w, h));
    }
    ui::handle_mouse(rect, &mut app, click(0, 0));
    assert!(app.palette.is_none());
    assert_eq!(app.view(), View::Announcements);
    let tasks = ui::layout::compute(rect, &app).tasks_trigger;
    ui::handle_mouse(rect, &mut app, click(tasks.x, tasks.y));
    assert_eq!(app.view(), View::Tasks);
}

#[compio::test]
async fn assignment_filter_counts_dividers_and_action_buttons_share_the_hit_layout() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.set_view(View::Assignments);
    let area = area(116, 25);
    let layout = ui::layout::compute(area, &app);
    assert_eq!(app.work_counts(), [3, 1, 1]);
    let inner = ui::layout::block_inner(layout.list.unwrap());
    let divider = inner.y + ui::layout::work_divider(&layout).unwrap();
    assert_eq!(
        ui::layout::list_index_at(&layout, &app, inner.x, divider),
        None
    );
    assert_eq!(
        ui::layout::list_index_at(&layout, &app, inner.x, divider + 1),
        Some(1)
    );
    let text = render_to_string(&app, 116, 25);
    assert!(text.contains("Space提交作业") && text.contains("d下载全部附件"));
    assert!(text.contains("PDFlab1.pdf") && !text.contains("https://course.pku.edu.cn"));
    assert_eq!(layout.buttons.len(), 2);
    for (button, bounds) in &layout.buttons {
        assert_eq!(
            ui::layout::button_at(&layout, bounds.right() - 1, bounds.y),
            Some(*button)
        );
    }
    let graded = layout.work_filters[2].2;
    ui::handle_mouse(area, &mut app, click(graded.x, graded.y));
    assert_eq!(app.work_filter, WorkFilter::Graded);
    assert_eq!(app.visible_assignments().len(), 1);
    assert_eq!(app.primary_button(), Some(UiButton::DownloadSubmission));
    app.handle_key(press(KeyCode::Left));
    assert_eq!(app.work_filter, WorkFilter::Pending);
    assert_eq!(app.primary_button(), Some(UiButton::SubmitAssignment));
    assert!(render_to_string(&app, 30, 22).contains("←待交→"));
    app.set_filter("进程");
    assert!(app.visible_assignments().is_empty());
    app.handle_key(press(KeyCode::Left));
    assert_eq!(app.visible_assignments().len(), 1);
    assert_eq!(app.filter(), "进程");
}

#[compio::test]
async fn reading_mode_centers_scrolls_and_returns_to_the_same_item() {
    let mut app = App::<MockDataSource>::new();
    app.load_all(&MockDataSource::new()).await.unwrap();
    app.announcements[0].body = vec!["这是公告正文，包含一段连续的中文。".repeat(160)];
    for width in [36, 80, 160] {
        let rect = area(width, 20);
        app.select_index(0);
        app.handle_key(press(KeyCode::Enter));
        ui::sync_list_viewport(&mut app, rect);
        let layout = ui::layout::compute(rect, &app);
        assert!(layout.list.is_none());
        let inner = ui::layout::detail_inner(layout.detail.unwrap(), &app);
        assert_eq!(inner.width, 84.min(width - 2));
        assert_eq!(inner.x, (width - inner.width) / 2);
        let buf = render_buffer(&app, width, 20);
        if width == 160 {
            assert_eq!(buf[(40, inner.y)].symbol(), "实");
            assert_eq!(buf[(39, inner.y)].symbol(), " ");
        }
        assert!(render_to_string(&app, width, 20).contains("Esc返回"));
        app.handle_key(press(KeyCode::Down));
        assert_eq!(app.detail_scroll(), 1);
        app.handle_key(press(KeyCode::PageDown));
        assert!(app.detail_scroll() > 1);
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!((app.selected_index(), app.detail_scroll()), (1, 0));
        if width == 80 {
            ui::handle_mouse(rect, &mut app, click(layout.back.x, layout.back.y));
        } else {
            app.handle_key(press(KeyCode::Esc));
        }
        assert!(!app.detail_open());
        assert_eq!(app.selected_index(), 1);
        assert!(ui::layout::compute(rect, &app).list.is_some());
    }
}

#[test]
fn completed_tasks_release_one_line_and_keep_the_next_stop_target() {
    let mut app = App::<MockDataSource>::new();
    let mut first = sample_task("a", TaskStatus::Running);
    app.set_tasks(vec![first.clone(), sample_task("b", TaskStatus::Running)]);
    let rect = area(108, 20);
    app.set_view(View::Downloads);
    let before = ui::layout::compute(rect, &app);
    first.progress.status = TaskStatus::Done;
    app.push_task_event(TaskEvent::Finished(first.progress));
    let after = ui::layout::compute(rect, &app);
    assert_eq!(after.task_rows[0].rect.height, 1);
    assert!(after.task_rows[0].stop.is_none());
    let stop = after.task_rows[1].stop.unwrap();
    assert_eq!(stop.y + 1, before.task_rows[1].stop.unwrap().y);
    assert_eq!(
        ui::task_stop_hit_test(rect, &app, stop.x, stop.y),
        Some("b".into())
    );
    app.set_view(View::Tasks);
    let layout = ui::layout::compute(rect, &app);
    let second = layout.task_list[1].rect;
    assert_eq!(layout.task_list[0].rect.bottom(), second.y);
    for y in second.y..second.bottom() {
        assert_eq!(
            ui::layout::list_index_at(&layout, &app, second.x, y),
            Some(1)
        );
    }
    app.set_tasks(
        (0..40)
            .map(|i| {
                sample_task(
                    &i.to_string(),
                    if i % 4 == 0 {
                        TaskStatus::Running
                    } else {
                        TaskStatus::Done
                    },
                )
            })
            .collect(),
    );
    for i in [0, 11, 31, 39, 0] {
        app.select_index(i);
        ui::sync_list_viewport(&mut app, rect);
        assert!(
            ui::layout::compute(rect, &app)
                .task_list
                .iter()
                .any(|r| r.index == i)
        );
    }
}

#[test]
fn palette_sections_are_visible_and_not_selectable() {
    let mut app = App::<MockDataSource>::new();
    app.open_palette();
    let text = render_to_string(&app, 110, 24);
    assert!(
        text.contains("页面跳转") && text.contains("常用操作"),
        "{text}"
    );
    assert_eq!(text.contains("原生命令"), cfg!(feature = "real"));
    let row = |label: &str| {
        (0..24)
            .find(|y| {
                render_row(&app, 110, 24, *y)
                    .replace(' ', "")
                    .contains(label)
            })
            .unwrap() as u16
    };
    let header = row("常用操作");
    let jump = row("作业与成绩");
    let shortcut = render_row(&app, 110, 24, jump as usize).replace(' ', "");
    assert!(shortcut.contains("als2"), "{shortcut}");
    let rect = area(110, 24);
    ui::handle_mouse(rect, &mut app, click(24, header));
    assert_eq!(app.palette.as_ref().unwrap().index, 0);
    ui::handle_mouse(rect, &mut app, click(24, jump));
    assert!(app.palette.is_none());
    assert_eq!(app.view(), View::Assignments);
}

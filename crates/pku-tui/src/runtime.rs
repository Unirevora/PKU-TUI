use std::collections::{HashMap, HashSet};
use std::io::{self, Stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, EventStream, KeyCode, KeyEventKind,
    KeyModifiers, MouseButton, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use futures_util::{FutureExt, StreamExt, stream::FusedStream};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::{App, AppAction, View};
use crate::data::DataSource;
use crate::domain::{
    LoginOutcome, TaskEvent, TaskId, TaskKind, TaskProgress, TaskRecord, TaskRequest, TaskStatus,
    ThesisItem,
};
use crate::ui;

const ANIMATION_INTERVAL: Duration = Duration::from_millis(90);
const INPUT_BATCH: usize = 64;

type LoadKey = (usize, Option<String>);

mod views;
use views::{ViewData, apply_view_data, load_view};

enum SourceRequest {
    Login(Option<String>),
    LoadView {
        view: View,
        course_id: Option<String>,
    },
    Refresh,
    SearchThesis(String),
    RunTask {
        request: TaskRequest,
        progress: UnboundedSender<TaskEvent>,
        cancel: Arc<AtomicBool>,
    },
}

enum UiEvent {
    Login(Result<LoginOutcome, String>),
    Refresh(Result<(), String>),
    SearchThesis {
        keyword: String,
        result: Result<Vec<ThesisItem>, String>,
    },
    ViewLoaded {
        key: LoadKey,
        data: Result<Box<ViewData>, String>,
    },
}

struct ActiveTask {
    cancel: Arc<AtomicBool>,
    receiver: UnboundedReceiver<TaskEvent>,
}

pub async fn run<D: DataSource + Clone + 'static>(
    mut app: App<D>,
    source: D,
    initial_otp: Option<String>,
) -> Result<()> {
    let mut terminal = setup_terminal()?;
    let outcome = event_loop(&mut terminal, &mut app, source, initial_otp).await;
    outcome.and(restore_terminal())
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode().context("enable raw mode")?;
    let result = (|| {
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;
        terminal.hide_cursor()?;
        Ok(terminal)
    })();
    if result.is_err() {
        let _ = restore_terminal();
    }
    result
}

fn restore_terminal() -> Result<()> {
    // On Windows disabling mouse capture restores the mode saved AFTER entering
    // raw mode. Disable raw mode last, even if one of the other steps failed.
    let mut stdout = io::stdout();
    let mouse = execute!(stdout, DisableMouseCapture);
    let screen = execute!(stdout, LeaveAlternateScreen);
    let cursor = execute!(stdout, crossterm::cursor::Show);
    let cooked = disable_raw_mode();
    mouse
        .and(screen)
        .and(cursor)
        .and(cooked)
        .context("restore terminal")
}

/// Re-enter this same binary in CLI mode. No shell, alias, PATH lookup or second
/// installation. The command has its own stdin, progress logger and cache override.
#[cfg(feature = "real")]
fn run_command<D: DataSource>(args: &[String], app: &App<D>) -> Result<bool> {
    use std::io::Write as _;
    anyhow::ensure!(!app.demo, "演示模式禁止执行外部操作");
    let mut command = std::process::Command::new(std::env::current_exe()?);
    if !app.settings.config_path.is_empty() {
        command.env("PKU3B_CONFIG", &app.settings.config_path);
    }
    command.env("PKU3B_CACHE_DIR", crate::campus::utils::cache_dir());
    crate::cli::forward_args(&mut command, args);
    let status = command.status()?;
    print!("\n按 Enter 返回 PKU-TUI…");
    io::stdout().flush()?;
    // Read key events using the same interface as the UI. A cooked read_line
    // can wait forever after another console client changed the input mode.
    enable_raw_mode()?;
    let key = loop {
        match crossterm::event::read() {
            Ok(Event::Key(key))
                if key.kind == KeyEventKind::Press
                    && matches!(key.code, KeyCode::Enter | KeyCode::Esc) =>
            {
                break Ok(());
            }
            Ok(_) => {}
            Err(err) => break Err(err),
        }
    };
    disable_raw_mode()?;
    key?;
    Ok(status.success())
}

async fn source_worker<D: DataSource + Clone + 'static>(
    mut source: D,
    mut requests: UnboundedReceiver<SourceRequest>,
    ui: UnboundedSender<UiEvent>,
) {
    // Aggregation can take longer than a single tab load. Keep other tabs responsive.
    let mut feeds: HashMap<usize, futures_util::future::AbortHandle> = HashMap::new();
    while let Some(request) = requests.next().await {
        match request {
            SourceRequest::Login(otp) => {
                let result = source.login(otp).await.map_err(|err| format!("{err:#}"));
                for (_, feed) in feeds.drain() {
                    feed.abort();
                }
                let _ = ui.unbounded_send(UiEvent::Login(result));
            }
            SourceRequest::LoadView { view, course_id } if view.supports_all_courses() => {
                let source = source.clone();
                let ui = ui.clone();
                let (abort, registration) = futures_util::future::AbortHandle::new_pair();
                if let Some(old) = feeds.insert(view.index(), abort) {
                    old.abort();
                }
                compio::runtime::spawn(async move {
                    if let Ok(result) = futures_util::future::Abortable::new(
                        load_view(&source, view, None),
                        registration,
                    )
                    .await
                    {
                        let data = result.map(Box::new).map_err(|err| format!("{err:#}"));
                        let _ = ui.unbounded_send(UiEvent::ViewLoaded {
                            key: (view.index(), course_id),
                            data,
                        });
                    }
                })
                .detach();
            }
            SourceRequest::LoadView { view, course_id } => {
                let key = (view.index(), course_id.clone());
                let data = load_view(&source, view, course_id)
                    .await
                    .map(Box::new)
                    .map_err(|err| format!("{err:#}"));
                let _ = ui.unbounded_send(UiEvent::ViewLoaded { key, data });
            }
            SourceRequest::Refresh => {
                let result = source.refresh().await.map_err(|err| format!("{err:#}"));
                if result.is_ok() {
                    for (_, feed) in feeds.drain() {
                        feed.abort();
                    }
                }
                let _ = ui.unbounded_send(UiEvent::Refresh(result));
            }
            SourceRequest::SearchThesis(keyword) => {
                let result = source
                    .thesis_search(&keyword)
                    .await
                    .map_err(|err| format!("{err:#}"));
                let _ = ui.unbounded_send(UiEvent::SearchThesis { keyword, result });
            }
            SourceRequest::RunTask {
                request,
                progress,
                cancel,
            } => {
                let task_source = source.clone();
                compio::runtime::spawn(async move {
                    let mut task_source = task_source;
                    let _ = task_source.run_task(request, progress, cancel).await;
                })
                .detach();
            }
        }
    }
}

// Fixtures exercise exactly the same loading and mapping as the event loop.
#[cfg(test)]
impl<D: DataSource> App<D> {
    pub async fn load_all(&mut self, source: &D) -> Result<()> {
        for view in View::ALL {
            let id = current_course_id(self, view);
            let data = load_view(source, view, id.clone()).await?;
            apply_view_data(self, id, data);
            if view == View::TaGrading
                && let Some(course) = self.ta_scope.clone()
            {
                let data = load_view(source, view, Some(course.clone())).await?;
                apply_view_data(self, Some(course), data);
            }
            self.set_view_loaded(view, true);
        }
        Ok(())
    }
}

fn request_load_view<D: DataSource>(
    app: &mut App<D>,
    request_tx: &UnboundedSender<SourceRequest>,
    pending: &mut HashSet<LoadKey>,
    view: View,
    course_id: Option<String>,
    force: bool,
) {
    if matches!(view, View::Tasks | View::Help) {
        return;
    }
    if view.is_course_scoped() && course_id.is_none() {
        app.set_view_loading(view, false);
        app.set_view_error(view, Some("请先选择课程".into()));
        return;
    }
    let key = (view.index(), course_id.clone());
    if !force && app.is_view_loaded(view) {
        return;
    }
    app.set_view_loading(view, true);
    if !pending.insert(key) {
        return;
    }
    let _ = request_tx.unbounded_send(SourceRequest::LoadView { view, course_id });
}

fn current_course_id<D: DataSource>(app: &App<D>, view: View) -> Option<String> {
    if view == View::TaGrading {
        app.ta_scope.clone().filter(|_| app.ta_ready)
    } else if view.is_course_scoped() {
        app.selected_course().map(|course| course.id.clone())
    } else {
        None
    }
}

fn reload_views<D: DataSource>(
    app: &mut App<D>,
    request_tx: &UnboundedSender<SourceRequest>,
    pending: &mut HashSet<LoadKey>,
) {
    pending.retain(|(index, _)| !View::from_index(*index).is_some_and(View::supports_all_courses));
    app.invalidate_views();
    if !matches!(app.view(), View::Courses | View::Tasks | View::Help) {
        app.set_view_loading(app.view(), true);
    }
    request_load_view(app, request_tx, pending, View::Courses, None, true);
}

fn handle_ui_event<D: DataSource + Clone + 'static>(
    app: &mut App<D>,
    event: UiEvent,
    request_tx: &UnboundedSender<SourceRequest>,
    pending: &mut HashSet<LoadKey>,
    login_pending: &mut bool,
) {
    match event {
        UiEvent::Login(result) => {
            *login_pending = false;
            match result {
                Ok(outcome) => {
                    app.set_login_outcome(outcome.clone());
                    if matches!(outcome, LoginOutcome::Success) {
                        reload_views(app, request_tx, pending);
                    }
                }
                Err(message) => app.set_login_outcome(LoginOutcome::Failed(message)),
            }
        }
        UiEvent::Refresh(result) => match result {
            Ok(()) => {
                reload_views(app, request_tx, pending);
                app.push_status("刷新完成");
            }
            Err(message) => {
                let view = app.view();
                app.set_view_loading(view, false);
                app.set_view_error(view, Some(message));
                if !*login_pending {
                    *login_pending = true;
                    let _ = request_tx.unbounded_send(SourceRequest::Login(None));
                }
            }
        },
        UiEvent::SearchThesis { keyword, result } => match result {
            Ok(items) => {
                app.set_view_loading(View::Thesis, false);
                app.set_view_loaded(View::Thesis, true);
                app.set_thesis_results(items);
                app.set_thesis_query(keyword);
                app.push_status("论文检索完成");
            }
            Err(message) => {
                app.set_view_loading(View::Thesis, false);
                app.set_view_error(View::Thesis, Some(message));
            }
        },
        UiEvent::ViewLoaded { key, data } => {
            pending.remove(&key);
            let view = View::from_index(key.0).unwrap_or(View::Courses);
            // A late response (including a failure) must never replace a different course.
            if view.has_course_picker() && current_course_id(app, view) != key.1 {
                return;
            }
            match data {
                Ok(data) => {
                    app.set_view_loaded(view, true);
                    app.set_view_loading(view, false);
                    app.set_view_error(view, None);
                    let got_ta_courses = matches!(*data, ViewData::TaCourses(_));
                    apply_view_data(app, key.1, *data);
                    if got_ta_courses && let Some(id) = app.ta_scope.clone() {
                        app.set_view_loaded(view, false);
                        request_load_view(app, request_tx, pending, view, Some(id), false);
                    }
                    if view == View::Courses {
                        // Prioritize the open tab over filesystem probes on startup.
                        let current = app.view();
                        let course_id = current_course_id(app, current);
                        request_load_view(app, request_tx, pending, current, course_id, false);
                        request_load_view(app, request_tx, pending, View::Settings, None, false);
                    }
                }
                Err(message) => {
                    if view == View::Courses
                        && (app.view().is_course_scoped() || app.view().supports_all_courses())
                    {
                        app.set_view_error(app.view(), Some(message.clone()));
                    }
                    app.set_view_error(view, Some(message));
                }
            }
        }
    }
}

fn task_conflict(running: &TaskRequest, next: &TaskRequest) -> bool {
    use TaskKind::*;
    match (&running.kind, &next.kind) {
        (ClearCache, ClearCache | DownloadReplay) | (DownloadReplay, ClearCache) => true,
        (SettingsSet | SettingsInit, SettingsSet | SettingsInit)
        | (SelectCourse | AutoEnroll, SelectCourse | AutoEnroll) => true,
        (DownloadReplay, DownloadReplay) => running.target_id == next.target_id,
        (SubmitAssignment, SubmitAssignment)
        | (DownloadContent(_), DownloadContent(_))
        | (DownloadAttachment, DownloadAttachment)
        | (TaUploadGrades, TaUploadGrades)
        | (TaDownloadGrades, TaDownloadGrades)
        | (DownloadSubmission, DownloadSubmission) => {
            running.course_id == next.course_id && running.target_id == next.target_id
        }
        _ => false,
    }
}

fn dispatch_action<D: DataSource + Clone + 'static>(
    app: &mut App<D>,
    action: AppAction,
    request_tx: &UnboundedSender<SourceRequest>,
    pending: &mut HashSet<LoadKey>,
    login_pending: &mut bool,
    active: &mut HashMap<TaskId, ActiveTask>,
) -> bool {
    match action {
        AppAction::None => false,
        AppAction::Quit => {
            app.quit();
            true
        }
        AppAction::Refresh => {
            let view = app.view();
            app.set_view_loading(view, true);
            let _ = request_tx.unbounded_send(SourceRequest::Refresh);
            false
        }
        AppAction::LoadCourse(course_id) => {
            let view = app.view();
            request_load_view(app, request_tx, pending, view, Some(course_id), true);
            false
        }
        #[cfg(feature = "real")]
        AppAction::RunCommand(_) => unreachable!("terminal commands handled by the event loop"),
        AppAction::LoadView(_) => unreachable!("view changes are coalesced per input batch"),
        AppAction::SearchThesis(keyword) => {
            app.set_view_loading(View::Thesis, true);
            let _ = request_tx.unbounded_send(SourceRequest::SearchThesis(keyword));
            false
        }
        AppAction::SubmitOtp(code) => {
            if *login_pending {
                app.push_status("登录进行中，请稍候");
            } else {
                *login_pending = true;
                app.set_loading(true);
                app.set_loading_message("登录…");
                let _ = request_tx.unbounded_send(SourceRequest::Login(Some(code)));
            }
            false
        }
        AppAction::RetryLogin => {
            if *login_pending {
                app.push_status("登录进行中，请稍候");
            } else {
                *login_pending = true;
                app.set_loading(true);
                app.set_loading_message("重试登录…");
                let _ = request_tx.unbounded_send(SourceRequest::Login(None));
            }
            false
        }
        AppAction::RunTask(request) => {
            if active
                .keys()
                .filter_map(|id| app.task_request(id))
                .any(|running| task_conflict(running, &request))
            {
                app.push_status("有冲突的任务正在运行，请稍后再试");
                return false;
            }
            if active.contains_key(&request.id) {
                app.push_status("任务已在运行");
                return false;
            }
            if request.kind == TaskKind::SettingsInit {
                app.set_loading_message("初始化配置…");
            }
            let (sender, receiver) = mpsc::unbounded();
            let cancel = Arc::new(AtomicBool::new(false));
            app.upsert_task(TaskRecord {
                request: request.clone(),
                progress: TaskProgress {
                    transfer: None,
                    id: request.id.clone(),
                    status: TaskStatus::Pending,
                    completed: 0,
                    total: None,
                    message: Some(request.title.clone()),
                },
                logs: Vec::new(),
            });
            active.insert(
                request.id.clone(),
                ActiveTask {
                    cancel: cancel.clone(),
                    receiver,
                },
            );
            let _ = request_tx.unbounded_send(SourceRequest::RunTask {
                request,
                progress: sender,
                cancel,
            });
            false
        }
        AppAction::StopTask(id) => {
            if let Some(task) = active.get(&id) {
                task.cancel.store(true, Ordering::Relaxed);
                app.push_status(format!("正在停止任务 {id}"));
            }
            false
        }
    }
}

fn prepare_startup<D: DataSource>(app: &mut App<D>, config_missing: bool) -> bool {
    if config_missing {
        app.open_config_init();
        app.set_loading(false);
        app.set_loading_message("请初始化配置");
        false
    } else {
        app.set_loading(true);
        app.set_loading_message("登录…");
        true
    }
}

async fn event_loop<D: DataSource + Clone + 'static>(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    app: &mut App<D>,
    source: D,
    initial_otp: Option<String>,
) -> Result<()> {
    let (ui_tx, mut ui_rx) = mpsc::unbounded();
    let (request_tx, request_rx) = mpsc::unbounded();
    let mut initial_otp = initial_otp;
    let mut login_pending = prepare_startup(app, source.config_missing());
    let mut awaiting_initial_config = !login_pending;
    compio::runtime::spawn(source_worker(source, request_rx, ui_tx)).detach();

    let mut pending: HashSet<LoadKey> = HashSet::new();
    let mut active: HashMap<TaskId, ActiveTask> = HashMap::new();
    let mut last_view = app.view();
    let mut last_course = current_course_id(app, last_view);

    // ready_chunks drains queued input using the executor's real waker. Polling
    // EventStream with a no-op waker can silently lose the next keypress.
    let mut input = EventStream::new().ready_chunks(INPUT_BATCH).fuse();
    let mut tick_at = Instant::now() + ANIMATION_INTERVAL;
    let mut last_minute = chrono::Utc::now().timestamp().div_euclid(60);
    terminal.draw(|frame| ui::draw(frame, app))?;
    if login_pending {
        let _ = request_tx.unbounded_send(SourceRequest::Login(initial_otp.take()));
    }

    loop {
        // Time-sensitive pages only wake at minute boundaries when idle.
        // Never poll crossterm synchronously alongside EventStream.
        let animate = login_pending || !active.is_empty() || app.is_view_loading(app.view());
        let clock_visible = matches!(
            app.view(),
            View::CourseTable | View::Assignments | View::Announcements
        );
        let timer = async move {
            if animate {
                compio::time::sleep(tick_at.saturating_duration_since(Instant::now())).await;
            } else if clock_visible {
                let millis = chrono::Utc::now().timestamp_millis().rem_euclid(60_000);
                compio::time::sleep(std::time::Duration::from_millis((60_000 - millis) as u64))
                    .await;
            } else {
                std::future::pending::<()>().await;
            }
        }
        .fuse();
        futures_util::pin_mut!(timer);
        let mut events = Vec::new();
        let mut first_reply = None;
        futures_util::select! {
            batch = input.next() => events = batch.context("terminal input closed")?,
            reply = ui_rx.next() => first_reply = Some(reply.context("source worker stopped")?),
            _ = timer => {}
        }
        let area = terminal.get_frame().area();
        let mut dirty = false;
        // Combine paste, key repeat and resize bursts into one frame.
        let mut load_requested = false;
        for event in events {
            let action = match event? {
                Event::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('c' | 'C'))
                    {
                        let selected = app.text_pane.borrow().selection();
                        if let Some(text) = selected {
                            ui::text::copy(app, text);
                            AppAction::None
                        } else {
                            AppAction::Quit
                        }
                    } else {
                        app.handle_key(key)
                    }
                }
                Event::Mouse(mouse)
                    if matches!(
                        mouse.kind,
                        MouseEventKind::Down(MouseButton::Left)
                            | MouseEventKind::Drag(MouseButton::Left)
                            | MouseEventKind::Up(MouseButton::Left)
                            | MouseEventKind::ScrollUp
                            | MouseEventKind::ScrollDown
                    ) =>
                {
                    ui::handle_mouse(area, app, mouse)
                }
                Event::Resize(..) | Event::FocusGained => AppAction::None,
                _ => continue,
            };
            dirty = true;
            if matches!(action, AppAction::LoadView(_)) {
                load_requested = true;
                continue;
            }
            #[cfg(feature = "real")]
            if let AppAction::RunCommand(args) = action {
                if login_pending || !active.is_empty() {
                    app.push_status("请等待登录或后台任务完成后再执行命令");
                    continue;
                }
                // No pending crossterm read may consume a prompt belonging to the command.
                drop(input);
                restore_terminal()?;
                let result = run_command(&args, app);
                *terminal = setup_terminal()?;
                input = EventStream::new().ready_chunks(INPUT_BATCH).fuse();
                match result {
                    Ok(true) => {
                        app.push_status("命令已完成");
                        app.set_view_loaded(View::Settings, false);
                        request_load_view(
                            app,
                            &request_tx,
                            &mut pending,
                            View::Settings,
                            None,
                            true,
                        );
                    }
                    Ok(false) => app.push_status("命令执行失败"),
                    Err(err) => app.push_status(format!("命令执行失败，{err:#}")),
                }
                break;
            }
            if dispatch_action(
                app,
                action,
                &request_tx,
                &mut pending,
                &mut login_pending,
                &mut active,
            ) {
                break;
            }
        }
        while let Some(event) = first_reply.take().or_else(|| ui_rx.try_recv().ok()) {
            dirty = true;
            handle_ui_event(app, event, &request_tx, &mut pending, &mut login_pending);
        }

        let mut finished = Vec::new();
        let mut refresh_settings = false;
        let mut config_init_succeeded = false;
        let mut config_init_failed = false;
        for (id, task) in active.iter_mut() {
            let is_config_init = awaiting_initial_config
                && app
                    .task_request(id)
                    .is_some_and(|request| request.kind == TaskKind::SettingsInit);
            while let Ok(event) = task.receiver.try_recv() {
                dirty = true;
                let is_finished = matches!(event, TaskEvent::Finished(_));
                if is_finished
                    && app.task_request(id).is_some_and(|r| {
                        matches!(
                            r.kind,
                            TaskKind::DownloadReplay
                                | TaskKind::ClearCache
                                | TaskKind::SettingsSet
                                | TaskKind::SettingsInit
                        )
                    })
                {
                    refresh_settings = true;
                }
                if is_config_init && let TaskEvent::Finished(progress) = &event {
                    if progress.status == TaskStatus::Done {
                        config_init_succeeded = true;
                    } else {
                        config_init_failed = true;
                    }
                }
                app.push_task_event(event);
                if is_finished {
                    finished.push(id.clone());
                }
            }
            if task.receiver.is_terminated() && !finished.contains(id) {
                app.push_task_event(TaskEvent::Finished(TaskProgress {
                    transfer: None,
                    id: id.clone(),
                    status: TaskStatus::Failed,
                    completed: 0,
                    total: None,
                    message: Some("后台任务中断，未收到完成状态".into()),
                }));
                config_init_failed |= is_config_init;
                finished.push(id.clone());
                dirty = true;
            }
        }
        for id in finished {
            active.remove(&id);
        }
        if refresh_settings {
            app.set_view_loaded(View::Settings, false);
            request_load_view(app, &request_tx, &mut pending, View::Settings, None, true);
        }
        if awaiting_initial_config {
            if config_init_succeeded {
                awaiting_initial_config = false;
                if !login_pending {
                    login_pending = true;
                    app.set_loading(true);
                    app.set_loading_message("登录…");
                    let _ = request_tx.unbounded_send(SourceRequest::Login(initial_otp.take()));
                }
            } else if config_init_failed {
                app.open_config_init();
                app.push_status("配置初始化失败，请重试");
            }
        }

        let view = app.view();
        let course_id = current_course_id(app, view);
        if load_requested || view != last_view || course_id != last_course {
            last_view = view;
            last_course = course_id.clone();
            request_load_view(app, &request_tx, &mut pending, view, course_id, false);
        }

        if app.should_quit() {
            for task in active.values() {
                task.cancel.store(true, Ordering::Relaxed);
            }
            return Ok(());
        }

        app.set_loading(login_pending || !active.is_empty());
        if clock_visible {
            let minute = chrono::Utc::now().timestamp().div_euclid(60);
            dirty |= minute != last_minute;
            last_minute = minute;
        }
        if Instant::now() >= tick_at {
            tick_at = Instant::now() + ANIMATION_INTERVAL;
            if animate {
                app.handle_tick();
                dirty = true;
            }
        }
        if dirty {
            terminal.draw(|frame| ui::draw(frame, app))?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::MockDataSource;
    use crate::domain::{Course, TaCourse};

    #[compio::test]
    async fn aggregate_views_load_across_courses_and_filter_locally() {
        let source = MockDataSource::new();
        let mut app = App::<MockDataSource>::new();
        app.set_courses(source.courses().await.unwrap());
        for view in [View::Announcements, View::Assignments] {
            let data = load_view(&source, view, None).await.unwrap();
            apply_view_data(&mut app, None, data);
        }
        assert_eq!(app.visible_announcements().len(), 5);
        assert_eq!(
            app.visible_announcements().get(0).unwrap().course_id,
            "course-2"
        );
        app.select_course_index(1);
        assert_eq!(app.visible_announcements().len(), 4);
        app.set_view(View::Assignments);
        assert_eq!(app.visible_assignments().len(), 3);
        app.set_filter("操作系统");
        assert_eq!(app.visible_assignments().len(), 1);
        app.set_view(View::Announcements);
        app.select_course_index(0);
        assert_eq!(app.visible_announcements().len(), 5);
        let (items, failed) =
            crate::data::collect_courses(source.courses().await.unwrap(), |id| async move {
                anyhow::ensure!(id != "course-2", "missing course");
                Ok(id)
            })
            .await
            .unwrap();
        assert_eq!(items, ["course-1", "course-3"]);
        assert_eq!(failed, 1);
    }

    #[test]
    fn ta_load_uses_only_the_assistant_roster() {
        let mut app = App::<MockDataSource>::new();
        app.set_courses(vec![Course {
            id: "student".into(),
            title: "普通课".into(),
            teachers: None,
            term: None,
        }]);
        let view = View::TaGrading;
        app.set_view(view);
        assert_eq!(current_course_id(&app, view), None);
        let (tx, mut rx) = mpsc::unbounded();
        let mut pending = HashSet::new();
        let mut login = false;
        let data = ViewData::TaCourses(vec![TaCourse {
            id: "assistant".into(),
            title: "助教课".into(),
            role: None,
        }]);
        handle_ui_event(
            &mut app,
            UiEvent::ViewLoaded {
                key: (view.index(), None),
                data: Ok(Box::new(data)),
            },
            &tx,
            &mut pending,
            &mut login,
        );
        assert!(
            matches!(rx.try_recv(),Ok(SourceRequest::LoadView{view:View::TaGrading,course_id:Some(id)}) if id=="assistant")
        );
        assert_eq!(app.selected_course().unwrap().id, "student");
        app.invalidate_views();
        assert_eq!(current_course_id(&app, view), None);
    }

    #[test]
    fn switching_back_refetches_evicted_rows_and_ignores_old_replies() {
        let mut app = App::<MockDataSource>::new();
        app.set_courses(
            ["a", "b"]
                .map(|id| Course {
                    id: id.into(),
                    title: id.into(),
                    term: None,
                    teachers: None,
                })
                .into(),
        );
        let view = View::CourseContent;
        app.set_view(view);
        let (tx, mut rx) = mpsc::unbounded();
        let mut pending = HashSet::new();
        let mut login = false;
        let mut request = |app: &mut App<MockDataSource>, pending: &mut HashSet<LoadKey>| {
            let id = current_course_id(app, view);
            request_load_view(app, &tx, pending, view, id.clone(), false);
            request_load_view(app, &tx, pending, view, id.clone(), false);
            assert!(
                matches!(rx.try_recv(), Ok(SourceRequest::LoadView { course_id, .. }) if course_id == id)
            );
            assert!(rx.try_recv().is_err());
        };
        app.set_view_loaded(view, true);
        app.cycle_course(1);
        request(&mut app, &mut pending);
        app.cycle_course(-1);
        request(&mut app, &mut pending);
        for data in [
            Err("old".into()),
            Ok(Box::new(ViewData::Contents(Vec::new()))),
        ] {
            handle_ui_event(
                &mut app,
                UiEvent::ViewLoaded {
                    key: (view.index(), Some("b".into())),
                    data,
                },
                &tx,
                &mut pending,
                &mut login,
            );
            assert!(app.is_view_loading(view));
            assert!(app.view_error(view).is_none());
            assert!(!app.is_view_loaded(view));
        }
        handle_ui_event(
            &mut app,
            UiEvent::ViewLoaded {
                key: (view.index(), Some("a".into())),
                data: Ok(Box::new(ViewData::Contents(Vec::new()))),
            },
            &tx,
            &mut pending,
            &mut login,
        );
        assert!(app.is_view_loaded(view));
        assert!(!app.is_view_loading(view));
        assert!(pending.is_empty());
    }

    #[test]
    fn missing_config_opens_initialization_without_login() {
        let mut app = App::<MockDataSource>::new();
        let should_login = prepare_startup(&mut app, true);
        assert!(!should_login);
        assert!(app.input_open());
        assert_eq!(app.input_title(), Some("初始化配置"));
        assert!(!app.is_loading());
        assert_eq!(app.loading_message(), "请初始化配置");
    }

    #[test]
    fn existing_config_keeps_automatic_login() {
        let mut app = App::<MockDataSource>::new();
        let should_login = prepare_startup(&mut app, false);
        assert!(should_login);
        assert!(!app.input_open());
        assert!(app.is_loading());
        assert_eq!(app.loading_message(), "登录…");
    }
}

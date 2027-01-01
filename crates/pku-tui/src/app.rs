use std::collections::{HashMap, VecDeque};
use std::marker::PhantomData;

use crate::data::DataSource;
use crate::domain::{
    Announcement, Assignment, AutoEnrollStatus, Course, CourseContentItem, CourseTableEntry,
    EnrollmentCourse, LoginOutcome, Replay, SettingsState, TaCourse, TaGradeTask, TaskEvent,
    TaskId, TaskProgress, TaskRecord, TaskRequest, ThesisItem, ThesisState,
};
use crate::theme::{Theme, ThemeMode};

mod actions;
mod data;
mod input;
mod meter;
mod model;
pub(crate) mod palette;
mod selectors;
mod tasks;

pub(crate) use data::runs_in_week;
use model::VIEW_COUNT;
pub use model::{
    AppAction, SETTINGS_ROWS, SessionState, SettingsItem, SettingsRow, UiButton, View,
    course_display_title, course_teacher_label, course_term_label, settings_dropdown_options,
    settings_items, settings_row_index,
};
pub(crate) use model::{
    ConfirmDialog, InputField, InputModal, InputPurpose, OtpModal, StatusEntry, StatusLevel,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkFilter {
    All,
    Pending,
    Graded,
}

impl WorkFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Pending, Self::Graded];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Pending => "待交",
            Self::Graded => "已评分",
        }
    }
    fn includes(self, a: &Assignment) -> bool {
        match self {
            Self::All => true,
            Self::Pending => a.can_submit(),
            Self::Graded => a.grade.is_some(),
        }
    }
}

pub struct App<D: DataSource> {
    pub(crate) demo: bool,
    pub(crate) palette: Option<palette::Palette>,
    pub(crate) system_path: crate::system_path::PathSetting,
    pub(crate) view: View,
    pub(crate) view_history: Vec<View>,
    pub(crate) courses: Vec<Course>,
    pub(crate) announcements: Vec<Announcement>,
    pub(crate) assignments: Vec<Assignment>,
    pub(crate) table: Vec<CourseTableEntry>,
    pub(crate) contents: Vec<CourseContentItem>,
    pub(crate) replays: Vec<Replay>,
    pub(crate) enrollment: Vec<EnrollmentCourse>,
    pub(crate) auto_enroll: AutoEnrollStatus,
    pub(crate) ta_courses: Vec<Course>,
    pub(crate) ta_ready: bool,
    pub(crate) table_week: u8,
    pub(crate) ta_grades: Vec<TaGradeTask>,
    pub(crate) thesis: ThesisState,
    pub(crate) thesis_results: Vec<ThesisItem>,
    pub(crate) thesis_query: String,
    pub(crate) settings: SettingsState,
    pub(crate) settings_viewport: usize,
    pub(crate) settings_dropdown: Option<SettingsItem>,
    pub(crate) settings_dropdown_index: usize,
    pub(crate) tasks: Vec<TaskProgress>,
    meters: HashMap<TaskId, meter::Meter>,
    pub(crate) task_requests: HashMap<TaskId, TaskRequest>,
    pub(crate) task_logs: HashMap<TaskId, Vec<String>>,
    pub(crate) selected_task: Option<TaskId>,
    pub(crate) selections: [usize; VIEW_COUNT],
    pub(crate) list_offsets: [usize; VIEW_COUNT],
    pub(crate) list_viewports: [usize; VIEW_COUNT],
    pub(crate) list_follow: [bool; VIEW_COUNT],
    filtered_indices: [std::cell::OnceCell<Vec<usize>>; VIEW_COUNT],
    pub(crate) filters: [String; VIEW_COUNT],
    pub(crate) filter_editing: bool,
    pub(crate) filter_draft: String,
    pub(crate) selected_course: Option<Course>,
    pub(crate) show_course_term: bool,
    pub(crate) course_dropdown_open: bool,
    pub(crate) course_dropdown_index: usize,
    course_dropdown_viewport: usize,
    pub(crate) course_dropdown_offset: usize,
    pub(crate) announcements_scope: Option<String>,
    pub(crate) work_filter: WorkFilter,
    pub(crate) assignments_scope: Option<String>,
    pub(crate) contents_scope: Option<String>,
    pub(crate) replays_scope: Option<String>,
    pub(crate) ta_scope: Option<String>,
    pub(crate) text_pane: std::cell::RefCell<crate::ui::text::TextPane>,
    pub(crate) attachment_cursor: Option<usize>,
    pub(crate) detail_open: bool,
    pub(crate) detail_scroll: u16,
    pub(crate) detail_page: u16,
    pub(crate) detail_max_scroll: u16,
    pub(crate) view_loading: [bool; VIEW_COUNT],
    pub(crate) view_errors: [Option<String>; VIEW_COUNT],
    pub(crate) view_loaded: [bool; VIEW_COUNT],
    pub(crate) otp: OtpModal,
    pub(crate) login_error: Option<String>,
    pub(crate) confirm: Option<ConfirmDialog>,
    pub(crate) input: Option<InputModal>,
    pub(crate) loading: bool,
    pub(crate) loading_message: String,
    pub(crate) status_log: VecDeque<StatusEntry>,
    pub(crate) session: SessionState,
    pub(crate) quit: bool,
    pub(crate) tick: usize,
    pub(crate) task_seq: u64,
    pub(crate) theme_mode: ThemeMode,
    pub(crate) _source: PhantomData<fn() -> D>,
}

impl<D: DataSource> Default for App<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: DataSource> App<D> {
    pub fn new() -> Self {
        Self {
            demo: false,
            palette: None,
            system_path: crate::system_path::PathSetting::read(),
            view: View::Announcements,
            view_history: Vec::new(),
            courses: Vec::new(),
            announcements: Vec::new(),
            assignments: Vec::new(),
            table: Vec::new(),
            contents: Vec::new(),
            replays: Vec::new(),
            enrollment: Vec::new(),
            auto_enroll: AutoEnrollStatus::default(),
            ta_courses: Vec::new(),
            ta_ready: false,
            table_week: 0,
            ta_grades: Vec::new(),
            thesis: ThesisState::default(),
            thesis_results: Vec::new(),
            thesis_query: String::new(),
            settings: SettingsState::default(),
            settings_viewport: 8,
            settings_dropdown: None,
            settings_dropdown_index: 0,
            tasks: Vec::new(),
            meters: HashMap::new(),
            task_requests: HashMap::new(),
            task_logs: HashMap::new(),
            selected_task: None,
            selections: [0; VIEW_COUNT],
            list_offsets: [0; VIEW_COUNT],
            list_viewports: [10; VIEW_COUNT],
            list_follow: [true; VIEW_COUNT],
            filtered_indices: std::array::from_fn(|_| std::cell::OnceCell::new()),
            filters: std::array::from_fn(|_| String::new()),
            filter_editing: false,
            filter_draft: String::new(),
            selected_course: None,
            show_course_term: false,
            course_dropdown_open: false,
            course_dropdown_index: 0,
            course_dropdown_viewport: 8,
            course_dropdown_offset: 0,
            announcements_scope: None,
            assignments_scope: None,
            work_filter: WorkFilter::All,
            contents_scope: None,
            replays_scope: None,
            ta_scope: None,
            text_pane: Default::default(),
            attachment_cursor: None,
            detail_open: false,
            detail_scroll: 0,
            detail_page: 1,
            detail_max_scroll: 0,
            view_loading: [false; VIEW_COUNT],
            view_errors: std::array::from_fn(|_| None),
            view_loaded: [false; VIEW_COUNT],
            otp: OtpModal::default(),
            login_error: None,
            confirm: None,
            input: None,
            loading: false,
            loading_message: "就绪".into(),
            status_log: VecDeque::new(),
            session: SessionState::Unknown,
            quit: false,
            tick: 0,
            task_seq: 0,
            theme_mode: ThemeMode::Dark,
            _source: PhantomData,
        }
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn selected_index(&self) -> usize {
        self.selections[self.view.index()]
    }

    pub fn list_offset(&self, view: View) -> usize {
        self.list_offsets[view.index()]
    }

    pub fn set_list_offset(&mut self, view: View, offset: usize) {
        let viewport = self.list_viewports[view.index()].max(1);
        let max_offset = self.visible_len(view).saturating_sub(viewport);
        self.list_offsets[view.index()] = offset.min(max_offset);
    }

    pub fn list_viewport(&self, view: View) -> usize {
        self.list_viewports[view.index()]
    }

    pub fn set_list_viewport(&mut self, view: View, visible_count: usize) {
        self.list_viewports[view.index()] = visible_count.max(1);
    }

    pub fn adjust_list_offset(&mut self, view: View, selected: usize, visible_count: usize) {
        let visible_count = visible_count.max(1);
        self.list_viewports[view.index()] = visible_count;
        let mut offset = self.list_offsets[view.index()];
        if selected < offset {
            offset = selected;
        } else if selected >= offset + visible_count {
            offset = selected - visible_count + 1;
        }
        let max_offset = self.visible_len(view).saturating_sub(visible_count);
        self.list_offsets[view.index()] = offset.min(max_offset);
    }

    pub fn follow_list_selection(&mut self, view: View) {
        if !self.list_follow[view.index()] {
            return;
        }
        let selected = self.selections[view.index()];
        let viewport = self.list_viewports[view.index()];
        self.adjust_list_offset(view, selected, viewport);
        self.list_follow[view.index()] = false;
    }

    pub fn is_view_loading(&self, view: View) -> bool {
        self.view_loading[view.index()]
    }

    pub fn view_error(&self, view: View) -> Option<&str> {
        self.view_errors[view.index()].as_deref()
    }

    pub fn invalidate_views(&mut self) {
        self.close_course_dropdown();
        self.ta_grades.clear();
        self.rows_changed(View::TaGrading);
        self.ta_ready = false;
        self.view_loaded.fill(false);
        self.view_loading.fill(false);
        self.view_errors.fill(None);
    }

    pub fn is_view_loaded(&self, view: View) -> bool {
        self.view_loaded[view.index()]
    }

    pub fn set_view_loading(&mut self, view: View, loading: bool) {
        self.view_loading[view.index()] = loading;
        if loading {
            self.view_errors[view.index()] = None;
        }
    }

    pub fn set_view_error(&mut self, view: View, error: Option<String>) {
        if error.is_some() {
            if self.view == view {
                self.attachment_cursor = None;
            }
            self.view_loaded[view.index()] = false;
        }
        self.view_errors[view.index()] = error;
        self.view_loading[view.index()] = false;
    }

    pub fn set_view_loaded(&mut self, view: View, loaded: bool) {
        self.view_loaded[view.index()] = loaded;
        if loaded {
            self.view_errors[view.index()] = None;
            self.view_loading[view.index()] = false;
        }
    }

    pub fn set_detail_max_scroll(&mut self, max: u16) {
        self.detail_max_scroll = max;
        self.detail_scroll = self.detail_scroll.min(max);
    }

    pub fn selected_course(&self) -> Option<&Course> {
        self.selected_course.as_ref()
    }

    pub fn show_course_term(&self) -> bool {
        self.show_course_term
    }

    pub fn load_preferences(&mut self) {
        let prefs = crate::preferences::Preferences::load();
        self.show_course_term = prefs.show_course_term;
        self.theme_mode = prefs.theme;
    }

    fn save_preferences(&mut self) {
        if self.demo || cfg!(test) {
            return;
        }
        let prefs = crate::preferences::Preferences {
            show_course_term: self.show_course_term,
            theme: self.theme_mode,
        };
        if let Err(err) = prefs.save() {
            self.push_status_level(format!("未保存界面偏好，{err}"), StatusLevel::Warning);
        }
    }

    fn refresh_course_labels(&mut self) {
        for view in [View::Announcements, View::Assignments, View::Courses] {
            self.rows_changed(view);
        }
    }

    pub fn toggle_course_term(&mut self) {
        self.show_course_term = !self.show_course_term;
        self.refresh_course_labels();
        self.push_status(if self.show_course_term {
            "课程学期显示：开启"
        } else {
            "课程学期显示：关闭"
        });
        self.save_preferences();
    }

    pub fn filter(&self) -> &str {
        &self.filters[self.view.index()]
    }

    pub fn is_filter_editing(&self) -> bool {
        self.filter_editing
    }

    pub fn detail_open(&self) -> bool {
        self.detail_open
    }

    pub fn detail_scroll(&self) -> u16 {
        self.detail_scroll
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn loading_message(&self) -> &str {
        &self.loading_message
    }

    pub fn session(&self) -> SessionState {
        self.session
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    pub fn otp_modal_open(&self) -> bool {
        self.otp.open
    }

    pub fn otp_input(&self) -> &str {
        &self.otp.input
    }

    pub fn otp_error(&self) -> Option<&str> {
        self.otp.error.as_deref()
    }

    pub fn login_error_open(&self) -> bool {
        self.login_error.is_some()
    }

    pub fn login_error_message(&self) -> Option<&str> {
        self.login_error.as_deref()
    }

    pub fn confirm_open(&self) -> bool {
        self.confirm.is_some()
    }

    pub fn confirm_title(&self) -> Option<&str> {
        self.confirm.as_ref().map(|dialog| dialog.title.as_str())
    }

    pub fn confirm_message(&self) -> Option<&str> {
        self.confirm.as_ref().map(|dialog| dialog.message.as_str())
    }

    pub fn input_open(&self) -> bool {
        self.input.is_some()
    }

    pub fn input_title(&self) -> Option<&str> {
        self.input.as_ref().map(|modal| modal.title.as_str())
    }

    pub fn input_hint(&self) -> Option<&str> {
        self.input.as_ref().map(|modal| modal.hint.as_str())
    }

    pub fn input_fields(&self) -> Option<&[InputField]> {
        self.input.as_ref().map(|modal| modal.fields.as_slice())
    }

    pub fn input_active(&self) -> usize {
        self.input.as_ref().map(|modal| modal.active).unwrap_or(0)
    }

    pub fn set_input_active(&mut self, index: usize) {
        if let Some(modal) = &mut self.input
            && !modal.fields.is_empty()
        {
            modal.active = index.min(modal.fields.len() - 1);
        }
    }

    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_mode
    }

    pub fn theme(&self) -> Theme {
        Theme::for_mode(self.theme_mode)
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = mode;
    }

    pub fn toggle_theme(&mut self) {
        self.set_theme_mode(self.theme_mode.toggled());
        self.push_status(format!("主题：{}", self.theme_mode.label()));
        self.save_preferences();
    }

    pub fn tasks(&self) -> &[TaskProgress] {
        &self.tasks
    }

    pub fn task_request(&self, id: &str) -> Option<&TaskRequest> {
        self.task_requests.get(id)
    }

    pub fn task_logs(&self, id: &str) -> Option<&Vec<String>> {
        self.task_logs.get(id)
    }

    pub fn selected_task(&self) -> Option<&TaskId> {
        self.selected_task.as_ref()
    }

    pub fn auto_enroll(&self) -> &AutoEnrollStatus {
        &self.auto_enroll
    }

    pub fn settings(&self) -> &SettingsState {
        &self.settings
    }

    pub fn thesis(&self) -> &ThesisState {
        &self.thesis
    }

    #[cfg(test)]
    pub fn thesis_results(&self) -> &[ThesisItem] {
        &self.thesis_results
    }

    pub fn thesis_query(&self) -> &str {
        &self.thesis_query
    }

    pub fn set_thesis_results(&mut self, items: Vec<ThesisItem>) {
        self.thesis_results = items;
        self.rows_changed(View::Thesis);
    }

    pub fn set_thesis_query(&mut self, query: impl Into<String>) {
        self.thesis_query = query.into();
    }

    pub fn status(&self) -> Option<&StatusEntry> {
        self.status_log.back()
    }

    pub fn status_log(&self) -> &VecDeque<StatusEntry> {
        &self.status_log
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }

    pub fn handle_tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    #[cfg(test)]
    pub fn set_view(&mut self, view: View) {
        self.navigate(view);
    }

    pub fn navigate(&mut self, view: View) -> AppAction {
        if view == self.view {
            return AppAction::None;
        }
        self.filter_editing = false;
        self.filter_draft.clear();
        if self.view == View::Courses {
            self.commit_course_selection();
        }
        self.close_course_dropdown();
        self.view_history.push(self.view);
        if self.view_history.len() > 32 {
            self.view_history.remove(0);
        }
        self.view = view;
        self.attachment_cursor = None;
        if view == View::Settings {
            self.system_path = crate::system_path::PathSetting::read();
        }
        self.detail_open = false;
        self.detail_scroll = 0;
        if view == View::Settings {
            self.follow_settings_selection();
        }
        self.clamp_selection(view);
        self.list_follow[view.index()] = true;
        AppAction::LoadView(view)
    }

    pub fn select_index(&mut self, index: usize) {
        let len = self.visible_len(self.view);
        if len == 0 {
            return;
        }
        self.selections[self.view.index()] = index.min(len - 1);
        self.follow_selection_change();
    }

    pub fn select_next(&mut self) {
        self.step_selection(1);
    }

    pub fn select_prev(&mut self) {
        self.step_selection(-1);
    }

    fn step_selection(&mut self, delta: isize) {
        let len = self.visible_len(self.view);
        if len == 0 {
            return;
        }
        let index = self.selections[self.view.index()] as isize;
        self.selections[self.view.index()] = (index + delta).rem_euclid(len as isize) as usize;
        self.follow_selection_change();
    }

    fn follow_selection_change(&mut self) {
        self.attachment_cursor = None;
        if self.view == View::Settings {
            self.follow_settings_selection();
            return;
        }
        self.detail_scroll = 0;
        self.list_follow[self.view.index()] = true;
        let viewport = self.list_viewports[self.view.index()];
        let selected = self.selections[self.view.index()];
        self.adjust_list_offset(self.view, selected, viewport);
    }

    pub fn scroll_list(&mut self, delta: i32) {
        let view = self.view;
        let viewport = self.list_viewports[view.index()].max(1);
        let max_offset = self.visible_len(view).saturating_sub(viewport) as i32;
        self.list_follow[view.index()] = false;
        let offset = self.list_offsets[view.index()] as i32 + delta;
        self.list_offsets[view.index()] = offset.clamp(0, max_offset) as usize;
    }

    pub fn scroll_detail(&mut self, delta: i32) {
        let next = self.detail_scroll as i32 + delta;
        self.detail_scroll = next.clamp(0, self.detail_max_scroll as i32) as u16;
    }

    pub fn open_detail(&mut self) {
        if self.view == View::Announcements && self.visible_announcements().is_empty() {
            return;
        }
        if self.view == View::Courses {
            self.commit_course_selection();
        }
        if self.view != View::Help {
            self.detail_open = true;
            self.detail_scroll = 0;
        }
    }

    pub fn set_courses(&mut self, courses: Vec<Course>) {
        let previous_id = self
            .selected_course
            .as_ref()
            .map(|course| course.id.clone());
        self.courses = courses;
        if let Some(previous_id) = previous_id {
            if let Some(course) = self
                .courses
                .iter()
                .find(|course| course.id == previous_id)
                .cloned()
            {
                self.selected_course = Some(course);
            } else {
                self.selected_course = None;
                self.clear_course_data();
            }
        }
        if self.selected_course.is_none() && !self.courses.is_empty() {
            self.selected_course = Some(self.courses[0].clone());
        }
        for scope in [&mut self.announcements_scope, &mut self.assignments_scope] {
            if scope
                .as_ref()
                .is_some_and(|id| !self.courses.iter().any(|c| &c.id == id))
            {
                *scope = None;
            }
        }
        self.rows_changed(View::Announcements);
        self.rows_changed(View::Assignments);
        self.rows_changed(View::Courses);
    }

    pub fn set_announcements(&mut self, mut items: Vec<Announcement>) {
        items.sort_by_cached_key(|item| std::cmp::Reverse(time_key(item.time.as_deref())));
        self.announcements = items;
        self.rows_changed(View::Announcements);
    }

    pub(crate) fn set_work_filter(&mut self, scope: WorkFilter) {
        self.work_filter = scope;
        self.detail_open = false;
        self.set_filter(self.filter().to_owned());
    }

    pub(crate) fn work_counts(&self) -> [usize; 3] {
        let mut counts = [0; 3];
        for item in &self.assignments {
            if self
                .assignments_scope
                .as_ref()
                .is_none_or(|id| id == &item.course_id)
            {
                for (i, filter) in WorkFilter::ALL.into_iter().enumerate() {
                    counts[i] += usize::from(filter.includes(item));
                }
            }
        }
        counts
    }

    pub fn set_assignments(&mut self, items: Vec<Assignment>) {
        let selection = self
            .visible_assignments()
            .get(self.selections[View::Assignments.index()])
            .map(|a| (a.course_id.clone(), a.id.clone()));
        self.replace_assignments(items, selection);
    }

    fn replace_assignments(
        &mut self,
        mut items: Vec<Assignment>,
        selection: Option<(String, String)>,
    ) {
        items.sort_by_cached_key(|item| {
            (
                !item.can_submit(),
                item.grade_only(),
                time_key(item.deadline.as_deref()).unwrap_or(chrono::NaiveDateTime::MAX),
            )
        });
        self.assignments = items;
        self.rows_changed(View::Assignments);
        if let Some((course, id)) = selection {
            let idx = self
                .visible_assignments()
                .iter()
                .position(|a| a.id == id && a.course_id == course);
            if let Some(i) = idx {
                self.selections[View::Assignments.index()] = i;
                self.adjust_list_offset(
                    View::Assignments,
                    i,
                    self.list_viewport(View::Assignments),
                );
            }
        }
    }

    pub fn set_course_table(&mut self, mut table: Vec<CourseTableEntry>) {
        table.sort_by_key(|entry| (entry.day, entry.start, entry.end));
        self.table = table;
        self.rows_changed(View::CourseTable);
    }

    pub fn set_contents_for(
        &mut self,
        course_id: Option<String>,
        contents: Vec<CourseContentItem>,
    ) {
        self.contents = contents;
        self.contents_scope = course_id;
        self.rows_changed(View::CourseContent);
    }

    #[cfg(test)]
    pub fn set_replays(&mut self, replays: Vec<Replay>) {
        let scope = self
            .selected_course
            .as_ref()
            .map(|course| course.id.clone());
        self.set_replays_for(scope, replays);
    }

    pub fn set_replays_for(&mut self, course_id: Option<String>, replays: Vec<Replay>) {
        self.replays = replays;
        self.replays_scope = course_id;
        self.rows_changed(View::Downloads);
    }

    pub fn set_enrollment(&mut self, enrollment: Vec<EnrollmentCourse>) {
        self.enrollment = enrollment;
        self.rows_changed(View::Enrollment);
    }

    pub fn set_auto_enroll(&mut self, status: AutoEnrollStatus) {
        if !self.auto_enroll.running {
            self.auto_enroll = status;
        }
    }

    pub fn set_ta_courses(&mut self, courses: Vec<TaCourse>) {
        self.ta_courses = courses
            .into_iter()
            .map(|c| Course {
                id: c.id,
                title: c.title,
                term: None,
                teachers: None,
            })
            .collect();
        self.ta_ready = true;
        if !self
            .ta_courses
            .iter()
            .any(|c| Some(&c.id) == self.ta_scope.as_ref())
        {
            self.ta_scope = self.ta_courses.first().map(|c| c.id.clone());
        }
        self.ta_grades.clear();
        self.rows_changed(View::TaGrading);
    }

    pub fn set_ta_grades_for(&mut self, course_id: Option<String>, grades: Vec<TaGradeTask>) {
        self.ta_grades = grades;
        self.ta_scope = course_id;
        self.rows_changed(View::TaGrading);
    }

    pub fn set_thesis(&mut self, thesis: ThesisState) {
        self.thesis = thesis;
    }

    pub fn set_settings(&mut self, settings: SettingsState) {
        self.settings = settings;
    }

    #[cfg(test)]
    pub fn set_tasks(&mut self, records: Vec<TaskRecord>) {
        self.tasks.clear();
        self.meters.clear();
        self.task_requests.clear();
        self.task_logs.clear();
        for record in records {
            self.task_requests
                .insert(record.request.id.clone(), record.request);
            self.task_logs
                .insert(record.progress.id.clone(), record.logs);
            self.tasks.push(record.progress);
        }
        self.rows_changed(View::Tasks);
    }

    pub fn upsert_task(&mut self, mut record: TaskRecord) {
        // Task history needs the target and title, never the password, token,
        // signed download URL or other request arguments.
        record.request.params.clear();
        if let crate::domain::TaskKind::DownloadContent(files) = &mut record.request.kind {
            files.clear();
        }
        self.task_requests
            .insert(record.request.id.clone(), record.request);
        self.task_logs
            .insert(record.progress.id.clone(), record.logs);
        self.upsert_progress(record.progress);
    }

    pub fn push_task_event(&mut self, event: TaskEvent) {
        match event {
            TaskEvent::Started(progress) | TaskEvent::Progress(progress) => {
                self.upsert_progress(progress)
            }
            TaskEvent::Finished(progress) => {
                if progress.status == crate::domain::TaskStatus::Done
                    && let Some(request) = self.task_requests.get(&progress.id)
                    && request.kind == crate::domain::TaskKind::SubmitAssignment
                    && let Some(item) = self.assignments.iter_mut().find(|item| {
                        request.target_id.as_ref() == Some(&item.id)
                            && request.course_id.as_ref() == Some(&item.course_id)
                    })
                {
                    item.submitted = true;
                    let selection = self
                        .visible_assignments()
                        .get(self.selections[View::Assignments.index()])
                        .map(|a| (a.course_id.clone(), a.id.clone()));
                    let items = std::mem::take(&mut self.assignments);
                    self.replace_assignments(items, selection);
                }
                if progress.status == crate::domain::TaskStatus::Done
                    && let Some(request) = self.task_requests.get(&progress.id)
                    && request.kind == crate::domain::TaskKind::DownloadReplay
                    && let Some(item) = self.replays.iter_mut().find(|item| {
                        request.target_id.as_ref() == Some(&item.id)
                            && request.course_id.as_ref() == Some(&item.course_id)
                    })
                {
                    item.downloaded = true;
                    self.rows_changed(View::Downloads);
                }
                self.upsert_progress(progress);
            }
            TaskEvent::Log { id, message } => {
                if let Some(id) = id {
                    self.task_logs.entry(id).or_default().push(message);
                } else {
                    self.push_status(message);
                }
            }
        }
    }

    pub fn select_task(&mut self, id: TaskId) {
        self.selected_task = Some(id);
    }

    pub fn stop_task(&mut self, id: TaskId) -> AppAction {
        self.selected_task = Some(id.clone());
        self.push_status(format!("请求停止任务 {id}"));
        AppAction::StopTask(id)
    }

    pub fn set_filter(&mut self, query: impl Into<String>) {
        self.filters[self.view.index()] = query.into();
        self.selections[self.view.index()] = 0;
        self.list_offsets[self.view.index()] = 0;
        self.detail_scroll = 0;
        self.filter_editing = false;
        self.filter_draft.clear();
        self.rows_changed(self.view);
        if self.view == View::Announcements && self.visible_announcements().is_empty() {
            self.detail_open = false;
        }
    }

    pub fn set_otp_modal(&mut self, open: bool) {
        self.otp.open = open;
        if open {
            self.otp.error = None;
            self.login_error = None;
        } else {
            self.otp.input.clear();
            self.otp.error = None;
        }
    }

    pub fn push_status(&mut self, message: impl Into<String>) {
        self.push_status_level(message, StatusLevel::Info);
    }

    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    pub fn set_loading_message(&mut self, message: impl Into<String>) {
        self.loading_message = message.into();
    }

    pub fn set_login_outcome(&mut self, outcome: LoginOutcome) {
        self.palette = None;
        match outcome {
            LoginOutcome::Success => {
                self.session = SessionState::Authenticated;
                self.loading = false;
                self.login_error = None;
                self.set_otp_modal(false);
                self.push_status_level("登录成功", StatusLevel::Success);
            }
            LoginOutcome::NeedOtp => {
                self.session = SessionState::NeedOtp;
                self.loading = false;
                self.login_error = None;
                self.set_otp_modal(true);
                self.push_status_level("需要动态验证码", StatusLevel::Warning);
            }
            LoginOutcome::Failed(message) => {
                self.session = SessionState::Failed;
                self.loading = false;
                self.set_otp_modal(false);
                self.login_error = Some(message.clone());
                self.push_status_level(format!("登录失败：{message}"), StatusLevel::Error);
            }
        }
    }

    pub fn cycle_course(&mut self, delta: isize) -> AppAction {
        let len = self.picker_len();
        if len == 0 {
            return AppAction::None;
        }
        let next = (self.picker_index() as isize + delta).rem_euclid(len as isize);
        self.select_course_index(next as usize)
    }

    fn commit_course_selection(&mut self) {
        let courses = self.visible_courses();
        let index = self.selections[View::Courses.index()];
        let Some(course) = courses.get(index) else {
            return;
        };
        if self.selected_course.as_ref().map(|selected| &selected.id) == Some(&course.id) {
            return;
        }
        self.selected_course = Some(course.clone());
        self.clear_course_data();
    }

    fn clear_course_data(&mut self) {
        for view in View::TAB_VIEWS.into_iter().filter(|v| v.is_course_scoped()) {
            self.view_loaded[view.index()] = false;
            self.view_errors[view.index()] = None;
            self.view_loading[view.index()] = false;
        }
        self.detail_scroll = 0;
        self.contents.clear();
        self.replays.clear();
        self.contents_scope = None;
        self.replays_scope = None;
        self.rows_changed(View::CourseContent);
        self.rows_changed(View::Downloads);
    }

    fn rows_changed(&mut self, view: View) {
        if view == self.view {
            self.attachment_cursor = None;
        }
        self.filtered_indices[view.index()].take();
        self.clamp_selection(view);
        self.adjust_list_offset(
            view,
            self.selections[view.index()],
            self.list_viewport(view),
        );
    }

    fn clamp_selection(&mut self, view: View) {
        let len = self.visible_len(view);
        let index = self.selections[view.index()];
        self.selections[view.index()] = if len == 0 { 0 } else { index.min(len - 1) };
    }

    fn push_status_level(&mut self, message: impl Into<String>, level: StatusLevel) {
        self.status_log.push_back(StatusEntry {
            message: message.into(),
            level,
        });
        while self.status_log.len() > 50 {
            self.status_log.pop_front();
        }
    }
}

// The service normalizes Blackboard timestamps to YYYY-MM-DD HH:MM.
pub(crate) fn time_key(value: Option<&str>) -> Option<chrono::NaiveDateTime> {
    let s = value?.trim();
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .ok()
        .or_else(|| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok())
        .or_else(|| {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })
}

#[cfg(test)]
mod tests;

use crossterm::event::{KeyCode, KeyEvent};

use super::{
    App, AppAction, SettingsItem, View, settings_dropdown_options, settings_items,
    settings_row_index,
};
use crate::data::DataSource;
use crate::domain::TaskKind;
use crate::theme::ThemeMode;

impl<D: DataSource> App<D> {
    pub fn selected_settings_item(&self) -> SettingsItem {
        settings_items()
            .nth(self.selections[View::Settings.index()])
            .unwrap_or(SettingsItem::ShowCourseTerm)
    }

    pub fn settings_viewport(&self) -> usize {
        self.settings_viewport
    }

    pub fn set_settings_viewport(&mut self, viewport: usize) {
        self.settings_viewport = viewport.max(1);
    }

    pub fn follow_settings_selection(&mut self) {
        if self.view != View::Settings {
            return;
        }
        let viewport = self.settings_viewport.max(1);
        let row = settings_row_index(self.selected_settings_item());
        let offset = self.detail_scroll as usize;
        // Reveal a section heading along with its first item when possible.
        let start = if viewport > 1
            && row > 0
            && matches!(
                super::SETTINGS_ROWS[row - 1],
                super::SettingsRow::Section(_)
            ) {
            row - 1
        } else {
            row
        };
        if start < offset {
            self.detail_scroll = start as u16;
        } else if row >= offset.saturating_add(viewport) {
            self.detail_scroll = (row + 1 - viewport).min(u16::MAX as usize) as u16;
        }
    }

    pub fn jump_settings_section(&mut self, forward: bool) {
        let current = self.selected_index();
        let mut next = 0;
        let mut starts = Vec::new();
        for row in super::SETTINGS_ROWS {
            match row {
                super::SettingsRow::Section(_) => starts.push(next),
                super::SettingsRow::Item(_) => next += 1,
            }
        }
        let section = starts.partition_point(|&i| i <= current).saturating_sub(1);
        let step = if forward { 1 } else { starts.len() - 1 };
        let target = starts[(section + step) % starts.len()];
        self.select_index(target);
    }

    pub fn settings_dropdown_item(&self) -> Option<SettingsItem> {
        self.settings_dropdown
    }

    pub fn settings_dropdown_index(&self) -> usize {
        self.settings_dropdown_index
    }

    pub(crate) fn current_settings_option_index(&self, item: SettingsItem) -> usize {
        let selected = match item {
            SettingsItem::ShowCourseTerm => self.show_course_term,
            SettingsItem::Theme => self.theme_mode == ThemeMode::Light,
            SettingsItem::SystemPath => self.system_path.enabled(),
            SettingsItem::SecretBackend => {
                self.settings.secret_backend.as_deref() == Some("plaintext")
            }
            _ => false,
        };
        usize::from(selected)
    }

    pub fn open_settings_dropdown(&mut self, item: SettingsItem) {
        if settings_dropdown_options(item).is_none() {
            return;
        }
        if item == SettingsItem::SystemPath {
            self.system_path = crate::system_path::PathSetting::read();
        }
        self.follow_settings_selection();
        self.settings_dropdown_index = self.current_settings_option_index(item);
        self.settings_dropdown = Some(item);
    }

    pub fn close_settings_dropdown(&mut self) {
        self.settings_dropdown = None;
    }

    pub fn move_settings_dropdown(&mut self, delta: isize) {
        let Some(item) = self.settings_dropdown else {
            return;
        };
        let Some(options) = settings_dropdown_options(item) else {
            self.settings_dropdown = None;
            return;
        };
        let len = options.len();
        if len == 0 {
            return;
        }
        self.settings_dropdown_index =
            (self.settings_dropdown_index as isize + delta).rem_euclid(len as isize) as usize;
    }

    pub fn select_settings_dropdown(&mut self, index: usize) -> AppAction {
        let Some(item) = self.settings_dropdown.take() else {
            return AppAction::None;
        };
        let Some(options) = settings_dropdown_options(item) else {
            return AppAction::None;
        };
        let Some(&(value, label)) = options.get(index) else {
            return AppAction::None;
        };
        match item {
            SettingsItem::ShowCourseTerm => {
                self.show_course_term = value == "true";
                self.refresh_course_labels();
                self.push_status(format!("课程学期：{label}"));
                self.save_preferences();
                AppAction::None
            }
            SettingsItem::Theme => {
                let mode = if value == "light" {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                self.set_theme_mode(mode);
                self.push_status(format!("主题：{label}"));
                self.save_preferences();
                AppAction::None
            }
            SettingsItem::SystemPath => self.set_system_path(value == "true"),
            SettingsItem::SecretBackend => {
                self.push_status(format!("正在切换密钥保存方式为{label}"));
                let request = self.make_request(
                    TaskKind::SettingsSet,
                    "设置密钥保存方式",
                    None,
                    None,
                    vec![
                        ("attr".into(), "secret-backend".into()),
                        ("value".into(), value.into()),
                        ("confirmed".into(), "true".into()),
                    ],
                );
                AppAction::RunTask(request)
            }
            _ => AppAction::None,
        }
    }

    pub(super) fn handle_settings_dropdown_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.close_settings_dropdown();
                AppAction::None
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                self.move_settings_dropdown(-1);
                AppAction::None
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                self.move_settings_dropdown(1);
                AppAction::None
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.select_settings_dropdown(self.settings_dropdown_index)
            }
            _ => AppAction::None,
        }
    }

    pub fn settings_item_value(&self, item: SettingsItem) -> String {
        match item {
            SettingsItem::ShowCourseTerm => {
                if self.show_course_term {
                    "显示".into()
                } else {
                    "隐藏".into()
                }
            }
            SettingsItem::Theme => self.theme_mode().label().into(),
            SettingsItem::SystemPath => self.system_path.label().into(),
            SettingsItem::Username => self
                .settings
                .username
                .clone()
                .unwrap_or_else(|| "未配置".into()),
            SettingsItem::Password => {
                if self.settings.username.is_some() {
                    "••••••••".into()
                } else {
                    "未配置".into()
                }
            }
            SettingsItem::TtshituUsername => self
                .settings
                .ttshitu_key
                .clone()
                .unwrap_or_else(|| "未配置".into()),
            SettingsItem::TtshituPassword => {
                if self.settings.ttshitu_enabled {
                    "••••••••".into()
                } else {
                    "未配置".into()
                }
            }
            SettingsItem::BarkToken => if self.settings.bark_enabled {
                "••••••••"
            } else {
                "未配置"
            }
            .into(),
            SettingsItem::SecretBackend => match self.settings.secret_backend.as_deref() {
                Some("plaintext") => "明文配置文件",
                Some("keyring") => "系统钥匙串",
                _ => "—",
            }
            .into(),
            SettingsItem::InitConfig | SettingsItem::BarkTest | SettingsItem::TtshituTest => {
                item.action_label().into()
            }
            SettingsItem::ClearCache => self
                .settings
                .cache_size
                .map(|size| match size {
                    0..1024 => format!("{size} B"),
                    1024..1048576 => format!("{:.1} KiB", size as f64 / 1024.0),
                    1048576..1073741824 => format!("{:.1} MiB", size as f64 / 1048576.0),
                    _ => format!("{:.1} GiB", size as f64 / 1073741824.0),
                })
                .unwrap_or_else(|| "—".into()),
            SettingsItem::Ffmpeg => if self.settings.ffmpeg_path.is_some() {
                "已识别"
            } else {
                "保存为 TS"
            }
            .into(),
        }
    }

    pub(super) fn settings_edit_attr(&self) -> Option<&'static str> {
        if self.view == View::Settings {
            self.selected_settings_item().attr()
        } else {
            Some("username")
        }
    }

    pub fn course_dropdown_open(&self) -> bool {
        self.course_dropdown_open
    }

    pub fn course_dropdown_index(&self) -> usize {
        self.course_dropdown_index
    }

    pub fn course_dropdown_offset(&self) -> usize {
        self.course_dropdown_offset
    }

    pub fn picker_courses(&self) -> &[crate::domain::Course] {
        match self.view {
            View::TaGrading if self.ta_ready => &self.ta_courses,
            view if view.is_course_scoped() || view.supports_all_courses() => &self.courses,
            _ => &[],
        }
    }

    pub fn course_name(&self, id: &str) -> String {
        self.courses
            .iter()
            .find(|c| c.id == id)
            .map(|c| super::course_display_title(c, self.show_course_term()))
            .unwrap_or_else(|| id.to_owned())
    }

    pub fn picker_len(&self) -> usize {
        self.picker_courses().len() + usize::from(self.view.supports_all_courses())
    }

    pub fn picker_title(&self, index: usize) -> String {
        let offset = usize::from(self.view.supports_all_courses());
        if index < offset {
            return "全部课程".into();
        }
        self.picker_courses()
            .get(index - offset)
            .map(|c| super::course_display_title(c, self.show_course_term()))
            .unwrap_or_default()
    }

    pub fn picker_course(&self) -> Option<&crate::domain::Course> {
        let scope = match self.view {
            View::TaGrading => &self.ta_scope,
            View::Announcements => &self.announcements_scope,
            View::Assignments => &self.assignments_scope,
            _ => return self.selected_course(),
        };
        self.picker_courses()
            .iter()
            .find(|c| Some(&c.id) == scope.as_ref())
    }

    pub(super) fn picker_index(&self) -> usize {
        self.picker_course()
            .and_then(|selected| {
                self.picker_courses()
                    .iter()
                    .position(|c| c.id == selected.id)
            })
            .map(|index| index + usize::from(self.view.supports_all_courses()))
            .unwrap_or(0)
    }

    pub fn open_course_dropdown(&mut self) {
        if !self.view.has_course_picker() {
            return;
        }
        if self.picker_courses().is_empty() {
            self.push_status(if self.view == View::TaGrading {
                "暂无可选助教课程"
            } else {
                "课程列表尚未加载"
            });
            return;
        }
        let index = self.picker_index();
        self.course_dropdown_index = index;
        self.course_dropdown_offset =
            index.saturating_sub(3.min(self.course_dropdown_viewport.saturating_sub(1)));
        self.course_dropdown_open = true;
    }

    pub fn close_course_dropdown(&mut self) {
        self.course_dropdown_open = false;
    }

    pub fn move_course_dropdown(&mut self, delta: isize) {
        let len = self.picker_len();
        if len == 0 {
            return;
        }
        let index = (self.course_dropdown_index as isize + delta).rem_euclid(len as isize) as usize;
        self.course_dropdown_index = index;
        let viewport = self.course_dropdown_viewport;
        if index < self.course_dropdown_offset {
            self.course_dropdown_offset = index;
        } else if index >= self.course_dropdown_offset + viewport {
            self.course_dropdown_offset = index + 1 - viewport;
        }
    }

    pub fn set_course_dropdown_viewport(&mut self, viewport: usize) {
        let viewport = viewport.max(1);
        if self.course_dropdown_viewport != viewport {
            self.course_dropdown_viewport = viewport;
            self.move_course_dropdown(0);
        }
        self.scroll_course_dropdown(0);
    }

    pub fn scroll_course_dropdown(&mut self, delta: i32) {
        let max_offset = self
            .picker_len()
            .saturating_sub(self.course_dropdown_viewport) as i32;
        let next = self.course_dropdown_offset as i32 + delta;
        self.course_dropdown_offset = next.clamp(0, max_offset) as usize;
    }

    pub fn select_course_index(&mut self, index: usize) -> AppAction {
        if self.view.supports_all_courses() {
            self.close_course_dropdown();
            if index >= self.picker_len() || index == self.picker_index() {
                return AppAction::None;
            }
            let id = index.checked_sub(1).map(|i| self.courses[i].id.clone());
            if self.view == View::Announcements {
                self.announcements_scope = id;
            } else {
                self.assignments_scope = id;
            }
            self.set_filter(self.filter().to_owned());
            return AppAction::None;
        }
        let Some(course) = self.picker_courses().get(index).cloned() else {
            return AppAction::None;
        };
        self.course_dropdown_open = false;
        if self.view == View::TaGrading {
            if self.ta_scope.as_ref() == Some(&course.id) {
                return AppAction::None;
            }
            self.set_ta_grades_for(Some(course.id), Vec::new());
            self.set_view_loaded(View::TaGrading, false);
            self.set_view_error(View::TaGrading, None);
            self.detail_scroll = 0;
            return AppAction::LoadView(View::TaGrading);
        }
        if self
            .selected_course
            .as_ref()
            .is_some_and(|selected| selected.id == course.id)
        {
            return AppAction::None;
        }
        self.selected_course = Some(course.clone());
        self.selections[View::Courses.index()] = index;
        self.clear_course_data();
        self.push_status(format!("切换课程：{}", course.title));
        AppAction::LoadView(self.view)
    }

    pub(super) fn handle_course_dropdown_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::F(2) => {
                self.course_dropdown_open = false;
                AppAction::None
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                self.move_course_dropdown(-1);
                AppAction::None
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                self.move_course_dropdown(1);
                AppAction::None
            }
            KeyCode::Enter => {
                let index = self.course_dropdown_index;
                self.select_course_index(index)
            }
            _ => AppAction::None,
        }
    }
}

#[test]
fn path_selection_requires_commit_and_demo_never_persists_it() {
    use crate::data::MockDataSource;
    let mut app = App::<MockDataSource>::new();
    app.demo = true;
    app.set_view(View::Settings);
    app.select_index(
        settings_items()
            .position(|item| item == SettingsItem::SystemPath)
            .unwrap(),
    );
    let press = |code| KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);
    let current = app.system_path.enabled();
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.settings_dropdown_item(), Some(SettingsItem::SystemPath));
    assert_eq!(app.settings_dropdown_index(), usize::from(current));
    app.handle_key(press(KeyCode::Down));
    assert_eq!(app.settings_dropdown_index(), usize::from(!current));
    app.handle_key(press(KeyCode::Esc));
    assert!(app.settings_dropdown.is_none());
    assert_eq!(app.system_path.enabled(), current);
    app.handle_key(press(KeyCode::Enter));
    app.handle_key(press(KeyCode::Down));
    assert_eq!(app.handle_key(press(KeyCode::Enter)), AppAction::None);
    assert!(app.status().unwrap().message.contains("演示模式"));
    assert_eq!(app.system_path.enabled(), current);
}

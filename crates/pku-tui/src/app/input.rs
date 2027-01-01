use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::{App, AppAction, InputField, UiButton, View, settings_dropdown_options};
use crate::data::DataSource;

impl<D: DataSource> App<D> {
    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        if key.kind == KeyEventKind::Release {
            return AppAction::None;
        }
        if key.kind == KeyEventKind::Repeat && key.code == KeyCode::Enter {
            return AppAction::None;
        }
        if self.palette.is_some() {
            return self.palette_key(key);
        }
        if self.login_error.is_some()
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('p' | 'P'))
        {
            self.login_error = None;
            return self.open_palette();
        }
        if self.login_error.is_some() {
            return self.handle_login_error_key(key);
        }
        if self.otp.open {
            return self.handle_otp_key(key);
        }
        if self.input.is_some() {
            return self.handle_input_key(key);
        }
        if self.confirm.is_some() {
            return self.handle_confirm_key(key);
        }
        if self.course_dropdown_open {
            return self.handle_course_dropdown_key(key);
        }
        if self.settings_dropdown.is_some() {
            return self.handle_settings_dropdown_key(key);
        }
        if self.filter_editing {
            return self.handle_filter_key(key);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('p' | 'P') => self.open_palette(),
                _ => AppAction::None,
            };
        }
        if let Some(index) = self.attachment_cursor {
            let count = self.attachments().len();
            match key.code {
                KeyCode::Esc | KeyCode::Char('a' | 'A') => {
                    self.attachment_cursor = None;
                    return AppAction::None;
                }
                KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k') if count > 0 => {
                    let down = matches!(key.code, KeyCode::Down | KeyCode::Char('j'));
                    let step = if down { 1 } else { count - 1 };
                    self.attachment_cursor = Some((index + step) % count);
                    return AppAction::None;
                }
                KeyCode::Enter => return self.download_attachment(index),
                _ => self.attachment_cursor = None,
            }
        }
        match key.code {
            KeyCode::Char('a' | 'A')
                if self.view_error(self.view).is_none() && !self.attachments().is_empty() =>
            {
                self.attachment_cursor = Some(0);
                AppAction::None
            }
            KeyCode::Char(':') => self.open_palette(),
            KeyCode::Enter if self.view_error(self.view).is_some() => {
                self.activate_button(UiButton::RetryView)
            }
            KeyCode::Char('y' | 'Y') => {
                crate::ui::text::copy_body(self);
                AppAction::None
            }
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.quit = true;
                AppAction::Quit
            }
            KeyCode::Esc => self.handle_escape(),
            KeyCode::Tab => self.navigate(self.view.next()),
            KeyCode::BackTab => self.navigate(self.view.prev()),
            KeyCode::Char(ch @ '1'..='8') => {
                let index = ch as usize - '1' as usize;
                match View::TAB_VIEWS.get(index).copied() {
                    Some(view) => self.navigate(view),
                    None => AppAction::None,
                }
            }
            KeyCode::F(3) => self.navigate(View::Tasks),
            KeyCode::Char('0') => self.navigate(View::Settings),
            KeyCode::Char('?') => self.navigate(View::Help),
            KeyCode::Left | KeyCode::Right | KeyCode::Home if self.view == View::CourseTable => {
                self.change_week(match key.code {
                    KeyCode::Left => -1,
                    KeyCode::Right => 1,
                    _ => 0,
                });
                AppAction::None
            }
            KeyCode::Left | KeyCode::Right if self.view == View::Assignments => {
                let choices = super::WorkFilter::ALL;
                let step = if key.code == KeyCode::Right {
                    1
                } else {
                    choices.len() - 1
                };
                let current = choices
                    .iter()
                    .position(|c| *c == self.work_filter)
                    .unwrap_or(0);
                self.set_work_filter(choices[(current + step) % choices.len()]);
                AppAction::None
            }
            KeyCode::Up | KeyCode::Down if self.view == View::Announcements && self.detail_open => {
                self.scroll_detail(if key.code == KeyCode::Down { 1 } else { -1 });
                AppAction::None
            }
            KeyCode::F(2) => {
                self.open_course_dropdown();
                AppAction::None
            }
            KeyCode::Char('[') => self.cycle_course(-1),
            KeyCode::Char(']') => self.cycle_course(1),
            KeyCode::Left | KeyCode::Right if self.view == View::Settings => {
                self.jump_settings_section(key.code == KeyCode::Right);
                AppAction::None
            }
            KeyCode::PageDown | KeyCode::PageUp => {
                let direction = if key.code == KeyCode::PageDown { 1 } else { -1 };
                if self.view == View::Settings
                    || (self.view != View::Help
                        && !self.detail_open
                        && self.view_error(self.view).is_none())
                {
                    let step = if self.view == View::Settings {
                        self.settings_viewport
                    } else {
                        self.list_viewport(self.view)
                    };
                    self.select_index(
                        self.selected_index()
                            .saturating_add_signed(direction * step.max(1) as isize),
                    );
                } else {
                    self.scroll_detail(direction as i32 * i32::from(self.detail_page));
                }
                AppAction::None
            }
            KeyCode::Down | KeyCode::Up | KeyCode::Char('j' | 'k')
                if self.view == View::Help || self.view_error(self.view).is_some() =>
            {
                self.scroll_detail(if matches!(key.code, KeyCode::Down | KeyCode::Char('j')) {
                    1
                } else {
                    -1
                });
                AppAction::None
            }
            KeyCode::Char('j') | KeyCode::Char('J') | KeyCode::Down => {
                self.select_next();
                AppAction::None
            }
            KeyCode::Char('k') | KeyCode::Char('K') | KeyCode::Up => {
                self.select_prev();
                AppAction::None
            }
            KeyCode::Enter => {
                if self.view == View::Settings {
                    let item = self.selected_settings_item();
                    if settings_dropdown_options(item).is_some() {
                        self.open_settings_dropdown(item);
                        return AppAction::None;
                    }
                    return match self.primary_button() {
                        Some(button) => self.activate_button(button),
                        None => AppAction::None,
                    };
                }
                if matches!(self.view, View::CourseTable | View::Help) {
                    return AppAction::None;
                }
                self.open_detail();
                if self.view == View::Courses
                    && let Some(course) = &self.selected_course
                {
                    return AppAction::LoadCourse(course.id.clone());
                }
                AppAction::None
            }
            KeyCode::Char('r') | KeyCode::Char('R') => AppAction::Refresh,
            KeyCode::Char('/') if !matches!(self.view, View::Help | View::Settings) => {
                self.filter_editing = true;
                self.filter_draft = self.filters[self.view.index()].clone();
                AppAction::None
            }
            KeyCode::Char(' ') | KeyCode::Char('s') | KeyCode::Char('S') => {
                if self.view == View::Settings {
                    let item = self.selected_settings_item();
                    if settings_dropdown_options(item).is_some() {
                        self.open_settings_dropdown(item);
                        return AppAction::None;
                    }
                }
                match self.primary_button() {
                    Some(button) => self.activate_button(button),
                    None => AppAction::None,
                }
            }
            KeyCode::Char('d' | 'D') if self.view_error(self.view).is_none() => {
                let button = match self.view {
                    View::TaGrading => UiButton::TaDownloadGrades,
                    View::Thesis => UiButton::ThesisDownload,
                    View::Assignments if self.attachments().is_empty() => {
                        UiButton::DownloadSubmission
                    }
                    View::Announcements | View::Assignments => UiButton::DownloadAllAttachments,
                    View::CourseContent | View::Downloads => match self.primary_button() {
                        Some(button) => button,
                        None if self.view == View::CourseContent
                            && !self.visible_contents().is_empty() =>
                        {
                            self.push_status("这条内容没有可保存的文件或正文");
                            return AppAction::None;
                        }
                        None => return AppAction::None,
                    },
                    _ => return AppAction::None,
                };
                self.activate_button(button)
            }
            KeyCode::Char('x' | 'X') if self.view == View::Tasks => {
                self.activate_button(UiButton::StopSelectedTask)
            }
            KeyCode::Char('x' | 'X') if self.view == View::Enrollment => {
                self.activate_button(UiButton::StopAutoEnroll)
            }
            KeyCode::Char('x' | 'X') if self.view == View::Downloads => {
                if let Some(id) = self.selected_task.clone() {
                    self.stop_task(id)
                } else {
                    AppAction::None
                }
            }
            KeyCode::Char('u' | 'U')
                if self.view == View::TaGrading && self.view_error(self.view).is_none() =>
            {
                self.activate_button(UiButton::TaUploadGrades)
            }
            KeyCode::Char('c' | 'C') => self.activate_button(UiButton::ClearCache),
            KeyCode::Char('b' | 'B') if self.view == View::Settings => {
                self.activate_button(UiButton::BarkTest)
            }
            KeyCode::Char('i' | 'I') if self.view == View::Settings => {
                self.activate_button(UiButton::TtshituTest)
            }
            KeyCode::Char('m') | KeyCode::Char('M') if self.view == View::Settings => {
                self.activate_button(UiButton::ToggleCourseTerm)
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                self.toggle_theme();
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    fn handle_escape(&mut self) -> AppAction {
        if self.confirm.is_some() {
            self.confirm = None;
            return AppAction::None;
        }
        if self.detail_open {
            self.detail_open = false;
            self.detail_scroll = 0;
            return AppAction::None;
        }
        if let Some(previous) = self.view_history.pop() {
            self.view = previous;
            self.detail_scroll = 0;
            self.clamp_selection(previous);
            if previous == View::Settings {
                self.follow_settings_selection();
            }
            return AppAction::None;
        }
        if self.view != View::Courses {
            self.view = View::Courses;
            self.clamp_selection(View::Courses);
        }
        AppAction::None
    }

    fn handle_login_error_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Char(':') if !self.loading => {
                self.login_error = None;
                self.open_palette()
            }
            KeyCode::Char('0') if !self.loading => {
                self.login_error = None;
                self.navigate(View::Settings)
            }
            KeyCode::Enter | KeyCode::Char('r') | KeyCode::Char('R') => AppAction::RetryLogin,
            KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                self.quit = true;
                AppAction::Quit
            }
            _ => AppAction::None,
        }
    }

    fn handle_otp_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc => {
                self.set_otp_modal(false);
                AppAction::None
            }
            KeyCode::Enter => {
                if self.otp.input.is_empty() {
                    self.otp.error = Some("请输入验证码".into());
                    return AppAction::None;
                }
                self.loading = true;
                self.loading_message = "提交验证码…".into();
                AppAction::SubmitOtp(self.otp.input.clone())
            }
            KeyCode::Backspace => {
                self.otp.input.pop();
                self.otp.error = None;
                AppAction::None
            }
            KeyCode::Char(ch) if ch.is_ascii_digit() => {
                if self.otp.input.len() < 16 {
                    self.otp.input.push(ch);
                }
                self.otp.error = None;
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                self.resolve_confirm(UiButton::Confirm)
            }
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                self.resolve_confirm(UiButton::Cancel)
            }
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.quit = true;
                AppAction::Quit
            }
            _ => AppAction::None,
        }
    }

    fn handle_input_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc => {
                self.input = None;
                AppAction::None
            }
            KeyCode::Enter => self.submit_input(),
            KeyCode::Tab | KeyCode::Down => {
                self.move_input_focus(true);
                AppAction::None
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.move_input_focus(false);
                AppAction::None
            }
            KeyCode::Backspace => {
                if let Some(field) = self.active_input_field_mut() {
                    field.value.pop();
                }
                AppAction::None
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                if let Some(field) = self.active_input_field_mut() {
                    field.value.push(ch);
                }
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    fn move_input_focus(&mut self, forward: bool) {
        let Some(modal) = &mut self.input else {
            return;
        };
        let len = modal.fields.len();
        if len == 0 {
            return;
        }
        modal.active = if forward {
            (modal.active + 1) % len
        } else {
            (modal.active + len - 1) % len
        };
    }

    fn active_input_field_mut(&mut self) -> Option<&mut InputField> {
        let modal = self.input.as_mut()?;
        modal.fields.get_mut(modal.active)
    }

    fn handle_filter_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc => {
                self.filter_editing = false;
                self.filter_draft.clear();
                AppAction::None
            }
            KeyCode::Enter => {
                let query = std::mem::take(&mut self.filter_draft);
                self.set_filter(query);
                AppAction::None
            }
            KeyCode::Backspace => {
                self.filter_draft.pop();
                AppAction::None
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                self.filter_draft.push(ch);
                AppAction::None
            }
            _ => AppAction::None,
        }
    }
}

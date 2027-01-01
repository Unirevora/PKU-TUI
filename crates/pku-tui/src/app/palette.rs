//! The palette owns editing and completion. It never evaluates a shell command.
use clap::{CommandFactory, Parser};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

use super::{App, AppAction, View};
use crate::{
    cli::{self, Cli},
    data::DataSource,
};

#[derive(Clone, Copy)]
pub(crate) enum Action {
    View(View),
    Theme,
    Refresh,
    Command,
}

pub(crate) struct Entry {
    pub text: String,
    pub hint: String,
    pub action: Action,
}

static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut entries = Vec::new();
    for (view, alias) in [
        (View::Announcements, "ann ls"),
        (View::Assignments, "a ls"),
        (View::CourseContent, "cc ls"),
        (View::Downloads, "v ls"),
        (View::CourseTable, "ct"),
        (View::Enrollment, "s show"),
        (View::TaGrading, "ta hw ls"),
        (View::Thesis, "th search"),
        (View::Tasks, "tasks"),
        (View::Settings, "settings"),
        (View::Help, "help"),
        (View::Courses, "courses"),
    ] {
        entries.push(Entry {
            text: match view {
                View::Assignments => "作业与成绩",
                _ => view.label(),
            }
            .into(),
            hint: alias.into(),
            action: Action::View(view),
        });
    }
    for (text, alias, action) in [
        ("切换主题", "theme", Action::Theme),
        ("刷新数据", "refresh", Action::Refresh),
    ] {
        entries.push(Entry {
            text: text.into(),
            hint: alias.into(),
            action,
        });
    }
    fn visit(cmd: &clap::Command, prefix: &str, entries: &mut Vec<Entry>) {
        for sub in cmd.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
            let name = format!("{prefix}{}", sub.get_name());
            let alias = sub.get_visible_aliases().collect::<Vec<_>>().join(", ");
            let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
            let hint = if alias.is_empty() {
                about
            } else {
                format!("{alias} · {about}")
            };
            entries.push(Entry {
                text: name.clone(),
                hint,
                action: Action::Command,
            });
            visit(sub, &format!("{name} "), entries);
        }
    }
    visit(&Cli::command(), "", &mut entries);
    entries
});

#[derive(Default)]
pub(crate) struct Palette {
    pub line: String,
    pub cursor: usize,
    pub index: usize,
    pub entries: Vec<&'static Entry>,
    pub help: Option<String>,
    pub scroll: u16,
    pub max_scroll: std::cell::Cell<u16>,
    pub confirm: bool,
    pub error: Option<String>,
    chosen: bool,
}

fn strip_prefix(line: &str) -> &str {
    let line = line.trim_start();
    let first = line.split_whitespace().next().unwrap_or("");
    if cli::is_prefix(first) {
        line[first.len()..].trim_start()
    } else {
        line
    }
}

// A backslash in a Windows path is literal. Only quote delimiters group words.
fn words(line: &str) -> Result<Vec<String>, &'static str> {
    let (mut args, mut word, mut quote, mut started) = (Vec::new(), String::new(), None, false);
    for ch in strip_prefix(line).chars() {
        if let Some(delimiter) = quote {
            if ch == delimiter {
                quote = None;
            } else {
                word.push(ch);
            }
        } else if matches!(ch, '"' | '\'') {
            quote = Some(ch);
            started = true;
        } else if ch.is_whitespace() {
            if started {
                args.push(std::mem::take(&mut word));
            }
            started = false;
        } else {
            word.push(ch);
            started = true;
        }
    }
    if quote.is_some() {
        return Err("请补全引号");
    }
    if started {
        args.push(word);
    }
    Ok(args)
}

fn canonical(input: &str) -> String {
    static ROOT: LazyLock<clap::Command> = LazyLock::new(Cli::command);
    let mut cmd = &*ROOT;
    let mut output = Vec::new();
    for token in input.split_whitespace() {
        if let Some(next) = cmd.find_subcommand(token) {
            output.push(next.get_name());
            cmd = next;
        } else {
            output.push(token);
        }
    }
    output.join(" ")
}

impl Palette {
    fn update(&mut self) {
        self.error = None;
        self.index = 0;
        self.chosen = false;
        self.confirm = false;
        self.help = None;
        self.scroll = 0;
        let search = strip_prefix(&self.line).trim().to_lowercase();
        let explicit = self.line.trim_start() != strip_prefix(&self.line);
        let full = canonical(&search);
        self.entries = CATALOG
            .iter()
            .filter(|entry| {
                let candidate = entry.text.to_lowercase();
                if explicit && !matches!(entry.action, Action::Command) {
                    return false;
                }
                candidate.contains(&full)
                    || entry.hint.to_lowercase().starts_with(&search)
                    || (!search.is_ascii() && entry.hint.contains(&search))
            })
            .collect();
        if !search.is_empty() {
            // Keep the highest-ranked match first, then keep each category contiguous.
            let rank = |entry: &&Entry| {
                let name = entry.text.to_lowercase();
                if name == full {
                    0
                } else if name.starts_with(&full) {
                    1
                } else {
                    2
                }
            };
            let group = |entry: &&Entry| match entry.action {
                Action::View(_) => 0,
                Action::Command => 2,
                _ => 1,
            };
            let mut best = [3; 3];
            for entry in &self.entries {
                best[group(entry)] = best[group(entry)].min(rank(entry));
            }
            self.entries
                .sort_by_key(|entry| (best[group(entry)], group(entry), rank(entry)));
        }
    }

    fn replace(&mut self, value: String) {
        self.cursor = value.len();
        self.line = value;
        self.update();
    }

    pub fn select(&mut self, index: usize) {
        self.index = index.min(self.entries.len().saturating_sub(1));
        self.chosen = true;
    }

    fn step(&mut self, delta: isize) {
        if self.help.is_some() {
            self.scroll = self
                .scroll
                .saturating_add_signed(delta as i16)
                .min(self.max_scroll.get());
        } else if !self.entries.is_empty() {
            self.select(
                (self.index as isize + delta).rem_euclid(self.entries.len() as isize) as usize,
            );
        }
    }

    pub fn sensitive(&self) -> bool {
        self.line.split_whitespace().any(|token| {
            let key = token.trim_matches(['"', '\'']);
            matches!(
                key,
                "password" | "ttshitu.password" | "bark.token" | "--otp-code"
            ) || key.starts_with("--otp-code=")
        })
    }

    pub fn masked_line(&self) -> String {
        let Ok(mut args) = words(&self.line) else {
            return "已隐藏敏感参数  ••••••".to_owned();
        };
        let mut hide = false;
        for arg in &mut args {
            if hide {
                *arg = "••••••".into();
                hide = false;
            } else if arg.starts_with("--otp-code=") {
                *arg = "--otp-code=••••••".into();
            } else {
                hide = matches!(
                    arg.as_str(),
                    "password" | "ttshitu.password" | "bark.token" | "--otp-code"
                );
            }
        }
        args.join(" ")
    }

    fn edit(&mut self, key: KeyEvent) {
        let left = self.line[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i);
        let right = self.cursor
            + self.line[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(0, str::len);
        match key.code {
            KeyCode::Left => {
                self.cursor = left;
                return;
            }
            KeyCode::Right => {
                self.cursor = right;
                return;
            }
            KeyCode::Home => {
                self.cursor = 0;
                return;
            }
            KeyCode::End => {
                self.cursor = self.line.len();
                return;
            }
            KeyCode::Backspace => {
                self.line.drain(left..self.cursor);
                self.cursor = left;
            }
            KeyCode::Delete => {
                self.line.drain(self.cursor..right);
            }
            KeyCode::Char('u' | 'U') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.line.clear();
                self.cursor = 0;
            }
            KeyCode::Char(ch)
                if !ch.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.line.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
            }
            _ => return,
        }
        self.update();
    }
}

impl<D: DataSource> App<D> {
    pub fn open_palette(&mut self) -> AppAction {
        self.filter_editing = false;
        self.filter_draft.clear();
        self.close_course_dropdown();
        self.close_settings_dropdown();
        let mut state = Palette::default();
        state.update();
        self.palette = Some(state);
        AppAction::None
    }

    pub fn palette_key(&mut self, key: KeyEvent) -> AppAction {
        let Some(state) = &mut self.palette else {
            return AppAction::None;
        };
        if matches!(key.code, KeyCode::Char('p' | 'P'))
            && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.palette = None;
            return AppAction::None;
        }
        match key.code {
            KeyCode::Esc if state.help.is_some() || state.confirm => state.update(),
            KeyCode::Esc => self.palette = None,
            KeyCode::Enter if state.help.is_some() => state.update(),
            KeyCode::Enter => return self.submit_palette(),
            _ if state.confirm => {}
            KeyCode::Up => state.step(-1),
            KeyCode::Down => state.step(1),
            KeyCode::PageUp => state.step(-6),
            KeyCode::PageDown => state.step(6),
            _ if state.help.is_some() => {}
            KeyCode::BackTab => state.step(-1),
            KeyCode::Tab => {
                if let Some(entry) = state.entries.get(state.index) {
                    let suffix = if matches!(entry.action, Action::Command) {
                        " "
                    } else {
                        ""
                    };
                    state.replace(format!("{}{suffix}", entry.text));
                }
            }
            _ => state.edit(key),
        }
        AppAction::None
    }

    pub fn submit_palette(&mut self) -> AppAction {
        let Some(state) = &mut self.palette else {
            return AppAction::None;
        };
        let query = state.line.trim();
        if !state.confirm
            && let Some(entry) = state.entries.get(state.index)
            && (state.chosen
                || query.is_empty()
                || query == entry.text
                || (!matches!(entry.action, Action::Command)
                    && (entry.text.contains(query)
                        || matches!(
                            query,
                            "tasks" | "settings" | "theme" | "refresh" | "courses" | "help"
                        ))))
        {
            match entry.action {
                Action::View(view) => {
                    self.palette = None;
                    return self.navigate(view);
                }
                Action::Refresh => {
                    self.palette = None;
                    return AppAction::Refresh;
                }
                Action::Theme => {
                    self.palette = None;
                    self.toggle_theme();
                    return AppAction::None;
                }
                Action::Command if state.chosen => {
                    state.replace(format!("{} ", entry.text));
                    return AppAction::None;
                }
                Action::Command => {}
            }
        }
        if state.line.split_whitespace().count() == 1 && cli::is_prefix(state.line.trim()) {
            state.help = Some(Cli::command().render_help().to_string());
            return AppAction::None;
        }
        let args = match words(&state.line) {
            Ok(args) => args,
            Err(msg) => {
                state.error = Some(msg.into());
                return AppAction::None;
            }
        };
        let parsed =
            Cli::try_parse_from(std::iter::once("pku-tui").chain(args.iter().map(String::as_str)));
        match parsed {
            Err(err) => {
                state.scroll = 0;
                state.help = Some(if state.sensitive() && err.use_stderr() {
                    "参数无效。请在设置中修改凭据，或使用 --help 查看用法。".into()
                } else {
                    err.to_string()
                });
            }
            #[cfg(feature = "real")]
            Ok(parsed)
                if parsed.command.is_some()
                    && !parsed.demo
                    && !parsed.licenses
                    && !parsed.force
                    && parsed.otp_code.is_none() =>
            {
                if self.demo {
                    // Show the corresponding local fixture. Never invoke a real handler in demo.
                    let full = canonical(strip_prefix(&state.line));
                    let view = match full.as_str() {
                        "announcement list" => Some(View::Announcements),
                        "assignment list"
                        | "assignment list -a"
                        | "assignment list --all"
                        | "grades" => Some(View::Assignments),
                        "course-content list" => Some(View::CourseContent),
                        "video list" => Some(View::Downloads),
                        "coursetable" => Some(View::CourseTable),
                        "syllabus show" => Some(View::Enrollment),
                        "ta hw ls" => Some(View::TaGrading),
                        "config" | "cache" | "cache show" => Some(View::Settings),
                        _ => None,
                    };
                    if let Some(view) = view {
                        self.palette = None;
                        return self.navigate(view);
                    }
                    state.error = Some("演示模式仅提供本地列表和命令帮助".into());
                } else if state.sensitive()
                    && matches!(
                        parsed.command,
                        Some(crate::commands::Commands::Config { .. })
                    )
                {
                    if let Some(crate::commands::Commands::Config {
                        attr: Some(attr),
                        value,
                    }) = parsed.command
                        && let Some(option) = clap::ValueEnum::to_possible_value(&attr)
                        && parsed
                            .config
                            .as_ref()
                            .is_none_or(|p| p.to_string_lossy() == self.settings.config_path)
                    {
                        self.palette = None;
                        self.open_config_set_with_attr(option.get_name());
                        if let Some(value) = value
                            && let Some(form) = self.input.as_mut()
                        {
                            form.fields[0].value = value;
                        }
                        return AppAction::None;
                    }
                    state.error = Some("请打开相应配置文件的设置页编辑凭据".into());
                } else if state.confirm {
                    self.palette = None;
                    return AppAction::RunCommand(args);
                } else {
                    state.confirm = true;
                }
            }
            Ok(_) => state.error = Some("请输入命令，或使用 --help 查看用法".into()),
        }
        AppAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::MockDataSource;
    type Demo = App<MockDataSource>;

    fn key(app: &mut Demo, code: KeyCode) -> AppAction {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }
    fn type_line(app: &mut Demo, line: &str) {
        key(app, KeyCode::Char(':'));
        for ch in line.chars() {
            key(app, KeyCode::Char(ch));
        }
    }

    #[test]
    fn treats_paths_as_data_without_shell_expansion() {
        assert_eq!(
            words(r#"pku3b a sb id "D:\春季 学期\一.pdf" 'a & b.doc' "" "#).unwrap(),
            ["a", "sb", "id", r"D:\春季 学期\一.pdf", "a & b.doc", ""]
        );
        assert!(words("th search \"未闭合").is_err());
    }

    #[test]
    fn palette_owns_keys_and_can_open_views() {
        let mut app = Demo::new();
        app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
        key(&mut app, KeyCode::Char('q'));
        assert!(!app.should_quit());
        key(&mut app, KeyCode::Esc);
        type_line(&mut app, "设置");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.view(), View::Settings);
        type_line(&mut app, "a中b");
        key(&mut app, KeyCode::Left);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.palette.as_ref().unwrap().line, "ab");
    }

    #[cfg(feature = "real")]
    #[test]
    fn aliases_help_completion_and_explicit_execution() {
        let mut app = Demo::new();
        type_line(&mut app, "pku3b a l");
        key(&mut app, KeyCode::Tab);
        assert_eq!(app.palette.as_ref().unwrap().line, "assignment list ");
        key(&mut app, KeyCode::Esc);
        type_line(&mut app, "ta hw grade -h");
        key(&mut app, KeyCode::Enter);
        assert!(
            app.palette
                .as_ref()
                .unwrap()
                .help
                .as_ref()
                .unwrap()
                .contains("--student")
        );
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        type_line(&mut app, "pku3b cache clean");
        assert_eq!(key(&mut app, KeyCode::Enter), AppAction::None);
        assert!(app.palette.as_ref().unwrap().confirm);
        key(&mut app, KeyCode::Esc);
        assert!(!app.palette.as_ref().unwrap().confirm);
        key(&mut app, KeyCode::Enter);
        assert_eq!(
            key(&mut app, KeyCode::Enter),
            AppAction::RunCommand(vec!["cache".into(), "clean".into()])
        );
    }

    #[test]
    fn both_assignment_and_grade_queries_open_assignments() {
        for query in ["作业", "成绩"] {
            let mut app = Demo::new();
            type_line(&mut app, query);
            assert_eq!(
                key(&mut app, KeyCode::Enter),
                AppAction::LoadView(View::Assignments)
            );
            assert!(app.palette.is_none());
        }
    }

    #[cfg(feature = "real")]
    #[test]
    fn grades_command_previews_assignments_only_in_demo() {
        for query in ["grades", "pku3b g"] {
            let mut app = Demo::new();
            app.demo = true;
            type_line(&mut app, query);
            assert_eq!(
                key(&mut app, KeyCode::Enter),
                AppAction::LoadView(View::Assignments)
            );
            app.demo = false;
            type_line(&mut app, query);
            assert_eq!(key(&mut app, KeyCode::Enter), AppAction::None);
            assert!(app.palette.as_ref().unwrap().confirm);
            assert_eq!(
                key(&mut app, KeyCode::Enter),
                AppAction::RunCommand(words(query).unwrap())
            );
        }
    }

    #[cfg(feature = "real")]
    #[test]
    fn accepts_otp_flags_without_echoing_the_code() {
        let mut app = Demo::new();
        type_line(&mut app, "pku3b a --otp-code 123456 ls");
        assert!(app.palette.as_ref().unwrap().sensitive());
        assert_eq!(
            app.palette.as_ref().unwrap().masked_line(),
            "a --otp-code •••••• ls"
        );
        assert_eq!(key(&mut app, KeyCode::Enter), AppAction::None);
        assert!(app.palette.as_ref().unwrap().confirm);
        key(&mut app, KeyCode::Esc);
        assert!(!app.palette.as_ref().unwrap().confirm);
    }

    #[cfg(feature = "real")]
    #[test]
    fn demo_never_runs_a_command() {
        let mut app = Demo::new();
        app.demo = true;
        type_line(&mut app, "pku3b a ls -a");
        assert_eq!(
            key(&mut app, KeyCode::Enter),
            AppAction::LoadView(View::Assignments)
        );
        type_line(&mut app, "cache clean");
        for _ in 0..2 {
            assert_eq!(key(&mut app, KeyCode::Enter), AppAction::None);
        }
        assert!(app.palette.as_ref().unwrap().error.is_some());
        assert!(!app.palette.as_ref().unwrap().confirm);
    }

    #[cfg(feature = "real")]
    #[test]
    fn sensitive_config_goes_to_the_masked_editor() {
        let mut app = Demo::new();
        type_line(&mut app, "config bark.token fake-secret");
        assert!(app.palette.as_ref().unwrap().sensitive());
        assert_eq!(key(&mut app, KeyCode::Enter), AppAction::None);
        assert!(app.input.as_ref().unwrap().fields[0].secret);
        assert!(app.palette.is_none());
    }
}

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::layout;
use crate::app::{App, SettingsItem, course_display_title};
use crate::data::DataSource;
use crate::theme::{Theme, ThemeMode};

pub(super) fn render<D: DataSource>(frame: &mut Frame, area: Rect, app: &App<D>, theme: &Theme) {
    let item = app.selected_settings_item();
    let inner = super::pane_inner(area);
    let mut lines = vec![
        Line::styled(item.label(), theme.title_style()),
        Line::default(),
        Line::styled(item.hint(), theme.foreground_style()),
        Line::default(),
    ];
    let option = if app.settings_dropdown_item() == Some(item) {
        app.settings_dropdown_index()
    } else {
        app.current_settings_option_index(item)
    };
    let heading =
        |s: &'static str| Line::styled(s, theme.accent_soft_style().add_modifier(Modifier::BOLD));
    let path = |s: &str| {
        Line::styled(
            if s.is_empty() { "—" } else { s }.to_owned(),
            theme.muted_style(),
        )
    };
    let settings = app.settings();
    match item {
        SettingsItem::ShowCourseTerm | SettingsItem::Theme => {
            let mode = if item == SettingsItem::Theme {
                if option == 1 {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                }
            } else {
                app.theme_mode()
            };
            let sample = Theme::for_mode(mode);
            let show_term = if item == SettingsItem::ShowCourseTerm {
                option == 1
            } else {
                app.show_course_term()
            };
            lines.push(heading(if item == SettingsItem::Theme {
                if mode == ThemeMode::Light {
                    "浅色预览"
                } else {
                    "深色预览"
                }
            } else if show_term {
                "预览  ·  显示学期"
            } else {
                "预览  ·  隐藏学期"
            }));
            lines.push(Line::default());
            let intro = Paragraph::new(lines).wrap(Wrap { trim: true });
            let top = intro.line_count(inner.width) as u16;
            frame.render_widget(intro, inner);
            if top >= inner.height {
                return;
            }
            let rows = inner.height - top;
            let size = app
                .courses
                .len()
                .min(5)
                .min(rows.saturating_sub(1) as usize);
            let selected = app
                .courses
                .iter()
                .position(|c| Some(c) == app.selected_course())
                .unwrap_or(0);
            let first = selected
                .saturating_sub(size / 2)
                .min(app.courses.len().saturating_sub(size));
            let rect = Rect {
                y: inner.y + top,
                height: 1,
                ..inner
            };
            let title = if app.courses.is_empty() {
                " 暂无课程".to_string()
            } else {
                format!(" 课程  ·  {} 门", app.courses.len())
            };
            frame.render_widget(
                Paragraph::new(title).style(sample.base_style().fg(sample.accent)),
                rect,
            );
            for (i, course) in app.courses.iter().enumerate().skip(first).take(size) {
                let row = Rect {
                    y: rect.y + 1 + (i - first) as u16,
                    ..rect
                };
                let current = i == selected;
                let style = if current {
                    sample.selected_style()
                } else {
                    sample.base_style()
                };
                let name = course_display_title(course, show_term);
                let width = row.width.saturating_sub(4);
                let short = course_display_title(course, false);
                let title = if show_term
                    && layout::text_width(&name) > width
                    && let Some(term) = name.strip_prefix(&short)
                    && !term.is_empty()
                    && layout::text_width(term) + 3 <= width
                {
                    format!(
                        "{}{term}",
                        layout::fit(&short, width - layout::text_width(term))
                    )
                } else {
                    layout::fit(&name, width).into_owned()
                };
                frame.render_widget(
                    Paragraph::new(format!(" {} {title}", if current { "›" } else { " " }))
                        .style(style),
                    row,
                );
            }
            return;
        }
        SettingsItem::Username
        | SettingsItem::Password
        | SettingsItem::SecretBackend
        | SettingsItem::InitConfig => {
            let plain = if item == SettingsItem::SecretBackend {
                option == 1
            } else {
                settings.secret_backend.as_deref() == Some("plaintext")
            };
            if plain {
                lines.push(Line::styled("明文配置文件", theme.warning_style()));
                lines.push(Line::styled("密码以明文保存在本机。", theme.muted_style()));
            } else if settings.secret_backend.is_some()
                || app.settings_dropdown_item() == Some(SettingsItem::SecretBackend)
            {
                lines.push(heading("系统钥匙串"));
                lines.push(Line::styled("由操作系统保管密码。", theme.muted_style()));
            }
            lines.push(Line::default());
            lines.push(heading("配置文件"));
            lines.push(path(&settings.config_path));
        }
        SettingsItem::SystemPath => {
            if app.demo {
                lines.push(Line::styled(
                    "演示模式不会更改用户 PATH。",
                    theme.warning_style(),
                ));
                lines.push(Line::default());
            }
            lines.push(heading("程序目录"));
            lines.push(path(app.system_path.directory()));
            lines.push(Line::default());
            lines.push(Line::styled(
                format!("当前状态  ·  {}", app.system_path.label()),
                if app.system_path.enabled() {
                    theme.success_style()
                } else {
                    theme.foreground_style()
                },
            ));
            lines.push(Line::styled(
                "关闭时只移除本程序添加的目录。",
                theme.muted_style(),
            ));
        }
        SettingsItem::BarkToken | SettingsItem::BarkTest => {
            lines.push(heading("Bark 推送"));
            lines.push(service_state(settings.bark_enabled, theme));
            if !settings.bark_enabled {
                lines.push(Line::styled(
                    "请先填写 Bark 推送密钥。",
                    theme.muted_style(),
                ));
            }
        }
        SettingsItem::TtshituUsername
        | SettingsItem::TtshituPassword
        | SettingsItem::TtshituTest => {
            lines.push(heading("验证码识别"));
            lines.push(service_state(settings.ttshitu_enabled, theme));
            if !settings.ttshitu_enabled {
                lines.push(Line::styled(
                    "请先填写识图账号和密码。",
                    theme.muted_style(),
                ));
            }
        }
        SettingsItem::ClearCache => {
            lines.push(heading("可清理空间"));
            lines.push(Line::styled(
                app.settings_item_value(item),
                theme.title_style(),
            ));
            lines.push(Line::default());
            lines.push(heading("缓存目录"));
            lines.push(path(&settings.cache_dir));
            lines.push(Line::default());
            lines.push(Line::styled(
                "回放保存成功后会自动清理分片。",
                theme.muted_style(),
            ));
        }
        SettingsItem::Ffmpeg => {
            if let Some(file) = settings.ffmpeg_path.as_deref() {
                lines.push(heading("程序路径"));
                lines.push(path(file));
            } else {
                lines.push(heading("内置合并  ·  TS"));
                lines.push(Line::styled(
                    "如需将分片回放转为 MP4，可将 FFmpeg 加入 PATH，或用 PKU_TUI_FFMPEG 指定程序路径。",
                    theme.muted_style(),
                ));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn service_state(enabled: bool, theme: &Theme) -> Line<'static> {
    if enabled {
        Line::styled("● 已配置", theme.success_style())
    } else {
        Line::styled("○ 未配置", theme.muted_style())
    }
}

use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    Ink,
    Paper,
}

impl ThemeMode {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Light, Self::Ink, Self::Paper];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "未名 · 湖蓝",
            Self::Light => "燕园 · 朱墨",
            Self::Ink => "墨夜 · 石墨",
            Self::Paper => "素纸 · 青灰",
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::Light | Self::Paper)
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
            Self::Ink => Self::Paper,
            Self::Paper => Self::Ink,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub background: Color,
    pub panel: Color,
    pub foreground: Color,
    pub muted: Color,
    pub border: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
}

const fn rgb(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl Theme {
    pub fn for_mode(mode: ThemeMode) -> Self {
        // Surface, toolbar, text, caption, rule, accent, secondary, selection,
        // selected text, success, warning and error, in the same order for every theme.
        let [
            background,
            panel,
            foreground,
            muted,
            border,
            accent,
            accent_soft,
            selection_bg,
            selection_fg,
            success,
            warning,
            error,
        ] = match mode {
            ThemeMode::Dark => [
                0x0f1724, 0x172234, 0xe1e8f5, 0xa1b2cd, 0x465e80, 0x8ebdff, 0xb1c6f2, 0x243e65,
                0xf7faff, 0x9dd99e, 0xffc17e, 0xff9b94,
            ],
            ThemeMode::Light => [
                0xfcfbf7, 0xf4f2ec, 0x282724, 0x65635e, 0xd4cfc4, 0x943735, 0x74514a, 0xf1e3db,
                0x3c211e, 0x356451, 0x964508, 0xb33e47,
            ],
            ThemeMode::Ink => [
                0x161719, 0x202124, 0xe5e3de, 0xb2afa8, 0x484847, 0xe3c69a, 0xcbbfae, 0x3f3831,
                0xfff7e8, 0xadc8ac, 0xf3b67e, 0xf19a99,
            ],
            ThemeMode::Paper => [
                0xfafafa, 0xeff2f4, 0x222933, 0x596575, 0xc4cdd4, 0x34566d, 0x415f71, 0xdce6eb,
                0x1d3442, 0x396650, 0x914d15, 0xa23f4c,
            ],
        }
        .map(rgb);
        Self {
            background,
            panel,
            foreground,
            muted,
            border,
            accent,
            accent_soft,
            selection_bg,
            selection_fg,
            success,
            warning,
            error,
        }
    }

    pub fn dark() -> Self {
        Self::for_mode(ThemeMode::Dark)
    }
    #[cfg(test)]
    pub fn light() -> Self {
        Self::for_mode(ThemeMode::Light)
    }

    pub fn heading_style(&self) -> Style {
        self.foreground_style().add_modifier(Modifier::BOLD)
    }

    pub fn base_style(&self) -> Style {
        Style::default().bg(self.background).fg(self.foreground)
    }

    pub fn panel_style(&self) -> Style {
        Style::default().bg(self.panel).fg(self.foreground)
    }

    pub fn backdrop_style(&self) -> Style {
        self.base_style()
            .fg(blend_rgb(self.muted, self.background, 0.28))
            .remove_modifier(Modifier::BOLD | Modifier::UNDERLINED | Modifier::REVERSED)
    }

    pub fn title_style(&self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    pub fn progress_tip(&self, fraction: f32) -> Style {
        Style::default().fg(blend_rgb(self.border, self.accent, fraction))
    }

    pub fn border_style(&self) -> Style {
        Style::default().fg(self.border)
    }

    pub fn focus_border_style(&self) -> Style {
        Style::default().fg(self.accent)
    }

    pub fn selected_style(&self) -> Style {
        Style::default()
            .bg(self.selection_bg)
            .fg(self.selection_fg)
            .add_modifier(Modifier::BOLD)
    }

    pub fn active_tab_style(&self) -> Style {
        Style::default()
            .bg(self.accent)
            .fg(self.background)
            .add_modifier(Modifier::BOLD)
    }

    pub fn muted_style(&self) -> Style {
        Style::default().fg(self.muted)
    }

    pub fn foreground_style(&self) -> Style {
        Style::default().fg(self.foreground)
    }

    pub fn accent_style(&self) -> Style {
        Style::default().fg(self.accent)
    }

    pub fn accent_soft_style(&self) -> Style {
        Style::default().fg(self.accent_soft)
    }

    pub fn course_color(&self, seed: &str) -> Color {
        const DARK_PALETTE: [u32; 8] = [
            0xa1c4ce, 0xb6c9a8, 0xddc39f, 0xc6b5ce, 0xa8b8d4, 0xdeb0ab, 0xd2b59c, 0x9dc9ba,
        ];
        const LIGHT_PALETTE: [u32; 8] = [
            0x365c6b, 0x4a6343, 0x775729, 0x66526d, 0x425779, 0x794846, 0x754f37, 0x365f58,
        ];
        let mut hash = 1469598103934665603u64;
        for byte in seed.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(1099511628211);
        }
        let light = matches!(self.background, Color::Rgb(r, g, b) if u32::from(r) + u32::from(g) + u32::from(b) > 500);
        let palette = if light { &LIGHT_PALETTE } else { &DARK_PALETTE };
        rgb(palette[(hash as usize) % palette.len()])
    }

    pub fn course_block_style(&self, seed: &str, selected: bool) -> Style {
        let color = self.course_color(seed);
        let alpha = if selected { 0.30 } else { 0.17 };
        let background = blend_rgb(self.panel, color, alpha);
        let foreground = if selected { self.selection_fg } else { color };
        let modifier = if selected {
            Modifier::BOLD | Modifier::UNDERLINED
        } else {
            Modifier::empty()
        };
        Style::default()
            .fg(foreground)
            .bg(background)
            .add_modifier(modifier)
    }

    pub fn button_style(&self) -> Style {
        Style::default()
            .bg(self.selection_bg)
            .fg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    pub fn button_disabled_style(&self) -> Style {
        Style::default()
            .bg(self.selection_bg)
            .fg(self.muted)
            .add_modifier(Modifier::BOLD)
    }

    pub fn success_style(&self) -> Style {
        Style::default().fg(self.success)
    }

    pub fn grade_style(&self) -> Style {
        self.success_style().add_modifier(Modifier::BOLD)
    }

    pub fn warning_style(&self) -> Style {
        Style::default().fg(self.warning)
    }

    pub fn error_style(&self) -> Style {
        Style::default().fg(self.error)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

fn blend_rgb(base: Color, tint: Color, alpha: f32) -> Color {
    match (base, tint) {
        (Color::Rgb(br, bg, bb), Color::Rgb(tr, tg, tb)) => {
            let mix = |base: u8, tint: u8| -> u8 {
                ((f32::from(base) * (1.0 - alpha) + f32::from(tint) * alpha).round())
                    .clamp(0.0, 255.0) as u8
            };
            Color::Rgb(mix(br, tr), mix(bg, tg), mix(bb, tb))
        }
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::{Theme, ThemeMode};
    use ratatui::style::{Color, Modifier};

    #[test]
    fn theme_mode_toggles_between_dark_and_light() {
        assert_eq!(ThemeMode::Dark.toggled(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggled(), ThemeMode::Dark);
        assert_eq!(Theme::for_mode(ThemeMode::Dark), Theme::dark());
        assert_eq!(Theme::for_mode(ThemeMode::Light), Theme::light());
    }

    #[test]
    fn selection_is_bold_with_subtle_background() {
        for theme in ThemeMode::ALL.map(Theme::for_mode) {
            let style = theme.selected_style();
            assert_eq!(style.bg, Some(theme.selection_bg));
            assert_eq!(style.fg, Some(theme.selection_fg));
            assert!(style.add_modifier.contains(Modifier::BOLD));
            let active_tab = theme.active_tab_style();
            assert_eq!(active_tab.bg, Some(theme.accent));
            assert_eq!(active_tab.fg, Some(theme.background));
            assert!(active_tab.add_modifier.contains(Modifier::BOLD));
            assert!(!active_tab.add_modifier.contains(Modifier::UNDERLINED));
            assert_eq!(theme.focus_border_style().fg, Some(theme.accent));
        }
    }

    #[test]
    fn four_themes_keep_legible_text_and_distinct_accents() {
        fn luminance(c: Color) -> f64 {
            let Color::Rgb(r, g, b) = c else {
                panic!("expected RGB")
            };
            let linear = |x: u8| {
                let v = f64::from(x) / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        }
        for mode in ThemeMode::ALL {
            let t = Theme::for_mode(mode);
            for (fg, bg) in [
                (t.foreground, t.background),
                (t.muted, t.panel),
                (t.accent, t.background),
                (t.selection_fg, t.selection_bg),
                (t.warning, t.selection_bg),
                (t.success, t.selection_bg),
            ] {
                let (a, b) = (luminance(fg), luminance(bg));
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{mode:?} {fg:?} on {bg:?}"
                );
            }
            for c in 'A'..='H' {
                let block = t.course_block_style(&c.to_string(), false);
                let (a, b) = (luminance(block.fg.unwrap()), luminance(block.bg.unwrap()));
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{mode:?} {block:?}"
                );
            }
            assert_eq!(mode.toggled().toggled(), mode);
            assert_ne!(mode.toggled().is_light(), mode.is_light());
            let doc = toml::to_string(&crate::preferences::Preferences {
                theme: mode,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(
                toml::from_str::<crate::preferences::Preferences>(&doc)
                    .unwrap()
                    .theme,
                mode
            );
        }
    }

    #[test]
    fn error_color_is_muted_not_pure_red() {
        for theme in ThemeMode::ALL.map(Theme::for_mode) {
            assert_ne!(theme.error, Color::Red);
            assert_ne!(theme.error, Color::LightRed);
            if let Color::Rgb(red, green, blue) = theme.error {
                assert!(red > green && red > blue);
                assert!(green > 60 && blue > 60);
            } else {
                panic!("expected rgb error color");
            }
        }
    }

    #[test]
    fn course_block_colors_are_stable_and_tinted() {
        for theme in ThemeMode::ALL.map(Theme::for_mode) {
            let seed = "数据结构:1:1:2";
            let color = theme.course_color(seed);
            assert_eq!(color, theme.course_color(seed));
            let style = theme.course_block_style(seed, false);
            assert_eq!(style.fg, Some(color));
            assert!(style.bg.is_some());
            assert_ne!(style.bg, Some(theme.panel));
            let selected = theme.course_block_style(seed, true);
            assert!(selected.add_modifier.contains(Modifier::UNDERLINED));
        }
    }
}

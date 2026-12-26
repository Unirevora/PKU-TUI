use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Dark => "深色",
            ThemeMode::Light => "浅色",
        }
    }

    pub fn toggled(self) -> ThemeMode {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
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

impl Theme {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            background: Color::Rgb(15, 23, 36),
            panel: Color::Rgb(23, 34, 52),
            foreground: Color::Rgb(225, 232, 245),
            muted: Color::Rgb(161, 178, 205),
            border: Color::Rgb(70, 94, 128),
            accent: Color::Rgb(142, 189, 255),
            accent_soft: Color::Rgb(177, 198, 242),
            selection_bg: Color::Rgb(36, 62, 101),
            selection_fg: Color::Rgb(247, 250, 255),
            success: Color::Rgb(157, 217, 158),
            warning: Color::Rgb(255, 193, 126),
            error: Color::Rgb(255, 155, 148),
        }
    }

    pub fn light() -> Self {
        Self {
            background: Color::Rgb(246, 248, 252),
            panel: Color::Rgb(255, 255, 255),
            foreground: Color::Rgb(32, 47, 73),
            muted: Color::Rgb(82, 101, 133),
            border: Color::Rgb(168, 186, 215),
            accent: Color::Rgb(33, 82, 165),
            accent_soft: Color::Rgb(65, 87, 145),
            selection_bg: Color::Rgb(219, 233, 255),
            selection_fg: Color::Rgb(21, 53, 106),
            success: Color::Rgb(43, 104, 56),
            warning: Color::Rgb(156, 75, 14),
            error: Color::Rgb(170, 61, 64),
        }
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
        const DARK_PALETTE: [Color; 8] = [
            Color::Rgb(133, 180, 251),
            Color::Rgb(152, 204, 131),
            Color::Rgb(225, 190, 115),
            Color::Rgb(205, 140, 225),
            Color::Rgb(163, 180, 240),
            Color::Rgb(235, 135, 145),
            Color::Rgb(225, 160, 105),
            Color::Rgb(165, 150, 235),
        ];
        const LIGHT_PALETTE: [Color; 8] = [
            Color::Rgb(35, 100, 180),
            Color::Rgb(55, 113, 50),
            Color::Rgb(145, 100, 10),
            Color::Rgb(120, 65, 155),
            Color::Rgb(64, 83, 153),
            Color::Rgb(170, 60, 70),
            Color::Rgb(170, 90, 30),
            Color::Rgb(85, 70, 170),
        ];
        let mut hash = 1469598103934665603u64;
        for byte in seed.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(1099511628211);
        }
        let light = matches!(self.background, Color::Rgb(r, g, b) if u32::from(r) + u32::from(g) + u32::from(b) > 500);
        let palette = if light { &LIGHT_PALETTE } else { &DARK_PALETTE };
        palette[(hash as usize) % palette.len()]
    }

    pub fn course_block_style(&self, seed: &str, selected: bool) -> Style {
        let color = self.course_color(seed);
        let alpha = if selected { 0.34 } else { 0.12 };
        let background = blend_rgb(self.panel, color, alpha);
        let foreground = if selected { self.selection_fg } else { color };
        let modifier = if selected {
            Modifier::BOLD | Modifier::UNDERLINED
        } else {
            Modifier::BOLD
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
        for theme in [Theme::dark(), Theme::light()] {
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
    fn accent_and_selection_stay_in_the_blue_palette() {
        for theme in [Theme::dark(), Theme::light()] {
            for color in [theme.accent, theme.accent_soft, theme.selection_bg] {
                let Color::Rgb(red, green, blue) = color else {
                    panic!("expected RGB");
                };
                assert!(
                    red < green && green < blue && blue - green >= 16,
                    "{color:?}"
                );
            }
        }
    }

    #[test]
    fn error_color_is_muted_not_pure_red() {
        for theme in [Theme::dark(), Theme::light()] {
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
        for theme in [Theme::dark(), Theme::light()] {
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

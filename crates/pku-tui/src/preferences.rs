use std::path::PathBuf;

fn preferences_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|base| {
            PathBuf::from(base)
                .join("sshwy")
                .join("pku3b")
                .join("config")
                .join("pku-tui.toml")
        })
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|base| base.join("pku-tui").join("preferences.toml"))
    }
}

#[derive(Default, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Preferences {
    pub show_course_term: bool,
    pub theme: crate::theme::ThemeMode,
}

impl Preferences {
    pub fn load() -> Self {
        preferences_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        use anyhow::Context;
        use std::io::Write;
        let path = preferences_path().context("找不到用户设置目录")?;
        let dir = path.parent().context("缺少设置目录")?;
        std::fs::create_dir_all(dir)?;
        let mut pending = tempfile::NamedTempFile::new_in(dir)?;
        pending.write_all(toml::to_string(self)?.as_bytes())?;
        pending.persist(&path)?;
        Ok(())
    }
}

#[test]
fn legacy_preferences_preserve_course_term_and_default_to_dark() {
    use crate::theme::ThemeMode;
    let mut prefs: Preferences = toml::from_str("show_course_term = true").unwrap();
    assert!(prefs.show_course_term);
    assert_eq!(prefs.theme, ThemeMode::Dark);
    prefs.theme = ThemeMode::Light;
    assert_eq!(
        toml::from_str::<Preferences>(&toml::to_string(&prefs).unwrap()).unwrap(),
        prefs
    );
}

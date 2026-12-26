use anyhow::Context as _;
use compio::fs;
use std::path::Path;

const KEYRING_SERVICE: &str = "org.sshwy.pku3b";

#[derive(serde::Deserialize, serde::Serialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum SecretBackend {
    #[default]
    Plaintext,
    Keyring,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub struct Config {
    pub username: String,
    #[serde(default)]
    pub password: String,
    pub ttshitu: Option<TTShiTuConfig>,
    pub bark: Option<BarkConfig>,
    #[serde(default)]
    pub secret_backend: SecretBackend,

    pub auto_supplement: Option<Vec<SupplementCourseConfig>>,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub struct SupplementCourseConfig {
    pub page_id: usize,
    pub name: String,
    pub teacher: String,
    pub class_id: String,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub struct TTShiTuConfig {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub struct BarkConfig {
    #[serde(default)]
    pub token: String,
}

/// Build the config written by `pku-tui init`: only the IAAA credentials change, other
/// settings (TT 识图, Bark, 补选列表, secret backend) are kept from `existing`.
pub fn init_config(existing: Option<Config>, username: String, password: String) -> Config {
    match existing {
        Some(cfg) => Config {
            username,
            password,
            ..cfg
        },
        None => Config {
            username,
            password,
            ttshitu: None,
            bark: None,
            secret_backend: SecretBackend::Plaintext,
            auto_supplement: None,
        },
    }
}

impl Config {
    pub fn redacted(&self) -> Self {
        let mut cfg = self.clone();
        cfg.redact_for_storage();
        cfg
    }

    pub fn display(&self, attr: ConfigAttrs, buf: &mut Vec<u8>) -> anyhow::Result<()> {
        use std::io::Write as _;
        match attr {
            ConfigAttrs::Username => writeln!(buf, "{}", self.username)?,
            ConfigAttrs::Password => writeln!(buf, "{}", self.password)?,
            ConfigAttrs::TTShiTuUsername => {
                if let Some(tt) = &self.ttshitu {
                    writeln!(buf, "{}", tt.username)?
                } else {
                    writeln!(buf, "<not set>")?
                }
            }
            ConfigAttrs::TTShiTuPassword => {
                if let Some(tt) = &self.ttshitu {
                    writeln!(buf, "{}", tt.password)?
                } else {
                    writeln!(buf, "<not set>")?
                }
            }
            ConfigAttrs::BarkToken => {
                if let Some(bark) = &self.bark {
                    writeln!(buf, "{}", bark.token)?
                } else {
                    writeln!(buf, "<not set>")?
                }
            }
            ConfigAttrs::SecretBackend => {
                let backend = match self.secret_backend {
                    SecretBackend::Plaintext => "plaintext",
                    SecretBackend::Keyring => "keyring",
                };
                writeln!(buf, "{backend}")?
            }
        };
        Ok(())
    }

    pub fn update(&mut self, attr: ConfigAttrs, value: String) -> anyhow::Result<()> {
        match attr {
            ConfigAttrs::Username => self.username = value,
            ConfigAttrs::Password => self.password = value,
            ConfigAttrs::TTShiTuUsername => {
                if let Some(tt) = &mut self.ttshitu {
                    tt.username = value
                } else {
                    self.ttshitu = Some(TTShiTuConfig {
                        username: value,
                        password: String::new(),
                    })
                }
            }
            ConfigAttrs::TTShiTuPassword => {
                if let Some(tt) = &mut self.ttshitu {
                    tt.password = value
                } else {
                    self.ttshitu = Some(TTShiTuConfig {
                        username: String::new(),
                        password: value,
                    })
                }
            }
            ConfigAttrs::BarkToken => self.bark = Some(BarkConfig { token: value }),
            ConfigAttrs::SecretBackend => {
                self.secret_backend = match value.to_ascii_lowercase().as_str() {
                    "plaintext" => SecretBackend::Plaintext,
                    "keyring" => SecretBackend::Keyring,
                    _ => anyhow::bail!(
                        "invalid secret backend: {value} (expected: plaintext | keyring)"
                    ),
                };
            }
        }

        Ok(())
    }

    fn keyring_account(path: &Path, key: &str) -> String {
        let path = path
            .canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned();
        format!("config:{path}:{key}")
    }

    fn keyring_set(path: &Path, key: &str, value: &str) -> anyhow::Result<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, &Self::keyring_account(path, key))?;
        entry.set_password(value)?;
        Ok(())
    }

    fn keyring_get(path: &Path, key: &str) -> anyhow::Result<Option<String>> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, &Self::keyring_account(path, key))?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn keyring_get_required(path: &Path, key: &str) -> anyhow::Result<String> {
        Self::keyring_get(path, key)?
            .with_context(|| format!("secret `{key}` not found in keyring"))
    }

    fn keyring_delete(path: &Path, key: &str) -> anyhow::Result<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, &Self::keyring_account(path, key))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn sync_to_keyring(&self, path: &Path) -> anyhow::Result<()> {
        Self::keyring_set(path, "password", &self.password)?;
        if let Some(tt) = &self.ttshitu {
            Self::keyring_set(path, "ttshitu.username", &tt.username)?;
            Self::keyring_set(path, "ttshitu.password", &tt.password)?;
        }
        if let Some(bark) = &self.bark {
            Self::keyring_set(path, "bark.token", &bark.token)?;
        }
        Ok(())
    }

    fn fill_from_keyring(&mut self, path: &Path) -> anyhow::Result<()> {
        self.password = Self::keyring_get_required(path, "password")?;
        if let Some(tt) = &mut self.ttshitu {
            tt.username = Self::keyring_get_required(path, "ttshitu.username")?;
            tt.password = Self::keyring_get_required(path, "ttshitu.password")?;
        }
        if let Some(bark) = &mut self.bark {
            bark.token = Self::keyring_get_required(path, "bark.token")?;
        }
        Ok(())
    }

    fn remove_from_keyring(path: &Path) {
        for key in [
            "password",
            "ttshitu.username",
            "ttshitu.password",
            "bark.token",
        ] {
            if let Err(e) = Self::keyring_delete(path, key) {
                log::warn!("failed to remove keyring secret `{key}`: {e:#}");
            }
        }
    }

    fn redact_for_storage(&mut self) {
        self.password.clear();
        if let Some(tt) = &mut self.ttshitu {
            tt.username.clear();
            tt.password.clear();
        }
        if let Some(bark) = &mut self.bark {
            bark.token.clear();
        }
    }
}

#[derive(Debug, Clone)]
pub enum ConfigAttrs {
    Username,
    Password,
    TTShiTuUsername,
    TTShiTuPassword,
    BarkToken,
    SecretBackend,
}

impl clap::ValueEnum for ConfigAttrs {
    fn value_variants<'a>() -> &'a [Self] {
        &[
            Self::Username,
            Self::Password,
            Self::TTShiTuUsername,
            Self::TTShiTuPassword,
            Self::BarkToken,
            Self::SecretBackend,
        ]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self {
            Self::Username => Some(clap::builder::PossibleValue::new("username")),
            Self::Password => Some(clap::builder::PossibleValue::new("password")),
            Self::TTShiTuUsername => Some(clap::builder::PossibleValue::new("ttshitu.username")),
            Self::TTShiTuPassword => Some(clap::builder::PossibleValue::new("ttshitu.password")),
            Self::BarkToken => Some(clap::builder::PossibleValue::new("bark.token")),
            Self::SecretBackend => Some(clap::builder::PossibleValue::new("secret-backend")),
        }
    }
}

/// Reads the configuration from the specified file path asynchronously.
///
/// # Errors
///
/// This function will return an error if:
/// - The file does not exist.
/// - The file cannot be opened.
/// - The file contents cannot be read.
/// - The file contents cannot be parsed as TOML.
///
pub async fn read_cfg(path: impl AsRef<std::path::Path>) -> anyhow::Result<Config> {
    let path = path.as_ref();

    if !path.exists() {
        anyhow::bail!("file not found");
    }

    let buffer = fs::read(path).await?;
    let content = String::from_utf8(buffer)?;
    let mut cfg: Config = toml::from_str(&content)
        .map_err(|error| anyhow::anyhow!("配置文件解析失败：{}", error.message()))?;
    if matches!(cfg.secret_backend, SecretBackend::Keyring) {
        cfg.fill_from_keyring(path)?;
    }

    Ok(cfg)
}

pub async fn write_cfg(path: impl AsRef<std::path::Path>, cfg: &Config) -> anyhow::Result<()> {
    let path = path.as_ref();
    // Create the parent directory if it does not exist
    if let Some(par) = path.parent()
        && !par.exists()
    {
        fs::create_dir_all(par).await?;
    }

    let cfg_to_write = if matches!(cfg.secret_backend, SecretBackend::Keyring) {
        cfg.sync_to_keyring(path)?;
        cfg.redacted()
    } else {
        cfg.clone()
    };

    let content = toml::to_string(&cfg_to_write)?;
    crate::campus::utils::write_private(path, content.as_bytes())?;
    if matches!(cfg.secret_backend, SecretBackend::Plaintext) {
        Config::remove_from_keyring(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_config_keeps_other_settings() {
        let existing = Config {
            username: "old".into(),
            password: "old-pass".into(),
            ttshitu: Some(TTShiTuConfig {
                username: "tt".into(),
                password: "tt-pass".into(),
            }),
            bark: Some(BarkConfig {
                token: "bark".into(),
            }),
            secret_backend: SecretBackend::Keyring,
            auto_supplement: Some(Vec::new()),
        };

        let cfg = init_config(Some(existing), "new".into(), "new-pass".into());

        assert_eq!(cfg.username, "new");
        assert_eq!(cfg.password, "new-pass");
        assert_eq!(cfg.ttshitu.unwrap().username, "tt");
        assert_eq!(cfg.bark.unwrap().token, "bark");
        assert!(matches!(cfg.secret_backend, SecretBackend::Keyring));
        assert!(cfg.auto_supplement.is_some());
    }

    #[test]
    fn init_config_without_existing_uses_defaults() {
        let cfg = init_config(None, "new".into(), "new-pass".into());

        assert_eq!(cfg.username, "new");
        assert_eq!(cfg.password, "new-pass");
        assert!(cfg.ttshitu.is_none());
        assert!(cfg.bark.is_none());
        assert!(matches!(cfg.secret_backend, SecretBackend::Plaintext));
        assert!(cfg.auto_supplement.is_none());
    }
}

//! Windows user PATH. Never copy the merged process PATH back into HKCU.
use anyhow::{Result, ensure};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Off,
    Managed,
    External,
}

pub(crate) struct PathSetting {
    directory: String,
    state: Option<State>,
}

impl PathSetting {
    pub(crate) fn read() -> Self {
        let directory = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.to_str()?.to_owned()))
            .unwrap_or_default();
        #[cfg(windows)]
        let state = windows::query(&directory).ok();
        #[cfg(not(windows))]
        let state = None;
        Self { directory, state }
    }

    pub(crate) fn directory(&self) -> &str {
        &self.directory
    }

    pub(crate) fn enabled(&self) -> bool {
        matches!(self.state, Some(State::Managed | State::External))
    }

    pub(crate) fn label(&self) -> &'static str {
        match self.state {
            Some(State::Off) => "关闭",
            Some(State::Managed) => "开启",
            Some(State::External) => "已有配置",
            None => "不可用",
        }
    }

    pub(crate) fn set(&mut self, enabled: bool) -> Result<&'static str> {
        ensure!(!cfg!(test), "测试期间禁止修改用户 PATH");
        #[cfg(windows)]
        {
            let result = windows::update(&self.directory, enabled);
            *self = Self::read();
            let changed = result?;
            ensure!(
                self.state.is_some() && self.enabled() == enabled,
                "未能核实最新设置，请刷新"
            );
            Ok(match (changed, enabled) {
                (false, _) => "用户 PATH 无需更改",
                (true, true) => "已加入用户 PATH，请重开终端",
                (true, false) => "已从用户 PATH 移除，请重开终端",
            })
        }
        #[cfg(not(windows))]
        {
            let _ = enabled;
            anyhow::bail!("此选项仅适用于 Windows")
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_registry::{CURRENT_USER, Key, Transaction, Type, Value};
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    const OWNERS: &str = r"Software\PKU-TUI\PathEntries";
    // One DWORD per installation directory records how to restore the original separator.
    const MISSING: u32 = 1;
    const NORMAL: u32 = 2;
    const TERMINATED: u32 = 3;

    fn optional<T>(result: windows_registry::Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND).
            Err(e) if matches!(e.code().0 as u32, 0x8007_0002 | 0x8007_0003) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn expand(path: &str) -> Result<String> {
        let input: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut output = vec![0; 32768];
        // SAFETY: input is NUL-terminated and output has the indicated capacity.
        let len = unsafe {
            ExpandEnvironmentStringsW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32)
        } as usize;
        ensure!(
            len > 0 && len <= output.len(),
            "展开用户 PATH 失败或长度超限"
        );
        Ok(String::from_utf16(&output[..len - 1])?)
    }

    fn normalized(entry: &str) -> String {
        entry
            .trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_uppercase()
    }

    struct Snapshot {
        path: Option<String>,
        kind: Type,
        owner: Option<u32>,
    }

    impl Snapshot {
        fn read(env: Option<&Key>, owners: Option<&Key>, dir: &str) -> Result<Self> {
            ensure!(
                !dir.is_empty() && !dir.contains([';', '%']),
                "程序目录为空，或含有分号、百分号"
            );
            let value = env
                .map(|key| optional(key.get_value("Path")))
                .transpose()?
                .flatten();
            let owner = owners
                .map(|key| optional(key.get_u32(dir)))
                .transpose()?
                .flatten();
            let kind = value.as_ref().map_or(Type::ExpandString, Value::ty);
            ensure!(
                !value.as_ref().is_some_and(|v| v.len() % 2 != 0),
                "用户 PATH 编码无效"
            );
            let path = value.map(String::try_from).transpose()?;
            ensure!(
                !path.as_deref().is_some_and(|s| s.contains('\0')),
                "用户 PATH 包含无效字符"
            );
            Ok(Self { path, kind, owner })
        }

        fn state(&self, dir: &str) -> Result<State> {
            let raw = self.path.as_deref().unwrap_or_default();
            let expanded;
            let path = if self.kind == Type::ExpandString && raw.contains('%') {
                expanded = expand(raw)?;
                expanded.as_str()
            } else {
                raw
            };
            let target = normalized(dir);
            let mut matches = path.split(';').filter(|entry| normalized(entry) == target);
            if matches.next().is_none() {
                return Ok(State::Off);
            }
            // A user-supplied, edited or ambiguous entry must survive an attempted removal.
            let owned = matches!(self.owner, Some(MISSING | NORMAL | TERMINATED))
                && matches.next().is_none()
                && raw.split(';').any(|entry| entry == dir);
            Ok(if owned {
                State::Managed
            } else {
                State::External
            })
        }

        fn change(&mut self, dir: &str, enabled: bool) -> Result<bool> {
            let state = self.state(dir)?;
            if enabled == (state != State::Off) {
                return Ok(false);
            }
            ensure!(
                state != State::External,
                "此目录由外部添加或修改，已保留原项"
            );
            let raw = self.path.as_deref().unwrap_or_default();
            if enabled {
                let mut path = raw.to_owned();
                self.owner = Some(if self.path.is_none() {
                    MISSING
                } else if raw.ends_with(';') {
                    TERMINATED
                } else {
                    if !raw.is_empty() {
                        path.push(';');
                    }
                    NORMAL
                });
                path.push_str(dir);
                ensure!(path.encode_utf16().count() < 32767, "用户 PATH 长度超限");
                if self.kind == Type::ExpandString && path.contains('%') {
                    ensure!(
                        expand(&path)?.encode_utf16().count() < 32767,
                        "用户 PATH 展开后长度超限"
                    );
                }
                self.path = Some(path);
            } else {
                let mut entries: Vec<_> = raw.split(';').collect();
                let index = entries.iter().position(|&s| s == dir).unwrap();
                let restore_separator =
                    self.owner == Some(TERMINATED) && index + 1 == entries.len();
                entries.remove(index);
                let mut path = entries.join(";");
                if restore_separator && index > 0 {
                    path.push(';');
                }
                self.path = (!entries.is_empty() || self.owner != Some(MISSING)).then_some(path);
                self.owner = None;
            }
            Ok(true)
        }
    }

    pub(super) fn query(dir: &str) -> Result<State> {
        let env = optional(CURRENT_USER.open("Environment"))?;
        let owners = optional(CURRENT_USER.open(OWNERS))?;
        Snapshot::read(env.as_ref(), owners.as_ref(), dir)?.state(dir)
    }

    pub(super) fn update(dir: &str, enabled: bool) -> Result<bool> {
        // Commit the PATH and its ownership marker together, or neither.
        let tx = Transaction::new()?;
        let mut opts = CURRENT_USER.options();
        opts.read().write().create().transaction(&tx);
        let env = opts.open("Environment")?;
        let owners = opts.open(OWNERS)?;
        let mut snapshot = Snapshot::read(Some(&env), Some(&owners), dir)?;
        if !snapshot.change(dir, enabled)? {
            return Ok(false);
        }
        match snapshot.path.as_deref() {
            Some(path) => {
                let mut value = Value::from(path);
                value.set_ty(snapshot.kind);
                env.set_value("Path", &value)?;
            }
            None => env.remove_value("Path")?,
        }
        match snapshot.owner {
            Some(marker) => owners.set_u32(dir, marker)?,
            None => owners.remove_value(dir)?,
        }
        tx.commit()?;
        // A slow window should not block the TUI event loop.
        let _ = std::thread::Builder::new().spawn(|| {
            // SAFETY: the system message takes a static, NUL-terminated UTF-16 string.
            unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    0,
                    windows_sys::w!("Environment") as isize,
                    SMTO_ABORTIFHUNG,
                    1000,
                    std::ptr::null_mut(),
                );
            }
        });
        Ok(true)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        const DIR: &str = r"D:\北大 应用\bin";

        fn snapshot(path: Option<&str>, kind: Type) -> Snapshot {
            Snapshot {
                path: path.map(str::to_owned),
                kind,
                owner: None,
            }
        }

        #[test]
        fn toggling_is_idempotent_and_restores_original_value_and_type() {
            for kind in [Type::String, Type::ExpandString] {
                for baseline in [
                    None,
                    Some(""),
                    Some(r"%USERPROFILE%\bin;C:\tools"),
                    Some(r"C:\tools;;"),
                ] {
                    let mut data = snapshot(baseline, kind);
                    assert!(data.change(DIR, true).unwrap());
                    assert!(!data.change(DIR, true).unwrap());
                    assert_eq!(data.path.as_deref().unwrap().matches(DIR).count(), 1);
                    assert!(data.change(DIR, false).unwrap());
                    assert!(!data.change(DIR, false).unwrap());
                    assert_eq!(data.path.as_deref(), baseline);
                    assert_eq!(data.kind, kind);
                    assert_eq!(data.owner, None);
                }
            }
        }

        #[test]
        fn manually_added_or_edited_entries_are_preserved() {
            let path = r#"C:\tools;"d:/北大 应用/BIN/";%USERPROFILE%\bin"#;
            let mut data = snapshot(Some(path), Type::ExpandString);
            assert!(!data.change(DIR, true).unwrap());
            assert!(data.change(DIR, false).is_err());
            data.owner = Some(NORMAL);
            assert!(data.change(DIR, false).is_err());
            assert_eq!(data.path.as_deref(), Some(path));
            let mut expanded = snapshot(Some(r"%USERPROFILE%\bin"), Type::ExpandString);
            let target = expand(r"%USERPROFILE%\bin").unwrap();
            assert!(!expanded.change(&target, true).unwrap());
        }

        #[test]
        fn removing_one_directory_preserves_entries_added_later() {
            let mut data = snapshot(Some(r"C:\tools"), Type::String);
            data.change(DIR, true).unwrap();
            data.path.as_mut().unwrap().push_str(r";C:\tools2");
            data.change(DIR, false).unwrap();
            assert_eq!(data.path.as_deref(), Some(r"C:\tools;C:\tools2"));
        }

        #[test]
        fn unsafe_names_and_ambiguous_duplicates_fail_closed() {
            for dir in ["", r"C:\A;B", r"C:\%HOME%"] {
                assert!(Snapshot::read(None, None, dir).is_err());
            }
            let path = format!("{DIR};{DIR}");
            let mut data = snapshot(Some(&path), Type::String);
            data.owner = Some(NORMAL);
            assert!(data.change(DIR, false).is_err());
            assert_eq!(data.path.as_deref(), Some(path.as_str()));
        }
    }
}

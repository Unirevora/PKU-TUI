//! 处理教学网（服务端）给出的文件名，再用于本地路径。

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

/// 把服务端给出的名字（附件名、学生上传的文件名、课程或作业标题等）变成一个安全的
/// 文件名：路径分隔符、Windows 不允许的字符和控制字符替换为 `_`，因此结果不会跳出
/// 目标目录；空名、`.`、`..` 变为 `_`。
pub fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows 不允许文件名以点或空格结尾；`.` 和 `..` 也因此变为空
    let s = s.trim_start().trim_end_matches(['.', ' ']);
    if s.is_empty() {
        "_".to_owned()
    } else if is_windows_device_name(s) {
        format!("_{s}")
    } else {
        s.to_owned()
    }
}

/// Windows 保留的设备名（`CON`、`NUL`、`COM1` 等，不区分大小写、可带扩展名）不能用作文件名
fn is_windows_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// Strip query parameters before decoding, then sanitize decoded separators.
pub fn from_url(uri: &str) -> String {
    let path = uri.split(['?', '#']).next().unwrap_or_default();
    let name = path
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("attachment");
    sanitize(&percent_encoding::percent_decode_str(name).decode_utf8_lossy())
}

/// An inline link may have a caption instead of a filename. Prefer the server's
/// UTF-8 filename, then a real filename over a caption or an opaque WebDAV id.
pub(crate) fn response_name(response: &cyper::Response, label: &str) -> String {
    if let Some(disposition) = response.headers().get(http::header::CONTENT_DISPOSITION)
        && let Ok(value) = std::str::from_utf8(disposition.as_bytes())
        && let Some(name) = disposition_name(value)
    {
        return name;
    }
    let from_path = from_url(response.url().as_str());
    if label.trim().is_empty()
        || (Path::new(label).extension().is_none() && Path::new(&from_path).extension().is_some())
    {
        from_path
    } else {
        sanitize(label)
    }
}

fn disposition_name(value: &str) -> Option<String> {
    let mut fallback = None;
    for pair in value.split(';').skip(1) {
        let Some((key, value)) = pair.trim().split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        if key.trim().eq_ignore_ascii_case("filename*")
            && let Some((charset, rest)) = value.split_once('\'')
            && charset.eq_ignore_ascii_case("utf-8")
            && let Some((_, name)) = rest.split_once('\'')
            && !name.is_empty()
        {
            return Some(sanitize(
                &percent_encoding::percent_decode_str(name).decode_utf8_lossy(),
            ));
        }
        if key.trim().eq_ignore_ascii_case("filename") && !value.is_empty() {
            fallback = Some(sanitize(
                &percent_encoding::percent_decode_str(value).decode_utf8_lossy(),
            ));
        }
    }
    fallback
}

fn same_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    let meta = b.symlink_metadata()?;
    if !meta.is_file() || a.metadata()?.len() != meta.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut left, mut right) = ([0; 32768], [0; 32768]);
    loop {
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right)? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}

/// Install a complete download without overwriting an existing file. Compare
/// duplicates in chunks so a large handout never needs to fit in memory.
pub(crate) fn persist_new(
    mut temp: tempfile::TempPath,
    dir: &Path,
    name: &str,
) -> std::io::Result<Option<PathBuf>> {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    let mut path = dir.join(name);
    let mut index = 0;
    loop {
        match temp.persist_noclobber(&path) {
            Ok(()) => return Ok(Some(path)),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                temp = e.path;
                if same_contents(&temp, &path).unwrap_or(false) {
                    return Ok(None);
                }
                index += 1;
                path = dir.join(format!("{stem} ({index}){ext}"));
            }
            Err(e) => return Err(e.error),
        }
    }
}

#[test]
fn names_never_include_signed_query_parameters() {
    assert_eq!(
        from_url("https://example.com/abc%2F%E6%96%87.pdf?key=secret#fragment"),
        "abc_文.pdf"
    );
}

/// 把 `data` 以 `name` 为名存到 `dir`，不覆盖已有文件，返回写入的路径：
///
/// - 同名文件已存在且内容相同时不再写入，返回 `None`；
/// - 内容不同时依次改用 `name (1).ext`、`name (2).ext`……
pub fn save_new(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<Option<PathBuf>> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(data)?;
    persist_new(temp.into_temp_path(), dir, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_headers_prefer_utf8_and_cannot_escape_the_directory() {
        assert_eq!(
            disposition_name(
                "attachment; filename=fall.pdf; filename*=UTF-8''..%2F%E8%AE%B2%E4%B9%89.pdf"
            )
            .as_deref(),
            Some(".._讲义.pdf")
        );
        assert_eq!(
            disposition_name("attachment; filename=\"CON.txt\"").as_deref(),
            Some("_CON.txt")
        );
    }

    #[test]
    fn save_new_skips_same_content_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("pku3b-save-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, data: &[u8]| save_new(&dir, name, data).unwrap();

        assert_eq!(save("a.pdf", b"v1"), Some(dir.join("a.pdf")));
        // 重复下载：内容相同，跳过
        assert_eq!(save("a.pdf", b"v1"), None);
        // 同名但内容不同：另存，原文件不变
        assert_eq!(save("a.pdf", b"v2"), Some(dir.join("a (1).pdf")));
        assert_eq!(save("a.pdf", b"v2"), None);
        assert_eq!(save("a.pdf", b"v3"), Some(dir.join("a (2).pdf")));
        assert_eq!(std::fs::read(dir.join("a.pdf")).unwrap(), b"v1");
        assert_eq!(std::fs::read(dir.join("a (1).pdf")).unwrap(), b"v2");

        assert_eq!(save("noext", b"x"), Some(dir.join("noext")));
        assert_eq!(save("noext", b"y"), Some(dir.join("noext (1)")));
        assert_eq!(save(".rc", b"x"), Some(dir.join(".rc")));
        assert_eq!(save(".rc", b"y"), Some(dir.join(".rc (1)")));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sanitize_removes_path_separators() {
        assert_eq!(sanitize("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(sanitize(r"a\b"), "a_b");
        assert_eq!(sanitize("/abs/report.pdf"), "_abs_report.pdf");
    }

    #[test]
    fn sanitize_replaces_characters_invalid_on_windows() {
        assert_eq!(sanitize("a:b*c?d\"e<f>g|h"), "a_b_c_d_e_f_g_h");
        assert_eq!(sanitize("tab\there"), "tab_here");
    }

    #[test]
    fn sanitize_keeps_normal_names() {
        assert_eq!(sanitize("实验报告 v2.pdf"), "实验报告 v2.pdf");
        assert_eq!(sanitize(".hidden"), ".hidden");
    }

    #[test]
    fn sanitize_never_returns_special_names() {
        assert_eq!(sanitize(""), "_");
        assert_eq!(sanitize("  "), "_");
        assert_eq!(sanitize("."), "_");
        assert_eq!(sanitize(".."), "_");
        // Windows 不允许结尾的点和空格
        assert_eq!(sanitize("name. "), "name");
        assert_eq!(sanitize("con"), "_con");
        assert_eq!(sanitize("NUL.txt"), "_NUL.txt");
        assert_eq!(sanitize("com1.tar.gz"), "_com1.tar.gz");
        assert_eq!(sanitize("console.log"), "console.log");
    }
}

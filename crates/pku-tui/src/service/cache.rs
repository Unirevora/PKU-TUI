//! Cache directories can also contain saved submissions, credentials and user
//! files (especially with --cache-dir). Only manage recognized cache entries.
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

fn hash_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn byte_cache(name: &str) -> bool {
    name.strip_prefix("with_cache_bytes-")
        .is_some_and(hash_name)
}

fn video_artifact(name: &str) -> bool {
    name == "playlist.m3u8"
        || name.ends_with(".ts")
        || name
            .strip_suffix(".tmp")
            .and_then(|s| s.rsplit_once('.'))
            .is_some_and(|(_, index)| {
                !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())
            })
}

fn ordinary_dir(path: &Path) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_dir() && !meta.is_symlink(),
        "非普通缓存目录：{}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "缓存目录为重解析点：{}",
            path.display()
        );
    }
    Ok(true)
}

pub(super) fn video_dir(root: &Path, id: &str) -> Result<PathBuf> {
    ensure!(hash_name(id), "无效回放 ID");
    let parent = root.join("video_download");
    let dir = parent.join(id);
    if ordinary_dir(root)? && ordinary_dir(&parent)? {
        ordinary_dir(&dir)?;
    }
    Ok(dir)
}

#[derive(Default)]
struct Scan {
    remove: bool,
    bytes: u64,
    failures: usize,
}

impl Scan {
    fn file(&mut self, path: &Path) -> Result<()> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if self.remove
            && let Err(error) = fs::remove_file(path)
        {
            if error.kind() != io::ErrorKind::NotFound {
                self.failures += 1;
            }
            return Ok(());
        }
        self.bytes += meta.len();
        Ok(())
    }

    fn video(&mut self, dir: &Path) -> Result<()> {
        if !ordinary_dir(dir)? {
            return Ok(());
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(video_artifact) {
                self.file(&entry.path())?;
            }
        }
        if self.remove {
            // Do not recurse if the directory contains anything else.
            if let Err(err) = fs::remove_dir(dir)
                && !matches!(
                    err.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                )
            {
                self.failures += 1;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<u64> {
        ensure!(
            self.failures == 0,
            "{} 个缓存项未能清理，请关闭占用文件的程序后重试",
            self.failures
        );
        Ok(self.bytes)
    }
}

pub(crate) fn scan(root: &Path, remove: bool) -> Result<u64> {
    if !ordinary_dir(root)? {
        return Ok(0);
    }
    let mut scan = Scan {
        remove,
        ..Scan::default()
    };
    for entry in fs::read_dir(root).context("读取缓存目录失败")? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if byte_cache(name) || name.strip_prefix("with_cache-").is_some_and(hash_name) {
            scan.file(&entry.path())?;
        } else if name == "video_download" && ordinary_dir(&entry.path())? {
            for video in fs::read_dir(entry.path())? {
                let video = video?;
                if video.file_type()?.is_dir() && video.file_name().to_str().is_some_and(hash_name)
                {
                    scan.video(&video.path())?;
                }
            }
        }
    }
    scan.finish()
}

pub(super) fn clear_video(root: &Path, id: &str, names: &HashSet<String>) -> Result<u64> {
    let mut scan = Scan {
        remove: true,
        ..Scan::default()
    };
    scan.video(&video_dir(root, id)?)?;
    for name in names {
        ensure!(byte_cache(name), "无效分片缓存名");
        scan.file(&root.join(name))?;
    }
    scan.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_is_scoped_and_manual_clear_preserves_user_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let first = video_dir(root, "abc")?;
        let other = video_dir(root, "def")?;
        fs::create_dir_all(&first)?;
        fs::create_dir_all(&other)?;
        for file in ["playlist.m3u8", "merged.ts", "chunk.ts", "chunk.3.tmp"] {
            fs::write(first.join(file), b"1")?;
        }
        fs::write(other.join("another.ts"), b"2")?;
        for file in [
            "with_cache-123",
            "with_cache_bytes-a1",
            "with_cache_bytes-b2",
            "ua-user.json",
            "report.pdf",
            "out.mp4",
            "with_cache-backup.txt",
        ] {
            fs::write(root.join(file), b"3")?;
        }
        assert_eq!(scan(root, false)?, 8);
        let names = HashSet::from(["with_cache_bytes-a1".to_owned()]);
        assert_eq!(clear_video(root, "abc", &names)?, 5);
        assert!(!first.exists());
        assert!(!root.join("with_cache_bytes-a1").exists());
        assert!(other.join("another.ts").exists());
        assert!(root.join("with_cache_bytes-b2").exists());
        assert!(root.join("with_cache-123").exists());
        fs::write(other.join("keep.mp4"), b"ok")?;
        assert_eq!(scan(root, true)?, 3);
        assert_eq!(scan(root, false)?, 0);
        for file in [
            "ua-user.json",
            "report.pdf",
            "out.mp4",
            "with_cache-backup.txt",
            "video_download/def/keep.mp4",
        ] {
            assert!(root.join(file).is_file(), "{file}");
        }
        Ok(())
    }

    #[test]
    fn video_id_cannot_escape_the_cache() {
        for id in [
            "",
            ".",
            "..",
            "../outside",
            "ab/cd",
            "C:\\data",
            "a123456789abcdef0",
        ] {
            assert!(video_dir(Path::new("."), id).is_err());
        }
    }
}

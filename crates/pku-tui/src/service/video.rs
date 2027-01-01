use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::campus::api::blackboard::{
    CourseHandle, CourseVideo, CourseVideoHandle, CourseVideoSource,
};
use crate::campus::filename;
use anyhow::{Context, Result, bail};
use compio::fs;
use compio::io::AsyncWriteExt;
use futures_channel::mpsc::UnboundedSender;
use futures_util::{StreamExt, TryStreamExt, stream};

use super::{RealDataSource, cache, check_cancel, emit, jobs, outdir, param, snapshot};
use crate::domain::{Replay, TaskEvent, TaskProgress, TaskRequest, TaskStatus, TransferUnit};

static FFMPEG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub(super) fn ffmpeg_path() -> Option<PathBuf> {
    FFMPEG_PATH.get_or_init(resolve_ffmpeg_path).clone()
}

fn resolve_ffmpeg_path() -> Option<PathBuf> {
    for key in ["PKU_TUI_FFMPEG", "FFMPEG_PATH"] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path).filter(|dir| dir.is_absolute()));
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            dirs.push(base.join("Microsoft").join("WinGet").join("Links"));
            dirs.push(base.join("scoop").join("shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
        if let Some(program_files) = std::env::var_os("ProgramFiles") {
            dirs.push(PathBuf::from(program_files).join("ffmpeg").join("bin"));
        }
    }
    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return find_winget_ffmpeg(&PathBuf::from(local).join("Microsoft/WinGet/Packages"));
    }
    None
}

#[cfg(windows)]
fn find_winget_ffmpeg(packages: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(packages).ok()?;
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("ffmpeg")
        {
            continue;
        }
        let base = entry.path();
        for candidate in [base.join("ffmpeg.exe"), base.join("bin").join("ffmpeg.exe")] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let Ok(children) = std::fs::read_dir(&base) else {
            continue;
        };
        for child in children.flatten() {
            let child = child.path();
            if !child.is_dir() {
                continue;
            }
            for candidate in [
                child.join("ffmpeg.exe"),
                child.join("bin").join("ffmpeg.exe"),
            ] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn replay_path(dir: &Path, course: &str, title: &str) -> PathBuf {
    dir.join(filename::sanitize(&format!("{course}_{title}.mp4")))
}

fn saved_video(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

pub(super) async fn list_replays(source: &RealDataSource, course_id: &str) -> Result<Vec<Replay>> {
    let course = source.course_handle(course_id)?.get().await?;
    let videos = course.get_video_list().await.context("获取回放列表失败")?;
    let mut items = stream::iter(videos.into_iter().enumerate())
        .map(|(index, video)| {
            let course_id = course_id.to_owned();
            async move {
                let id = video.id();
                let output = replay_path(Path::new("."), video.course_name(), video.meta().title());
                let downloaded = saved_video(&output) || saved_video(&output.with_extension("ts"));
                let duration = replay_duration(&video).await;
                let replay = Replay {
                    id,
                    course_id,
                    title: video.meta().title().to_owned(),
                    url: String::new(),
                    duration,
                    size: None,
                    downloaded,
                };
                (index, replay)
            }
        })
        .buffer_unordered(6)
        .collect::<Vec<_>>()
        .await;
    items.sort_by_key(|(index, _)| *index);
    Ok(items.into_iter().map(|(_, replay)| replay).collect())
}

async fn replay_duration(handle: &CourseVideoHandle) -> Option<String> {
    match handle.get().await {
        Ok(CourseVideoSource::Hls(video)) => hls_duration(&video.m3u8_raw()),
        _ => None,
    }
}

fn hls_duration(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let mut seconds = 0.0f64;
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("#EXTINF:") else {
            continue;
        };
        let Some(value) = rest.split(',').next() else {
            continue;
        };
        if let Ok(value) = value.trim().parse::<f64>()
            && value.is_finite()
            && value > 0.0
        {
            seconds += value;
        }
    }
    if seconds <= 0.0 {
        return None;
    }
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        Some(format!("{hours}:{minutes:02}:{secs:02}"))
    } else {
        Some(format!("{minutes:02}:{secs:02}"))
    }
}

pub(super) async fn download_replay(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    let video_id = request
        .target_id
        .as_deref()
        .or_else(|| param(request, "video_id"))
        .context("任务缺少回放 ID")?;
    let outdir = outdir(request);
    if !outdir.is_dir() {
        bail!("输出目录不存在: {}", outdir.display());
    }

    let blackboard = source.blackboard.as_ref().context("尚未登录")?;
    let all_term = matches!(param(request, "all_term"), Some("true" | "1"));
    let handles = match &request.course_id {
        Some(course_id) => vec![source.course_handle(course_id)?.clone()],
        None => blackboard.get_courses(!all_term).await?,
    };

    let transfer = Transfer {
        cancel,
        report: &|completed, total, message, unit| {
            emit(
                progress,
                TaskEvent::Progress(
                    snapshot(
                        &request.id,
                        TaskStatus::Running,
                        completed,
                        total,
                        Some(message),
                    )
                    .measured(unit),
                ),
            );
        },
    };
    let (count, message) = transfer
        .download(handles, video_id, &outdir, jobs(request))
        .await?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        count,
        Some(count),
        Some(message),
    ))
}

/// Both the TUI worker and the command line use the same media pipeline.
/// Only progress presentation and the source of cancellation differ.
pub(crate) struct Transfer<'a> {
    pub cancel: &'a AtomicBool,
    pub report: &'a dyn Fn(u64, Option<u64>, String, TransferUnit),
}

fn staging_file(dir: &Path, suffix: &str) -> Result<tempfile::TempPath> {
    Ok(tempfile::Builder::new()
        .prefix(".pku-")
        .suffix(suffix)
        .tempfile_in(dir)?
        .into_temp_path())
}

impl Transfer<'_> {
    pub async fn download(
        &self,
        courses: Vec<CourseHandle>,
        video_id: &str,
        outdir: &Path,
        jobs: usize,
    ) -> Result<(u64, String)> {
        for handle in courses {
            check_cancel(self.cancel)?;
            let course = handle.get().await.context("获取课程失败")?;
            let videos = course.get_video_list().await.context("获取回放列表失败")?;
            let Some(handle) = videos.into_iter().find(|video| video.id() == video_id) else {
                continue;
            };
            let source = handle.get().await.context("获取回放元数据失败")?;
            return match source {
                CourseVideoSource::Mp4 {
                    course_name,
                    title,
                    response,
                } => {
                    let dest = replay_path(outdir, &course_name, &title);
                    let count = self.download_mp4(response, &dest).await?;
                    Ok((count, format!("已保存 {}", dest.display())))
                }
                CourseVideoSource::Hls(video) => {
                    let root = crate::campus::utils::cache_dir();
                    let dir = cache::video_dir(&root, video_id)?;
                    fs::create_dir_all(&dir).await.context("创建分片目录失败")?;
                    let paths = self.download_segments(&video, &dir, jobs).await?;
                    let dest = replay_path(outdir, video.course_name(), video.meta().title());
                    let message = self
                        .finish_hls(
                            ffmpeg_path().as_deref(),
                            &dest,
                            root,
                            video_id,
                            video.download_cache_names(),
                            &paths,
                        )
                        .await?;
                    Ok((paths.len() as u64, message))
                }
            };
        }
        bail!("未找到回放 {video_id}")
    }

    async fn download_mp4(&self, response: cyper::Response, dest: &Path) -> Result<u64> {
        anyhow::ensure!(
            response.status() == http::StatusCode::OK,
            "MP4 源返回状态 {}",
            response.status()
        );
        let expected = response.content_length();
        let partial = staging_file(dest.parent().context("缺少输出目录")?, ".mp4.part")?;
        let file = fs::File::create(&partial)
            .await
            .context("创建 MP4 临时文件失败")?;
        let mut file = Cursor::new(file);
        let mut stream = response.bytes_stream();
        let mut downloaded = 0_u64;
        let mut last = std::time::Instant::now();
        (self.report)(0, expected, "正在下载 MP4".into(), TransferUnit::Bytes);
        while let Some(chunk) = stream.next().await {
            check_cancel(self.cancel)?;
            let chunk = chunk.context("读取 MP4 数据失败")?;
            downloaded += chunk.len() as u64;
            compio::buf::buf_try!(@try file.write_all(chunk).await);
            if last.elapsed() >= std::time::Duration::from_millis(100)
                || Some(downloaded) == expected
            {
                last = std::time::Instant::now();
                (self.report)(
                    downloaded,
                    expected,
                    format!("已下载 {:.1} MiB", downloaded as f64 / 1048576.0),
                    TransferUnit::Bytes,
                );
            }
        }
        anyhow::ensure!(downloaded > 0, "MP4 响应为空");
        if let Some(expected) = expected {
            anyhow::ensure!(downloaded == expected, "MP4 长度不匹配");
        }
        drop(file);
        check_cancel(self.cancel)?;
        partial.persist(dest).context("发布 MP4 文件失败")?;
        Ok(downloaded)
    }

    async fn download_segments(
        &self,
        video: &CourseVideo,
        dir: &Path,
        jobs: usize,
    ) -> Result<Vec<PathBuf>> {
        let total = video.len_segments();
        anyhow::ensure!(total > 0, "回放没有可下载的分片");
        (self.report)(
            0,
            Some(total as u64),
            format!("共 {total} 个分片"),
            TransferUnit::Segments,
        );

        let mut key = None;
        let mut segments = Vec::with_capacity(total);
        for index in 0..total {
            key = video.refresh_key(index, key);
            // Never put signed URLs into filenames. The video-specific directory
            // separates playlists, and the index preserves order on resume.
            let uri = &video.segment(index).uri;
            let name = format!("{index}.ts");
            let path = if *uri == name {
                dir.join(name)
            } else {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::hash::DefaultHasher::new();
                uri.split(['?', '#']).next().hash(&mut hasher);
                dir.join(format!("part-{index}-{:x}.ts", hasher.finish()))
            };
            segments.push((index, key, path));
        }

        let counter = AtomicU64::new(0);
        let mut results = stream::iter(segments)
            .map(|(index, key, path)| {
                let counter = &counter;
                async move {
                    check_cancel(self.cancel)?;
                    if !saved_video(&path) {
                        let data = video
                            .get_segment_data(index, key)
                            .await
                            .with_context(|| format!("下载分片 #{index} 失败"))?;
                        anyhow::ensure!(!data.is_empty(), "分片 #{index} 为空");
                        let tmp = staging_file(dir, &format!(".{index}.tmp"))?;
                        compio::buf::buf_try!(@try fs::write(&tmp, data).await);
                        tmp.persist(&path).context("发布分片失败")?;
                    }
                    let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
                    (self.report)(
                        done,
                        Some(total as u64),
                        format!("分片 {done}/{total}"),
                        TransferUnit::Segments,
                    );
                    anyhow::Ok((index, path))
                }
            })
            .buffer_unordered(jobs)
            .try_collect::<Vec<_>>()
            .await?;
        results.sort_by_key(|(index, _)| *index);
        Ok(results.into_iter().map(|(_, path)| path).collect())
    }

    async fn merge_segments(&self, dest: &Path, paths: &[PathBuf], require_ts: bool) -> Result<()> {
        let file = fs::File::create(dest).await.context("创建合并文件失败")?;
        let mut file = Cursor::new(file);
        for (index, path) in paths.iter().enumerate() {
            check_cancel(self.cancel)?;
            let data = fs::read(path).await.context("读取分片失败")?;
            if require_ts {
                // Reject empty, truncated or non-TS data before replacing an older
                // recording. FFmpeg can probe other media formats on its own.
                let (packets, trailing) = data.as_chunks::<188>();
                anyhow::ensure!(
                    !packets.is_empty()
                        && trailing.is_empty()
                        && packets.iter().all(|packet| packet[0] == 0x47),
                    "第 {} 个分片不是完整的 MPEG-TS 数据，已保留缓存",
                    index + 1
                );
            }
            compio::buf::buf_try!(@try file.write_all(data).await);
            (self.report)(
                (index + 1) as u64,
                Some(paths.len() as u64),
                format!("合并 {}/{}", index + 1, paths.len()),
                TransferUnit::Merge,
            );
        }
        Ok(())
    }

    async fn finish_hls(
        &self,
        ffmpeg: Option<&Path>,
        dest: &Path,
        root: PathBuf,
        video_id: &str,
        names: Result<HashSet<String>>,
        paths: &[PathBuf],
    ) -> Result<String> {
        check_cancel(self.cancel)?;
        let outdir = dest.parent().context("缺少输出目录")?;
        let cache_dir = cache::video_dir(&root, video_id)?;
        anyhow::ensure!(
            outdir.canonicalize()? != cache_dir.canonicalize()?,
            "输出目录不能与回放分片缓存目录相同"
        );

        // Stage on the output volume. Without FFmpeg the merged TS itself is
        // the final recording, so even cross-drive downloads need no extra copy.
        let merged = staging_file(outdir, ".ts")?;
        self.merge_segments(&merged, paths, ffmpeg.is_none())
            .await?;
        check_cancel(self.cancel)?;
        let (partial, dest) = if let Some(ffmpeg) = ffmpeg {
            let partial = staging_file(outdir, ".mp4.part")?;
            let output = compio::process::Command::new(ffmpeg)
                .args(["-y", "-nostdin", "-hide_banner", "-loglevel", "quiet", "-i"])
                .arg(&merged)
                .args(["-c", "copy", "-f", "mp4"])
                .arg(&partial)
                .output()
                .await
                .context("执行 FFmpeg 失败")?;
            anyhow::ensure!(
                output.status.success(),
                "FFmpeg 退出码 {:?}",
                output.status.code()
            );
            (partial, dest.to_owned())
        } else {
            (merged, dest.with_extension("ts"))
        };
        check_cancel(self.cancel)?;
        anyhow::ensure!(saved_video(&partial), "未生成有效回放文件");
        partial.persist(&dest).context("发布回放文件失败")?;

        // Failure to reclaim space must not turn a completed download into a retry.
        let video_id = video_id.to_owned();
        let cleanup =
            compio::runtime::spawn_blocking(move || cache::clear_video(&root, &video_id, &names?))
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("清理任务中断")));
        Ok(match cleanup {
            Ok(_) => format!("已保存 {}，下载缓存已清理", dest.display()),
            Err(err) => format!("已保存，缓存清理未完成：{err:#}（{}）", dest.display()),
        })
    }
}

#[cfg(test)]
mod tests;

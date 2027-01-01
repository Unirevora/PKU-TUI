use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use futures_channel::mpsc::UnboundedSender;
use futures_util::{StreamExt, TryStreamExt, stream};

use super::{RealDataSource, check_cancel, emit, jobs, outdir, param, required_param, snapshot};
use crate::data::DataSource;
use crate::domain::{TaskEvent, TaskProgress, TaskRequest, TaskStatus, ThesisItem};

use crate::campus::api::thesis_lib::ThesisLib;

pub(super) type Session = Rc<futures_util::lock::Mutex<Option<Rc<ThesisLib>>>>;

// A fresh cookie jar starts the CAS flow once. Re-entering it with the existing
// SSO cookies can skip the login form and return a redirect instead.
pub(crate) async fn login(cfg: &crate::campus::config::Config) -> Result<ThesisLib> {
    super::network::client_builder()?
        .build()
        .await
        .context("初始化论文库客户端失败")?
        .thesis_lib(&cfg.username, &cfg.password)
        .await
        .context("登录学位论文库失败")
}

async fn session(source: &RealDataSource) -> Result<Rc<ThesisLib>> {
    let mut cached = source.thesis_session.lock().await;
    if let Some(current) = cached.as_ref() {
        return Ok(current.clone());
    }
    let cfg = source.cfg.as_ref().context("配置未加载")?;
    let current = Rc::new(login(cfg).await?);
    *cached = Some(current.clone());
    Ok(current)
}

async fn discard_session(source: &RealDataSource, stale: &Rc<ThesisLib>) {
    let mut cached = source.thesis_session.lock().await;
    if cached
        .as_ref()
        .is_some_and(|current| Rc::ptr_eq(current, stale))
    {
        *cached = None;
    }
}

pub(super) async fn search(source: &RealDataSource, keyword: &str) -> Result<Vec<ThesisItem>> {
    let thesis = session(source).await?;
    let data = match thesis.search(keyword).await {
        Ok(data) => data,
        Err(err) => {
            if err.is::<crate::campus::api::thesis_lib::SessionExpired>() {
                discard_session(source, &thesis).await;
                session(source)
                    .await?
                    .search(keyword)
                    .await
                    .context("重新登录后检索学位论文失败")?
            } else {
                return Err(err).context("检索学位论文失败");
            }
        }
    };
    Ok(data
        .items()
        .iter()
        .map(|item| ThesisItem {
            keyid: item.keyid.clone(),
            title: item.title.clone(),
            author: item.author.clone(),
            department: item.department.clone(),
            teacher_name: item.teacher_name.clone(),
            degree_type: item.degree_type.clone(),
            degree_year: item.degree_year.clone(),
        })
        .collect())
}

fn pdf_stem(title: &str) -> String {
    let title = title.strip_prefix("下载论文：").unwrap_or(title).trim();
    let title = if title.is_empty() {
        "学位论文"
    } else {
        title
    };
    let name = title.chars().take(100).collect::<String>();
    crate::campus::filename::sanitize(&name)
}

fn publish(mut temp: tempfile::TempPath, dir: &Path, stem: &str) -> Result<PathBuf> {
    for n in 0u32.. {
        let name = if n == 0 {
            format!("{stem}.pdf")
        } else {
            format!("{stem} ({n}).pdf")
        };
        let target = dir.join(name);
        match temp.persist_noclobber(&target) {
            Ok(()) => return Ok(target),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.path,
            Err(e) => return Err(e.error).context("保存论文失败"),
        }
    }
    anyhow::bail!("同名文件过多")
}

pub(super) async fn download(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    cancel: &AtomicBool,
) -> Result<TaskProgress> {
    let keyid = match request
        .target_id
        .clone()
        .or_else(|| param(request, "keyid").map(str::to_owned))
    {
        Some(keyid) => keyid,
        None => {
            let keyword = required_param(request, "keyword")?;
            let results = source.thesis_search(keyword).await?;
            let index: usize = param(request, "index")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            results
                .get(index)
                .with_context(|| format!("检索结果中没有第 {index} 项"))?
                .keyid
                .clone()
        }
    };
    let outdir = outdir(request);
    let download = Download {
        outdir: &outdir,
        title: Some(&request.title),
        jobs: jobs(request).min(3),
        save_image: matches!(param(request, "save_image"), Some("true" | "1")),
    };
    let thesis = session(source).await?;
    let (total, pdf_path) = download
        .save(&thesis, &keyid, cancel, |done, total| {
            let message = if done == total {
                "正在校验页面并生成 PDF".to_owned()
            } else {
                format!("页面 {done}/{total}")
            };
            emit(
                progress,
                TaskEvent::Progress(
                    snapshot(
                        &request.id,
                        TaskStatus::Running,
                        done,
                        Some(total),
                        Some(message),
                    )
                    .measured(crate::domain::TransferUnit::Pages),
                ),
            );
        })
        .await?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        total,
        Some(total),
        Some(format!("已保存 {}", pdf_path.display())),
    ))
}

pub(crate) struct Download<'a> {
    pub outdir: &'a Path,
    /// The command line has only an ID, so keep its output.pdf and 0.jpg names.
    pub title: Option<&'a str>,
    pub jobs: usize,
    pub save_image: bool,
}

impl Download<'_> {
    pub async fn save(
        &self,
        thesis: &ThesisLib,
        keyid: &str,
        cancel: &AtomicBool,
        report: impl Fn(u64, u64),
    ) -> Result<(u64, PathBuf)> {
        check_cancel(cancel)?;
        let drm = thesis.drm_view(keyid).await.context("获取 DRM 视图失败")?;
        let doc = drm.get_pdf().await.context("获取 PDF 索引失败")?;
        let total = doc.maxpage().checked_add(1).context("论文页数无效")?;
        let path = self
            .save_pages(total, |page| doc.get_page_image(page), cancel, report)
            .await?;
        Ok((total.into(), path))
    }

    async fn save_pages<F>(
        &self,
        total: u32,
        fetch: impl Fn(u32) -> F,
        cancel: &AtomicBool,
        report: impl Fn(u64, u64),
    ) -> Result<PathBuf>
    where
        F: Future<Output = Result<bytes::Bytes>>,
    {
        check_cancel(cancel)?;
        anyhow::ensure!(total != 0, "论文没有页面");
        compio::fs::create_dir_all(self.outdir)
            .await
            .context("创建输出目录失败")?;
        report(0, total.into());
        // Buffered futures preserve document order even when later pages arrive first.
        let mut pages = stream::iter(0..total)
            .map(|page| fetch_page(page, &fetch, cancel))
            .buffered(self.jobs.clamp(1, 5));
        let mut images = Vec::new();
        while let Some(image) = pages.try_next().await? {
            images.push(image);
            report(images.len() as u64, total.into());
        }

        check_cancel(cancel)?;
        let temp = tempfile::Builder::new()
            .prefix(".thesis-")
            .tempfile_in(self.outdir)?
            .into_temp_path();
        let stem = self.title.map(pdf_stem).unwrap_or_else(|| "output".into());
        let image_dir = self.save_image.then(|| self.outdir.to_owned());
        let prefix = self.title.map(|_| stem.clone());
        let temp = compio::runtime::spawn_blocking(move || {
            crate::campus::pdf::images2pdf(&images, &temp).context("生成 PDF 失败")?;
            if let Some(dir) = image_dir {
                for (index, bytes) in images.iter().enumerate() {
                    let name = match &prefix {
                        Some(stem) => format!("{stem}-{}.jpg", index + 1),
                        None => format!("{index}.jpg"),
                    };
                    crate::campus::filename::save_new(&dir, &name, bytes)
                        .with_context(|| format!("保存第 {} 页图片失败", index + 1))?;
                }
            }
            anyhow::Ok(temp)
        })
        .await
        .map_err(|_| anyhow::anyhow!("PDF 生成任务中断"))??;
        check_cancel(cancel)?;
        publish(temp, self.outdir, &stem)
    }
}

async fn fetch_page<F>(
    page: u32,
    fetch: &impl Fn(u32) -> F,
    cancel: &AtomicBool,
) -> Result<bytes::Bytes>
where
    F: Future<Output = Result<bytes::Bytes>>,
{
    for attempt in 1..=3 {
        check_cancel(cancel)?;
        if let Ok(bytes) = fetch(page).await
            && bytes.starts_with(&[0xff, 0xd8, 0xff])
            && bytes.ends_with(&[0xff, 0xd9])
        {
            return Ok(bytes);
        }
        if attempt < 3 {
            compio::time::sleep(std::time::Duration::from_millis(500 * attempt)).await;
        }
    }
    anyhow::bail!(
        "第 {} 页获取失败或图片不完整，已尝试 3 次，未保存 PDF",
        page + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(color: u8) -> bytes::Bytes {
        let mut encoded = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut encoded)
            .encode(&[color; 32 * 32], 32, 32, image::ExtendedColorType::L8)
            .unwrap();
        encoded.into()
    }

    #[compio::test]
    async fn command_download_preserves_order_and_existing_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("output.pdf"), b"previous pdf")?;
        std::fs::write(dir.path().join("0.jpg"), b"previous image")?;
        let download = Download {
            outdir: dir.path(),
            title: None,
            jobs: usize::MAX,
            save_image: true,
        };
        let active = std::cell::Cell::new(0);
        let peak = std::cell::Cell::new(0);
        let fetch = |index: u32| {
            let active = &active;
            let peak = &peak;
            async move {
                active.set(active.get() + 1);
                peak.set(peak.get().max(active.get()));
                let delay = if index == 0 { 30 } else { 10 };
                compio::time::sleep(std::time::Duration::from_millis(delay)).await;
                active.set(active.get() - 1);
                Ok(page(index as u8 * 10))
            }
        };
        let path = download
            .save_pages(8, fetch, &AtomicBool::new(false), |_, _| {})
            .await?;
        assert_eq!(peak.get(), 5);
        assert_eq!(path, dir.path().join("output (1).pdf"));
        assert_eq!(
            std::fs::read(dir.path().join("output.pdf"))?,
            b"previous pdf"
        );
        assert_eq!(std::fs::read(dir.path().join("0.jpg"))?, b"previous image");
        assert_eq!(std::fs::read(dir.path().join("0 (1).jpg"))?, page(0));
        assert_eq!(std::fs::read(dir.path().join("1.jpg"))?, page(10));
        assert_eq!(lopdf::Document::load(path)?.get_pages().len(), 8);
        Ok(())
    }

    #[compio::test]
    async fn missing_or_cancelled_page_never_publishes_a_partial_pdf() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let download = Download {
            outdir: dir.path(),
            title: Some("论文"),
            jobs: 2,
            save_image: true,
        };
        let attempts = std::cell::Cell::new(0);
        let fetch = |index: u32| {
            std::future::ready(if index == 1 {
                attempts.set(attempts.get() + 1);
                Ok(bytes::Bytes::from_static(b"truncated"))
            } else {
                Ok(page(0))
            })
        };
        let result = download
            .save_pages(3, fetch, &AtomicBool::new(false), |_, _| {})
            .await;
        assert!(result.unwrap_err().to_string().contains("第 2 页"));
        assert_eq!(attempts.get(), 3);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);

        let cancelled = AtomicBool::new(false);
        let result = download
            .save_pages(1, fetch, &cancelled, |done, total| {
                if done == total {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            })
            .await;
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn duplicate_titles_never_replace_existing_papers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let stem = pdf_stem("下载论文：城市/空间:研究");
        assert_eq!(stem, "城市_空间_研究");
        for i in 0..3 {
            let tmp = tempfile::NamedTempFile::new_in(dir.path())?.into_temp_path();
            std::fs::write(&tmp, [i])?;
            let path = publish(tmp, dir.path(), &stem)?;
            assert_eq!(std::fs::read(path)?, [i]);
        }
        assert_eq!(std::fs::read(dir.path().join("城市_空间_研究.pdf"))?, [0]);
        assert_eq!(
            std::fs::read(dir.path().join("城市_空间_研究 (1).pdf"))?,
            [1]
        );
        Ok(())
    }

    #[compio::test]
    #[ignore = "requires configured PKU account and online thesis access"]
    async fn repeated_search_reuses_thesis_session() -> Result<()> {
        let mut source = RealDataSource::new(None, false);
        source.ensure_client().await?;
        let first = search(&source, "经济").await?;
        let login = session(&source).await?;
        let second = search(&source.clone(), "城市").await?;
        assert!(!first.is_empty() && !second.is_empty());
        assert!(Rc::ptr_eq(&login, &session(&source).await?));
        Ok(())
    }
}

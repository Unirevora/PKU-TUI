use crate::campus::api::Client;
use crate::campus::config;
use anyhow::{Context, Result};
use futures_channel::mpsc::UnboundedSender;

use super::{RealDataSource, confirmed, emit, required_param, snapshot};
use crate::data::DataSource;
use crate::domain::{TaskEvent, TaskProgress, TaskRequest, TaskStatus};

pub(super) fn cache_size() -> Option<u64> {
    super::cache::scan(&crate::campus::utils::cache_dir(), false).ok()
}

pub(super) async fn init(
    source: &mut RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
) -> Result<TaskProgress> {
    anyhow::ensure!(confirmed(request), "初始化配置需要显式确认");
    let username = required_param(request, "username")?.to_owned();
    let password = required_param(request, "password")?.to_owned();
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some("初始化配置".into()),
        )),
    );
    source.config_init(username, password).await?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some("配置已初始化".into()),
    ))
}

pub(super) async fn set(
    source: &mut RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
) -> Result<TaskProgress> {
    anyhow::ensure!(confirmed(request), "修改配置需要显式确认");
    let attr = required_param(request, "attr")?.to_owned();
    let value = required_param(request, "value")?.to_owned();
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some(format!("设置 {attr}")),
        )),
    );
    source.config_set(attr.clone(), value).await?;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(format!("已设置 {attr}")),
    ))
}

pub(super) async fn clear_cache(
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
    root: std::path::PathBuf,
) -> Result<TaskProgress> {
    anyhow::ensure!(confirmed(request), "清理缓存需要显式确认");
    emit(
        progress,
        TaskEvent::Progress(snapshot(
            &request.id,
            TaskStatus::Running,
            0,
            Some(1),
            Some("正在清理缓存…".into()),
        )),
    );
    let size = compio::runtime::spawn_blocking(move || super::cache::scan(&root, true))
        .await
        .map_err(|_| anyhow::anyhow!("清理缓存任务中断"))??;
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(format!("已清理 {} 字节", size)),
    ))
}

#[cfg(test)]
#[compio::test]
async fn clear_cache_respects_the_confirmation_dialog() -> Result<()> {
    use crate::app::{App, AppAction, UiButton};
    let root = tempfile::tempdir()?;
    let cached = root.path().join("with_cache-a123");
    std::fs::write(&cached, b"demo")?;
    let (tx, _rx) = futures_channel::mpsc::unbounded();
    let mut app = App::<crate::data::MockDataSource>::new();
    assert_eq!(app.activate_button(UiButton::ClearCache), AppAction::None);
    let pending = &app.confirm.as_ref().unwrap().request;
    assert!(clear_cache(pending, &tx, root.path().into()).await.is_err());
    assert!(cached.is_file());
    let AppAction::RunTask(request) = app.activate_button(UiButton::Confirm) else {
        panic!("no task after confirmation");
    };
    let result = clear_cache(&request, &tx, root.path().into()).await?;
    assert_eq!(result.status, TaskStatus::Done);
    assert!(!cached.exists());
    Ok(())
}

pub(super) async fn bark_test(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
) -> Result<TaskProgress> {
    let cfg = config::read_cfg(&source.config_path)
        .await
        .context("读取配置失败")?;
    let bark = cfg.bark.context("Bark 未配置")?;
    anyhow::ensure!(confirmed(request), "测试推送需要确认");
    crate::campus::send_bark_notification(&bark.token, "PKU-TUI 测试", "Bark 通知功能正常").await?;
    emit(
        progress,
        TaskEvent::Log {
            id: Some(request.id.clone()),
            message: "Bark 测试通知已发送".into(),
        },
    );
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some("Bark 测试成功".into()),
    ))
}

pub(super) async fn ttshitu_test(
    source: &RealDataSource,
    request: &TaskRequest,
    progress: &UnboundedSender<TaskEvent>,
) -> Result<TaskProgress> {
    let cfg = config::read_cfg(&source.config_path)
        .await
        .context("读取配置失败")?;
    let ttshitu = cfg.ttshitu.context("TT 识图未配置")?;
    anyhow::ensure!(confirmed(request), "识图测试需要确认");
    let client = Client::builder().build().await?;
    let code = client
        .ttshitu_recognize(
            ttshitu.username,
            ttshitu.password,
            crate::campus::ttshitu::TEST_IMAGE.to_owned(),
        )
        .await
        .context("TT 识图测试失败")?;
    anyhow::ensure!(code == "vfg8", "示例图片识别错误");
    let message = "示例图片识别正确".to_owned();
    emit(
        progress,
        TaskEvent::Log {
            id: Some(request.id.clone()),
            message: message.clone(),
        },
    );
    Ok(snapshot(
        &request.id,
        TaskStatus::Done,
        1,
        Some(1),
        Some(message),
    ))
}

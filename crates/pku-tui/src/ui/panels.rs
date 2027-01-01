use crate::app::{App, StatusLevel};
use crate::data::DataSource;
use crate::theme::Theme;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

/// All content panes reserve the outer cell on every edge. The scrollbar
/// replaces part of the right edge without changing the text viewport.
pub(super) fn pane(theme: &Theme) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style())
        .style(theme.base_style())
}

pub fn help_lines<'a, D: DataSource>(app: &'a App<D>, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    for (keys, action) in [
        ("", "浏览"),
        ("Ctrl+P / :", "打开命令面板，输入 PKU3B 命令或搜索操作"),
        ("1–8 / 0 / ?", "切换功能页、设置与帮助"),
        ("Tab / Shift-Tab", "下一页、上一页"),
        ("← / → / Home", "课表上一周、下一周、全部周次"),
        ("Y / 鼠标拖选", "复制正文、拖选松开自动复制"),
        ("Ctrl + 单击", "打开带下划线的网页链接"),
        ("F3", "打开任务列表"),
        ("F2 / [ / ]", "课程页或 TA 页选课、上一门、下一门"),
        ("j / k 或 ↑↓", "移动选择，在帮助和错误页滚动"),
        ("Enter / Esc", "展开详情、返回"),
        ("PgUp / PgDn", "翻动列表或已展开的详情"),
        ("/", "筛选当前列表，清空后回车恢复全部"),
        ("作业 ← / →", "切换全部、待交、已评分，可叠加课程和关键词"),
        ("公告 Enter", "居中阅读，↑↓ 滚动，j/k 换篇，Esc 返回"),
        ("a / ↑↓ / Enter", "选择并下载单个附件，Esc 返回"),
        ("3 → d", "下载所选条目的全部文件，无文件时保存正文"),
        ("", "操作"),
        ("Space / s", "执行当前页的主要操作"),
        ("d / x", "下载、停止任务"),
        ("u", "助教登分"),
        ("← / →", "在设置页切换分组"),
        ("M", "在设置中切换课程学期显示"),
        ("c", "确认后清理缓存"),
        ("b / i", "在设置中测试 Bark 或验证码识别"),
        ("r / t / q", "刷新、切换主题、退出"),
        ("鼠标", "点击切换标签或选择条目，滚轮滚动所在区域"),
        ("", "最近状态"),
    ] {
        if keys.is_empty() {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::styled(action, theme.title_style()));
        } else {
            let gap = 19u16.saturating_sub(super::layout::text_width(keys));
            lines.push(Line::from(vec![
                Span::styled(keys, theme.accent_soft_style()),
                Span::raw(" ".repeat(gap as usize)),
                Span::raw(action),
            ]));
        }
    }
    for entry in app.status_log().iter().rev().take(10) {
        let style = match entry.level {
            StatusLevel::Success => theme.success_style(),
            StatusLevel::Warning => theme.warning_style(),
            StatusLevel::Error => theme.error_style(),
            StatusLevel::Info => theme.foreground_style(),
        };
        lines.push(Line::styled(entry.message.as_str(), style));
    }
    lines
}

# PKU-TUI

北京大学教学网的非官方终端客户端。在一个窗口里读公告、查看作业和成绩、查课表，下载课件和回放。想直接执行命令时，按 **`Ctrl+P`** 打开命令面板。

Windows 版的交互界面和命令行共用一个 `pku-tui.exe`，无需另外安装 PKU3B。已有的 PKU3B 配置和登录会话可以继续使用。

![深色主题下的公告列表、正文与附件，使用内置演示数据](docs/previews/news.png)

[浅色作业页](docs/previews/work.png) · [公告阅读](docs/previews/reading.png) · [课程内容](docs/previews/content.png) · [下载任务](docs/previews/download.png) · [周课表](docs/previews/table.png) · [窄屏日程](docs/previews/agenda.png) · [命令面板](docs/previews/commands.png) · [主题预览](docs/previews/themes.png)

## 快速开始

### 已有可执行文件

下载 [Windows x64 最新版](https://github.com/Unirevora/PKU-TUI/releases/latest/download/pku-tui.exe)，把 `pku-tui.exe` 放在一个准备长期使用的目录。在该目录打开 PowerShell，运行下面任一条命令。

```powershell
.\pku-tui.exe --demo    # 用内置数据试用，不需要账号
.\pku-tui.exe           # 连接教学网
.\pku-tui.exe --help    # 查看命令及选项
```

首次使用时，按 `Tab` 从学号切换到密码，按 `Enter` 保存并登录。如果需要手机令牌，按界面提示输入。按 `Esc` 可以先跳过初始化，按 `0` 进入设置。

**希望在任意目录启动？** 打开「设置 → 界面与系统 → 加入用户 PATH」，按 `Enter` 选择「开启」，然后重新打开终端，输入 `pku-tui` 即可。该选项只管理当前 Windows 用户的 PATH。关闭时会保留原有路径，只移除本程序添加且能唯一识别的目录。若要移动 exe，建议先在原目录关闭开关。

### 从源码构建

仓库包含源码和依赖锁文件。使用支持 Rust 2024 的近期稳定版 Rust 工具链，在仓库根目录执行以下命令。

```powershell
cargo build --release --locked -p pku-tui
.\target\release\pku-tui.exe --demo
```

构建完成后，可单独复制 `target\release\pku-tui.exe` 到日常使用的目录。请把下载的资料放在构建目录以外，以免 `cargo clean` 一并清除。

## 在界面里操作

| 操作 | 按键 |
| --- | --- |
| 依次打开公告、作业（含成绩）、内容、回放、课表、选课、TA、论文 | `1` 至 `8` |
| 查看任务、设置、帮助 | `F3`、`0`、`?` |
| 切换标签 | `Tab` / `Shift+Tab` |
| 移动选择、查看详情、返回 | `↑↓` 或 `j` / `k`、`Enter`、`Esc` |
| 翻动列表或正文 | `PgUp` / `PgDn` |
| 展开课程菜单、切换到上一门或下一门课 | `F2`、`[` / `]` |
| 筛选当前页面 | `/` 输入关键词，`Enter` 应用，清空后再确认可重置 |
| 执行主操作、下载、停止任务 | `Space` 或 `s`、`d`、`x` |
| 单独下载附件 | 按 `a`，用 `↑↓` 选择，`Enter` 下载，`Esc` 返回 |
| 复制正文、打开链接 | `Y`、`Ctrl` + 单击链接 |
| 刷新、切换深浅主题、退出 | `r`、`t`、`q` |

公告和作业默认汇总全部课程，两页分别记住当前筛选。宽窗口并排显示列表和详情，窄窗口按 `Enter` 展开正文。

公告、作业和课程内容的附件都能单独下载。点击文件名右侧的「↓ 下载」，或按 `a` 跳到附件区，用 `↑↓` 选中文件后按 `Enter`。`Esc` 返回原来的阅读位置。按住 `Ctrl` 单击带下划线的文件名可打开原链接。要下载公告或作业的所有附件，按 `d` 或点击底部的「下载全部附件」。

- **公告阅读**　在公告页按 `Enter` 隐藏列表，正文居中，最多占 80 个终端列。用 `↑↓` 滚动、`j` / `k` 换篇，按 `Esc` 回到当前条目。
- **切换主题**　按 `0` 进入「界面与系统 → 界面主题」。用方向键预览，按 `Enter` 保存或 `Esc` 取消。`t` 在同组的深浅主题间切换，默认组为「未名 · 湖蓝」和「燕园 · 朱墨」，另一组为「墨夜 · 石墨」和「素纸 · 青灰」。
- **课表**　按 `5` 打开周课表。用 `←` / `→` 换周，`Home` 回到全部周次。窄屏自动显示日程。相同课程沿用同一色块，今天和上课中的课程会另行标出。

「上课中」按北京时间、课程周次和[北京大学 2026–2027 学年校历与作息](https://www.pku.edu.cn/detail/3377.html)推算，适用于校本部的常规教学周。临时调课以学校通知为准。其他学期可将环境变量 `PKU_TUI_TERM_START` 设为第一教学周的周一（`YYYY-MM-DD`）。自定义日期后按连续 20 周计算，不套用内置假期。

### 查看作业成绩

按 **`2`** 打开「作业」。待交作业按截止时间排在前面，已交作业和成绩在下方。用 `←` / `→` 或点击顶部的「全部」「待交」「已评分」切换，也可以叠加 `F2` 课程筛选和 `/` 关键词。按 `r` 刷新后，仍可见的选中项会保留。

![燕园主题下的作业分组、截止时间和得分，使用内置演示数据](docs/previews/work.png)

作业页显示本学期的成绩。测验等无法可靠关联到某一份作业的分数会以只读的「课程成绩」列在末尾。要查往期成绩，可在命令面板输入 `grades --all-term`。

### 下载课程内容

按 **`3`** 打开「内容」，用 `F2` 选课，按 `/` 可以搜标题、正文或附件名。按 **`d`** 或 **空格** 执行底部的主操作。「下载内容」会保存主文件和全部附件，「下载全部附件」只保存附件。回放条目优先下载视频，有附件时可单独点击对应按钮。文件夹内的条目在列表中单独选择。

![课程内容页选中含两个附件的条目，使用内置演示数据](docs/previews/content.png)

- 文件保存在启动程序时的工作目录。相同文件自动跳过，同名但内容不同的文件会加上 ` (1)` 等后缀。详情和 `F3` 任务页会显示保存位置。
- 只有正文或普通网页链接时，按同样的键即可「保存正文」，生成以标题命名的 UTF-8 文本文件。外部链接只保存网址。
- 按 `F3` 查看各文件的处理结果，任务进行时按 `x` 可停止。个别文件失败不会中断其余下载，重试时会保留已保存的文件。列表状态只记录本次运行。`--demo` 模拟下载，不写入磁盘。
- 下载期间显示字符进度条。文件按字节计速，分片回放按片计速。总量和速度都可用时显示当前文件或处理阶段的预计剩余时间。任务结束后收为一行，详情保留保存位置或错误信息。可在本地 `--demo` 中按 `4` 再按 `d` 体验。

## 命令面板与命令行

按 `Ctrl+P`、`:` 或点击底栏的「命令」。可以搜索「作业」「设置」「切换主题」，也可以直接输入 PKU3B 命令，前缀 `pku3b` 可省略。用 `↑↓` 选择，`Tab` 补全，`Ctrl+U` 清空，`Esc` 返回。包含空格的文件路径请加引号。

![命令面板按页面跳转、常用操作和原生命令分组，右侧列出快捷键](docs/previews/commands.png)

面板与终端共用命令定义。以下示例假设程序已加入 PATH。

| 用途 | 面板输入 | 终端输入 |
| --- | --- | --- |
| 列出作业，包含已提交的作业 | `pku3b a ls -a` | `pku-tui a ls -a` |
| 查询所有可用学期的成绩 | `g --all-term` | `pku-tui grades --all-term` |
| 查看公告 | `ann ls` | `pku-tui announcement list` |
| 列出课程内容 | `cc ls` | `pku-tui cc ls` |
| 下载指定条目到指定目录 | `cc down <课程ID:内容ID> -o downloads` | `pku-tui cc down <课程ID:内容ID> -o downloads` |
| 查看个人课表 | `ct` | `pku-tui ct` |
| 查看回放下载参数 | `v down --help` | `pku-tui video download --help` |
| 按关键词检索论文 | `th search "城市 规划"` | `pku-tui th search "城市 规划"` |
| 查看可清理缓存大小 | `cache show` | `pku-tui cache show` |

兼容 PKU3B 0.17.0 的 14 组命令。除表中示例外，还包括 `syllabus`、`ta`、`ttshitu`、`bark`、`init` 和 `config`。在任意命令后加 `--help` 可查看参数与别名。

下载课程内容时，把 `<课程ID:内容ID>` 整体换成 `cc ls` 对应行末尾的标识。需要同时保存附件和正文时可加 `--output-desc 说明.txt`。

- 面板会先检查参数并显示帮助或确认提示。确认后，同一个 exe 在当前终端执行命令，支持交互选择文件和课程。命令结束后按 `Enter` 回到界面。
- 演示模式只提供页面操作、常用列表预览和命令帮助，不执行真实命令，也不写入 PATH 或界面偏好。
- 面板只接受内置命令，不解析 Shell 管道或重定向。

## 下载与提交

**作业**　未提交的作业按 `Space` 填写本地文件路径，多个文件用 `|` 分隔。核对作业名称和文件后再确认。上传前程序会再次检查提交记录，已有记录时会停止并提示刷新。已提交的作业可按 `Space` 下载本人提交的文件。

**回放**　MP4 直链直接保存。HLS 回放默认可合并为 `.ts`，检测到 FFmpeg 时会转封装为 `.mp4`。可通过 `PKU_TUI_FFMPEG` 指定 `ffmpeg.exe`。下载取消或合并失败时保留分片，成功后自动清理对应缓存。

**助教与选课**　TA 页按 `d` 下载当前作业的待批提交，按 `u` 输入学生内部 ID 和分数。选课功能受开放时间和账号权限限制。退选请在选课网办理。使用识图服务可能消耗额度，Bark 测试会发送真实通知。

## 配置与隐私

- Windows 默认配置位于 `%APPDATA%\sshwy\pku3b\config\cfg.toml`。首次初始化默认以明文保存凭据。可在「设置 → 账号与安全 → 密钥保存方式」切换为系统钥匙串。主题和学期显示偏好保存在同目录的 `pku-tui.toml`。
- `--config <PATH>` 和 `--cache-dir <PATH>` 优先于 `PKU3B_CONFIG` 和 `PKU3B_CACHE_DIR`。面板继承当前配置与缓存目录。`--force` 可在启动时强制重新登录。
- 建议在界面中录入密码、令牌和密钥。直接在终端查询 `config password` 等敏感字段会输出明文。分享日志或截图前请检查个人信息。
- 按 `c` 可确认清理数据缓存和未完成的回放分片。命令行的 `cache clean` 会直接清理，保留登录会话、成片和作业文件。

## 排查与验证

登录失败可按 `0` 检查配置，按 `r` 重试。默认网络模式会为校园站点选择可用的 HTTPS 连接。若当前网络要求所有请求经过系统代理，可在本次 PowerShell 会话中运行 `$env:PKU_TUI_NETWORK = 'system'`，恢复自动选择时设为 `'auto'`。

```powershell
cargo fmt -p pku-tui --check
cargo test --locked -p pku-tui
cargo test --locked -p pku-tui --no-default-features
cargo clippy --locked -p pku-tui --all-targets --no-deps -- -D warnings
.\scripts\smoke.ps1 -SkipBuild
```

最后一项需要 Windows ConPTY、Python 3 和已构建的 Release 文件。脚本把单个 exe 复制到隔离目录，验证演示模式、首次启动、命令面板、缓存查询和退出后的终端恢复。无需真实账号。

## 致谢与许可

本项目使用 [MIT 许可](LICENSE)。教学网协议与兼容命令改编自 [sshwy/pku3b](https://github.com/sshwy/pku3b)，网络层使用带有[本地补丁](vendor/cyper/LOCAL_CHANGES.md)的 cyper。第三方版权声明见 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)，也可运行 `pku-tui --licenses` 查看。

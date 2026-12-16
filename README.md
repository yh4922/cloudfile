# CloudFile

CloudFile 是一个把云存储挂载为本地驱动器或目录的桌面工具：**Rust + GPUI** 界面，内置 **rclone** 引擎，通过 **GitHub Releases** 在线升级。

- 云存储与挂载分开管理：先在“云存储”里创建连接，再到“挂载”里选择该云存储下的任意目录进行挂载。
- 首版支持三种协议，后续可按同一套配置/环境变量注入方式扩展：
  - **S3 兼容存储（固定桶）**：AWS S3、MinIO、Ceph RGW 等
  - **SFTP**：密码或私钥认证
  - **WebDAV**：通用 WebDAV 地址 + 账号密码
- 所有密码、Access Key、Secret Key、私钥口令只保存在**系统钥匙串**（Windows 凭据管理器 / macOS 钥匙串），以环境变量方式传给 rclone，**不写入任何配置文件**。SFTP / WebDAV 密码按 rclone 要求做 obscure 处理后传入。

## 系统托盘

- 点击窗口关闭按钮（或 Alt+F4 / Cmd+W）时窗口隐藏到系统托盘，程序与所有挂载继续在后台运行。
- 托盘图标左键单击恢复窗口；右键菜单提供“打开 CloudFile”、当前挂载状态与“退出 CloudFile（并卸载全部挂载）”。
- 通过开机自启动拉起时带 `--autostart` 参数，启动后直接驻留托盘并恢复上次的挂载，不弹出窗口。
- 系统托盘使用 `tray-icon`（Windows 通知区域 / macOS 菜单栏 NSStatusItem）。

## 应用图标

- 图标源文件为 `assets/icons/icon.svg`（蓝色圆角底板上的白色云朵与挂载驱动器），由 `cargo run --example gen_icons` 生成多尺寸 PNG、`icon.ico` 与 `icon.icns`。
- Windows 构建通过 `build.rs` 将 `icon.ico` 嵌入 exe；macOS Release 包把 `icon.icns` 放进 `CloudFile.app/Contents/Resources/AppIcon.icns` 并写入 `Info.plist`。
- 应用窗口内的标题栏与侧边栏 Logo 直接使用同一图标的 128px PNG。

## 挂载能力

| 平台 | 挂载方式 |
| --- | --- |
| Windows | 驱动器盘符：**本地盘**（固定磁盘）或**网络驱动器**（`--network-mode`）。依赖 [WinFsp](https://winfsp.dev/rel/) 2.x，未安装时界面会提示。 |
| macOS | 挂载到指定目录。默认 `~/CloudFile/<挂载名>`；目录不存在自动创建，权限不足时通过 `osascript` 弹出系统密码框。首次挂载如未检测到 FUSE-T，会自动下载官方安装包并弹出管理员密码框安装（无需内核扩展，无需重启）。 |

其他挂载选项：VFS 缓存模式（关 / Minimal / Full）、只读挂载。挂载时机：新建或编辑保存挂载配置后不会自动挂载，需要手动点击“挂载”；手动挂载成功后会在下次启动时自动恢复；用户手动卸载后，下次启动不再自动挂载。挂载运行期间不能编辑配置，需要先卸载再修改。退出程序时清理挂载进程。

### 上传进度

S3 / SFTP / WebDAV 都通过 rclone 的 VFS 缓存写入：资源管理器（或 Finder）把文件写入本地缓存后会立刻显示复制完成，随后 rclone 在后台把文件上传到远端（SFTP 远端此时可见临时文件）。缓存模式默认 **Full**（也可选 Minimal）：上传开始时，程序会解析各挂载的 rclone 上传日志，自动弹出 **独立的“文件上传”进度窗口并获取焦点**，把所有挂载的上传任务合并在一个列表里显示（总进度、单文件进度、速度与剩余时间）。

- **暂停 / 继续**：通过 rclone RC 的带宽限制暂停该挂载下的全部上传，再次点击恢复。
- **取消**：从挂载盘删除文件并等待 rclone 中止上传，然后删除远端可能已经生成的部分文件或已上传文件。
- **自动清理**：上传成功和手动取消的任务短暂展示后自动从列表移除；上传失败的任务保留并显示原因，需要手动点击“清除失败”。当列表全部清空后进度窗口自动关闭，下次有新上传时会重新弹出并聚焦。
- 进度窗口不允许手动关闭（标题栏关闭按钮禁用，Alt+F4 等关闭操作会被拦截），只能通过取消全部任务或等待任务清理完毕后由程序自动关闭。
- 进度窗口尺寸紧凑（500×400），任务栏按钮同步显示上传进度。

另保留 **直接上传**（rclone `--vfs-cache-mode off`）作为可选模式：写入直接传到云端，资源管理器复制进度条会持续到上传完成，不弹出上传进度窗口；但该模式不支持覆盖已有文件、随机写等操作，复制 `.exe` 等文件可能失败。首次运行本版本会把旧版本自动保存的 `Off` 迁移为 Full，之后手动选择的“直接上传”会保留。

## 界面

界面沿用 `cloudfile-gui.vetd/` 设计稿的视觉（冷调中性色 + 钴蓝强调色），并按桌面工具的易用性重新组织了交互框架：**左侧固定导航 + 右侧单任务工作区**，不再把列表、详情和日志挤在同一屏。窗口采用无系统边框设计，标题栏由应用自绘（Windows 右侧为最小化 / 最大化 / 关闭，macOS 左上角为红绿灯）；所有页面共用固定高度页头与固定高度内容视口，内容超出时在视口内滚动。

- **挂载**：每个挂载一行卡片，直接显示来源、挂载目标与状态，行内完成“挂载 / 打开 / 卸载 / 编辑 / 移除”；运行中的挂载“编辑”按钮禁用，必须先卸载再修改；移除需二次确认。底部展示最近事件。
- **云存储**：两列连接卡片，显示协议、摘要与测试状态，行内提供“测试连接 / 创建挂载 / 编辑 / 删除（二次确认）”，新建与编辑进入独立表单页。
- **新建挂载**：线性三步向导——① 选择云存储 → ② 浏览并选择目录 → ③ 挂载选项（Windows 本地盘/网络驱动器与空闲盘符列表；macOS 路径；缓存模式；只读）→ 保存配置（不自动挂载，回到列表后点击“挂载”）。WebDAV 挂载必须选择至少一个子目录：部分 WebDAV 服务禁止在根目录上传文件，CloudFile 在目录选择页会对根目录给出提示并禁用下一步；没有子目录时请先在网盘网页端新建目录。所有挂载使用 `--dir-cache-time 1s`，在不支持变更推送的 WebDAV / SFTP 上，云端直接删除或新增的文件约 1 秒后即可在本地刷新看到。

挂载选项页可填写**挂载名称**（用于挂载列表、Windows 卷标和 macOS 默认目录名），留空时自动使用“存储名 · 目录名”。目录选择器为单列表样式，支持按名称排序、隐藏/显示隐藏文件夹（`.` 开头）、输入字母或前缀自动定位并选中文件夹；单击选中、双击进入下一级。SFTP 默认从用户主目录开始，可通过“上一层”切到服务器根目录（`/`）并继续浏览任意绝对路径，“主目录”按钮可回到用户主目录。目录列表与各页面滚动区域都有可见、可拖动的滚动条。
- **设置**：单列分组卡片（在线升级、开机自启动开关、挂载默认值、运行环境）。
- 全局状态提示条出现在工作区顶部，可手动关闭。

开机自启动：Windows 写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，macOS 写入 `~/Library/LaunchAgents/com.yh4922.cloudfile.plist`。

## 在线升级

- 启动时（可关闭）与设置页手动触发，请求 `https://api.github.com/repos/yh4922/cloudfile/releases/latest`。
- 发现新版本后在界面提示，用户点击“下载并更新”后下载当前平台安装包（`cloudfile-windows-x64.zip` / `cloudfile-macos-arm64.zip` / `cloudfile-macos-x64.zip`），解压出新版可执行文件并借助 `self-replace` 替换当前程序，下次启动生效。

## 开发

需要 Rust stable（建议 1.98+，工程使用 GPUI 0.2.2）与对应平台的 C/C++ 链接环境。

```bash
# 准备 rclone 引擎（也可直接使用 PATH 中的 rclone，或设置 CLOUDFILE_RCLONE）
mkdir -p resources/bin
# 从 https://downloads.rclone.org/ 下载 v1.76.1 的 rclone(.exe) 放到 resources/bin/

cargo build
cargo test --lib
cargo run

# 端到端自测（Windows，需要本机已安装 WinFsp）：用 rclone 自带的本地 WebDAV / S3 / SFTP 服务
# 验证连接测试、目录浏览、实际挂载读写、只读、网络驱动器与卸载
cargo run --example e2e_smoke

# 重新生成应用图标（会覆盖 assets/icons 下的 PNG / ICO / ICNS）
cargo run --example gen_icons
```

本地调试时可用 `CLOUDFILE_DATA_DIR` 指定独立的数据目录（配置、cache、mounts.json）。

自测覆盖情况：

- `cargo test --lib`：配置序列化、slug、rclone 环境变量注入与 obscure、路径拼接、盘符规范化等单元测试。
- `examples/e2e_smoke.rs`：本机真实挂载验证，WebDAV 读写 + 只读 + 网络驱动器模式，S3 固定桶前缀浏览，SFTP 密码认证与目录浏览，系统钥匙串读写。

数据目录默认位于系统应用数据目录（Windows `%APPDATA%\CloudFile`，macOS `~/Library/Application Support/CloudFile`）：

- `config.json`：云存储连接（非敏感字段）与设置
- `mounts.json`：挂载配置
- `cache/`：rclone VFS 缓存
- `rclone.conf`：空文件，避免读取用户已有 rclone 配置

## 目录结构

```
src/
  main.rs / lib.rs
  config.rs      连接、挂载偏好、设置的模型与持久化
  secrets.rs     系统钥匙串读写
  rclone.rs      rclone 定位、环境变量注入、目录浏览、连接测试
  mounts.rs      挂载/卸载、平台驱动检查、FUSE-T 安装、盘符分配
  autostart.rs   开机自启动
  update.rs      GitHub Releases 检查、下载与自替换
  logbus.rs      运行事件（界面“最近事件”与日志）
  ui/
    input.rs     GPUI 单行文本输入组件
    app.rs       主窗口与五个页面
cloudfile-gui.vetd/   界面设计稿（设计画布）
.github/workflows/    CI 与多平台 Release 构建
```

## 发布流程

`.github/workflows/release.yml` 在推送 `v*` 标签时触发，构建 Windows x64、macOS arm64、macOS x64 三个包，并把 `rclone` 一并打包，随后创建 GitHub Release：

```bash
git tag v0.1.0
git push origin v0.1.0
```

发布前请同步修改 `Cargo.toml` 中的版本号，使升级检查的版本与标签一致。当前产物未做代码签名：Windows 首次运行可能触发 SmartScreen 提示，macOS 首次运行需右键打开。

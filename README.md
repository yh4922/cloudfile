# CloudFile

CloudFile 是一个把云存储挂载为本地驱动器或目录的桌面工具：**Rust + GPUI** 界面，内置 **rclone** 引擎，通过 **GitHub Releases** 在线升级。

- 云存储与挂载分开管理：先在“云存储”里创建连接，再到“挂载”里选择该云存储下的任意目录进行挂载。
- 首版支持三种协议，后续可按同一套配置/环境变量注入方式扩展：
  - **S3 兼容存储（固定桶）**：AWS S3、MinIO、Ceph RGW 等
  - **SFTP**：密码或私钥认证
  - **WebDAV**：通用 WebDAV 地址 + 账号密码
- 所有密码、Access Key、Secret Key、私钥口令只保存在**系统钥匙串**（Windows 凭据管理器 / macOS 钥匙串），以环境变量方式传给 rclone，**不写入任何配置文件**。

## 挂载能力

| 平台 | 挂载方式 |
| --- | --- |
| Windows | 驱动器盘符：**本地盘**（固定磁盘）或**网络驱动器**（`--network-mode`）。依赖 [WinFsp](https://winfsp.dev/rel/) 2.x，未安装时界面会提示。 |
| macOS | 挂载到指定目录。默认 `~/CloudFile/<挂载名>`；目录不存在自动创建，权限不足时通过 `osascript` 弹出系统密码框。首次挂载如未检测到 FUSE-T，会自动下载官方安装包并弹出管理员密码框安装（无需内核扩展，无需重启）。 |

其他挂载选项：VFS 缓存模式（关 / Minimal / Full）、只读挂载。应用启动后会自动恢复上次已保存的挂载；退出时清理挂载进程。

## 界面

界面按照 `cloudfile-gui.vetd/` 中的设计稿实现（Hardware Tactile 冷调现代化版本，钴蓝主题色），包含五个页面：

1. **挂载**：挂载列表、挂载/卸载、所选挂载详情、最近事件
2. **创建挂载**：选择云存储 → 选择挂载点与选项 → 浏览并选择目录
3. **云存储**：连接列表与编辑、测试连接、删除、用此云存储创建挂载
4. **新建云存储**：协议选择与对应表单
5. **设置**：在线升级、挂载默认值、开机自启动开关、运行环境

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
```

本地调试时可用 `CLOUDFILE_DATA_DIR` 指定独立的数据目录（配置、cache、mounts.json）。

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

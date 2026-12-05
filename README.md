<div align="center">

<img src="./docs/assets/icon-128.png" alt="Kissa Logo" width="100" />

# Kissa (Terminal-Chat)

**将原生终端交互重塑为丝滑优雅的会话流**  
*以真实终端状态为事实来源（Source of Truth），聊天气泡只是增强视图*

[![Version](https://img.shields.io/badge/version-0.3.0-blue.svg?style=flat-square)](./package.json)
[![Platform](https://img.shields.io/badge/platform-Linux%20(AppImage%20%7C%20RPM)-orange.svg?style=flat-square)](https://github.com/Plus2z/kissa)
[![Tauri](https://img.shields.io/badge/Tauri-v2-FFC131.svg?style=flat-square&logo=tauri)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-1.80+-DEA584.svg?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB.svg?style=flat-square&logo=react)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.7-3178C6.svg?style=flat-square&logo=typescript)](https://www.typescriptlang.org/)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](./LICENSE)

[English](./README_EN.md) | **简体中文**

[功能特性](#-核心特性) • [安装与运行](#-安装与运行) • [架构原理](#-系统架构) • [快捷指令](#-快捷指令与快捷键) • [高级配置](#-高级配置与安全)

<br/>

<img src="./docs/assets/screenshot.png" alt="Kissa Screenshot" width="850" />

</div>

---

## 📖 简介

**Kissa（喫茶）** 取名自日文中的“喝茶、咖啡馆”，灵感源于我们对一段惬意、有序对话的想象——写终端也可以像坐在喫茶店里品一杯咖啡那样从容。它不是为了颠覆世界而造的严肃生产力怪物，纯粹是出于好玩（Just for fun），试图把黑底白字的冰冷滚动流，变成一场赏心悦目的“人机茶谈”。

### 核心特色

- **气泡式会话交互**：告别杂乱的无限文本瀑布流。通过旁路状态机与 Shell 深度集成，命令、输出、耗时统计与退出状态被重构为清晰易读的独立对话气泡，每一次敲击回车都像在发送一条消息。
- **真实终端作为唯一事实来源（Source of Truth）**：不同于浮于表面的包装器，Kissa 的底层 PTY 字节流在后台完整保真运转，不篡改、不吞行、不丢数据。气泡仅仅是附着其上的“无害旁路增强”；遇到复杂全屏程序或未知模式时，支持随时切回标准终端视图，提供 100% 可靠的硬降级保证。

---

## ✨ 核心特性

### 💬 终端会话气泡化
- **指令与输出解耦**：命令独立右对齐展示（附带工作目录 cwd 与执行时间戳），输出左对齐呈现。
- **智能折叠与实时刷新区**：超过 30 行的长输出自动折叠中间部分（保留关键首尾 8 行）；内置基于 `vt100` 虚拟屏的实时刷新区（Live Viewport），对 `dnf`、`docker`、`wget` 等单行/多行进度覆盖原地重绘。
- **📄 分页器与文档卡片 (Pager Bubble)**：对 `man`、`cat`、`less` 等长篇手册与文档输出，提供独立自适应高度的阅读卡片，内置行号、一键复制、全屏切换以及直观的底部操作栏，支持沉浸式翻阅浏览。
- **结构化输出高亮**：自动识别 `git diff` 增删对比视图与纯 JSON 输出（支持折叠树），并可随时一键切换回原始文本。
- **状态与退出码标识**：运行中实时闪烁指示，成功展示绿色状态，失败高亮非零退出码并精确统计运行耗时。

### 👥 常驻左侧联系人栏与系统通知
- **微信式多会话侧边栏**：支持 `Ctrl+B` 一键展开/折叠，实时展示本机 Shell、沙箱与 SSH 会话的头像、环境角标、运行状态及最近输出摘要。
- **未读红点与状态高亮**：后台会话完成、报错或等待输入时自动累加未读红点，并在联系人列表以红色 `[等待输入]` / `[失败]` 高亮提醒，切入会话自动清零。
- **原生桌面通知**：后台命令完成（长耗时/报错）或等待密码确认时弹出桌面通知（Linux 下通过 `notify-send` 触发，Web 端支持浏览器 `Notification`）。

### 🛡️ 稳固的双层架构 (Truth Layer)
- **常驻真相层**：后端持续消化全量原始 PTY 字节流并维护 4MB 循环回放缓冲（Replay Buffer）与 `vt100` 虚拟屏状态机。
- **一键切换终端**：顶栏与 `Ctrl+\`` 随时可切入标准 `@xterm/xterm` 终端视图，键盘输入直连 PTY，支持无缝终端 resize（TIOCSWINSZ）与历史完整重放。

### 🖥️ 全屏与 TUI 程序无缝感知
- **双通道智能识别**：
  - **备用屏幕序列**：自动捕获 `\x1b[?1049h` / `\x1b[?47h`，覆盖 Vim、Nano、Less、Htop 等经典全屏工具；
  - **内联 TUI 名单**：对 Claude Code、Gemini CLI、Antigravity (agy)、Aider、OpenCode 等内联渲染型 AI CLI 工具进行命令级穿透识别；
- **自适应切换**：程序启动自动切换至全屏终端视图，程序退出自动恢复聊天对话，并配备 400ms 抖动吸收与异常退出强制收敛机制。

### ⌨️ 气泡内嵌交互式答题
- 命令行等待用户输入时（如 `sudo` 密码请求、`apt/dnf` 的 `[y/N]` 确认、CLI 文本输入提示等），无需跳出对话流。
- 自动在气泡下方唤起内嵌表单组件：
  - 密码输入框（输入内容遮罩）
  - 确认按钮组（支持回车/点击快速回答）
- 提交后自动转为遮蔽态，防止敏感情报暴露在聊天历史中。

### 🌐 SSH 远程会话一等公民
- **多层嵌套边界识别**：在远程 SSH、Docker 容器或 Sudo 嵌套 Shell 下，利用两级路标机制（OSC 133 + 哨兵 Prompt 注入），自动将远程命令拆分为独立的气泡流。
- **连接管理器**：会话面板提供独立 SSH 连接入口，支持 `user@host[:port]` 快捷创建，历史主机自动保存与一键复用。
- **身份感知**：连接成功后顶栏自动切换为远程主机设备名，断开后自动平滑恢复。

### 🐚 多 Shell 支持与智能补全
- **Bash / Zsh / Fish 原生集成**：自动探测系统可用 Shell（也可在设置或新建会话时指定），通过 `ZDOTDIR` 代理与事件钩子无侵入注入 OSC 133 语义标记，完整保留用户原有配置。
- **可编程 Tab 补全**：独立于主会话的后台补全引擎，支持 Rust 原生路径/命令快速路径及 Bash / Zsh / Fish 补全适配，穿透 `sudo`、`env`、`nohup` 等前缀。
- **可视化候选菜单**：支持 Tab 循环、方向键选择与目录斜杠自动识别。

### ⌨️ 现代输入体验与表情包指令
- **多行编辑与历史检索**：自动增高输入框（`Shift+Enter` 换行、`Enter` 发送），内置 `Ctrl+R` 模糊历史检索浮层与 Fish 风格灰字幽灵联想（`→` 全量采纳、`Alt+→` 逐词采纳）。
- **表情包快捷指令 (Stickers)**：支持 `{param}` 动态参数模板一键填入与 `Tab` 占位符跳转，并可配置命令成功、报错或等待 `sudo` 密码时的自定义表情包回复。

### 🔒 安全防御与隔离机制
- **高危命令双重防御**：前后端协同拦截 `rm -rf /`、磁盘格式化、fork 炸弹等破坏性指令，必须用户明确二次确认后方可放行。
- **Bubblewrap 容器沙箱**：支持通过环境变量启用 Linux 用户命名空间轻量隔离，阻断非受信命令的网络访问与关键路径篡改。

### 🎨 丰富视觉与个性化
- **多套经典配色**：支持微信（WeChat）、WhatsApp、iMessage 配色方案与深浅色自适应。
- **高保真 ANSI 颜色**：支持 16 色、256 色及 24 位真彩色（TrueColor）高保真文本渲染。
- **等宽字体定制**：内置 JetBrains Mono、Fira Code、Cascadia Code 等主流开发字体即时切换。
- **历史检索与导出**：支持会话全文检索（`Ctrl+F`）与一键导出整洁的 Markdown 会话记录（`/export`）。

---

## 📦 安装与运行

### 方式 1：下载开箱即用的 Linux 发行包（推荐）

Kissa 在 [GitHub Releases](https://github.com/Plus2z/kissa/releases) 提供了适用于现代 Linux 系统的发行包：

#### 🚀 AppImage（免安装便携版）
适用于所有主流 Linux 发行版（Ubuntu、Debian、Fedora、Arch、Manjaro 等）：
```bash
# 赋予可执行权限并直接运行
chmod +x kissa_0.3.0_amd64.AppImage
./kissa_0.3.0_amd64.AppImage
```

#### 📦 RPM 安装包（Fedora / Nobara / RHEL / openSUSE）
```bash
sudo dnf install ./kissa-0.3.0-1.x86_64.rpm
# 安装后可从系统应用程序菜单直接启动，或在终端输入 kissa 运行
```

---

### 方式 2：从源码构建运行

#### 环境要求
- **Rust**: >= 1.80 (`cargo` 编译工具链)
- **Node.js**: >= 18.0.0 (`npm`)
- **系统库**: `webkit2gtk-4.1`（现代主流 Linux 发行版均已预装）
- **Shell**: Bash、Zsh 或 Fish（默认自动探测系统 `$SHELL`）

#### 1. 安装依赖
```bash
git clone https://github.com/Plus2z/kissa.git
cd kissa
npm install
```

#### 2. 启动桌面客户端
```bash
# 方式 A：独立秒开模式（零端口占用、离线内嵌运行）
npm run start:tauri

# 方式 B：前端热重载开发模式（带 Vite HMR 实时预览）
npm run dev:tauri
```

#### 3. 启动无头服务版（远程访问 / 网页终端）
```bash
# 启动轻量 Axum 服务（默认访问 http://127.0.0.1:7788）
cargo run -p kissa-server
```

#### 4. 自行打包 RPM 与 AppImage
```bash
# 同时打包 RPM 和 AppImage
npm run bundle:tauri
```
构建产物将保存在 `target/release/bundle/` 目录下。

---

## 🏛️ 系统架构

Kissa 采用清晰的分层与旁路解耦架构：

```
┌─────────────────────────────────────────────────────────────┐
│                  Kissa Desktop (Tauri v2)                   │
│    本地原生 WebKitGTK 渲染，单进程高效运行，零网络端口开销    │
└──────────────────────────────┬──────────────────────────────┘
                               │ (Tauri IPC 二进制 Channel)
┌──────────────────────────────▼──────────────────────────────┐
│                    Web UI (React 18 + Zustand)              │
│  ┌─────────────────────────────┐  ┌───────────────────────┐ │
│  │   增强展示层 (Bubble Layer)  │  │  事实真相层 (Truth)   │ │
│  │  - 聊天气泡流 (Virtuoso)     │  │  - xterm.js 可视化终端│ │
│  │  - 交互输入框 (InlineInput)  │  │  - 4MB 循环回放缓冲区 │ │
│  │  - 结构化渲染 (Diff / JSON)  │  │  - vt100 虚拟屏状态机 │ │
│  └──────────────▲──────────────┘  └───────────▲───────────┘ │
└─────────────────┼─────────────────────────────┼─────────────┘
                  │ 结构化事件 (Events)          │ 原始字节流 (Raw)
┌─────────────────┴─────────────────────────────┴─────────────┐
│                     Kissa Core (Rust 原生库)                │
│  ┌─────────────────────────────┐  ┌───────────────────────┐ │
│  │    OSC 133 Tokio Actor 标注 │  │     PTY 进程组管理器  │ │
│  │  - 命令边界解析 (A/B/C/D)    │  │  - portable-pty+killpg│ │
│  │  - 哨兵注入与三级降级状态机 │  │  - Bash/Zsh/Fish 集成 │ │
│  │  - 多会话轻量事件广播       │  │  - 智能前缀穿透 Tab补全│ │
│  └─────────────────────────────┘  └───────────────────────┘ │
└──────────────────────────────┬──────────────────────────────┘
                               │
                    ┌──────────▼──────────┐
                    │      系统 PTY       │
                    │  Bash/Zsh/Fish/SSH  │
                    └─────────────────────┘
```

---

## ⌨️ 快捷指令与快捷键

### Slash 斜杠指令（直接在输入框键入）
| 指令 | 说明 |
| :--- | :--- |
| `/clear` | 清理当前界面上的所有对话气泡（不影响后台真实 Shell 状态） |
| `/export` | 将当前会话历史一键导出为格式规范的 Markdown 文档 |
| `/ssh` | 打开 SSH 远程连接面板，支持快速连接历史主机 |
| `/help` | 在聊天流中打印帮助说明指南 |

### 常用快捷键
| 快捷键 | 功能说明 |
| :--- | :--- |
| `Enter` | 发送当前输入的命令 / 在多选补全菜单中确认选中的候选项 |
| `Shift + Enter` | 在输入框中插入换行，编写多行命令 |
| `Tab` | 触发可编程 Tab 补全（在补全菜单中继续向下遍历候选词） |
| `Shift + Tab` | 在补全候选菜单中向上反向遍历 |
| `↑` / `↓` | 浏览历史命令输入记录 / 挑选补全候选项 |
| `→` / `Alt + →` | 采纳灰字幽灵补全 / 逐词采纳 |
| `Ctrl + R` | 打开历史命令模糊检索浮层 |
| `Ctrl + B` | 展开 / 折叠左侧联系人会话栏 |
| `Ctrl + C` | 命令运行中直接向后台 PTY 发送 `\x03` 中断信号 |
| `Ctrl + F` | 唤起全文检索浮层，高亮匹配的历史命令与终端输出 |
| `Ctrl + \`` | 在对话视图与标准终端视图之间切换 |
| `Esc` | 关闭补全浮层或关闭模态窗口 |

---

## ⚙️ 高级配置与安全

### 1. 访问令牌鉴权 (Auth Token)
若将无头服务部署在远程局域网或服务器上，建议配置安全令牌：
```bash
# 启动时注入自定义访问令牌
KISSA_AUTH_TOKEN='YourSecureRandomToken' cargo run -p kissa-server
```
此时 Web 端访问地址需携带令牌：`http://ip:7788/?token=YourSecureRandomToken`，未授权访问将被恒定时间拦截阻断。

### 2. Bubblewrap 隔离沙箱 (Sandbox)
在 Linux 环境下，可以通过 `bwrap` 启用轻量进程沙箱：
```bash
KISSA_SANDBOX=bwrap KISSA_WORKSPACE="$PWD" cargo run -p kissa-server
```
该模式会隔离网络连接，将宿主文件系统设为只读，仅允许会话在指定的 `$PWD` 及临时目录内操作。

---

## 🛠️ 技术栈

- **桌面外壳**：[Tauri v2](https://tauri.app/)（原生 WebKitGTK 驱动，**4.6 MB** 极小体积，冷启动 **< 150ms**）
- **核心底层**：[Rust](https://www.rust-lang.org/) (`kissa-core`) + [portable-pty](https://github.com/wez/wezterm/tree/main/pty) + [Tokio](https://tokio.rs/) + [vt100](https://crates.io/crates/vt100)
- **前端视图**：[React 18](https://react.dev/) + [TypeScript 5.7](https://www.typescriptlang.org/) + [Tailwind CSS v4](https://tailwindcss.com/)
- **状态管理**：[Zustand 5](https://github.com/pmndrs/zustand)
- **虚拟滚动**：[React Virtuoso](https://virtuoso.dev/)
- **终端仿真**：[@xterm/xterm](https://xtermjs.org/) + [@xterm/addon-fit](https://xtermjs.org/)
- **无头服务**：[Axum](https://github.com/tokio-rs/axum) (`kissa-server`) + WebSocket

---

## 🤝 参与贡献

欢迎提交 Issue 与 Pull Request！

```bash
# 运行全部测试（68 项 Rust 原生单测 + 43 项 E2E 协议回归测试）
npm test

# 运行前端静态类型检查
npm run typecheck

# 运行 Rust 规范检查
cargo clippy --workspace -- -D warnings
```

---

## 📄 开源许可

本项目基于 [MIT License](./LICENSE) 开源发布。

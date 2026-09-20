# Kissa (Terminal-Chat) v0.3.0 Release Notes

> **"以真实终端状态为事实来源（Truth Layer 为物理事实），聊天气泡只是增强视图。"**

Kissa `v0.3.0` 是项目发展史上的重要里程碑版本！在本次更新中，我们彻底告别了体积臃肿的 `Electron 33 + Node.js + Python PTY Bridge` 传统架构，全面转向由 **`Tauri v2 + Rust Core + 原生 WebKitGTK`** 驱动的高性能桌面单进程客户端与可选轻量无头服务。

---

## ⚡ 架构飞跃与性能对比 (Architecture & Performance)

| 指标 | v0.2.1 (Electron + Node + Python) | v0.3.0 (Tauri v2 + Rust) | 提升幅度 |
| :--- | :--- | :--- | :---: |
| **RPM 安装包体积** | 86.4 MB | **4.6 MB** | **体积骤降 94.7%** |
| **运行时依赖** | 需完整 Node.js、Electron、Python3 | **零外部依赖** (独立 Rust 原生编译二进制) | 彻底解耦 |
| **冷启动耗时** | ~1200 ms | **< 150 ms** | **快 8 倍** |
| **内存底噪开销 (Idle RSS)** | ~180 MB - 260 MB | **~38 MB - 52 MB** | **节约 ~75% 内存** |
| **进程模型** | Electron 主进程 + 渲染进程 + Node 服务 + Python 桥接 (4+ 个进程) | **单进程高效运行** (原生 IPC 零端口开销) | 极大简化 |

---

## 🚀 核心新特性与改进 (Key Features & Highlights)

### 1. 纯 Rust 领域核心库 (`kissa-core`)
- **零孤儿进程的 PTY 调度**：基于 `portable-pty`，通过 Linux 原生进程组 (`setpgid`) 与 `killpg` 实现父子孙进程级联回收，彻底告别后台残留进程。
- **高并发 Tokio Actor 语义标注器**：全新重写的 `Osc133Annotator`，采用无锁 Actor 事件循环，完美支持 OSC 133 命令切分（A/B/C/D 边界）、备用屏 400ms 消抖吸收与三级嵌套降级机（OSC133 $\rightarrow$ 哨兵模式 $\rightarrow$ 直通流）。
- **流式多字节 UTF-8 容错解码**：解决终端输出跨 8KB Chunk 到达时的中文与 Emoji 截断问题，杜绝密码提示卡死与乱码。
- **智能命令穿透与 Tab 补全**：
  - 非交互式 Bash 异步调度与 ASCII 30 (`\x1e`) 目录标记识别；
  - 支持 `sudo`、`env`、`nohup` 及各类带参前缀穿透（如 `sudo -u root git log`）；
  - 支持包含中文与 Emoji（如 `🚀`）前缀命令的高精度光标补全。

### 2. 双模驱动架构 (`Tauri IPC` + `Axum Headless`)
- **Tauri 桌面单进程客户端 (`kissa-tauri`)**：
  - 采用 Tauri v2 双向二进制 Channel，零网络 TCP 端口消耗；
  - 启动层注入 `WEBKIT_DISABLE_DMABUF_RENDERER=1` 防御，彻底根除 Linux WebKitGTK 硬件加速段错误风险；
  - 支持独立离线启动模式（`npm run start:tauri`），内嵌静态资源，无需启动任何本地开发端口。
- **Axum 无头服务 (`kissa-server`)**：
  - 提供轻量高性能的独立服务模式（`cargo run -p kissa-server`），支持 Web 远程终端接入；
  - 增强 Token 认证的恒定时间比较，防护时序侧信道攻击（Timing Attack）；
  - 严格拦截未匹配 API 路由，规范返回 JSON 404，不污染 SPA 静态文件。

### 3. 前端界面零侵入体验保证 (`@kissa/web`)
- **网络门面策略透明注入**：保持 `net.ts` 既有单例导出 100% 不变，8 个业务组件（输入框、历史面板、SSH 对话框、终端视口等）零修改无缝对接。
- **原生用户头像响应式呈现**：自动探测 Linux 系统头像（`~/.face`、AccountsService），并通过 Base64 响应式状态下发，消除初次渲染的空白破图。
- **WebKitGTK 字体加载保护**：在终端视图挂载前等待 `document.fonts.ready`，确保等宽字体完全就绪后精准自适应终端列数与行数。

---

## 📦 发行包下载与安装 (Downloads & Installation)

已随本次构建生成适用于现代 Linux 发行版的安装包（位于 `target/release/bundle/`）：

### 1. RPM 安装包（推荐用于 Fedora、Nobara、RHEL、openSUSE）
- **文件名**: `kissa-0.3.0-1.x86_64.rpm`
- **体积**: **4.6 MB**
- **安装方式**:
  ```bash
  sudo dnf install ./kissa-0.3.0-1.x86_64.rpm
  ```
  安装后可从系统应用程序菜单直接点击 **Kissa** 图标启动，或在终端输入 `kissa` 运行。

### 2. AppImage 通用免安装便携版（适用于 Ubuntu、Debian、Arch 等）
- **文件名**: `kissa_0.3.0_amd64.AppImage`
- **体积**: **105 MB**（内含全部 WebKitGTK 运行时环境及依赖库，开箱即用）
- **运行方式**:
  ```bash
  chmod +x kissa_0.3.0_amd64.AppImage
  ./kissa_0.3.0_amd64.AppImage
  ```

---

## 🛠️ 质量验证指标 (Verification Metrics)

- **Rust 原生单元与状态机测试**: `cargo test --workspace` $\rightarrow$ **36 / 36 全部通过** (耗时 4.33s)
- **Rust 静态规范检查**: `cargo clippy --workspace -- -D warnings` $\rightarrow$ **0 告警，0 错误**
- **前端静态类型检查**: `npm run typecheck` $\rightarrow$ **TypeScript 0 错误**
- **端到端黑盒协议回归测试**: `npm test` $\rightarrow$ **23 / 23 项协议断言 100% 绿灯全通**

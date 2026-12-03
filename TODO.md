# Kissa (Terminal-Chat) Roadmap & TODO List

> 优先级排序原则：**基线收尾 → 当前选定方向 → 实用升级 → 有趣玩法**

---

## P0：当前基线收尾

- [x] 验收并合并 `feat/refresh-card` 分支（`vt100` 虚拟屏 `CommandScreen` 实时刷新区、`kissa-server` 鉴权与跨域加固、`ssh.rs` 目标校验）
- [x] 清理 v0.3.0 迁移后遗留的旧 `server/`、`desktop/` 目录与 `package.json` 中的 Electron 残余配置

---

## P1：下一步重点 — 微信式桌面 UI 重构 × 常驻左侧联系人栏与通知

- [ ] 使用 Google Stitch 重新设计桌面端微信式 UI（导出 `screen.png` / `code.html` / `DESIGN.md` 至 `docs/ui-stitch-v2/`），保留深浅色与微信/WhatsApp/iMessage 皮肤令牌体系
- [x] 实现可折叠常驻「左侧联系人/会话列表」（搜索过滤、新建本地/SSH 快捷入口、独立头像、环境角标如 `SSH`/`PROD`/`Sandbox`、最近输出摘要与时间）
- [x] 后端多会话后台事件轻量广播（`kissa-core` + `kissa-tauri` / `kissa-server`：原始 PTY 字节流仍仅推当前激活会话，同时向前端广播非激活会话的状态变更、摘要与输入请求）
- [x] 未读红点与状态高亮（未读计数、运行中呼吸指示、红色 `[等待输入]` / `[失败]` 摘要提示，切入会话自动清零）
- [x] 桌面原生系统通知（Tauri 接入 `tauri-plugin-notification`，Web 端降级为浏览器 `Notification` API；后台命令完成/报错/等待密码时弹出，点击直达对应会话）
- [ ] 自动解析 `~/.ssh/config` 主机别名并在 SSH 面板/联系人栏中一键连接（扩展 `crates/kissa-core/src/ssh.rs`）

---

## P2：实用方向 — 迈向主力日用终端

- [x] 真正接通 Zsh / Fish 支持（接入 `crates/kissa-core/assets/shell/integration.zsh` 与 `integration.fish`，解除 `session.rs` 对 Bash 的强绑定，扩展 `completion.rs` 补全引擎）
- [x] 输入体验升级：将 `InputBar.tsx` 升级为自动增高多行 `<textarea>`（`Enter` 发送、`Shift+Enter` 换行），增加 Fish 风格历史幽灵联想与 `Ctrl+R` 模糊历史搜索弹层
- [ ] 输出气泡可交互语义：自动识别 URL、`file:line:col` 报错位置与本地路径，支持点击打开或跳转
- [ ] 扩充结构化视图：在 `git diff` 与 `JSON` 基础上支持表格类输出卡片（`docker ps`、`ss`、`df -h`、`ps` 等，带排序/筛选）与图片内联预览
- [ ] 会话与配置持久化：聊天历史落盘至本地 SQLite/JSONL（重启可回溯历史记录）；将 `stickers.ts` 中的贴纸与状态回复配置从 `localStorage` 迁移至 `~/.config/kissa/`

---

## P3：有趣方向 — 把「IM 聊天 + 喫茶」玩到极致

- [ ] 「多机群聊」模式（SSH Broadcast Group）：将多台 SSH 主机拉入同一个群聊并行发命令，各主机带独立头像与标识依次回复气泡，支持 `@host` 单点对话
- [ ] 微信式「文件传输」气泡：SSH 会话拖入本地文件时支持选择“插入路径”或“通过 SCP/SFTP 发送文件并展示文件进度卡片”，支持远端文件一键下载
- [ ] 表情包升级为「终端情绪 / 梗图规则引擎」：支持按耗时阈值、输出关键词（`Permission denied` / `OOM` / `CONFLICT`）、连续失败次数触发回复表情包，并支持 `.kissa-pack.json` 表情包合集导入导出
- [ ] 气泡「引用回复」与轻量 `@AI` 咖啡师：右键引用输出气泡进行快捷 `grep`/`jq`/`awk` 过滤；可选接入本地 CLI（`claude`/`gemini`/`aider`/`ollama`）或自定义 API Key，支持报错诊断与带「填入/运行」按钮的命令建议气泡
- [ ] 喫茶氛围与仪式感：可选轻量提示音（发送/后台完成/报错）、自定义聊天背景图、`/stats` 生成「今日喫茶小票」统计卡片

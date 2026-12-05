<div align="center">

<img src="./docs/assets/icon-128.png" alt="Kissa Logo" width="100" />

# Kissa (Terminal-Chat)

**Transforming native terminal interactions into an elegant, conversational stream.**  
*The real terminal state is the single source of truth; chat bubbles are just an enhanced view.*

[![Version](https://img.shields.io/badge/version-0.3.0-blue.svg?style=flat-square)](./package.json)
[![Platform](https://img.shields.io/badge/platform-Linux%20(AppImage%20%7C%20RPM)-orange.svg?style=flat-square)](https://github.com/Plus2z/kissa)
[![Tauri](https://img.shields.io/badge/Tauri-v2-FFC131.svg?style=flat-square&logo=tauri)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-1.80+-DEA584.svg?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB.svg?style=flat-square&logo=react)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.7-3178C6.svg?style=flat-square&logo=typescript)](https://www.typescriptlang.org/)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](./LICENSE)

**English** | [简体中文](./README.md)

[Features](#-key-features) • [Installation & Usage](#-installation--usage) • [Architecture](#-architecture) • [Shortcuts](#-shortcuts--slash-commands) • [Configuration](#-advanced-configuration--security)

<br/>

<img src="./docs/assets/screenshot.png" alt="Kissa Screenshot" width="850" />

</div>

---

## 📖 Introduction

**Kissa (喫茶)** draws its name from the Japanese word for "tea-drinking" or a cozy café (*kissaten*). The idea was born from an imagery of calm, orderly conversation—interacting with a terminal should feel as unhurried and delightful as sipping coffee in an afternoon tearoom. It was never built to be a rigid, world-disrupting "productivity behemoth." Built purely **just for fun**, Kissa reimagines the cold, monochrome scrolling waterfall into a charming, aesthetic tea chat between human and machine.

### Core Highlights

- **Bubble-Based Conversational Flow**: Say goodbye to cluttered, infinite walls of scrolling text. Deeply integrated with your shell via an out-of-band state machine, commands, outputs, duration metrics, and exit codes are reconstructed into clean, self-contained dialogue bubbles—every press of Enter feels as natural as sending a message.
- **The Real Terminal as Single Source of Truth**: Unlike superficial UI wrappers, Kissa's underlying PTY byte stream runs uninhibited in the background—never tampering with, swallowing, or dropping data. The bubbles are merely a harmless, non-intrusive sideband enhancement; whenever complex full-screen applications or unfamiliar output patterns are encountered, Kissa seamlessly falls back to a standard terminal view with a 100% reliable hard fallback guarantee.

---

## ✨ Key Features

### 💬 Conversational Bubbles
- **Decoupled Commands & Outputs**: Commands are right-aligned with current working directory (Cwd) and execution timestamps; outputs are neatly left-aligned.
- **Smart Folding & Live Viewport**: Outputs exceeding 30 lines are automatically folded in the middle (preserving the first 8 and last 8 lines); a built-in `vt100` virtual screen renders a Live Viewport for in-place multi-line/single-line progress updates (`dnf`, `docker`, `curl`, `wget`).
- **📄 Pager Bubble (Document Cards)**: Long outputs from tools like `man`, `cat`, and `less` are rendered as responsive reading cards with line numbers, copy actions, full-screen toggle, and native pager navigation keys (`b`, `Space`, `/`, `q`).
- **Structured Rendering**: Automatically recognizes `git diff` with unified syntax-highlighted additions/deletions and pure JSON formatted as interactive collapsible trees, with instant toggling back to raw text.
- **Status & Exit Codes**: Live pulsating indicators during execution, green success badges, and clear red indicators for non-zero exit codes with millisecond-precision timing.

### 👥 Persistent Contact Sidebar & Notifications
- **WeChat-Style Multi-Session Sidebar**: Collapsible left contact list (`Ctrl+B`) showing local, sandbox, and SSH sessions with avatars, environment badges, live activity indicators, and latest output previews.
- **Unread Badges & Status Highlights**: Background sessions accumulate red unread counts and highlight `[Input]` / `[Failed]` states in the sidebar, clearing automatically when switched into focus.
- **Native Desktop Notifications**: Sends desktop notifications when background commands finish, fail, or await password input (`notify-send` on Linux, browser `Notification` API in Web mode).

### 🛡️ Resilient Dual-Layer Architecture (Truth Layer)
- **Persistent Replay Buffer**: Continuously captures the full raw PTY byte stream in a 4MB rolling replay buffer backed by a `vt100` virtual screen state machine.
- **Instant Terminal Fallback**: Switch to a fully functional `@xterm/xterm` view at any time (`Ctrl+\``), featuring direct PTY keyboard interaction, dynamic window resizing (TIOCSWINSZ), and complete historical replay.

### 🖥️ Full-Screen & TUI Program Awareness
- **Dual-Channel Detection**:
  - **Alternate Screen Buffer Detection**: Catches `\x1b[?1049h` / `\x1b[?47h` sequences for classic tools like Vim, Nano, Less, and Htop.
  - **Inline TUI Registry**: Command-level detection for modern inline AI CLI tools (such as Claude Code, Gemini CLI, Antigravity/agy, Aider, OpenCode, etc.).
- **Smooth Auto-Switching**: Automatically transitions to the full-screen terminal on launch and smoothly restores the chat stream upon exit, equipped with a 400ms jitter debounce and crash convergence safeguards.

### ⌨️ In-Bubble Interactive Prompts
- Prompts requiring user input (such as `sudo` password requests, `[y/N]` confirmations, or text inputs) are handled directly within the bubble stream without switching views.
- Embedded input components include:
  - Masked password input fields.
  - Quick-action confirmation buttons (Yes / No).
- Completed inputs transition into an obscured state to prevent sensitive credentials from lingering in conversation history.

### 🌐 First-Class SSH & Nested Shells
- **Multi-Tier Boundary Recognition**: In remote SSH, Docker containers, or `sudo` nested shells, a two-level landmark mechanism (OSC 133 + Sentinel Prompt Injection) reliably breaks down remote sessions into distinct command bubbles.
- **Connection Manager**: Dedicated SSH connection modal supporting `user@host[:port]`, complete with persistent history and quick reconnects.
- **Device Identity**: Automatically reflects the remote hostname in the top bar while connected, returning seamlessly to the local machine identity upon disconnect.

### 🐚 Multi-Shell Support & Smart Completion
- **Native Bash / Zsh / Fish Integration**: Automatically detects available shells (or lets you pick a default in Settings / per new session), injecting OSC 133 markers non-invasively via `ZDOTDIR` proxies and shell event hooks without altering user dotfiles.
- **Programmable Tab Completion**: Out-of-band completion engine with Rust native fast-paths and Bash / Zsh / Fish completion adapters, piercing prefixes like `sudo`, `env`, and `nohup`.
- **Visual Candidate Popup**: Supports Tab cycling, arrow-key navigation, and automatic trailing slashes for directories.

### ⌨️ Modern Input & Command Stickers
- **Multi-line Editing & History Search**: Auto-expanding input bar (`Shift+Enter` for newlines, `Enter` to send), `Ctrl+R` fuzzy reverse history search overlay, and Fish-style inline ghost autosuggestions (`→` to accept, `Alt+→` word-by-word).
- **Command Stickers**: Parameterized `{param}` command templates with `Tab` placeholder jumping, plus configurable custom sticker replies on command success, failure, or `sudo` password prompts.

### 🔒 Safety & Sandboxing
- **Dual-Layer Dangerous Command Interception**: Client and server cooperate to trap destructive commands (e.g., `rm -rf /`, disk formatting, fork bombs), requiring explicit confirmation before execution.
- **Bubblewrap Container Isolation**: Optional Linux user-namespace sandboxing via `bwrap` to disable network access and restrict filesystem modifications to designated directories.

### 🎨 Customization & Aesthetics
- **Theme Palettes**: Clean WeChat, WhatsApp, and iMessage inspired bubble styles with adaptive Light and Dark modes.
- **TrueColor ANSI Fidelity**: Full support for 16-color, 256-color, and 24-bit TrueColor output.
- **Typography**: On-the-fly switching between popular developer monospaced fonts (JetBrains Mono, Fira Code, Cascadia Code, etc.).
- **Search & Export**: Full-text conversational search (`Ctrl+F`) and one-click export to structured Markdown logs (`/export`).

---

## 📦 Installation & Usage

### Method 1: Ready-to-Use Linux Packages (Recommended)

Pre-built binaries are available on [GitHub Releases](https://github.com/Plus2z/kissa/releases):

#### 🚀 AppImage (Portable, Universal Linux)
Works on virtually any modern Linux distribution (Ubuntu, Debian, Fedora, Arch, Manjaro, etc.):
```bash
chmod +x kissa_0.3.0_amd64.AppImage
./kissa_0.3.0_amd64.AppImage
```

#### 📦 RPM Package (Fedora / Nobara / RHEL / openSUSE)
```bash
sudo dnf install ./kissa-0.3.0-1.x86_64.rpm
# Launch directly from your application launcher or run `kissa` from the terminal
```

---

### Method 2: Building from Source

#### Prerequisites
- **Rust**: >= 1.80 (`cargo` build toolchain)
- **Node.js**: >= 18.0.0 (`npm`)
- **System Libraries**: `webkit2gtk-4.1` (pre-installed on most modern Linux distributions)
- **Shell**: Bash, Zsh, or Fish (auto-detected from `$SHELL`)

#### 1. Clone and Install Dependencies
```bash
git clone https://github.com/Plus2z/kissa.git
cd kissa
npm install
```

#### 2. Start Desktop Client
```bash
# Option A: Standalone Instant Mode (embedded offline assets, zero local ports)
npm run start:tauri

# Option B: Frontend Hot-Reload Development Mode (with Vite HMR)
npm run dev:tauri
```

#### 3. Start Headless Server (Remote / Web Terminal)
```bash
# Start lightweight Axum server (default at http://127.0.0.1:7788)
cargo run -p kissa-server
```

#### 4. Packaging RPM & AppImage
```bash
# Package both RPM and AppImage
npm run bundle:tauri
```
Artifacts will be placed in the `target/release/bundle/` directory.

---

## 🏛️ Architecture

Kissa implements a decoupled, sideband streaming architecture:

```
┌─────────────────────────────────────────────────────────────┐
│                  Kissa Desktop (Tauri v2)                   │
│    Native WebKitGTK rendering, single-process, zero TCP     │
└──────────────────────────────┬──────────────────────────────┘
                               │ (Tauri IPC Binary Channel)
┌──────────────────────────────▼──────────────────────────────┐
│                    Web UI (React 18 + Zustand)              │
│  ┌─────────────────────────────┐  ┌───────────────────────┐ │
│  │     Enhanced Bubble Layer   │  │   Truth Layer (Core)  │ │
│  │  - Virtualized Chat Stream  │  │  - xterm.js Visualizer│ │
│  │  - Inline Prompt Forms      │  │  - 4MB Rolling Buffer │ │
│  │  - Structured Views (Diff)  │  │  - vt100 Virtual Screen│ │
│  └──────────────▲──────────────┘  └───────────▲───────────┘ │
└─────────────────┼─────────────────────────────┼─────────────┘
                  │ Structured Events            │ Raw Stream
┌─────────────────┴─────────────────────────────┴─────────────┐
│                    Kissa Core (Rust Native)                 │
│  ┌─────────────────────────────┐  ┌───────────────────────┐ │
│  │     OSC 133 Tokio Actor     │  │  PTY Process Manager  │ │
│  │  - Command Boundary (A/B/C) │  │  - portable-pty+killpg│ │
│  │  - Sentinel SSH Engine      │  │  - Bash/Zsh/Fish Hook │ │
│  │  - Multi-Session Broadcast  │  │  - Prefix-Aware Compl │ │
│  └─────────────────────────────┘  └───────────────────────┘ │
└──────────────────────────────┬──────────────────────────────┘
                               │
                    ┌──────────▼──────────┐
                    │      System PTY     │
                    │  Bash/Zsh/Fish/SSH  │
                    └─────────────────────┘
```

---

## ⌨️ Shortcuts & Slash Commands

### Slash Commands (Type in input bar)
| Command | Description |
| :--- | :--- |
| `/clear` | Clears all current chat bubbles (underlying shell state remains intact) |
| `/export` | Exports the full conversation history to a clean Markdown document |
| `/ssh` | Opens the SSH connection modal for quick host management |
| `/help` | Prints the interactive guide card in the stream |

### Keyboard Shortcuts
| Shortcut | Action |
| :--- | :--- |
| `Enter` | Submits command / Applies highlighted completion candidate |
| `Shift + Enter` | Inserts a newline for multi-line command editing |
| `Tab` | Triggers programmable completion / Cycles through candidates |
| `Shift + Tab` | Cycles backwards through completion candidates |
| `↑` / `↓` | Navigates command history / Highlights completion items |
| `→` / `Alt + →` | Accepts ghost autosuggestion / accepts next word |
| `Ctrl + R` | Opens fuzzy reverse command history search |
| `Ctrl + B` | Toggles the left session contact sidebar |
| `Ctrl + C` | Sends `\x03` interrupt signal to running foreground processes |
| `Ctrl + F` | Toggles full-text search bar with result navigation |
| `Ctrl + \`` | Switches between Chat View and Terminal View |
| `Esc` | Closes completion menu or active modal |

---

## ⚙️ Advanced Configuration & Security

### 1. Authentication Token
When deploying the headless service on a local network or remote server, setting an authentication token is strongly recommended:
```bash
KISSA_AUTH_TOKEN='YourSecureRandomToken' cargo run -p kissa-server
```
Access the client with the token query parameter: `http://<ip>:7788/?token=YourSecureRandomToken`. Unauthorized requests will be rejected with constant-time comparison.

### 2. Bubblewrap Sandbox
On Linux systems with `bwrap` installed, enable lightweight user-namespace isolation:
```bash
KISSA_SANDBOX=bwrap KISSA_WORKSPACE="$PWD" cargo run -p kissa-server
```
This isolates network access, mounts the host root as read-only, and restricts write operations strictly to the designated workspace and session temporary directory.

---

## 🛠️ Tech Stack

- **Desktop Shell**: [Tauri v2](https://tauri.app/) (Native WebKitGTK engine, **4.6 MB** tiny footprint, cold start **< 150ms**)
- **Core Engine**: [Rust](https://www.rust-lang.org/) (`kissa-core`) + [portable-pty](https://github.com/wez/wezterm/tree/main/pty) + [Tokio](https://tokio.rs/) + [vt100](https://crates.io/crates/vt100)
- **Frontend**: [React 18](https://react.dev/) + [TypeScript 5.7](https://www.typescriptlang.org/) + [Tailwind CSS v4](https://tailwindcss.com/)
- **State Management**: [Zustand 5](https://github.com/pmndrs/zustand)
- **Virtualization**: [React Virtuoso](https://virtuoso.dev/)
- **Terminal Core**: [@xterm/xterm](https://xtermjs.org/) + [@xterm/addon-fit](https://xtermjs.org/)
- **Headless Server**: [Axum](https://github.com/tokio-rs/axum) (`kissa-server`) + WebSocket

---

## 🤝 Contributing

Contributions, issues, and feature requests are welcome!

```bash
# Run all tests (68 Rust native unit tests + 43 E2E protocol tests)
npm test

# Run frontend TypeScript type checking
npm run typecheck

# Run Rust linter
cargo clippy --workspace -- -D warnings
```

---

## 📄 License

This project is licensed under the [MIT License](./LICENSE).

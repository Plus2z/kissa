/**
 * 聊天消息状态(增强视图层)。
 *
 * 注意边界:这里的消息全部来自服务端旁路标注(command_start/output/command_end)。
 * 标注缺失或损坏时,视图层应引导用户切换到终端视图(真相层)兜底,
 * 而不是假设数据总是完整。
 */

import { create } from 'zustand'
import type { ServerMessage, SessionSummaryData, SshTarget } from './protocol'
import type { ConnStatus } from './transport/types'

/** 超过此行数的输出气泡默认折叠 */
const COLLAPSE_THRESHOLD = 30
const HISTORY_STORAGE_KEY = 'kissa.history'
const SIDEBAR_STORAGE_KEY = 'kissa.sidebarOpen'
const HISTORY_MAX = 500

function loadPersistedHistory(): string[] {
  try {
    const raw = localStorage.getItem(HISTORY_STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    if (Array.isArray(parsed)) {
      return parsed.filter((x): x is string => typeof x === 'string' && x.trim().length > 0).slice(-HISTORY_MAX)
    }
  } catch {
    /* ignore */
  }
  return []
}

function savePersistedHistory(history: string[]): void {
  try {
    localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(history.slice(-HISTORY_MAX)))
  } catch {
    /* ignore */
  }
}

function loadSidebarOpen(): boolean {
  try {
    const raw = localStorage.getItem(SIDEBAR_STORAGE_KEY)
    if (raw === 'true') return true
    if (raw === 'false') return false
  } catch {
    /* ignore */
  }
  return typeof window !== 'undefined' ? window.innerWidth >= 768 : true
}

function exceedsCollapseThreshold(content: string): boolean {
  let newlines = 0
  let idx = -1
  while ((idx = content.indexOf('\n', idx + 1)) !== -1) {
    if (++newlines >= COLLAPSE_THRESHOLD) return true
  }
  return false
}

function appendCommandHistory(history: string[], cmdText: string): string[] {
  if (!cmdText || !cmdText.trim()) return history
  if (history.length > 0 && history[history.length - 1] === cmdText) return history
  const idx = history.indexOf(cmdText)
  const next =
    idx === -1
      ? [...history, cmdText]
      : [...history.slice(0, idx), ...history.slice(idx + 1), cmdText]
  const capped = next.length > HISTORY_MAX ? next.slice(next.length - HISTORY_MAX) : next
  savePersistedHistory(capped)
  return capped
}

export type OutputStatus = 'running' | 'done' | 'failed' | 'ended'

export interface ChatMessage {
  id: string
  kind: 'command' | 'output' | 'system' | 'sticker'
  ts: number
  // sticker 独立图片气泡
  image?: string
  stickerName?: string
  // command
  text?: string
  cwd?: string | null
  /** 发送命令时携带的表情包图标 (emoji) */
  stickerIcon?: string
  // output
  commandId?: string
  content?: string
  status?: OutputStatus
  exitCode?: number | null
  durationMs?: number
  collapsed?: boolean
  /** 结构化增强视图(diff/json);原文仍在 content,可随时切回 */
  structured?: { kind: 'diff' | 'json'; data: unknown }
  /** 是否以分页长文本卡片气泡呈现 */
  isPager?: boolean
  program?: string
  /** 命令关联的专属完成态图标 */
  stickerSuccessIcon?: string
  stickerFailureIcon?: string
  /** 活跃刷新区文本 (运行中原地替换，DOM 节点恒定) */
  live?: string
}

export interface PendingStickerMeta {
  text: string
  name?: string
  image?: string
  icon?: string
  successIcon?: string
  failureIcon?: string
  ts: number
}

const pendingStickers: PendingStickerMeta[] = []

export function queuePendingSticker(meta: Omit<PendingStickerMeta, 'ts'>) {
  pendingStickers.push({ ...meta, ts: Date.now() })
  if (pendingStickers.length > 20) pendingStickers.shift()
}

export function consumePendingSticker(cmdText: string): PendingStickerMeta | null {
  const trimmed = cmdText.trim()
  const now = Date.now()
  while (pendingStickers.length > 0 && now - pendingStickers[0]!.ts > 60_000) {
    pendingStickers.shift()
  }
  const idx = pendingStickers.findIndex((s) => s.text === trimmed)
  if (idx !== -1) {
    const [found] = pendingStickers.splice(idx, 1)
    return found || null
  }
  return null
}

/** 当前活跃的交互输入请求(气泡内嵌输入组件的数据) */
export interface InputRequest {
  commandId: string
  kind: 'password' | 'confirm' | 'text'
  prompt: string
}

interface AppState {
  connStatus: ConnStatus
  sessionId: string | null
  cwd: string
  /** 服务端上报的主机名(本机设备名,终端名的默认来源) */
  hostname: string
  /** 用户自定义会话名(终端名);空 = 回退设备名/SSH 目标 */
  sessionName: string
  /** 当前 SSH 连接目标(终端名 = 目标设备) */
  sshTarget: SshTarget | null
  /** 当前边界识别模式 */
  boundaryMode: 'osc133' | 'sentinel' | 'passthrough'
  boundaryDepth: number
  nestedTargetName: string | null
  messages: ChatMessage[]
  /** 当前正在运行的命令 ID (增量维护,避免组件订阅整个 messages 数组) */
  runningCommandId: string | null
  /** 去重且按执行时间顺序排列的命令历史 */
  commandHistory: string[]
  /** 全屏程序状态(备用屏缓冲区/程序名单) */
  fullscreen: { active: boolean; commandId: string | null; mode?: 'tui' | 'pager'; program?: string }
  /** 活跃的输入请求 */
  inputRequest: InputRequest | null
  /** 全局会话列表(左侧联系人栏) */
  sessions: SessionSummaryData[]
  /** 后台会话未读消息计数 */
  unreadCounts: Record<string, number>
  /** 左侧联系人栏展开状态 */
  sidebarOpen: boolean
  handleServer: (msg: ServerMessage) => void
  setConnStatus: (s: ConnStatus) => void
  /** 本地即时更新当前会话名(重命名后无服务端回执) */
  setSessionName: (name: string) => void
  setSessions: (sessions: SessionSummaryData[]) => void
  upsertSession: (summary: SessionSummaryData) => void
  removeSession: (sessionId: string) => void
  incrementUnread: (sessionId: string) => void
  clearUnread: (sessionId: string) => void
  setSidebarOpen: (open: boolean) => void
  reset: () => void
  toggleCollapse: (id: string) => void
  togglePager: (id: string) => void
}

export function isPagerCommandClient(cmdline: string): boolean {
  const skip = new Set(['sudo', 'env', 'nohup', 'command', 'exec', 'time', 'nice'])
  const parts = cmdline.trim().split(/\s+/)
  let prog = ''
  for (const t of parts) {
    if (skip.has(t)) continue
    if (t.includes('=')) continue
    if (t.length === 0) continue
    prog = t.split('/').pop()!.toLowerCase()
    break
  }
  const pagers = new Set([
    'man', 'less', 'more', 'most', 'pg',
    'cat', 'bat', 'batcat', 'tac', 'nl', 'head', 'tail',
    'info', 'pydoc', 'perldoc', 'ri', 'tldr', 'cheat',
    'zcat', 'zless', 'zmore', 'bzcat', 'bzless', 'xzcat', 'xzless',
  ])
  if (pagers.has(prog)) return true
  const trimmed = cmdline.trim().replace(/^(?:sudo|env|command|time|nice)\s+/, '')
  if (/^git\s+(log|diff|show|blame)\b/.test(trimmed)) return true
  if (/^journalctl\b/.test(trimmed)) return true
  if (/^systemctl\s+(status|cat|list-unit-files)\b/.test(trimmed)) return true
  return false
}

export const useStore = create<AppState>()((set) => ({
  connStatus: 'connecting',
  sessionId: null,
  cwd: '~',
  hostname: '',
  sessionName: '',
  sshTarget: null,
  boundaryMode: 'osc133',
  boundaryDepth: 0,
  nestedTargetName: null,
  messages: [],
  runningCommandId: null,
  commandHistory: loadPersistedHistory(),
  fullscreen: { active: false, commandId: null },
  inputRequest: null,
  sessions: [],
  unreadCounts: {},
  sidebarOpen: loadSidebarOpen(),

  handleServer: (msg) => {
    switch (msg.type) {
      case 'ready':
        set((s) => {
          const { [msg.sessionId]: _cleared, ...restUnread } = s.unreadCounts
          return {
            sessionId: msg.sessionId,
            hostname: msg.hostname,
            sessionName: msg.name ?? '',
            unreadCounts: restUnread,
            messages: msg.resumed
              ? s.messages
              : [
                  ...s.messages,
                  { id: `sys-${Date.now()}`, kind: 'system', ts: Date.now(), text: `会话就绪(${msg.shell})` },
                ],
          }
        })
        break
      case 'cwd':
        set({ cwd: msg.cwd })
        break
      case 'ssh_target': {
        // SSH 会话在对话流里的呈现:连接/断开系统气泡(适配对话界面)
        const text = msg.target
          ? `🔌 已连接 ${msg.target.user ? msg.target.user + '@' : ''}${msg.target.host}(SSH)`
          : '🔌 SSH 连接已断开'
        set((s) => ({
          sshTarget: msg.target,
          messages: [
            ...s.messages,
            { id: `ssh-${Date.now()}-${s.messages.length}`, kind: 'system', ts: Date.now(), text },
          ],
        }))
        break
      }
      case 'boundary_mode': {
        const modeLabel =
          msg.mode === 'osc133'
            ? '🎯 高精度 Shell 集成 (OSC 133)'
            : msg.mode === 'sentinel'
            ? '⚡ 哨兵兼容模式'
            : '🛡️ 兼容透传模式 (整段流式展示)'
        set((s) => {
          const messages =
            msg.depth > 0
              ? [
                  ...s.messages,
                  {
                    id: `bmode-${Date.now()}-${s.messages.length}`,
                    kind: 'system' as const,
                    ts: Date.now(),
                    text: `[${msg.targetName || '嵌套环境'}] 边界模式: ${modeLabel}`,
                  },
                ]
              : s.messages
          return {
            boundaryMode: msg.mode,
            boundaryDepth: msg.depth,
            nestedTargetName: msg.targetName ?? null,
            messages,
            runningCommandId: selectRunning(messages, msg.depth)?.commandId ?? null,
          }
        })
        break
      }
      case 'command_start': {
        const isPager = isPagerCommandClient(msg.text)
        const stickerMeta = consumePendingSticker(msg.text)
        const newMsgs: ChatMessage[] = []

        // 如果命令有关联表情包(图片或图标), 先发送独立的表情包图片气泡(如截图所示)
        if (stickerMeta && (stickerMeta.image || stickerMeta.icon)) {
          newMsgs.push({
            id: `stk-${msg.commandId}`,
            kind: 'sticker',
            ts: msg.startedAt,
            image: stickerMeta.image,
            stickerIcon: stickerMeta.icon,
            stickerName: stickerMeta.name,
          })
        }

        newMsgs.push(
          {
            id: `cmd-${msg.commandId}`,
            kind: 'command',
            ts: msg.startedAt,
            text: msg.text,
            cwd: msg.cwd,
          },
          {
            id: `out-${msg.commandId}`,
            kind: 'output',
            ts: msg.startedAt,
            commandId: msg.commandId,
            content: '',
            status: 'running',
            isPager,
            stickerSuccessIcon: stickerMeta?.successIcon,
            stickerFailureIcon: stickerMeta?.failureIcon,
          },
        )

        set((s) => {
          const runningCommandId =
            s.boundaryDepth > 0
              ? msg.commandId.startsWith('nest-')
                ? msg.commandId
                : s.runningCommandId
              : msg.commandId
          return {
            messages: [...s.messages, ...newMsgs],
            runningCommandId,
            commandHistory: appendCommandHistory(s.commandHistory, msg.text),
          }
        })
        break
      }
      case 'output': {
        set((s) => {
          let targetIdx = -1
          for (let i = s.messages.length - 1; i >= 0; i--) {
            const m = s.messages[i]!
            if (m.commandId === msg.commandId && m.kind === 'output') {
              targetIdx = i
              break
            }
          }
          if (targetIdx === -1) return s
          const m = s.messages[targetIdx]!
          const next: ChatMessage = { ...m, content: msg.content, live: msg.live }
          // 自动折叠只在非分页长文本气泡且跨过阈值时置一次 true;用户手动展开/折叠优先于后续增长
          if (m.collapsed === undefined && !m.isPager && exceedsCollapseThreshold(msg.content)) {
            next.collapsed = true
          }
          const messages = s.messages.slice()
          messages[targetIdx] = next
          return { messages }
        })
        break
      }
      case 'command_end': {
        const status: OutputStatus =
          msg.exitCode === null ? 'ended' : msg.exitCode === 0 ? 'done' : 'failed'
        set((s) => {
          let targetIdx = -1
          for (let i = s.messages.length - 1; i >= 0; i--) {
            const m = s.messages[i]!
            if (m.commandId === msg.commandId && m.kind === 'output') {
              targetIdx = i
              break
            }
          }
          const messages = targetIdx === -1 ? s.messages : s.messages.slice()
          if (targetIdx !== -1) {
            messages[targetIdx] = {
              ...messages[targetIdx]!,
              status,
              exitCode: msg.exitCode,
              durationMs: msg.durationMs,
              live: undefined,
            }
          }
          const runningCommandId =
            s.runningCommandId === msg.commandId
              ? (selectRunning(messages, s.boundaryDepth)?.commandId ?? null)
              : s.runningCommandId
          return {
            messages,
            runningCommandId,
            inputRequest:
              s.inputRequest?.commandId === msg.commandId ? null : s.inputRequest,
          }
        })
        break
      }
      case 'fullscreen': {
        const isPager = msg.mode === 'pager'
        set((s) => ({
          fullscreen: {
            active: msg.status === 'active',
            commandId: msg.commandId,
            mode: msg.mode,
            program: msg.program,
          },
          messages: isPager
            ? s.messages.map((m) =>
                m.commandId === msg.commandId && m.kind === 'output'
                  ? { ...m, isPager: true, program: msg.program }
                  : m,
              )
            : [
                ...s.messages,
                {
                  id: `fs-${Date.now()}-${s.messages.length}`,
                  kind: 'system',
                  ts: Date.now(),
                  text:
                    msg.status === 'active'
                      ? '🖥 已进入全屏程序,已切换到终端视图'
                      : '🖥 全屏程序已退出,返回对话',
                },
              ],
        }))
        break
      }
      case 'input_request':
        set({
          inputRequest: { commandId: msg.commandId, kind: msg.kind, prompt: msg.prompt },
        })
        break
      case 'input_request_end':
        set((s) => ({
          inputRequest:
            s.inputRequest?.commandId === msg.commandId ? null : s.inputRequest,
        }))
        break
      case 'output_structured':
        set((s) => ({
          messages: s.messages.map((m) =>
            m.commandId === msg.commandId && m.kind === 'output'
              ? { ...m, structured: { kind: msg.kind, data: msg.data } }
              : m,
          ),
        }))
        break
      case 'replay':
        /* replay 在 net.ts 展开后逐条路由,不会直接进到这里 */
        break
      case 'system':
      case 'error':
        set((s) => ({
          messages: [...s.messages, { id: `sys-${Date.now()}-${s.messages.length}`, kind: 'system', ts: Date.now(), text: msg.text }],
        }))
        break
      case 'raw':
        /* raw 由真相层直接消费,不进聊天状态 */
        break
    }
  },

  setConnStatus: (connStatus) => set({ connStatus }),

  setSessionName: (sessionName) => set({ sessionName }),

  setSessions: (sessions) => set({ sessions }),

  upsertSession: (summary) =>
    set((s) => {
      const idx = s.sessions.findIndex((item) => item.id === summary.id)
      const next =
        idx === -1
          ? [summary, ...s.sessions]
          : s.sessions.map((item, i) => (i === idx ? summary : item))
      next.sort((a, b) => b.lastActiveAt - a.lastActiveAt)
      return { sessions: next }
    }),

  removeSession: (sessionId) =>
    set((s) => {
      const { [sessionId]: _removed, ...restUnread } = s.unreadCounts
      return {
        sessions: s.sessions.filter((item) => item.id !== sessionId),
        unreadCounts: restUnread,
      }
    }),

  incrementUnread: (sessionId) =>
    set((s) => ({
      unreadCounts: {
        ...s.unreadCounts,
        [sessionId]: (s.unreadCounts[sessionId] ?? 0) + 1,
      },
    })),

  clearUnread: (sessionId) =>
    set((s) => {
      if (!(sessionId in s.unreadCounts)) return s
      const { [sessionId]: _cleared, ...rest } = s.unreadCounts
      return { unreadCounts: rest }
    }),

  setSidebarOpen: (sidebarOpen) => {
    try {
      localStorage.setItem(SIDEBAR_STORAGE_KEY, String(sidebarOpen))
    } catch {
      /* ignore */
    }
    set({ sidebarOpen })
  },

  reset: () =>
    set({
      sessionId: null,
      messages: [],
      runningCommandId: null,
      cwd: '~',
      sessionName: '',
      sshTarget: null,
      boundaryMode: 'osc133',
      boundaryDepth: 0,
      nestedTargetName: null,
      fullscreen: { active: false, commandId: null },
      inputRequest: null,
    }),

  toggleCollapse: (id) =>
    set((s) => ({
      messages: s.messages.map((m) => (m.id === id ? { ...m, collapsed: !m.collapsed } : m)),
    })),

  togglePager: (id) =>
    set((s) => ({
      messages: s.messages.map((m) => (m.id === id ? { ...m, isPager: !m.isPager } : m)),
    })),
}))

/** 是否有命令在跑:
 * - 本地环境(boundaryDepth === 0): 最后一个 output 气泡处于 running;
 * - 嵌套环境(boundaryDepth > 0): 最后一个远程 nest- output 气泡处于 running。
 * 远程提示符就绪时返回 undefined, 允许正常触发 Tab 补全与命令提交 */
export function selectRunning(messages: ChatMessage[], boundaryDepth = 0): ChatMessage | undefined {
  if (boundaryDepth > 0) {
    for (let i = messages.length - 1; i >= 0; i--) {
      const m = messages[i]!
      if (m.kind === 'output' && m.commandId?.startsWith('nest-') && m.status === 'running') {
        return m
      }
    }
    return undefined
  }
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i]!
    if (m.kind === 'output') {
      return m.status === 'running' ? m : undefined
    }
  }
  return undefined
}


/** 未读辅助:导出给组件使用 */
export { COLLAPSE_THRESHOLD }

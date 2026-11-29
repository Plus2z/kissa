/**
 * 表情包(常用命令快捷发送)核心数据层与状态管理。
 *
 * 实体包含:
 * - 基础元数据: id, icon(emoji), label, commandTemplate, params, category
 * - 完成态反馈定制: successIcon, failureIcon
 * - 安全与时间戳: isDangerous, createdAt, lastUsedAt
 */

import { create } from 'zustand'
import { matchDangerClient } from './net'

export interface StickerParam {
  name: string
  placeholder?: string
  defaultValue?: string
}

export interface Sticker {
  id: string
  /** 自定义表情包图片 (Base64 DataURL 或 URL) */
  image?: string
  /** 兼容/回退的 Emoji 图标 */
  icon?: string
  label: string
  commandTemplate: string
  params: StickerParam[]
  category: string
  successIcon?: string
  failureIcon?: string
  isDangerous?: boolean
  createdAt: number
  lastUsedAt?: number
}

export interface StatusReplyConfig {
  enabled: boolean
  image?: string // Base64 DataURL 或 URL
}

export interface StickerSettings {
  showCompletionSticker: boolean
  clickToSendWithoutParams: boolean
  defaultSuccessIcon?: string
  defaultFailureIcon?: string
  /** 成功完成时的回复表情包 */
  successReply: StatusReplyConfig
  /** 报错异常时的回复表情包 */
  failureReply: StatusReplyConfig
  /** 提示输入 sudo 密码时的回复表情包 */
  sudoReply: StatusReplyConfig
}

const STICKERS_STORAGE_KEY = 'kissa.stickers'
const SETTINGS_STORAGE_KEY = 'kissa.sticker_settings'

export const DEFAULT_STICKER_SETTINGS: StickerSettings = {
  showCompletionSticker: true,
  clickToSendWithoutParams: false,
  defaultSuccessIcon: '🎉',
  defaultFailureIcon: '💥',
  successReply: { enabled: false },
  failureReply: { enabled: false },
  sudoReply: { enabled: false },
}

/** 生成内置 SVG 风格的表情包图片 DataURL */
export function makeSvgSticker(emoji: string, bg = '#f3f4f6'): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128"><rect width="128" height="128" rx="28" fill="${bg}"/><text x="64" y="80" font-size="62" text-anchor="middle" font-family="system-ui, -apple-system, sans-serif">${emoji}</text></svg>`
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`
}

/** 自动提取模板中的 {param} 变量列表(跳过 shell 变量 ${VAR}) */
export function extractParamsFromTemplate(template: string): StickerParam[] {
  const re = /\{([a-zA-Z0-9_-]+)\}/g
  const names = new Set<string>()
  const params: StickerParam[] = []
  let m: RegExpExecArray | null
  while ((m = re.exec(template)) !== null) {
    if (m.index > 0 && template[m.index - 1] === '$') continue
    const name = m[1]
    if (name && !names.has(name)) {
      names.add(name)
      params.push({
        name,
        placeholder: name,
      })
    }
  }
  return params
}

export const PRESET_STICKERS: Sticker[] = [
  // 系统维护
  {
    id: 'preset-sys-df',
    icon: '💾',
    label: '查磁盘',
    commandTemplate: 'df -h',
    params: [],
    category: '系统维护',
    createdAt: 1,
  },
  {
    id: 'preset-sys-free',
    icon: '🧠',
    label: '查内存',
    commandTemplate: 'free -h',
    params: [],
    category: '系统维护',
    createdAt: 2,
  },
  {
    id: 'preset-sys-ps',
    icon: '📊',
    label: '看高耗进程',
    commandTemplate: 'ps aux --sort=-%mem | head -n 15',
    params: [],
    category: '系统维护',
    createdAt: 3,
  },
  {
    id: 'preset-sys-restart',
    icon: '🔄',
    label: '重启服务',
    commandTemplate: 'systemctl restart {service}',
    params: [{ name: 'service', placeholder: '服务名 (如 nginx)' }],
    category: '系统维护',
    successIcon: '🚀',
    createdAt: 4,
  },
  {
    id: 'preset-sys-uptime',
    icon: '⏱️',
    label: '运行时间与负载',
    commandTemplate: 'uptime',
    params: [],
    category: '系统维护',
    createdAt: 5,
  },

  // Git 常用
  {
    id: 'preset-git-status',
    icon: '📊',
    label: '看分支状态',
    commandTemplate: 'git status -sb',
    params: [],
    category: 'Git 常用',
    createdAt: 6,
  },
  {
    id: 'preset-git-pull',
    icon: '📥',
    label: '拉取更新',
    commandTemplate: 'git pull',
    params: [],
    category: 'Git 常用',
    createdAt: 7,
  },
  {
    id: 'preset-git-push',
    icon: '📤',
    label: '推送提交',
    commandTemplate: 'git push',
    params: [],
    category: 'Git 常用',
    createdAt: 8,
  },
  {
    id: 'preset-git-branch',
    icon: '🌿',
    label: '查看全部分支',
    commandTemplate: 'git branch -a',
    params: [],
    category: 'Git 常用',
    createdAt: 9,
  },
  {
    id: 'preset-git-log',
    icon: '📜',
    label: '最近提交日志',
    commandTemplate: 'git log --oneline -n 10',
    params: [],
    category: 'Git 常用',
    createdAt: 10,
  },
  {
    id: 'preset-git-commit',
    icon: '💾',
    label: '一键暂存提交',
    commandTemplate: 'git commit -am "{message}"',
    params: [{ name: 'message', placeholder: '提交说明' }],
    category: 'Git 常用',
    createdAt: 11,
  },

  // Docker 相关
  {
    id: 'preset-docker-ps',
    icon: '🐳',
    label: '运行中容器',
    commandTemplate: 'docker ps',
    params: [],
    category: 'Docker 相关',
    createdAt: 12,
  },
  {
    id: 'preset-docker-logs',
    icon: '📜',
    label: '实时查看日志',
    commandTemplate: 'docker logs -f --tail 100 {container}',
    params: [{ name: 'container', placeholder: '容器名或 ID' }],
    category: 'Docker 相关',
    createdAt: 13,
  },
  {
    id: 'preset-docker-restart',
    icon: '🔄',
    label: '重启容器',
    commandTemplate: 'docker restart {container}',
    params: [{ name: 'container', placeholder: '容器名或 ID' }],
    category: 'Docker 相关',
    createdAt: 14,
  },
  {
    id: 'preset-docker-prune',
    icon: '🧯',
    label: '清理虚悬镜像',
    commandTemplate: 'docker image prune -f',
    params: [],
    category: 'Docker 相关',
    createdAt: 15,
  },

  // 网络诊断
  {
    id: 'preset-net-ping',
    icon: '🌐',
    label: 'Ping 探测',
    commandTemplate: 'ping -c 4 {host}',
    params: [{ name: 'host', placeholder: '域名或 IP', defaultValue: 'baidu.com' }],
    category: '网络诊断',
    createdAt: 16,
  },
  {
    id: 'preset-net-ports',
    icon: '🔌',
    label: '查看监听端口',
    commandTemplate: 'ss -tulpn',
    params: [],
    category: '网络诊断',
    createdAt: 17,
  },
  {
    id: 'preset-net-ip',
    icon: '🌍',
    label: '查本机公网 IP',
    commandTemplate: 'curl -s ifconfig.me && echo',
    params: [],
    category: '网络诊断',
    createdAt: 18,
  },
]

function checkIsDangerous(template: string): boolean {
  try {
    return !!matchDangerClient(template)
  } catch {
    return false
  }
}

function loadInitialStickers(): Sticker[] {
  try {
    const raw = localStorage.getItem(STICKERS_STORAGE_KEY)
    if (!raw) {
      return PRESET_STICKERS.map((s) => ({
        ...s,
        image: s.image || (s.icon ? makeSvgSticker(s.icon) : undefined),
        isDangerous: checkIsDangerous(s.commandTemplate),
      }))
    }
    const parsed = JSON.parse(raw) as Sticker[]
    if (Array.isArray(parsed) && parsed.length > 0) {
      return parsed.map((s) => ({
        ...s,
        image: s.image || (s.icon ? makeSvgSticker(s.icon) : undefined),
        isDangerous: checkIsDangerous(s.commandTemplate),
      }))
    }
  } catch {
    /* 出错则回退默认预设 */
  }
  return PRESET_STICKERS.map((s) => ({
    ...s,
    image: s.image || (s.icon ? makeSvgSticker(s.icon) : undefined),
    isDangerous: checkIsDangerous(s.commandTemplate),
  }))
}

function loadInitialSettings(): StickerSettings {
  try {
    const raw = localStorage.getItem(SETTINGS_STORAGE_KEY)
    if (!raw) return { ...DEFAULT_STICKER_SETTINGS }
    const parsed = JSON.parse(raw) as Partial<StickerSettings>
    return {
      ...DEFAULT_STICKER_SETTINGS,
      ...parsed,
      successReply: { ...DEFAULT_STICKER_SETTINGS.successReply, ...(parsed.successReply || {}) },
      failureReply: { ...DEFAULT_STICKER_SETTINGS.failureReply, ...(parsed.failureReply || {}) },
      sudoReply: { ...DEFAULT_STICKER_SETTINGS.sudoReply, ...(parsed.sudoReply || {}) },
    }
  } catch {
    return { ...DEFAULT_STICKER_SETTINGS }
  }
}

interface StickerStoreState {
  stickers: Sticker[]
  settings: StickerSettings
  addSticker: (item: Omit<Sticker, 'id' | 'createdAt' | 'isDangerous'>) => Sticker
  updateSticker: (id: string, patch: Partial<Omit<Sticker, 'id' | 'createdAt'>>) => void
  deleteSticker: (id: string) => void
  recordUsage: (id: string) => void
  updateSettings: (patch: Partial<StickerSettings>) => void
  resetToDefaults: () => void
  exportJson: () => string
  importJson: (json: string) => { count: number; error?: string }
}

export const useStickerStore = create<StickerStoreState>()((set, get) => ({
  stickers: loadInitialStickers(),
  settings: loadInitialSettings(),

  addSticker: (item) => {
    const newSticker: Sticker = {
      ...item,
      id: `sticker-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      isDangerous: checkIsDangerous(item.commandTemplate),
      createdAt: Date.now(),
    }
    set((state) => {
      const next = [newSticker, ...state.stickers]
      try {
        localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(next))
      } catch {
        /* ignore */
      }
      return { stickers: next }
    })
    return newSticker
  },

  updateSticker: (id, patch) => {
    set((state) => {
      const next = state.stickers.map((s) => {
        if (s.id !== id) return s
        const updated = { ...s, ...patch }
        if (patch.commandTemplate !== undefined) {
          updated.isDangerous = checkIsDangerous(patch.commandTemplate)
        }
        return updated
      })
      try {
        localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(next))
      } catch {
        /* ignore */
      }
      return { stickers: next }
    })
  },

  deleteSticker: (id) => {
    set((state) => {
      const next = state.stickers.filter((s) => s.id !== id)
      try {
        localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(next))
      } catch {
        /* ignore */
      }
      return { stickers: next }
    })
  },

  recordUsage: (id) => {
    set((state) => {
      const next = state.stickers.map((s) => (s.id === id ? { ...s, lastUsedAt: Date.now() } : s))
      try {
        localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(next))
      } catch {
        /* ignore */
      }
      return { stickers: next }
    })
  },

  updateSettings: (patch) => {
    set((state) => {
      const next = { ...state.settings, ...patch }
      try {
        localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(next))
      } catch {
        /* ignore */
      }
      return { settings: next }
    })
  },

  resetToDefaults: () => {
    const defaults = PRESET_STICKERS.map((s) => ({
      ...s,
      isDangerous: checkIsDangerous(s.commandTemplate),
    }))
    try {
      localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(defaults))
      localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(DEFAULT_STICKER_SETTINGS))
    } catch {
      /* ignore */
    }
    set({ stickers: defaults, settings: { ...DEFAULT_STICKER_SETTINGS } })
  },

  exportJson: () => {
    return JSON.stringify(get().stickers, null, 2)
  },

  importJson: (json: string) => {
    try {
      const parsed = JSON.parse(json) as Sticker[]
      if (!Array.isArray(parsed)) {
        return { count: 0, error: '格式不正确,须为表情包数组' }
      }
      const sanitized: Sticker[] = parsed
        .filter(
          (s) =>
            s &&
            (typeof s.image === 'string' || typeof s.icon === 'string') &&
            typeof s.commandTemplate === 'string',
        )
        .map((s) => ({
          ...s,
          id: s.id || `sticker-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          image: s.image || (s.icon ? makeSvgSticker(s.icon) : undefined),
          label: s.label || s.commandTemplate.slice(0, 10),
          category: s.category || '未分类',
          params: Array.isArray(s.params) ? s.params : extractParamsFromTemplate(s.commandTemplate),
          isDangerous: checkIsDangerous(s.commandTemplate),
          createdAt: s.createdAt || Date.now(),
        }))
      if (sanitized.length === 0) {
        return { count: 0, error: '未识别到有效表情包数据' }
      }
      set((state) => {
        const existingIds = new Set(state.stickers.map((s) => s.id))
        const newItems = sanitized.filter((s) => !existingIds.has(s.id))
        const next = [...newItems, ...state.stickers]
        try {
          localStorage.setItem(STICKERS_STORAGE_KEY, JSON.stringify(next))
        } catch {
          /* ignore */
        }
        return { stickers: next }
      })
      return { count: sanitized.length }
    } catch (e: unknown) {
      return { count: 0, error: (e as Error).message }
    }
  },
}))

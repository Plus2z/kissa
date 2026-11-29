import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { useStore, queuePendingSticker } from '../store'
import { useSettings } from '../settings'
import { t } from '../i18n'
import { net, setCompletionHandler, matchDangerClient } from '../net'
import type { DangerRule } from '../protocol'
import type { ServerMessage } from '../protocol'
import {
  useStickerStore,
  extractParamsFromTemplate,
  type Sticker,
} from '../stickers'
import { StickerPanel } from './StickerPanel'
import { StickerModal } from './StickerModal'
import { HistorySearchOverlay } from './HistorySearchOverlay'

let seq = 0

type CompletionMsg = Extract<ServerMessage, { type: 'completion' }>

interface CompState {
  items: string[]
  dirs: Set<string>
  start: number
  end: number
  mode: 'command' | 'file'
  sel: number
}

function commonPrefix(items: string[]): string {
  if (items.length === 0) return ''
  let p = items[0]!
  for (const s of items.slice(1)) {
    let i = 0
    while (i < p.length && i < s.length && p[i] === s[i]) i++
    p = p.slice(0, i)
  }
  return p
}

/** 应用补全词到输入框;含空格等字符时做最小转义(贴近 readline 行为) */
function quoteIfNeeded(word: string): string {
  if (/[\s"'`$*?[\]{}~]/.test(word) && !word.includes('\\')) {
    return word.replace(/([\s"'`$*?[\]{}~])/g, '\\$1')
  }
  return word
}

export function InputBar() {
  const runningCommandId = useStore((s) => s.runningCommandId)
  const commandHistory = useStore((s) => s.commandHistory)
  const connStatus = useStore((s) => s.connStatus)
  const fullscreen = useStore((s) => s.fullscreen)
  const boundaryDepth = useStore((s) => s.boundaryDepth)
  const inputRequest = useStore((s) => s.inputRequest)
  const running = !!runningCommandId || fullscreen.active || !!inputRequest
  const [value, setValue] = useState('')
  const [caretAtEnd, setCaretAtEnd] = useState(true)
  const [isDragging, setIsDragging] = useState(false)
  const [comp, setComp] = useState<CompState | null>(null)
  const [showHistorySearch, setShowHistorySearch] = useState(false)
  /** 危险命令待确认状态(前端预检;服务端仍是权威拦截层) */
  const [danger, setDanger] = useState<{ rule: DangerRule; text: string } | null>(null)

  // 表情包相关状态
  const [showStickerPanel, setShowStickerPanel] = useState(false)
  const [showStickerModal, setShowStickerModal] = useState(false)
  const [editingSticker, setEditingSticker] = useState<Sticker | null>(null)
  const [initialTemplateForModal, setInitialTemplateForModal] = useState('')
  const [stickerPlaceholderErr, setStickerPlaceholderErr] = useState<string | null>(null)

  const stickerSettings = useStickerStore((s) => s.settings)
  const recordStickerUsage = useStickerStore((s) => s.recordUsage)

  const inputRef = useRef<HTMLTextAreaElement>(null)
  const tokenRef = useRef(0)
  const contextRef = useRef<{ text: string; cursor: number } | null>(null)
  const listRef = useRef<HTMLDivElement>(null)

  // 历史命令回溯状态
  const historyRef = useRef<string[]>([])
  const historyIdxRef = useRef<number>(-1)
  const draftRef = useRef<string>('')
  // 仅在点击带参数表情包时记录活跃占位符名,避免误拦普通 Shell 命令中的花括号语法
  const activeTemplateParamsRef = useRef<Set<string>>(new Set())

  const appendDroppedPaths = (rawPaths: string[]) => {
    const valid = rawPaths.filter((p) => typeof p === 'string' && p.length > 0)
    if (valid.length === 0) return
    const inserted = valid.map(quoteIfNeeded).join(' ')
    setValue((prev) => (prev ? `${prev} ${inserted}` : inserted))
    historyIdxRef.current = -1
    activeTemplateParamsRef.current.clear()
    setStickerPlaceholderErr(null)
    inputRef.current?.focus()
  }

  // 同步历史命令(仅在 commandHistory 变更时触发,避免跟随每帧输出重算)
  useEffect(() => {
    historyRef.current = [...commandHistory]
  }, [commandHistory])

  // 多行输入自动增高 (最高 180px)
  useLayoutEffect(() => {
    const el = inputRef.current
    if (!el) return
    el.style.height = 'auto'
    const maxHeight = 180
    const nextHeight = Math.min(el.scrollHeight, maxHeight)
    el.style.height = `${nextHeight}px`
    el.style.overflowY = el.scrollHeight > maxHeight ? 'auto' : 'hidden'
  }, [value])

  const syncCaret = () => {
    const el = inputRef.current
    if (!el) return
    const atEnd =
      (el.selectionStart ?? el.value.length) === el.value.length &&
      (el.selectionEnd ?? el.value.length) === el.value.length
    setCaretAtEnd(atEnd)
  }

  // Fish 风格灰字幽灵联想（基于最近历史前缀匹配）
  const ghostSuffix = useMemo(() => {
    if (running || comp || showHistorySearch || !caretAtEnd) return ''
    if (!value || value.includes('\n')) return ''
    for (let i = commandHistory.length - 1; i >= 0; i--) {
      const candidate = commandHistory[i]!
      if (candidate !== value && !candidate.includes('\n') && candidate.startsWith(value)) {
        return candidate.slice(value.length)
      }
    }
    return ''
  }, [commandHistory, value, running, comp, showHistorySearch, caretAtEnd])

  // Tauri v2 原生文件拖拽监听
  useEffect(() => {
    if (typeof window === 'undefined' || !isTauri()) return
    let disposed = false
    let unlisten: (() => void) | null = null

    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'enter' || event.payload.type === 'over') {
          setIsDragging(true)
        } else if (event.payload.type === 'leave') {
          setIsDragging(false)
        } else if (event.payload.type === 'drop') {
          setIsDragging(false)
          if (event.payload.paths.length > 0) {
            appendDroppedPaths(event.payload.paths)
          }
        }
      })
      .then((fn) => {
        if (disposed) {
          fn()
        } else {
          unlisten = fn
        }
      })
      .catch((err) => {
        console.warn('Tauri drag-drop listener failed:', err)
      })

    return () => {
      disposed = true
      unlisten?.()
    }
  }, [])

  // Web 浏览器模式全局文件拖拽监听
  useEffect(() => {
    if (typeof window === 'undefined' || isTauri()) return

    const hasFiles = (e: globalThis.DragEvent) =>
      Array.from(e.dataTransfer?.types ?? []).includes('Files')

    const onDragEnter = (e: globalThis.DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      setIsDragging(true)
    }
    const onDragOver = (e: globalThis.DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      setIsDragging(true)
    }
    const onDragLeave = (e: globalThis.DragEvent) => {
      if (e.relatedTarget === null) {
        setIsDragging(false)
      }
    }
    const onDrop = (e: globalThis.DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      setIsDragging(false)
      const files = Array.from(e.dataTransfer?.files ?? [])
      if (files.length === 0) return
      const paths = files.map((f) => (f as File & { path?: string }).path || f.name)
      appendDroppedPaths(paths)
    }

    window.addEventListener('dragenter', onDragEnter)
    window.addEventListener('dragover', onDragOver)
    window.addEventListener('dragleave', onDragLeave)
    window.addEventListener('drop', onDrop)
    return () => {
      window.removeEventListener('dragenter', onDragEnter)
      window.removeEventListener('dragover', onDragOver)
      window.removeEventListener('dragleave', onDragLeave)
      window.removeEventListener('drop', onDrop)
    }
  }, [])

  // 监听外部重填命令与聚焦事件
  useEffect(() => {
    const handleFill = (e: Event) => {
      const custom = e as CustomEvent<{ text: string }>
      if (custom.detail?.text) {
        activeTemplateParamsRef.current.clear()
        setValue(custom.detail.text)
        historyIdxRef.current = -1
        inputRef.current?.focus()
      }
    }
    const handleFocus = () => {
      inputRef.current?.focus()
    }
    const handleBlur = () => {
      inputRef.current?.blur()
    }

    const handleSaveSticker = (e: Event) => {
      const custom = e as CustomEvent<{ text: string }>
      if (custom.detail?.text) {
        setEditingSticker(null)
        setInitialTemplateForModal(custom.detail.text)
        setShowStickerModal(true)
      }
    }

    const handleOpenHistory = () => {
      setComp(null)
      setShowHistorySearch(true)
    }

    window.addEventListener('kissa:fill-input', handleFill)
    window.addEventListener('kissa:focus-input', handleFocus)
    window.addEventListener('kissa:blur-input', handleBlur)
    window.addEventListener('kissa:save-as-sticker', handleSaveSticker)
    window.addEventListener('kissa:open-history-search', handleOpenHistory)
    return () => {
      window.removeEventListener('kissa:fill-input', handleFill)
      window.removeEventListener('kissa:focus-input', handleFocus)
      window.removeEventListener('kissa:blur-input', handleBlur)
      window.removeEventListener('kissa:save-as-sticker', handleSaveSticker)
      window.removeEventListener('kissa:open-history-search', handleOpenHistory)
    }
  }, [])

  // 当进入 Pager 分页模式时，自动退出输入状态，让焦点留给气泡卡片快捷键
  useEffect(() => {
    if (fullscreen.active && fullscreen.mode === 'pager') {
      inputRef.current?.blur()
      window.dispatchEvent(new CustomEvent('kissa:focus-pager'))
    }
  }, [fullscreen.active, fullscreen.mode])

  // 自动聚焦
  useEffect(() => {
    // 若当前已经是 pager 模式，则不抢占焦点
    if (fullscreen.active && fullscreen.mode === 'pager') return
    inputRef.current?.focus()
  }, [])

  useEffect(() => {
    setCompletionHandler((msg: CompletionMsg) => {
      if (msg.token !== tokenRef.current) return
      // 过期响应:用户已继续输入或移动光标
      const el = inputRef.current
      const ctx = contextRef.current
      if (!el || !ctx || ctx.text !== value || (el.selectionStart ?? value.length) !== ctx.cursor)
        return

      const dirs = new Set(msg.dirs)
      if (msg.items.length === 0) {
        setComp(null)
        return
      }
      if (msg.items.length === 1) {
        applyWord(msg.items[0]!, msg, dirs, true)
        return
      }
      // 多候选:先补到公共前缀(不闭层,继续 Tab 循环)
      const prefix = commonPrefix(msg.items)
      const word = value.slice(msg.start, msg.end)
      if (prefix.length > word.length) {
        const next = value.slice(0, msg.start) + prefix + value.slice(msg.end)
        setValue(next)
        requestAnimationFrame(() => {
          el.focus()
          el.setSelectionRange(msg.start + prefix.length, msg.start + prefix.length)
        })
      }
      setComp({ items: msg.items, dirs, start: msg.start, end: msg.end, mode: msg.mode, sel: -1 })
    })
    return () => setCompletionHandler(null)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value])

  const applyWord = (
    word: string,
    range: { start: number; end: number },
    dirs: Set<string>,
    withSuffix: boolean,
  ) => {
    const el = inputRef.current
    const cleanWord = word.trimEnd()
    const quoted = quoteIfNeeded(cleanWord)
    const suffix = !withSuffix ? '' : dirs.has(cleanWord) ? '/' : ' '
    const next = value.slice(0, range.start) + quoted + suffix + value.slice(range.end)
    setValue(next)
    const caret = range.start + quoted.length + suffix.length
    requestAnimationFrame(() => {
      el?.focus()
      el?.setSelectionRange(caret, caret)
    })
    if (withSuffix) setComp(null)
  }

  const requestCompletion = () => {
    const el = inputRef.current
    if (!el) return
    const cursor = el.selectionStart ?? value.length
    tokenRef.current = ++seq
    contextRef.current = { text: value, cursor }
    net.send({ type: 'complete', token: tokenRef.current, text: value, cursor })
  }

  // 选中项滚动到可见
  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-sel="true"]`)
    el?.scrollIntoView({ block: 'nearest' })
  }, [comp?.sel])

  const language = useSettings((s) => s.language)
  const tr = t(language)

  const handleSlashCommand = (cmd: string): boolean => {
    const trimmed = cmd.trim()
    if (trimmed === '/clear') {
      useStore.setState({
        messages: [
          {
            id: `sys-clear-${Date.now()}`,
            kind: 'system',
            ts: Date.now(),
            text: tr.chatCleared,
          },
        ],
      })
      return true
    }
    if (trimmed === '/export') {
      window.dispatchEvent(new CustomEvent('kissa:export'))
      return true
    }
    if (trimmed === '/ssh') {
      window.dispatchEvent(new CustomEvent('kissa:open-ssh'))
      return true
    }
    if (trimmed === '/help') {
      useStore.setState((s) => ({
        messages: [
          ...s.messages,
          {
            id: `help-${Date.now()}`,
            kind: 'system',
            ts: Date.now(),
            text: tr.helpGuide,
          },
        ],
      }))
      return true
    }
    return false
  }

  const submit = (confirmed = false, overrideText?: string) => {
    const text = overrideText !== undefined ? overrideText : value
    if (!text.trim()) return

    // 占位符残留检测: 仅检测当前选中表情包声明的参数占位符,避免误拦普通 Shell 语法
    if (activeTemplateParamsRef.current.size > 0) {
      const placeholderRe = /\{([a-zA-Z0-9_-]+)\}/g
      let placeholderMatch: RegExpExecArray | null = null
      let m: RegExpExecArray | null
      while ((m = placeholderRe.exec(text)) !== null) {
        if (m.index > 0 && text[m.index - 1] === '$') continue
        if (m[1] && activeTemplateParamsRef.current.has(m[1])) {
          placeholderMatch = m
          break
        }
      }
      if (placeholderMatch && placeholderMatch.index !== undefined) {
        const matchIdx = placeholderMatch.index
        const matchLen = placeholderMatch[0].length
        setStickerPlaceholderErr(tr.stickerPlaceholderMissing(placeholderMatch[1]!))
        requestAnimationFrame(() => {
          const el = inputRef.current
          if (el) {
            el.focus()
            el.setSelectionRange(matchIdx, matchIdx + matchLen)
          }
        })
        return
      }
    }
    setStickerPlaceholderErr(null)

    if (!running && text.startsWith('/') && handleSlashCommand(text)) {
      activeTemplateParamsRef.current.clear()
      historyIdxRef.current = -1
      draftRef.current = ''
      setValue('')
      setComp(null)
      setDanger(null)
      return
    }

    if (running) {
      activeTemplateParamsRef.current.clear()
      historyIdxRef.current = -1
      draftRef.current = ''
      setValue('')
      setComp(null)
      net.send({ type: 'stdin', data: text + '\n' })
      return
    }

    // 危险命令预检放在嵌套会话分支之前,确保 SSH/sudo/docker 等嵌套会话同样要求确认
    if (!confirmed) {
      const rule = matchDangerClient(text)
      if (rule) {
        setDanger({ rule, text })
        return // 先确认,不发送
      }
    }

    // 记录到历史
    if (!text.startsWith('/')) {
      historyRef.current = [...historyRef.current.filter((c) => c !== text), text]
    }
    historyIdxRef.current = -1
    draftRef.current = ''
    activeTemplateParamsRef.current.clear()

    if (boundaryDepth > 0) {
      // 嵌套 Shell 场景：命令通过 stdin 流入远程 PTY，由哨兵/OSC133 自动切分子命令气泡
      setValue('')
      setComp(null)
      setDanger(null)
      net.send({ type: 'stdin', data: text + '\n' })
      return
    }
    setValue('')
    setComp(null)
    setDanger(null)
    net.send({ type: 'command', text, clientMsgId: `c${Date.now()}-${seq++}`, confirmed })
  }

  const handleSelectSticker = (st: Sticker) => {
    recordStickerUsage(st.id)
    setStickerPlaceholderErr(null)

    const rawTemplate = st.commandTemplate
    const params = extractParamsFromTemplate(rawTemplate)
    activeTemplateParamsRef.current = new Set(params.map((p) => p.name))

    queuePendingSticker({
      text: rawTemplate,
      name: st.label,
      image: st.image,
      icon: st.icon,
      successIcon: st.successIcon,
      failureIcon: st.failureIcon,
    })

    if (params.length > 0) {
      setValue(rawTemplate)
      historyIdxRef.current = -1
      requestAnimationFrame(() => {
        const el = inputRef.current
        if (!el) return
        el.focus()
        const m = /\{([a-zA-Z0-9_-]+)\}/.exec(rawTemplate)
        if (m && m.index !== undefined) {
          el.setSelectionRange(m.index, m.index + m[0].length)
        }
      })
    } else {
      if (stickerSettings.clickToSendWithoutParams && !st.isDangerous && !running) {
        setValue(rawTemplate)
        setTimeout(() => {
          submit(false, rawTemplate)
        }, 0)
      } else {
        setValue(rawTemplate)
        historyIdxRef.current = -1
        requestAnimationFrame(() => {
          inputRef.current?.focus()
        })
      }
    }
  }

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // Ctrl+C:运行中即中断(经典终端行为);未运行时保持浏览器默认(复制)
    if (e.ctrlKey && e.key.toLowerCase() === 'c' && running) {
      e.preventDefault()
      net.send({ type: 'stdin', data: '\x03' })
      return
    }

    // Ctrl+R: 历史模糊检索
    if (e.ctrlKey && !e.metaKey && e.key.toLowerCase() === 'r' && !running) {
      e.preventDefault()
      setComp(null)
      setShowHistorySearch(true)
      return
    }

    // Ctrl+Tab / Ctrl+Tap: 退出输入状态，焦点返回分页卡片
    if (e.key === 'Tab' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault()
      setComp(null)
      inputRef.current?.blur()
      window.dispatchEvent(new CustomEvent('kissa:focus-pager'))
      return
    }

    // 如果存在活跃表情包模板占位符，Tab 键用于在占位符之间循环跳转
    if (
      e.key === 'Tab' &&
      !e.shiftKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      activeTemplateParamsRef.current.size > 0 &&
      (!comp || comp.items.length === 0)
    ) {
      const el = inputRef.current
      if (el) {
        const matches: Array<{ start: number; end: number }> = []
        const re = /\{([a-zA-Z0-9_-]+)\}/g
        let m: RegExpExecArray | null
        while ((m = re.exec(value)) !== null) {
          if (m.index > 0 && value[m.index - 1] === '$') continue
          if (m[1] && activeTemplateParamsRef.current.has(m[1])) {
            matches.push({ start: m.index, end: m.index + m[0].length })
          }
        }

        if (matches.length > 0) {
          e.preventDefault()
          const curEnd = el.selectionEnd ?? 0
          let nextMatch = matches.find((item) => item.start >= curEnd)
          if (!nextMatch) {
            nextMatch = matches[0]!
          }
          el.setSelectionRange(nextMatch.start, nextMatch.end)
          setCaretAtEnd(false)
          return
        }
      }
    }

    // 右箭头采纳 Fish 风格灰字幽灵补全 (Alt+→ 逐词采纳)
    if (
      e.key === 'ArrowRight' &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.shiftKey &&
      ghostSuffix &&
      caretAtEnd
    ) {
      e.preventDefault()
      let accepted = ghostSuffix
      if (e.altKey) {
        const m = ghostSuffix.match(/^\s*\S+/)
        if (m) accepted = m[0]
      }
      const next = value + accepted
      setValue(next)
      setCaretAtEnd(true)
      requestAnimationFrame(() => {
        inputRef.current?.setSelectionRange(next.length, next.length)
      })
      return
    }

    if (comp && comp.items.length > 0) {
      if (e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey)) {
        e.preventDefault()
        const sel = (comp.sel + 1) % comp.items.length
        setComp({ ...comp, sel })
        return
      }
      if (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) {
        e.preventDefault()
        const sel = (comp.sel - 1 + comp.items.length) % comp.items.length
        setComp({ ...comp, sel })
        return
      }
      if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
        if (comp.sel >= 0) {
          // 确认选中项,不立即执行命令
          e.preventDefault()
          applyWord(comp.items[comp.sel]!, comp, comp.dirs, true)
          return
        }
        setComp(null) // 未选中:按普通回车提交
      }
      if (e.key === 'Escape') {
        e.preventDefault()
        setComp(null)
        return
      }
    } else {
      const el = inputRef.current
      const selCollapsed = el ? el.selectionStart === el.selectionEnd : true
      const posStart = el?.selectionStart ?? 0
      const posEnd = el?.selectionEnd ?? value.length
      const onFirstLine = selCollapsed && !value.slice(0, posStart).includes('\n')
      const onLastLine = selCollapsed && !value.slice(posEnd).includes('\n')

      // 历史命令导航 (仅光标处于首行/末行且未打开补全列表时)
      if (e.key === 'ArrowUp' && !e.ctrlKey && !e.metaKey && !e.shiftKey && !running && onFirstLine) {
        const history = historyRef.current
        if (history.length > 0) {
          e.preventDefault()
          if (historyIdxRef.current === -1) {
            draftRef.current = value
          }
          if (historyIdxRef.current < history.length - 1) {
            historyIdxRef.current++
          }
          const targetCmd = history[history.length - 1 - historyIdxRef.current]!
          activeTemplateParamsRef.current.clear()
          setValue(targetCmd)
          setCaretAtEnd(true)
          requestAnimationFrame(() => {
            inputRef.current?.setSelectionRange(targetCmd.length, targetCmd.length)
          })
          return
        }
      } else if (
        e.key === 'ArrowDown' &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.shiftKey &&
        !running &&
        onLastLine
      ) {
        const history = historyRef.current
        if (historyIdxRef.current !== -1) {
          e.preventDefault()
          activeTemplateParamsRef.current.clear()
          if (historyIdxRef.current > 0) {
            historyIdxRef.current--
            const targetCmd = history[history.length - 1 - historyIdxRef.current]!
            setValue(targetCmd)
            setCaretAtEnd(true)
            requestAnimationFrame(() => {
              inputRef.current?.setSelectionRange(targetCmd.length, targetCmd.length)
            })
          } else {
            historyIdxRef.current = -1
            setValue(draftRef.current)
            setCaretAtEnd(true)
          }
          return
        }
      } else if (e.key === 'Tab' && !running) {
        e.preventDefault()
        requestCompletion()
        return
      }
    }

    if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
      if (e.shiftKey) {
        // Shift+Enter 插入换行符，支持多行命令编写
        return
      }
      e.preventDefault()
      submit()
    }
  }

  return (
    /* 微信式底栏:白底 + 发丝线,输入框浅灰圆角,右侧圆形绿色发送钮 */
    <footer className="shrink-0 border-t border-line bg-panel p-3 sm:p-4">
      <div className="relative flex items-end gap-3">
        {/* 危险命令确认:命中规则先确认再发送;服务端会再拦一道未确认的 */}
        {danger && (
          <div className="absolute bottom-full left-0 z-10 mb-2 w-full rounded-xl border border-danger/40 bg-danger-bg px-4 py-3 shadow-lg shadow-black/10">
            <div className="text-danger-ink mb-1 text-[13px] font-medium">
              {tr.dangerTitle}
            </div>
            <div className="font-mono-term term-fs text-danger-ink/90 mb-1 break-all">{danger.text}</div>
            <div className="mb-2.5 text-[11px] text-danger-ink/70">{danger.rule.message}</div>
            <div className="flex items-center gap-2">
              <button
                onClick={() => submit(true, danger.text)}
                className="bg-danger rounded-lg px-3 py-1.5 text-[12px] font-medium text-white hover:opacity-90"
              >
                {tr.dangerProceed}
              </button>
              <button
                onClick={() => setDanger(null)}
                className="rounded-lg border border-line bg-panel px-3 py-1.5 text-[12px] text-ink hover:bg-ink/5"
              >
                {tr.dangerCancel}
              </button>
              <span className="ml-auto text-[10px] text-danger-ink/50">{tr.dangerServerNotice}</span>
            </div>
          </div>
        )}
        {/* Ctrl+R 模糊历史检索浮层 */}
        {showHistorySearch && (
          <HistorySearchOverlay
            history={commandHistory}
            initialQuery={value.includes('\n') ? '' : value}
            onSelect={(cmd, execute) => {
              setShowHistorySearch(false)
              activeTemplateParamsRef.current.clear()
              historyIdxRef.current = -1
              if (execute) {
                submit(false, cmd)
                requestAnimationFrame(() => inputRef.current?.focus())
              } else {
                setValue(cmd)
                setCaretAtEnd(true)
                requestAnimationFrame(() => {
                  inputRef.current?.focus()
                  inputRef.current?.setSelectionRange(cmd.length, cmd.length)
                })
              }
            }}
            onClose={() => {
              setShowHistorySearch(false)
              requestAnimationFrame(() => inputRef.current?.focus())
            }}
          />
        )}

        {/* Tab 补全候选弹层(浅色) */}
        {comp && comp.items.length > 0 && (
          <div
            ref={listRef}
            className="absolute bottom-full left-0 z-10 mb-2 max-h-56 w-full overflow-auto rounded-xl border border-line bg-panel py-1 shadow-xl shadow-black/10"
          >
            <div className="px-3 py-1 text-[10px] text-ink-2">
              {comp.mode === 'command' ? tr.compModeCommand : tr.compModeFile} · {tr.compTotal(comp.items.length)}
            </div>
            {comp.items.map((item, i) => (
              <div
                key={item}
                data-sel={i === comp.sel}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => applyWord(item, comp, comp.dirs, true)}
                className={
                  'font-mono-term cursor-pointer truncate px-3 py-1 text-[12px] ' +
                  (i === comp.sel
                    ? 'bg-brand-bg text-brand-deep'
                    : 'text-ink hover:bg-ink/5')
                }
              >
                {comp.dirs.has(item) ? `${item}/` : item}
              </div>
            ))}
          </div>
        )}

        {/* 参数占位符残留错误提示 */}
        {stickerPlaceholderErr && (
          <div className="absolute bottom-full left-12 z-20 mb-2 flex items-center gap-1.5 rounded-xl border border-danger/40 bg-panel px-3 py-1.5 text-[12px] text-danger shadow-lg shadow-danger/10 animate-in fade-in slide-in-from-bottom-1 duration-150">
            <span>⚠️</span>
            <span>{stickerPlaceholderErr}</span>
            <span className="text-[11px] text-ink-2 ml-1">({tr.stickerFillParamTip})</span>
          </div>
        )}

        {/* 表情包弹出选择面板 */}
        <StickerPanel
          isOpen={showStickerPanel}
          onClose={() => setShowStickerPanel(false)}
          onSelectSticker={handleSelectSticker}
          onOpenAddModal={() => {
            setShowStickerPanel(false)
            setEditingSticker(null)
            setInitialTemplateForModal('')
            setShowStickerModal(true)
          }}
          onOpenEditModal={(st) => {
            setShowStickerPanel(false)
            setEditingSticker(st)
            setInitialTemplateForModal(st.commandTemplate)
            setShowStickerModal(true)
          }}
        />

        {/* 表情包新增 / 编辑弹窗 */}
        <StickerModal
          isOpen={showStickerModal}
          sticker={editingSticker}
          initialTemplate={initialTemplateForModal}
          onClose={() => {
            setShowStickerModal(false)
            setEditingSticker(null)
          }}
        />

        {/* 左侧:运行中显示停止 */}
        <div className="flex items-center gap-1 pb-1.5">
          {running ? (
            <button
              onClick={() => net.send({ type: 'stdin', data: '\x03' })}
              className="text-danger flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-danger-bg"
              title={tr.stopCtrlC}
            >
              <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor">
                <rect x="5" y="5" width="14" height="14" rx="3" />
              </svg>
            </button>
          ) : (
            <button
              onClick={requestCompletion}
              className="flex h-10 w-10 items-center justify-center rounded-full text-ink-2 transition-colors hover:bg-ink/5 hover:text-ink"
              title={tr.tabComplete}
            >
              <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                <path d="M3 7h14l-4-4" />
                <path d="M21 17H7l4 4" />
              </svg>
            </button>
          )}
        </div>

        {/* 输入框（支持多行自动增高与灰字幽灵补全） */}
        <div
          className={
            'flex min-h-[46px] flex-1 items-start rounded-xl border px-4 py-2.5 shadow-sm transition-all focus-within:border-brand focus-within:ring-1 focus-within:ring-brand relative ' +
            (isDragging ? 'border-brand ring-2 ring-brand/30 bg-brand-bg/30' : 'border-line bg-canvas')
          }
        >
          <span className="font-mono-term mr-2 mt-[1px] text-sm leading-[1.5] text-brand-deep select-none">
            ❯
          </span>
          <div className="relative min-w-0 flex-1">
            {ghostSuffix && (
              <div
                aria-hidden="true"
                className="font-mono-term term-fs pointer-events-none absolute inset-0 z-0 overflow-hidden whitespace-pre-wrap break-words leading-[1.5]"
              >
                <span className="invisible">{value}</span>
                <span className="text-ink-2/45">{ghostSuffix}</span>
              </div>
            )}
            <textarea
              ref={inputRef}
              rows={1}
              value={value}
              onChange={(e) => {
                const nextVal = e.target.value
                if (!nextVal) {
                  activeTemplateParamsRef.current.clear()
                }
                setValue(nextVal)
                historyIdxRef.current = -1
                setComp(null)
                setDanger(null)
                if (stickerPlaceholderErr) setStickerPlaceholderErr(null)
                syncCaret()
              }}
              onSelect={syncCaret}
              onClick={syncCaret}
              onKeyUp={syncCaret}
              onKeyDown={onKeyDown}
              spellCheck={false}
              autoComplete="off"
              disabled={connStatus !== 'ready' && connStatus !== 'connecting'}
              placeholder={
                connStatus === 'ready'
                  ? running
                    ? fullscreen.active && fullscreen.mode !== 'pager'
                      ? tr.inputPlaceholderFullscreen
                      : tr.inputPlaceholderRunning
                    : tr.inputPlaceholderReady
                  : tr.inputPlaceholderConnecting
              }
              className="font-mono-term term-fs relative z-10 m-0 block w-full resize-none border-0 bg-transparent p-0 leading-[1.5] text-ink outline-none placeholder:text-ink-2"
            />
          </div>
          {ghostSuffix && (
            <span className="ml-2 mt-[2px] hidden shrink-0 rounded bg-ink/8 px-1.5 py-0.5 text-[10px] text-ink-2 sm:inline select-none">
              {tr.ghostHint}
            </span>
          )}
        </div>

        {/* 表情包快捷入口按钮 (移至输入框外, 与发送键并列摆放且尺寸一致 h-11 w-11) */}
        <button
          type="button"
          data-sticker-trigger
          onClick={() => setShowStickerPanel((v) => !v)}
          className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-full border border-line bg-panel text-ink shadow-sm transition-all hover:bg-ink/5 active:scale-95 ${
            showStickerPanel
              ? 'border-brand ring-2 ring-brand/30 bg-brand-bg text-brand-deep'
              : 'text-ink-2 hover:text-ink'
          }`}
          title={tr.stickersTitle}
        >
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <circle cx="12" cy="12" r="10" />
            <path d="M8 14s1.5 2 4 2 4-2 4-2" />
            <line x1="9" y1="9" x2="9.01" y2="9" strokeWidth="3" />
            <line x1="15" y1="9" x2="15.01" y2="9" strokeWidth="3" />
          </svg>
        </button>

        {/* 右侧:圆形绿色发送钮 */}
        <button
          onClick={() => submit()}
          disabled={!value.trim()}
          className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-brand text-white shadow-sm transition-all hover:bg-[#06b057] active:scale-95 disabled:opacity-40"
          title={tr.send}
        >
          <svg width="19" height="19" viewBox="0 0 24 24" fill="currentColor">
            <path d="M3.4 20.4l17.45-7.48a1 1 0 0 0 0-1.84L3.4 3.6a.993.993 0 0 0-1.39.91L2 9.12c0 .5.37.93.87.99L17 12 2.87 13.88c-.5.07-.87.5-.87 1l.01 4.61c0 .71.73 1.2 1.39.91z" />
          </svg>
        </button>
      </div>
    </footer>
  )
}

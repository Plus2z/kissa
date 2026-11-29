import { useState, type KeyboardEvent } from 'react'
import type { ChatMessage } from '../store'
import { useStore, COLLAPSE_THRESHOLD } from '../store'
import { net } from '../net'
import { useSettings } from '../settings'
import { t, type Language } from '../i18n'
import { useStickerStore } from '../stickers'
import { Avatar } from './Avatar'
import { DiffView, JsonView } from './StructuredViews'
import { AnsiText, stripAllAnsi } from '../ansi'
import { ContextMenu, type ContextMenuItem } from './ContextMenu'

import { PagerBubble } from './PagerBubble'
import { copyToClipboard } from './clipboard'

function fmtDuration(ms: number): string {
  if (ms < 1000) return `${ms}ms`
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`
  return `${Math.floor(ms / 60_000)}m${Math.floor((ms % 60_000) / 1000)}s`
}

const COLLAPSED_HEAD_LINES = 8
const COLLAPSED_TAIL_LINES = 8

/**
 * 气泡内嵌输入组件:程序等待输入时(密码/确认/文本),直接在气泡里作答,
 * 不必切到终端视图。提交后由父组件切换为"已提交"遮蔽态,避免历史暴露明文。
 */
function InlineInput({
  kind,
  prompt,
  lang,
  onSubmit,
}: {
  kind: 'password' | 'confirm' | 'text'
  prompt: string
  lang: Language
  onSubmit: (value: string) => void
}) {
  const [value, setValue] = useState('')
  const tr = t(lang)

  const submit = () => {
    const v = value
    setValue('')
    onSubmit(v)
  }
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      submit()
    }
    e.stopPropagation()
  }

  return (
    <div className="border-t border-line/60 px-3.5 py-2.5">
      <div className="font-mono-term term-fs text-ink-2 mb-1.5 break-all">{prompt}</div>
      {kind === 'confirm' ? (
        <div className="flex items-center gap-2">
          <button
            onClick={() => onSubmit('y')}
            className="bg-brand rounded-lg px-3 py-1 text-[12px] font-medium text-white hover:opacity-90"
          >
            {tr.yes}
          </button>
          <button
            onClick={() => onSubmit('n')}
            className="rounded-lg border border-line px-3 py-1 text-[12px] text-ink hover:bg-ink/5"
          >
            {tr.no}
          </button>
        </div>
      ) : (
        <div className="flex items-center gap-2">
          <input
            autoFocus
            type={kind === 'password' ? 'password' : 'text'}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={onKeyDown}
            spellCheck={false}
            autoComplete="off"
            placeholder={kind === 'password' ? tr.pwdPlaceholder : tr.textPromptPlaceholder}
            className="font-mono-term term-fs min-w-0 flex-1 rounded-lg border border-line bg-panel px-2.5 py-1.5 text-ink outline-none focus:border-brand"
          />
          <button
            onClick={submit}
            className="bg-brand rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-white hover:opacity-90"
          >
            {tr.submit}
          </button>
        </div>
      )}
    </div>
  )
}

/** 输出气泡 = 微信"接收方"样式:白底、左对齐、左下小尾巴、发丝线描边、宽度自适应、支持右键菜单 */
export function OutputBubble({ msg }: { msg: ChatMessage }) {
  const toggleCollapse = useStore((s) => s.toggleCollapse)
  const togglePager = useStore((s) => s.togglePager)
  const termAvatar = useSettings((s) => s.termAvatar)
  const language = useSettings((s) => s.language)
  const stickerSettings = useStickerStore((s) => s.settings)
  const inputRequest = useStore((s) => s.inputRequest)
  const [menuPos, setMenuPos] = useState<{ x: number; y: number } | null>(null)
  const [answered, setAnswered] = useState<string | null>(null)
  const [showRaw, setShowRaw] = useState(false)

  const tr = t(language)

  // 处于分页长文本模式时,直接挂载 PagerBubble
  if (msg.isPager) {
    return <PagerBubble msg={msg} />
  }

  // 本命令的活跃输入请求(read -p 场景输出为空也要显示输入组件)
  const activeInput =
    msg.status === 'running' && inputRequest?.commandId === msg.commandId ? inputRequest : null

  const hasCommitted = (msg.content ?? '').trim() !== ''
  const hasLive = Boolean(msg.live && msg.live.trim() !== '')

  if (!hasCommitted && !hasLive && msg.status === 'running' && !activeInput) {
    return (
      <div className="flex items-end gap-2.5 px-4 py-1.5">
        <Avatar cfg={termAvatar} kind="term" />
        <div className="flex items-center gap-2 rounded-2xl rounded-bl-sm border border-line/60 bg-bubble-in px-4 py-2.5 shadow-sm">
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-brand" />
          <span className="text-[13px] text-ink-2">{tr.running}…</span>
        </div>
      </div>
    )
  }

  // 去掉尾部空行再计数/切片,保证"最后几行"是真正有内容的结尾
  const lines = (msg.content ?? '').replace(/\n+$/, '').split('\n')
  const collapsible = hasCommitted && lines.length > COLLAPSE_THRESHOLD
  const failed = msg.status === 'failed'

  const copy = async () => {
    const full =
      msg.content && msg.live ? `${msg.content}\n${msg.live}` : msg.content || msg.live || ''
    await copyToClipboard(stripAllAnsi(full))
  }

  const menuItems: ContextMenuItem[] = [
    {
      label: tr.copyOutput,
      icon: (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
          <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
          <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
        </svg>
      ),
      onClick: () => void copy(),
    },
  ]

  if (collapsible && !msg.structured) {
    menuItems.push({
      label: msg.collapsed ? tr.expandOutput : tr.collapseOutput,
      icon: (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
          {msg.collapsed ? (
            <path d="M7 13l5 5 5-5M7 6l5 5 5-5" />
          ) : (
            <path d="M7 11l5-5 5 5M7 18l5-5 5 5" />
          )}
        </svg>
      ),
      onClick: () => toggleCollapse(msg.id),
    })
  }

  if (!msg.structured && lines.length > 5) {
    menuItems.push({
      label: tr.pagerMode,
      icon: (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
          <path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" />
          <path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" />
        </svg>
      ),
      onClick: () => togglePager(msg.id),
    })
  }

  if (msg.structured) {
    menuItems.push({
      label: showRaw ? tr.structuredView : tr.viewRaw,
      icon: (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
          <circle cx="12" cy="12" r="3" />
          <path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7z" />
        </svg>
      ),
      onClick: () => setShowRaw((v) => !v),
    })
  }

  if (msg.status === 'running') {
    menuItems.push({
      label: tr.interruptCommand,
      icon: (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor">
          <rect x="5" y="5" width="14" height="14" rx="2" />
        </svg>
      ),
      danger: true,
      divider: true,
      onClick: () => net.send({ type: 'stdin', data: '\x03' }),
    })
  }

  return (
    <div className="flex items-end gap-2.5 px-4 py-1.5">
      <Avatar cfg={termAvatar} kind="term" />
      <div
        onContextMenu={(e) => {
          e.preventDefault()
          e.stopPropagation()
          setMenuPos({ x: e.clientX, y: e.clientY })
        }}
        className={
          'w-fit min-w-[140px] max-w-[85%] cursor-context-menu overflow-hidden rounded-2xl rounded-bl-sm border bg-bubble-in shadow-sm ' +
          (failed ? 'border-danger/30' : 'border-line/60')
        }
      >
        {/* 状态栏 */}
        <div className="flex items-center justify-between border-b border-line/60 bg-bubble-in px-3.5 py-1.5">
          <div className="flex items-center gap-2">
            {msg.status === 'running' ? (
              <>
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-brand" />
                <span className="text-[11px] text-ink-2">{tr.running}</span>
              </>
            ) : msg.status === 'done' ? (
              <span className="text-brand-deep text-[11px] font-medium">{tr.completed}</span>
            ) : msg.status === 'failed' ? (
              <span className="text-danger text-[11px] font-medium">
                {tr.failedExit(msg.exitCode ?? '?')}
              </span>
            ) : (
              <span className="text-[11px] text-ink-2">{tr.ended}</span>
            )}
            {msg.durationMs !== undefined && (
              <span className="text-[10px] text-ink-2">{fmtDuration(msg.durationMs)}</span>
            )}
            {stickerSettings.showCompletionSticker && (msg.status === 'done' || msg.status === 'failed') && (
              <span className="text-[12px] select-none leading-none ml-0.5 animate-in zoom-in-50 duration-200">
                {msg.status === 'done'
                  ? (msg.stickerSuccessIcon || stickerSettings.defaultSuccessIcon || '🎉')
                  : (msg.stickerFailureIcon || stickerSettings.defaultFailureIcon || '💥')}
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            {!msg.structured && lines.length > 10 && (
              <button
                onClick={() => togglePager(msg.id)}
                className="flex items-center gap-1 text-[10px] text-brand-deep hover:underline pl-2"
                title={tr.pagerMode}
              >
                <span>📖</span>
                <span>{tr.pagerMode}</span>
              </button>
            )}
            {msg.structured && (
              <button
                onClick={() => setShowRaw((v) => !v)}
                className="text-[10px] text-brand-deep hover:underline pl-3"
              >
                {showRaw ? tr.structuredView : tr.viewRaw}
              </button>
            )}
          </div>
        </div>

        {/* 内容:有结构化增强时优先渲染增强视图,可切回原文(降级路径) */}
        {msg.structured && !showRaw ? (
          msg.structured.kind === 'diff' ? (
            <DiffView data={msg.structured.data as never} />
          ) : (
            <JsonView data={msg.structured.data} />
          )
        ) : (
          <div>
            {/* 1. 定稿历史区 (History Region) */}
            {hasCommitted &&
              (msg.collapsed ? (
                <>
                  <pre className="font-mono-term term-fs text-bubble-in-ink overflow-x-auto px-3.5 py-2 leading-[1.55] whitespace-pre-wrap">
                    <AnsiText text={lines.slice(0, COLLAPSED_HEAD_LINES).join('\n')} />
                  </pre>
                  <button
                    onClick={() => toggleCollapse(msg.id)}
                    className="mx-3.5 my-1 flex w-[calc(100%-1.75rem)] items-center gap-2 rounded-md border border-dashed border-line px-3 py-1.5 text-left text-[11px] text-ink-2 hover:border-ink-2/50 hover:text-ink"
                  >
                    {tr.collapsedMiddle(lines.length - COLLAPSED_HEAD_LINES - COLLAPSED_TAIL_LINES, lines.length)}
                  </button>
                  <pre className="font-mono-term term-fs text-bubble-in-ink overflow-x-auto px-3.5 pb-2 leading-[1.55] whitespace-pre-wrap">
                    <AnsiText text={lines.slice(-COLLAPSED_TAIL_LINES).join('\n')} />
                  </pre>
                </>
              ) : (
                <pre className="font-mono-term term-fs text-bubble-in-ink overflow-x-auto px-3.5 py-2 leading-[1.55] whitespace-pre-wrap">
                  <AnsiText text={lines.join('\n')} />
                </pre>
              ))}

            {/* 2. 活跃刷新区 (Live Viewport Region) */}
            {hasLive && (
              <div
                className={
                  'overflow-x-auto px-3.5 py-2 bg-canvas/30 ' +
                  (hasCommitted ? 'border-t border-dashed border-line/70' : '')
                }
              >
                <div className="flex items-center justify-between pb-1 select-none text-[10px] text-brand font-medium">
                  <div className="flex items-center gap-1.5">
                    <span className="relative flex h-2 w-2">
                      <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-brand opacity-75"></span>
                      <span className="relative inline-flex rounded-full h-2 w-2 bg-brand"></span>
                    </span>
                    <span>{tr.liveRegion}</span>
                  </div>
                </div>
                <pre className="font-mono-term term-fs text-bubble-in-ink leading-[1.55] whitespace-pre-wrap">
                  <AnsiText text={msg.live!} />
                </pre>
              </div>
            )}
          </div>
        )}

        {/* 成功 / 报错 自定义回复表情包图片 */}
        {msg.status === 'done' && stickerSettings.successReply?.enabled && stickerSettings.successReply.image && (
          <div className="border-t border-line/40 px-3.5 py-2.5 bg-canvas/30">
            <img
              src={stickerSettings.successReply.image}
              alt="Success Reply Sticker"
              className="max-h-32 max-w-[140px] rounded-xl object-contain shadow-xs select-none"
            />
          </div>
        )}
        {msg.status === 'failed' && stickerSettings.failureReply?.enabled && stickerSettings.failureReply.image && (
          <div className="border-t border-line/40 px-3.5 py-2.5 bg-canvas/30">
            <img
              src={stickerSettings.failureReply.image}
              alt="Failure Reply Sticker"
              className="max-h-32 max-w-[140px] rounded-xl object-contain shadow-xs select-none"
            />
          </div>
        )}

        {/* 需要输入 sudo 密码时回复表情包图片 */}
        {activeInput &&
          (activeInput.kind === 'password' || /password|sudo/i.test(activeInput.prompt)) &&
          stickerSettings.sudoReply?.enabled &&
          stickerSettings.sudoReply.image && (
            <div className="border-t border-line/40 px-3.5 py-2.5 bg-canvas/30">
              <img
                src={stickerSettings.sudoReply.image}
                alt="Sudo Password Prompt Sticker"
                className="max-h-32 max-w-[140px] rounded-xl object-contain shadow-xs select-none"
              />
            </div>
          )}

        {/* 等待输入:气泡内嵌作答;已提交则显示遮蔽态,历史不暴露明文 */}
        {activeInput ? (
          <InlineInput
            kind={activeInput.kind}
            prompt={activeInput.prompt}
            lang={language}
            onSubmit={(v) => {
              net.send({ type: 'stdin', data: v + '\n' })
              setAnswered(activeInput.kind === 'password' ? '••••••' : v)
            }}
          />
        ) : (
          answered !== null &&
          msg.status === 'running' && (
            <div className="border-t border-line/60 px-3.5 py-2 text-[11px] text-ink-2">
              {tr.submitted(answered)}
            </div>
          )
        )}
      </div>

      {menuPos && (
        <ContextMenu
          x={menuPos.x}
          y={menuPos.y}
          items={menuItems}
          onClose={() => setMenuPos(null)}
        />
      )}
    </div>
  )
}

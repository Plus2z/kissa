import { useEffect, useMemo, useRef, useState } from 'react'
import {
  closeSession,
  createSession,
  listShells,
  refreshSessions,
  renameSession,
  switchSession,
  type SessionInfo,
  type ShellOption,
} from '../net'
import { useStore } from '../store'
import { useSettings } from '../settings'
import { ensureWebNotificationPermission } from '../notifications'
import { t, type Language } from '../i18n'
import { ContextMenu, type ContextMenuItem } from './ContextMenu'

function shortCwd(cwd: string): string {
  return (cwd || '~').replace(/^\/home\/[^/]+/, '~')
}

function displayName(session: SessionInfo, hostname: string, lang: Language): string {
  if (session.name) return session.name
  if (session.sshTarget) {
    const { user, host } = session.sshTarget
    return user ? `${user}@${host}` : host
  }
  const cwd = shortCwd(session.cwd)
  const tr = t(lang)
  if (cwd === '~' || !cwd) {
    return hostname || tr.defaultSessionName
  }
  return cwd
}

function shellTag(shellPath?: string): string | null {
  if (!shellPath) return null
  const base = shellPath.split('/').pop()?.toLowerCase() ?? ''
  if (base === 'zsh' || base === 'fish') return base
  return null
}

function fmtShortTime(ts: number): string {
  if (!ts) return ''
  const d = new Date(ts)
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

function RenameInline({
  session,
  lang,
  onDone,
}: {
  session: SessionInfo
  lang: Language
  onDone: () => void
}) {
  const [value, setValue] = useState(session.name)
  const tr = t(lang)
  const commit = () => {
    renameSession(session.id, value.trim())
    onDone()
  }
  return (
    <div
      className="mt-1.5 flex items-center gap-1.5"
      onClick={(e) => e.stopPropagation()}
      onMouseDown={(e) => e.stopPropagation()}
    >
      <input
        autoFocus
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit()
          if (e.key === 'Escape') onDone()
        }}
        spellCheck={false}
        placeholder={tr.renamePlaceholder}
        className="font-mono-term min-w-0 flex-1 rounded-md border border-line bg-panel px-2 py-1 text-[12px] text-ink outline-none focus:border-brand"
      />
      <button onClick={commit} className="text-[11px] font-medium text-brand-deep hover:underline">
        {tr.save}
      </button>
      <button onClick={onDone} className="text-[11px] text-ink-2 hover:underline">
        {tr.cancel}
      </button>
    </div>
  )
}

export function SessionSidebar({
  onOpenSsh,
  onOpenSettings,
}: {
  onOpenSsh: () => void
  onOpenSettings: () => void
}) {
  const sessions = useStore((s) => s.sessions)
  const activeId = useStore((s) => s.sessionId)
  const hostname = useStore((s) => s.hostname)
  const unreadCounts = useStore((s) => s.unreadCounts)
  const setSidebarOpen = useStore((s) => s.setSidebarOpen)

  const language = useSettings((s) => s.language)
  const notificationsEnabled = useSettings((s) => s.notificationsEnabled)
  const setNotificationsEnabled = useSettings((s) => s.setNotificationsEnabled)
  const defaultShell = useSettings((s) => s.shell)

  const tr = t(language)

  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [shells, setShells] = useState<ShellOption[]>([])
  const [showShellMenu, setShowShellMenu] = useState(false)
  const [menuState, setMenuState] = useState<{ x: number; y: number; session: SessionInfo } | null>(
    null,
  )

  const shellMenuRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    void refreshSessions()
    void listShells().then(setShells)
  }, [])

  useEffect(() => {
    if (!showShellMenu) return
    const onOutside = (e: MouseEvent) => {
      if (shellMenuRef.current && !shellMenuRef.current.contains(e.target as Node)) {
        setShowShellMenu(false)
      }
    }
    document.addEventListener('mousedown', onOutside)
    return () => document.removeEventListener('mousedown', onOutside)
  }, [showShellMenu])

  const filteredSessions = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return sessions
    return sessions.filter((s) => {
      const name = displayName(s, hostname, language).toLowerCase()
      const cwd = shortCwd(s.cwd).toLowerCase()
      const host = s.sshTarget
        ? `${s.sshTarget.user}@${s.sshTarget.host}:${s.sshTarget.port}`.toLowerCase()
        : ''
      const preview = (s.lastPreview || '').toLowerCase()
      return name.includes(q) || cwd.includes(q) || host.includes(q) || preview.includes(q)
    })
  }, [sessions, query, hostname, language])

  const handleNewSession = async (shellChoice?: string) => {
    if (busy) return
    setBusy(true)
    setError('')
    setShowShellMenu(false)
    try {
      const created = await createSession(shellChoice ?? defaultShell)
      switchSession(created.id)
      if (window.innerWidth < 768) {
        setSidebarOpen(false)
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : tr.createSessionFailed)
    } finally {
      setBusy(false)
    }
  }

  const handleDelete = async (session: SessionInfo) => {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await closeSession(session.id)
      useStore.getState().removeSession(session.id)
      if (session.id === activeId) {
        const remaining = useStore.getState().sessions
        switchSession(remaining[0]?.id ?? null)
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : tr.closeSessionFailed)
    } finally {
      setBusy(false)
    }
  }

  const handleToggleNotifications = async () => {
    const next = !notificationsEnabled
    setNotificationsEnabled(next)
    if (next) {
      await ensureWebNotificationPermission()
    }
  }

  const contextItems: ContextMenuItem[] = menuState
    ? [
        {
          label: tr.renameTerminal,
          onClick: () => setRenamingId(menuState.session.id),
        },
        {
          label: tr.closeSession,
          danger: true,
          divider: true,
          onClick: () => void handleDelete(menuState.session),
        },
      ]
    : []

  const sidebarContent = (
    <aside className="flex h-full w-[272px] shrink-0 flex-col border-r border-line bg-bar/90 select-none">
      {/* 顶部搜索与新建操作栏 (56px 与主顶栏齐平) */}
      <div className="flex h-14 shrink-0 items-center gap-1.5 border-b border-line px-3">
        <div className="relative flex min-w-0 flex-1 items-center">
          <svg
            width="13"
            height="13"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            className="pointer-events-none absolute left-2.5 text-ink-2"
          >
            <circle cx="11" cy="11" r="8" />
            <line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tr.sidebarSearchPlaceholder}
            spellCheck={false}
            className="h-8 w-full rounded-lg border border-line/80 bg-panel pl-7 pr-6 text-[12px] text-ink outline-none placeholder:text-ink-2 focus:border-brand"
          />
          {query && (
            <button
              onClick={() => setQuery('')}
              className="absolute right-1.5 rounded p-0.5 text-[11px] text-ink-2 hover:text-ink"
              aria-label={tr.close}
            >
              ✕
            </button>
          )}
        </div>

        {/* 新建本地会话 (+ 或 Shell 选择菜单) */}
        <div className="relative flex shrink-0 items-center" ref={shellMenuRef}>
          <button
            onClick={() => void handleNewSession()}
            disabled={busy}
            title={tr.newLocalSession}
            aria-label={tr.newLocalSession}
            className={
              'flex h-8 items-center justify-center border border-line bg-panel text-ink-2 transition-colors hover:bg-ink/5 hover:text-ink disabled:opacity-50 ' +
              (shells.length > 1 ? 'w-7 rounded-l-lg border-r-0' : 'w-8 rounded-lg')
            }
          >
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2">
              <line x1="12" y1="5" x2="12" y2="19" />
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
          </button>
          {shells.length > 1 && (
            <button
              onClick={() => setShowShellMenu((v) => !v)}
              disabled={busy}
              title={tr.defaultShell}
              className="flex h-8 w-4 items-center justify-center rounded-r-lg border border-line bg-panel text-[9px] text-ink-2 transition-colors hover:bg-ink/5 hover:text-ink disabled:opacity-50"
            >
              ▾
            </button>
          )}
          {showShellMenu && (
            <div className="absolute right-0 top-full z-30 mt-1 min-w-[148px] rounded-xl border border-line bg-panel p-1 shadow-xl">
              {shells.map((sh) => (
                <button
                  key={sh.path}
                  onClick={() => void handleNewSession(sh.kind)}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-[12px] text-ink hover:bg-brand-bg hover:text-brand-deep"
                >
                  <span>{tr.newShellWith(sh.name)}</span>
                  <span className="font-mono-term text-[10px] text-ink-2">{sh.kind}</span>
                </button>
              ))}
            </div>
          )}
        </div>

        {/* SSH 快捷入口 */}
        <button
          onClick={onOpenSsh}
          title={tr.sshDialogTitle}
          aria-label={tr.sshDialogTitle}
          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-line bg-panel text-ink-2 transition-colors hover:bg-ink/5 hover:text-ink"
        >
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <rect x="2" y="3" width="20" height="8" rx="2" />
            <rect x="2" y="13" width="20" height="8" rx="2" />
            <line x1="6" y1="7" x2="6.01" y2="7" />
            <line x1="6" y1="17" x2="6.01" y2="17" />
          </svg>
        </button>
      </div>

      {/* 会话联系人列表 */}
      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2 space-y-1">
        {filteredSessions.map((session) => {
          const isActive = session.id === activeId
          const unread = unreadCounts[session.id] ?? 0
          const isSsh = !!session.sshTarget
          const isSandbox = session.sandboxMode === 'bwrap'
          const shTag = shellTag(session.shell)
          const status = session.status ?? 'idle'
          const title = displayName(session, hostname, language)
          const cwdLabel = shortCwd(session.cwd)

          return (
            <div
              key={session.id}
              onClick={() => {
                if (session.id !== activeId) {
                  switchSession(session.id)
                } else {
                  useStore.getState().clearUnread(session.id)
                }
                if (window.innerWidth < 768) {
                  setSidebarOpen(false)
                }
              }}
              onContextMenu={(e) => {
                e.preventDefault()
                e.stopPropagation()
                setMenuState({ x: e.clientX, y: e.clientY, session })
              }}
              className={
                'group relative cursor-pointer rounded-xl border px-2.5 py-2.5 transition-colors ' +
                (isActive
                  ? 'border-brand/30 bg-brand-bg/80 shadow-xs'
                  : 'border-transparent hover:bg-ink/5')
              }
            >
              <div className="flex items-start gap-2.5">
                {/* 微信风格方形圆角头像 + 未读红点 + 活跃指示点 */}
                <div className="relative shrink-0">
                  <div
                    className={
                      'flex h-10 w-10 items-center justify-center rounded-lg border text-[15px] font-semibold ' +
                      (isSsh
                        ? 'border-sky-500/25 bg-sky-500/12 text-sky-600 dark:text-sky-400'
                        : isSandbox
                        ? 'border-amber-500/25 bg-amber-500/12 text-amber-600 dark:text-amber-400'
                        : 'border-brand/25 bg-brand/12 text-brand-deep')
                    }
                  >
                    {isSsh ? '🌐' : isSandbox ? '📦' : '❯_'}
                  </div>

                  {unread > 0 && (
                    <span className="absolute -right-1.5 -top-1.5 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-[#fa5151] px-1 text-[10px] font-semibold leading-none text-white shadow-xs">
                      {unread > 99 ? '99+' : unread}
                    </span>
                  )}

                  {status === 'running' && (
                    <span
                      className="absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-bar bg-brand animate-pulse"
                      title={tr.statusRunning}
                    />
                  )}
                  {status === 'waiting_input' && (
                    <span
                      className="absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-bar bg-[#fa5151] animate-pulse"
                      title={tr.statusWaitingInput}
                    />
                  )}
                </div>

                {/* 右侧信息 */}
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex min-w-0 items-center gap-1">
                      <span className="truncate text-[13px] font-medium text-ink" title={title}>
                        {title}
                      </span>
                      {isSsh && (
                        <span className="shrink-0 rounded bg-sky-500/15 px-1 py-0.2 text-[9px] font-semibold text-sky-700 dark:text-sky-300">
                          SSH
                        </span>
                      )}
                      {isSandbox && (
                        <span className="shrink-0 rounded bg-amber-500/15 px-1 py-0.2 text-[9px] font-semibold text-amber-700 dark:text-amber-300">
                          {tr.modeSandbox}
                        </span>
                      )}
                      {!isSsh && shTag && (
                        <span className="font-mono-term shrink-0 rounded bg-ink/8 px-1 py-0.2 text-[9px] text-ink-2">
                          {shTag}
                        </span>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1">
                      <span className="text-[10px] text-ink-2 group-hover:hidden">
                        {fmtShortTime(session.lastActiveAt)}
                      </span>
                      <button
                        onClick={(e) => {
                          e.stopPropagation()
                          void handleDelete(session)
                        }}
                        title={tr.deleteSession}
                        className="hidden h-4 w-4 items-center justify-center rounded text-[11px] text-ink-2 hover:bg-danger/15 hover:text-danger group-hover:flex"
                      >
                        ✕
                      </button>
                    </div>
                  </div>

                  {/* 第二行摘要：模仿微信红色高亮提示 */}
                  <div className="mt-0.5 truncate text-[11px] leading-snug">
                    {status === 'waiting_input' ? (
                      <>
                        <span className="font-semibold text-[#fa5151]">{tr.statusWaitingInput} </span>
                        <span className="font-mono-term text-ink-2">
                          {session.waitingPrompt || session.lastPreview || cwdLabel}
                        </span>
                      </>
                    ) : status === 'failed' ? (
                      <>
                        <span className="font-semibold text-[#fa5151]">{tr.statusFailed} </span>
                        <span className="font-mono-term text-ink-2">
                          {session.lastCommand || session.lastPreview || cwdLabel}
                        </span>
                      </>
                    ) : status === 'running' ? (
                      <span className="font-mono-term text-brand-deep">
                        {session.lastPreview || `⏳ ${tr.running}...`}
                      </span>
                    ) : (
                      <span className="font-mono-term text-ink-2">
                        {session.lastPreview || cwdLabel}
                      </span>
                    )}
                  </div>
                </div>
              </div>

              {renamingId === session.id && (
                <RenameInline
                  session={session}
                  lang={language}
                  onDone={() => setRenamingId(null)}
                />
              )}
            </div>
          )
        })}

        {filteredSessions.length === 0 && (
          <div className="py-8 text-center text-[12px] text-ink-2">
            {sessions.length === 0 ? '...' : tr.noSessionsFound}
          </div>
        )}

        {error && <div className="px-2 pt-2 text-[11px] text-danger">{error}</div>}
      </div>

      {/* 底部快捷栏：通知开关 + 设置 + 收起侧栏 */}
      <div className="flex h-11 shrink-0 items-center justify-between border-t border-line px-3 text-ink-2">
        <button
          onClick={() => void handleToggleNotifications()}
          className={
            'flex items-center gap-1.5 rounded-lg px-2 py-1 text-[11px] transition-colors ' +
            (notificationsEnabled
              ? 'text-brand-deep hover:bg-brand-bg/60'
              : 'text-ink-2 hover:bg-ink/5 hover:text-ink')
          }
          title={notificationsEnabled ? tr.notificationsOn : tr.notificationsOff}
        >
          {notificationsEnabled ? (
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9" />
              <path d="M13.73 21a2 2 0 0 1-3.46 0" />
            </svg>
          ) : (
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M13.73 21a2 2 0 0 1-3.46 0" />
              <path d="M18.63 13A17.89 17.89 0 0 1 18 8" />
              <path d="M6.26 6.26A5.86 5.86 0 0 0 6 8c0 7-3 9-3 9h14" />
              <path d="M18 8a6 6 0 0 0-9.33-5" />
              <line x1="1" y1="1" x2="23" y2="23" />
            </svg>
          )}
          <span className="truncate max-w-[110px]">
            {notificationsEnabled ? tr.notificationsOn : tr.notificationsOff}
          </span>
        </button>

        <div className="flex items-center gap-1">
          <button
            onClick={onOpenSettings}
            className="flex h-7 w-7 items-center justify-center rounded-lg hover:bg-ink/5 hover:text-ink"
            title={tr.settings}
            aria-label={tr.settings}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
          </button>
          <button
            onClick={() => setSidebarOpen(false)}
            className="flex h-7 w-7 items-center justify-center rounded-lg hover:bg-ink/5 hover:text-ink"
            title={tr.toggleSidebar}
            aria-label={tr.toggleSidebar}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <polyline points="15 18 9 12 15 6" />
            </svg>
          </button>
        </div>
      </div>

      {menuState && (
        <ContextMenu
          x={menuState.x}
          y={menuState.y}
          items={contextItems}
          onClose={() => setMenuState(null)}
        />
      )}
    </aside>
  )

  return (
    <>
      {/* 移动端滑出遮罩 */}
      <div
        className="fixed inset-0 z-30 bg-black/25 md:hidden"
        onMouseDown={() => setSidebarOpen(false)}
      />
      <div className="fixed inset-y-0 left-0 z-40 h-full md:static md:z-auto">
        {sidebarContent}
      </div>
    </>
  )
}

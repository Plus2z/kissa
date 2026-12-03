import { invoke, isTauri } from '@tauri-apps/api/core'
import { useSettings } from './settings'
import { t, type Language } from './i18n'
import type { ServerMessage } from './protocol'

type SessionEventMsg = Extract<ServerMessage, { type: 'session_event' }>

export async function ensureWebNotificationPermission(): Promise<NotificationPermission | 'unsupported'> {
  if (typeof window === 'undefined') return 'unsupported'
  if (isTauri()) return 'granted'
  if (!('Notification' in window)) return 'unsupported'
  if (Notification.permission === 'granted' || Notification.permission === 'denied') {
    return Notification.permission
  }
  try {
    return await Notification.requestPermission()
  } catch {
    return Notification.permission
  }
}

export function sendSystemNotification(opts: {
  title: string
  body: string
  sessionId?: string
  urgency?: 'normal' | 'critical'
  onSelectSession?: (sessionId: string) => void
}): void {
  const { title, body, sessionId, urgency = 'normal', onSelectSession } = opts
  if (typeof window === 'undefined') return

  if (isTauri()) {
    void invoke('send_desktop_notification', { title, body, urgency }).catch(() => {
      /* ignore notification failure */
    })
    return
  }

  if ('Notification' in window && Notification.permission === 'granted') {
    try {
      const n = new Notification(title, {
        body,
        tag: sessionId ? `kissa-${sessionId}` : undefined,
      })
      n.onclick = () => {
        window.focus()
        if (sessionId && onSelectSession) {
          onSelectSession(sessionId)
        }
        n.close()
      }
    } catch {
      /* ignore notification failure */
    }
  }
}

export function notifySessionActivity(
  msg: SessionEventMsg,
  activeSessionId: string | null,
  sessionLabel: string,
  lang: Language,
  onSelectSession?: (sessionId: string) => void,
): void {
  if (!useSettings.getState().notificationsEnabled) return
  if (msg.event !== 'command_end' && msg.event !== 'input_request') return

  const isBackgroundSession = msg.sessionId !== activeSessionId
  const isWindowUnfocused =
    typeof document !== 'undefined' && (document.hidden || !document.hasFocus())

  if (msg.event === 'input_request') {
    if (!isBackgroundSession && !isWindowUnfocused) return
    const tr = t(lang)
    sendSystemNotification({
      title: tr.notifInputTitle(sessionLabel),
      body: msg.prompt || tr.notifInputBody,
      sessionId: msg.sessionId,
      urgency: 'critical',
      onSelectSession,
    })
    return
  }

  if (msg.event === 'command_end') {
    const failed = typeof msg.exitCode === 'number' && msg.exitCode !== 0
    const longRunning = (msg.durationMs ?? 0) >= 5000
    if (!isBackgroundSession && (!isWindowUnfocused || (!failed && !longRunning))) {
      return
    }
    const tr = t(lang)
    const cmdText = msg.command?.trim() || 'command'
    const title = failed
      ? tr.notifCmdFailedTitle(sessionLabel, msg.exitCode ?? '?')
      : tr.notifCmdDoneTitle(sessionLabel)
    const body = failed
      ? tr.notifCmdFailedBody(cmdText)
      : tr.notifCmdDoneBody(cmdText, msg.durationMs ?? 0)
    sendSystemNotification({
      title,
      body,
      sessionId: msg.sessionId,
      urgency: failed ? 'critical' : 'normal',
      onSelectSession,
    })
  }
}

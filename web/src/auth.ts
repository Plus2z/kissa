import { isTauri, invoke } from '@tauri-apps/api/core'
import { useSettings } from './settings'

const token =
  typeof window !== 'undefined'
    ? new URLSearchParams(window.location.search).get('token') ?? ''
    : ''

let cachedTauriAvatar: string | null = null

export function setTauriUserAvatar(url: string | null): void {
  cachedTauriAvatar = url
  try {
    useSettings.getState().setSysAvatarUrl(url)
  } catch {}
}

/** 供 img 等无法附加自定义请求头的资源使用。 */
export function authenticatedApiUrl(path: string): string {
  if (typeof window !== 'undefined' && isTauri()) {
    if (path === '/api/user-avatar') {
      return useSettings.getState().sysAvatarUrl ?? cachedTauriAvatar ?? ''
    }
    return path
  }
  if (!token) return path
  return `${path}${path.includes('?') ? '&' : '?'}token=${encodeURIComponent(token)}`
}

export async function apiFetch(input: string, init: RequestInit = {}): Promise<Response> {
  if (typeof window !== 'undefined' && isTauri()) {
    return tauriApiFetch(input, init)
  }
  const headers = new Headers(init.headers)
  if (token) {
    headers.set('x-kissa-token', token)
    headers.set('x-liminal-token', token)
  }
  return fetch(input, { ...init, headers })
}

async function tauriApiFetch(input: string, init: RequestInit = {}): Promise<Response> {
  const rawUrl = typeof input === 'string' ? input : (input as Request).url
  const url = rawUrl.split('?')[0].split('#')[0]
  const method = (init.method || 'GET').toUpperCase()

  // 1. Settings
  if (url === '/api/settings') {
    if (method === 'GET') {
      const data = await invoke('get_settings')
      return new Response(JSON.stringify(data), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    } else if (method === 'PUT') {
      const body = typeof init.body === 'string' ? JSON.parse(init.body) : init.body
      await invoke('save_settings', { data: body })
      return new Response(null, { status: 204 })
    }
  }

  // 2. User Avatar
  if (url === '/api/user-avatar') {
    if (method === 'HEAD') {
      const exists = await invoke<boolean>('check_user_avatar')
      return new Response(null, { status: exists ? 200 : 404 })
    } else if (method === 'GET') {
      const avatarUrl = await invoke<string | null>('get_user_avatar')
      if (avatarUrl) {
        setTauriUserAvatar(avatarUrl)
        return new Response(avatarUrl, { status: 200 })
      }
      return new Response(null, { status: 404 })
    }
  }

  // 3. Danger rules
  if (url === '/api/danger-rules') {
    const rules = await invoke('get_danger_rules')
    return new Response(JSON.stringify(rules), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    })
  }

  // 3b. Available Shells
  if (url === '/api/shells') {
    const shells = await invoke('list_shells')
    return new Response(JSON.stringify(shells), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    })
  }

  // 4. Sessions
  if (url === '/api/sessions') {
    if (method === 'GET') {
      const sessions = await invoke('list_sessions')
      return new Response(JSON.stringify(sessions), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    } else if (method === 'POST') {
      const body = init.body
        ? typeof init.body === 'string'
          ? JSON.parse(init.body)
          : init.body
        : null
      if (body && body.type === 'ssh') {
        const session = await invoke('create_ssh_session', { target: body })
        return new Response(JSON.stringify(session), {
          status: 201,
          headers: { 'content-type': 'application/json' },
        })
      } else {
        const session = await invoke('create_session', { shell: body?.shell ?? null })
        return new Response(JSON.stringify(session), {
          status: 201,
          headers: { 'content-type': 'application/json' },
        })
      }
    }
  }

  if (url.startsWith('/api/sessions/')) {
    const id = decodeURIComponent(url.slice('/api/sessions/'.length))
    if (method === 'DELETE') {
      await invoke('close_session', { sessionId: id })
      return new Response(null, { status: 204 })
    }
  }

  // 5. SSH hosts
  if (url === '/api/ssh-hosts') {
    if (method === 'GET') {
      const hosts = await invoke('list_ssh_hosts')
      return new Response(JSON.stringify(hosts), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    } else if (method === 'POST') {
      const host = typeof init.body === 'string' ? JSON.parse(init.body) : init.body
      const hosts = await invoke('record_ssh_host', { host })
      return new Response(JSON.stringify(hosts), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    } else if (method === 'DELETE') {
      const host = typeof init.body === 'string' ? JSON.parse(init.body) : init.body
      const hosts = await invoke('remove_ssh_host', { host })
      return new Response(JSON.stringify(hosts), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    }
  }

  return new Response('Not Found', { status: 404 })
}

export function websocketPath(): string {
  return token ? `/ws?token=${encodeURIComponent(token)}` : '/ws'
}

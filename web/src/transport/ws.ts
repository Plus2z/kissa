/**
 * WebSocket 传输实现:用于 Web 浏览器模式与远程服务器连接。
 */

import type { ClientMessage, ServerMessage } from '../protocol'
import { websocketPath } from '../auth'
import type { ITransport, ConnStatus } from './types'

export class WebSocketTransport implements ITransport {
  private ws: WebSocket | null = null
  private backoff = 1000
  private closedByUser = false
  private onMessage: ((msg: ServerMessage) => void) | null = null
  private onStatus: ((status: ConnStatus) => void) | null = null
  private onOpen: (() => void) | null = null

  connect(
    onMessage: (msg: ServerMessage) => void,
    onStatus: (status: ConnStatus) => void,
    onOpen: () => void,
  ): void {
    this.onMessage = onMessage
    this.onStatus = onStatus
    this.onOpen = onOpen
    this.closedByUser = false
    this.onStatus('connecting')

    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
    const ws = new WebSocket(`${proto}//${location.host}${websocketPath()}`)
    this.ws = ws

    ws.onopen = () => {
      this.backoff = 1000
      this.onOpen?.()
    }
    ws.onmessage = (ev) => {
      try {
        this.onMessage?.(JSON.parse(ev.data as string) as ServerMessage)
      } catch {
        /* 非 JSON 帧忽略 */
      }
    }
    ws.onclose = () => {
      if (this.ws !== ws) return
      if (this.closedByUser) {
        this.onStatus?.('closed')
        return
      }
      this.onStatus?.('closed')
      setTimeout(() => {
        if (this.onMessage && this.onStatus && this.onOpen) {
          this.connect(this.onMessage, this.onStatus, this.onOpen)
        }
      }, this.backoff)
      this.backoff = Math.min(this.backoff * 2, 10_000)
    }
    ws.onerror = () => {
      /* onclose 会跟着触发,重连逻辑在那里 */
    }
  }

  send(msg: ClientMessage): void {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg))
    }
  }

  restart(): void {
    this.closedByUser = true
    const previous = this.ws
    this.ws = null
    previous?.close()
    if (this.onMessage && this.onStatus && this.onOpen) {
      this.connect(this.onMessage, this.onStatus, this.onOpen)
    }
  }

  dispose(): void {
    this.closedByUser = true
    this.ws?.close()
  }
}

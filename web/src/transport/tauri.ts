/**
 * Tauri IPC 传输实现:利用 Tauri v2 的 Channel 推送与原生命令。
 */

import { Channel, invoke } from '@tauri-apps/api/core'
import type { ClientMessage, ServerMessage } from '../protocol'
import type { ITransport, ConnStatus } from './types'

export class TauriTransport implements ITransport {
  public channel: Channel<ServerMessage> | null = null
  private onMessage: ((msg: ServerMessage) => void) | null = null
  private onStatus: ((status: ConnStatus) => void) | null = null
  private onOpen: (() => void) | null = null

  async connect(
    onMessage: (msg: ServerMessage) => void,
    onStatus: (status: ConnStatus) => void,
    onOpen: () => void,
  ): Promise<void> {
    this.onMessage = onMessage
    this.onStatus = onStatus
    this.onOpen = onOpen
    this.onStatus('connecting')

    try {
      const channel = new Channel<ServerMessage>()
      this.channel = channel
      channel.onmessage = (msg: ServerMessage) => {
        this.onMessage?.(msg)
      }
      await invoke('session_subscribe', { channel })
      this.onStatus('ready')
      this.onOpen()
    } catch (err) {
      console.error('Tauri transport connection error:', err)
      this.onStatus('closed')
    }
  }

  send(msg: ClientMessage): void {
    invoke('send_client_message', { msg }).catch((err) => {
      console.error('Tauri send error:', err)
    })
  }

  restart(): void {
    if (this.onMessage && this.onStatus && this.onOpen) {
      void this.connect(this.onMessage, this.onStatus, this.onOpen)
    }
  }

  dispose(): void {
    this.onStatus?.('closed')
    this.channel = null
  }
}

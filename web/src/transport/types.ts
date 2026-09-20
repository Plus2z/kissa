import type { ClientMessage, ServerMessage } from '../protocol'

export type ConnStatus = 'connecting' | 'ready' | 'closed'

export interface ITransport {
  connect(
    onMessage: (msg: ServerMessage) => void,
    onStatus: (status: ConnStatus) => void,
    onOpen: () => void,
  ): void
  send(msg: ClientMessage): void
  restart(): void
  dispose(): void
}

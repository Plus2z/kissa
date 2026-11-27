import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import { Virtuoso, type VirtuosoHandle } from 'react-virtuoso'
import { useStore } from '../store'
import { CommandBubble } from './CommandBubble'
import { OutputBubble } from './OutputBubble'
import { SystemBubble } from './SystemBubble'
import { StickerBubble } from './StickerBubble'

export interface MessageListHandle {
  scrollToIndex: (index: number) => void
}

export const MessageList = forwardRef<MessageListHandle>((_props, ref) => {
  const messages = useStore((s) => s.messages)
  const virtuosoRef = useRef<VirtuosoHandle>(null)
  const atBottomRef = useRef(true)

  useImperativeHandle(ref, () => ({
    scrollToIndex: (index: number) => {
      atBottomRef.current = false
      virtuosoRef.current?.scrollToIndex({ index, align: 'center', behavior: 'smooth' })
    },
  }))

  useEffect(() => {
    if (messages.length === 0) {
      atBottomRef.current = true
      return
    }
    const last = messages[messages.length - 1]
    const prev = messages.length >= 2 ? messages[messages.length - 2] : undefined
    const isNewCommand =
      last?.kind === 'command' ||
      (last?.kind === 'output' &&
        last.status === 'running' &&
        last.content === '' &&
        prev?.kind === 'command')
    if (atBottomRef.current || isNewCommand) {
      virtuosoRef.current?.scrollToIndex({ index: messages.length - 1, behavior: 'auto' })
    }
  }, [messages.length])

  return (
    <div className="min-h-0 flex-1 bg-canvas">
      <Virtuoso
        ref={virtuosoRef}
        data={messages}
        initialTopMostItemIndex={Math.max(0, messages.length - 1)}
        atBottomStateChange={(atBottom) => {
          atBottomRef.current = atBottom
        }}
        followOutput={(isAtBottom) => (isAtBottom ? 'auto' : false)}
        itemContent={(_i, msg) => {
          if (msg.kind === 'sticker') return <StickerBubble key={msg.id} msg={msg} />
          if (msg.kind === 'command') return <CommandBubble key={msg.id} msg={msg} />
          if (msg.kind === 'output') return <OutputBubble key={msg.id} msg={msg} />
          return <SystemBubble key={msg.id} msg={msg} />
        }}
        style={{ height: '100%' }}
      />
    </div>
  )
})

MessageList.displayName = 'MessageList'

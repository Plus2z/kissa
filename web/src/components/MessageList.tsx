import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef } from 'react'
import { Virtuoso, type VirtuosoHandle } from 'react-virtuoso'
import { useStore } from '../store'
import { CommandBubble } from './CommandBubble'
import { OutputBubble } from './OutputBubble'
import { SystemBubble } from './SystemBubble'
import { StickerBubble } from './StickerBubble'

const AT_BOTTOM_THRESHOLD = 28
const ListFooter = () => <div className="h-3" />
const VIRTUOSO_COMPONENTS = { Footer: ListFooter }

export interface MessageListHandle {
  scrollToIndex: (index: number) => void
}

export const MessageList = forwardRef<MessageListHandle>((_props, ref) => {
  const messages = useStore((s) => s.messages)
  const sessionId = useStore((s) => s.sessionId)
  const inputRequest = useStore((s) => s.inputRequest)
  const virtuosoRef = useRef<VirtuosoHandle>(null)
  const scrollerElRef = useRef<HTMLElement | null>(null)
  const stickToBottomRef = useRef(true)
  const prevScrollTopRef = useRef(0)
  const scrollCleanupRef = useRef<(() => void) | null>(null)
  const rafIdRef = useRef<number | null>(null)

  const scrollToBottom = useCallback((jumpToLast = false) => {
    if (rafIdRef.current !== null) {
      cancelAnimationFrame(rafIdRef.current)
      rafIdRef.current = null
    }
    rafIdRef.current = requestAnimationFrame(() => {
      rafIdRef.current = null
      if (!stickToBottomRef.current) return
      if (jumpToLast) {
        virtuosoRef.current?.scrollToIndex({ index: 'LAST', align: 'end', behavior: 'auto' })
      }
      const el = scrollerElRef.current
      if (el) {
        el.scrollTop = el.scrollHeight
        prevScrollTopRef.current = el.scrollTop
      }
    })
  }, [])

  useEffect(() => {
    return () => {
      if (rafIdRef.current !== null) {
        cancelAnimationFrame(rafIdRef.current)
      }
      scrollCleanupRef.current?.()
    }
  }, [])

  const handleScrollerRef = useCallback((el: HTMLElement | Window | null) => {
    const nextEl = el instanceof HTMLElement ? el : null
    if (nextEl === scrollerElRef.current) return
    scrollCleanupRef.current?.()
    scrollCleanupRef.current = null
    scrollerElRef.current = nextEl

    if (nextEl) {
      prevScrollTopRef.current = nextEl.scrollTop
      const onScroll = () => {
        const distanceFromBottom = nextEl.scrollHeight - nextEl.scrollTop - nextEl.clientHeight
        const scrolledUp = nextEl.scrollTop < prevScrollTopRef.current - 1
        prevScrollTopRef.current = nextEl.scrollTop
        if (distanceFromBottom <= AT_BOTTOM_THRESHOLD) {
          stickToBottomRef.current = true
        } else if (scrolledUp) {
          stickToBottomRef.current = false
        }
      }
      nextEl.addEventListener('scroll', onScroll, { passive: true })
      scrollCleanupRef.current = () => nextEl.removeEventListener('scroll', onScroll)
    }
  }, [])

  useImperativeHandle(ref, () => ({
    scrollToIndex: (index: number) => {
      if (rafIdRef.current !== null) {
        cancelAnimationFrame(rafIdRef.current)
        rafIdRef.current = null
      }
      stickToBottomRef.current = false
      virtuosoRef.current?.scrollToIndex({ index, align: 'center', behavior: 'smooth' })
    },
  }))

  useEffect(() => {
    stickToBottomRef.current = true
    scrollToBottom(true)
  }, [sessionId, scrollToBottom])

  useEffect(() => {
    if (messages.length === 0) {
      stickToBottomRef.current = true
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
    if (isNewCommand) {
      stickToBottomRef.current = true
      scrollToBottom(true)
    } else if (stickToBottomRef.current) {
      scrollToBottom(true)
    }
  }, [messages.length, scrollToBottom])

  const lastMsg = messages[messages.length - 1]
  useEffect(() => {
    if (stickToBottomRef.current && messages.length > 0) {
      scrollToBottom(false)
    }
  }, [
    lastMsg?.id,
    lastMsg?.content,
    lastMsg?.live,
    lastMsg?.status,
    lastMsg?.structured,
    lastMsg?.collapsed,
    inputRequest?.commandId,
    inputRequest?.kind,
    inputRequest?.prompt,
    messages.length,
    scrollToBottom,
  ])

  return (
    <div className="min-h-0 flex-1 bg-canvas">
      <Virtuoso
        ref={virtuosoRef}
        data={messages}
        computeItemKey={(_i, msg) => msg.id}
        initialTopMostItemIndex={messages.length > 0 ? { index: messages.length - 1, align: 'end' } : 0}
        scrollerRef={handleScrollerRef}
        atBottomThreshold={AT_BOTTOM_THRESHOLD}
        followOutput={(isAtBottom) => (stickToBottomRef.current || isAtBottom ? 'auto' : false)}
        totalListHeightChanged={() => {
          if (stickToBottomRef.current) scrollToBottom(false)
        }}
        components={VIRTUOSO_COMPONENTS}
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

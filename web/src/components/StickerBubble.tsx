import type { ChatMessage } from '../store'
import { useSettings } from '../settings'
import { Avatar } from './Avatar'

function fmtTime(ts: number): string {
  const d = new Date(ts)
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

/**
 * 独立的表情包图片气泡 = 微信/IM 表情包样式:
 * 靠右对齐、用户头像、直接呈现圆角图片、无多余气泡底色、与后续指令气泡分开发送
 */
export function StickerBubble({ msg }: { msg: ChatMessage }) {
  const userAvatar = useSettings((s) => s.userAvatar)

  return (
    <div className="flex items-end justify-end gap-2.5 px-4 py-1 animate-in fade-in slide-in-from-bottom-2 duration-150">
      <div className="w-fit max-w-[75%]">
        <div className="inline-block max-w-full overflow-hidden rounded-2xl select-none">
          {msg.image ? (
            <img
              src={msg.image}
              alt={msg.stickerName || 'sticker'}
              className="max-h-36 max-w-[150px] rounded-2xl object-contain shadow-sm bg-transparent"
              loading="lazy"
            />
          ) : (
            <div className="flex h-24 w-24 items-center justify-center rounded-2xl bg-panel text-5xl shadow-sm border border-line">
              {msg.stickerIcon || '😀'}
            </div>
          )}
        </div>
        <div className="mt-1 flex items-center justify-end gap-2 pr-1 text-[11px] text-ink-2">
          <span>{fmtTime(msg.ts)}</span>
        </div>
      </div>
      <Avatar cfg={userAvatar} kind="user" />
    </div>
  )
}

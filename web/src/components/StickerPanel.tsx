import { useState, useMemo, useRef, useEffect } from 'react'
import { useStickerStore, type Sticker } from '../stickers'
import { useSettings } from '../settings'
import { t } from '../i18n'

interface StickerPanelProps {
  isOpen: boolean
  onClose: () => void
  onSelectSticker: (sticker: Sticker) => void
  onOpenAddModal: () => void
  onOpenEditModal: (sticker: Sticker) => void
}

export function StickerPanel({
  isOpen,
  onClose,
  onSelectSticker,
  onOpenAddModal,
  onOpenEditModal,
}: StickerPanelProps) {
  const language = useSettings((s) => s.language)
  const tr = t(language)
  const stickers = useStickerStore((s) => s.stickers)
  const deleteSticker = useStickerStore((s) => s.deleteSticker)

  const [search, setSearch] = useState('')
  const [activeCategory, setActiveCategory] = useState<string>('all')
  const [hoveredSticker, setHoveredSticker] = useState<Sticker | null>(null)
  const panelRef = useRef<HTMLDivElement>(null)

  // 提取分类列表
  const categories = useMemo(() => {
    const set = new Set<string>()
    stickers.forEach((s) => {
      if (s.category) set.add(s.category)
    })
    return Array.from(set)
  }, [stickers])

  // 最近使用的表情包 (按 lastUsedAt 降序, 最多 8 个)
  const recentStickers = useMemo(() => {
    return stickers
      .filter((s) => typeof s.lastUsedAt === 'number' && s.lastUsedAt > 0)
      .sort((a, b) => (b.lastUsedAt || 0) - (a.lastUsedAt || 0))
      .slice(0, 8)
  }, [stickers])

  // 根据搜索与分类过滤
  const filteredStickers = useMemo(() => {
    const q = search.trim().toLowerCase()
    return stickers.filter((s) => {
      if (activeCategory === 'recent') {
        if (!s.lastUsedAt) return false
      } else if (activeCategory !== 'all' && s.category !== activeCategory) {
        return false
      }
      if (!q) return true
      return (
        s.label.toLowerCase().includes(q) ||
        s.commandTemplate.toLowerCase().includes(q) ||
        s.category.toLowerCase().includes(q)
      )
    })
  }, [stickers, search, activeCategory])

  // 点击外部自动关闭
  useEffect(() => {
    if (!isOpen) return
    const handleClickOutside = (e: MouseEvent) => {
      const target = e.target as HTMLElement
      // 如果点击的是面板内部或表情包触发按钮, 不关闭
      if (panelRef.current && !panelRef.current.contains(target) && !target.closest('[data-sticker-trigger]')) {
        onClose()
      }
    }
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('mousedown', handleClickOutside)
    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('mousedown', handleClickOutside)
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [isOpen, onClose])

  if (!isOpen) return null

  return (
    <div
      ref={panelRef}
      className="absolute bottom-full right-0 z-30 mb-2.5 w-[380px] max-w-[calc(100vw-32px)] overflow-hidden rounded-2xl border border-line bg-panel shadow-2xl shadow-black/15 animate-in fade-in zoom-in-95 duration-150"
    >
      {/* 顶栏: 搜索框与新增按钮 */}
      <div className="flex items-center gap-2 border-b border-line/60 bg-canvas/60 p-2.5">
        <div className="flex flex-1 items-center gap-1.5 rounded-xl border border-line bg-panel px-2.5 py-1.5 focus-within:border-brand">
          <svg
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            className="text-ink-2 shrink-0"
          >
            <circle cx="11" cy="11" r="8" />
            <line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
          <input
            autoFocus
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={tr.stickerSearchPlaceholder}
            className="w-full bg-transparent text-[12px] text-ink outline-none placeholder:text-ink-2"
          />
          {search && (
            <button
              onClick={() => setSearch('')}
              className="text-ink-2 hover:text-ink text-[11px]"
            >
              ✕
            </button>
          )}
        </div>

        <button
          onClick={onOpenAddModal}
          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-brand/10 text-brand-deep hover:bg-brand/20 transition-colors"
          title={tr.stickerAdd}
        >
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5">
            <line x1="12" y1="5" x2="12" y2="19" />
            <line x1="5" y1="12" x2="19" y2="12" />
          </svg>
        </button>
      </div>

      {/* 分类切换 Tab */}
      <div className="flex items-center gap-1 overflow-x-auto border-b border-line/60 bg-panel px-2.5 py-1.5 no-scrollbar">
        <button
          onClick={() => setActiveCategory('all')}
          className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors ${
            activeCategory === 'all'
              ? 'bg-brand text-white shadow-xs'
              : 'text-ink-2 hover:bg-ink/5 hover:text-ink'
          }`}
        >
          {tr.stickerAll}
        </button>

        {recentStickers.length > 0 && (
          <button
            onClick={() => setActiveCategory('recent')}
            className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors ${
              activeCategory === 'recent'
                ? 'bg-brand text-white shadow-xs'
                : 'text-ink-2 hover:bg-ink/5 hover:text-ink'
            }`}
          >
            ⏱️ {tr.stickerRecent}
          </button>
        )}

        {categories.map((cat) => (
          <button
            key={cat}
            onClick={() => setActiveCategory(cat)}
            className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors ${
              activeCategory === cat
                ? 'bg-brand text-white shadow-xs'
                : 'text-ink-2 hover:bg-ink/5 hover:text-ink'
            }`}
          >
            {cat}
          </button>
        ))}
      </div>

      {/* 表情包网格内容 */}
      <div className="max-h-72 min-h-[160px] overflow-y-auto p-2.5">
        {filteredStickers.length === 0 ? (
          <div className="flex h-32 flex-col items-center justify-center text-[12px] text-ink-2">
            <span>{tr.noResults}</span>
          </div>
        ) : (
          <div className="grid grid-cols-2 gap-2">
            {filteredStickers.map((st) => (
              <div
                key={st.id}
                onMouseEnter={() => setHoveredSticker(st)}
                onMouseLeave={() => setHoveredSticker(null)}
                className="group relative flex items-center gap-2 rounded-xl border border-line/60 bg-canvas/60 p-2 text-left transition-all hover:border-brand hover:bg-panel hover:shadow-sm"
              >
                {/* 点击主体触发选择 */}
                <button
                  onClick={() => {
                    onSelectSticker(st)
                    onClose()
                  }}
                  className="flex flex-1 items-center gap-2 overflow-hidden text-left"
                >
                  <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-panel overflow-hidden shadow-xs group-hover:scale-105 transition-transform border border-line/40">
                    {st.image ? (
                      <img
                        src={st.image}
                        alt={st.label}
                        className="h-full w-full object-contain p-0.5 rounded-lg"
                      />
                    ) : (
                      <span className="text-xl">{st.icon || '⚡'}</span>
                    )}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1">
                      <span className="truncate text-[12px] font-medium text-ink">
                        {st.label}
                      </span>
                      {st.isDangerous && (
                        <span
                          className="shrink-0 text-[10px] text-danger"
                          title={tr.stickerDangerWarning}
                        >
                          ⚠️
                        </span>
                      )}
                    </div>
                    <div className="font-mono-term truncate text-[10px] text-ink-2">
                      {st.commandTemplate}
                    </div>
                  </div>
                </button>

                {/* 操作入口: hover 时展现编辑与删除 */}
                <div className="hidden group-hover:flex items-center gap-0.5 shrink-0">
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      onOpenEditModal(st)
                    }}
                    className="flex h-6 w-6 items-center justify-center rounded-md text-ink-2 hover:bg-ink/10 hover:text-ink text-[11px]"
                    title={tr.stickerEdit}
                  >
                    ✎
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      if (window.confirm(tr.stickerDeleteConfirm)) {
                        deleteSticker(st.id)
                      }
                    }}
                    className="flex h-6 w-6 items-center justify-center rounded-md text-ink-2 hover:bg-danger/10 hover:text-danger text-[11px]"
                    title={tr.stickerDelete}
                  >
                    ✕
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* 底部固定高度预览栏(高度固定以彻底防止移动时弹窗上下跳动闪烁) */}
      <div className="h-[64px] shrink-0 border-t border-line/60 bg-panel px-3 py-2 text-[11px] flex flex-col justify-center overflow-hidden">
        {hoveredSticker ? (
          <>
            <div className="flex items-center justify-between font-medium text-ink mb-1">
              <span className="truncate flex items-center gap-1.5">
                {hoveredSticker.image ? (
                  <img
                    src={hoveredSticker.image}
                    alt=""
                    className="h-4 w-4 object-contain rounded"
                  />
                ) : (
                  <span>{hoveredSticker.icon}</span>
                )}
                <span>{hoveredSticker.label}</span>
              </span>
              <span className="text-[10px] text-ink-2 shrink-0">{hoveredSticker.category}</span>
            </div>
            <div className="font-mono-term term-fs rounded-md bg-canvas px-2 py-1 text-ink-2 truncate border border-line/50 text-[11px]">
              {hoveredSticker.commandTemplate}
            </div>
          </>
        ) : (
          <div className="text-center text-[11px] text-ink-2 opacity-60">
            {tr.stickerHoverHint}
          </div>
        )}
      </div>
    </div>
  )
}

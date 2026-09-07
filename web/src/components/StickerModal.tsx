import { useState, useEffect, useMemo } from 'react'
import {
  useStickerStore,
  extractParamsFromTemplate,
  type Sticker,
} from '../stickers'
import { useSettings } from '../settings'
import { t } from '../i18n'

const COMMON_EMOJIS = [
  '💾', '🧠', '📊', '🔄', '⏹️', '▶️', '🧹', '🚀', '📦', '⏱️',
  '📥', '📤', '🌿', '📜', '🔍', '🛠️', '⚙️', '🐳', '🧯', '🌐',
  '🔌', '📡', '🌍', '🛡️', '⚡', '💻', '🔒', '🔑', '📝', '✨',
  '🎉', '💥', '🔥', '⚠️', '🚨', '📌', '🏷️', '📈', '🩺', '🧪',
]

interface StickerModalProps {
  sticker?: Sticker | null // 若传入则为编辑, 否则为新建
  initialTemplate?: string
  initialLabel?: string
  isOpen: boolean
  onClose: () => void
}

export function StickerModal({
  sticker,
  initialTemplate,
  initialLabel,
  isOpen,
  onClose,
}: StickerModalProps) {
  const language = useSettings((s) => s.language)
  const tr = t(language)
  const stickers = useStickerStore((s) => s.stickers)
  const addSticker = useStickerStore((s) => s.addSticker)
  const updateSticker = useStickerStore((s) => s.updateSticker)

  const existingCategories = useMemo(() => {
    const set = new Set<string>()
    stickers.forEach((s) => {
      if (s.category) set.add(s.category)
    })
    return Array.from(set)
  }, [stickers])

  const [image, setImage] = useState('')
  const [icon, setIcon] = useState('⚡')
  const [label, setLabel] = useState('')
  const [commandTemplate, setCommandTemplate] = useState('')
  const [category, setCategory] = useState('')
  const [newCategory, setNewCategory] = useState('')
  const [err, setErr] = useState('')

  useEffect(() => {
    if (!isOpen) return
    if (sticker) {
      setImage(sticker.image || '')
      setIcon(sticker.icon || '⚡')
      setLabel(sticker.label || '')
      setCommandTemplate(sticker.commandTemplate || '')
      setCategory(sticker.category || existingCategories[0] || '默认')
      setNewCategory('')
    } else {
      setImage('')
      setIcon('⚡')
      setLabel(initialLabel || '')
      setCommandTemplate(initialTemplate || '')
      setCategory(existingCategories[0] || '常用')
      setNewCategory('')
    }
    setErr('')
  }, [isOpen, sticker, initialTemplate, initialLabel, existingCategories])

  if (!isOpen) return null

  const detectedParams = extractParamsFromTemplate(commandTemplate)

  const handleImageFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file) return
    if (file.size > 2 * 1024 * 1024) {
      setErr(tr.stickerImageSizeError)
      return
    }
    setErr('')
    const reader = new FileReader()
    reader.onload = () => {
      setImage(String(reader.result))
    }
    reader.readAsDataURL(file)
  }

  const handleSave = () => {
    if (!label.trim()) {
      setErr(tr.stickerLabelPlaceholder)
      return
    }
    if (!commandTemplate.trim()) {
      setErr(tr.stickerCommandPlaceholder)
      return
    }
    const finalCategory = (newCategory.trim() || category.trim() || '常用').trim()

    if (sticker) {
      updateSticker(sticker.id, {
        image: image.trim() || undefined,
        icon: icon.trim() || '⚡',
        label: label.trim(),
        commandTemplate: commandTemplate.trim(),
        params: detectedParams,
        category: finalCategory,
      })
    } else {
      addSticker({
        image: image.trim() || undefined,
        icon: icon.trim() || '⚡',
        label: label.trim(),
        commandTemplate: commandTemplate.trim(),
        params: detectedParams,
        category: finalCategory,
      })
    }
    onClose()
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-xs p-4 animate-in fade-in duration-150"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose()
      }}
    >
      <div className="w-full max-w-lg rounded-2xl border border-line bg-panel p-6 shadow-2xl">
        {/* 头部 */}
        <div className="flex items-center justify-between pb-3 border-b border-line/60">
          <h2 className="text-base font-semibold text-ink">
            {sticker ? tr.stickerEdit : tr.stickerAdd}
          </h2>
          <button
            onClick={onClose}
            className="flex h-8 w-8 items-center justify-center rounded-lg text-ink-2 hover:bg-ink/5 hover:text-ink transition-colors"
          >
            ✕
          </button>
        </div>

        {/* 错误提示 */}
        {err && (
          <div className="mt-3 rounded-lg bg-danger/10 px-3 py-1.5 text-[12px] text-danger">
            {err}
          </div>
        )}

        <div className="mt-4 space-y-4 max-h-[70vh] overflow-y-auto pr-1">
          {/* 表情包图片上传 (优先于 Emoji) */}
          <div>
            <label className="text-[12px] font-medium text-ink-2 block mb-1.5">
              {tr.stickerImageUpload}
            </label>
            <div className="flex items-center gap-3">
              <div className="flex h-16 w-16 shrink-0 items-center justify-center rounded-xl border border-line bg-canvas p-1 shadow-inner overflow-hidden">
                {image ? (
                  <img src={image} alt="preview" className="h-full w-full object-contain rounded-lg" />
                ) : (
                  <span className="text-3xl">{icon || '🖼️'}</span>
                )}
              </div>
              <div className="space-y-1.5">
                <div className="flex items-center gap-2">
                  <label className="cursor-pointer rounded-xl border border-line bg-panel px-3 py-1.5 text-[12px] font-medium text-ink hover:bg-ink/5 transition-colors shadow-xs">
                    📁 {tr.stickerSelectImage}
                    <input
                      type="file"
                      accept="image/*"
                      onChange={handleImageFile}
                      className="hidden"
                    />
                  </label>
                  {image && (
                    <button
                      type="button"
                      onClick={() => setImage('')}
                      className="rounded-lg px-2.5 py-1.5 text-[11px] text-danger hover:bg-danger/10 transition-colors"
                    >
                      {tr.stickerClearImage}
                    </button>
                  )}
                </div>
                <div className="text-[11px] text-ink-2">{tr.stickerImageFormats}</div>
              </div>
            </div>

            {/* 如果未上传图片，则展示备用 Emoji 选择器 */}
            {!image && (
              <div className="mt-2.5">
                <div className="flex items-center gap-2 mb-1.5">
                  <span className="text-[11px] text-ink-2">{tr.stickerOrFallbackEmoji}</span>
                  <input
                    value={icon}
                    onChange={(e) => setIcon(e.target.value)}
                    maxLength={4}
                    className="w-16 rounded-lg border border-line bg-canvas px-2 py-1 text-center text-sm text-ink outline-none focus:border-brand"
                    placeholder="Emoji"
                  />
                </div>
                <div className="flex flex-wrap gap-1 rounded-xl border border-line/50 bg-canvas/40 p-1.5">
                  {COMMON_EMOJIS.slice(0, 16).map((em) => (
                    <button
                      key={em}
                      type="button"
                      onClick={() => setIcon(em)}
                      className={`flex h-7 w-7 items-center justify-center rounded-lg text-sm transition-transform hover:scale-115 hover:bg-ink/5 ${
                        icon === em ? 'bg-brand/20 ring-1 ring-brand' : ''
                      }`}
                    >
                      {em}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>

          {/* 名称 */}
          <div>
            <label className="text-[12px] font-medium text-ink-2 block mb-1.5">
              {tr.stickerLabel}
            </label>
            <input
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder={tr.stickerLabelPlaceholder}
              className="w-full rounded-xl border border-line bg-canvas px-3.5 py-2 text-sm text-ink outline-none focus:border-brand"
            />
          </div>

          {/* 命令模板 */}
          <div>
            <label className="text-[12px] font-medium text-ink-2 block mb-1.5">
              {tr.stickerCommand}
            </label>
            <input
              value={commandTemplate}
              onChange={(e) => setCommandTemplate(e.target.value)}
              placeholder={tr.stickerCommandPlaceholder}
              className="font-mono-term term-fs w-full rounded-xl border border-line bg-canvas px-3.5 py-2 text-ink outline-none focus:border-brand"
            />
            <p className="mt-1.5 text-[11px] text-ink-2 leading-relaxed">
              {tr.stickerParamHint}
            </p>

            {/* 实时识别出的参数预览 */}
            {detectedParams.length > 0 && (
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <span className="text-[11px] text-brand-deep font-medium">{tr.stickerDetectedParams}</span>
                {detectedParams.map((p) => (
                  <span
                    key={p.name}
                    className="font-mono-term rounded-md bg-brand-bg px-2 py-0.5 text-[11px] text-brand-deep border border-brand/20"
                  >
                    {'{' + p.name + '}'}
                  </span>
                ))}
              </div>
            )}
          </div>

          {/* 分类 */}
          <div>
            <label className="text-[12px] font-medium text-ink-2 block mb-1.5">
              {tr.stickerCategory}
            </label>
            <div className="grid grid-cols-2 gap-2">
              <select
                value={category}
                onChange={(e) => {
                  setCategory(e.target.value)
                  if (e.target.value !== '__new__') setNewCategory('')
                }}
                className="rounded-xl border border-line bg-canvas px-3 py-2 text-sm text-ink outline-none focus:border-brand"
              >
                {existingCategories.map((c) => (
                  <option key={c} value={c}>
                    {c}
                  </option>
                ))}
                <option value="__new__">{tr.stickerNewCategory}</option>
              </select>
              {category === '__new__' && (
                <input
                  value={newCategory}
                  onChange={(e) => setNewCategory(e.target.value)}
                  placeholder={tr.stickerCategoryPlaceholder}
                  className="rounded-xl border border-line bg-canvas px-3 py-2 text-sm text-ink outline-none focus:border-brand"
                />
              )}
            </div>
          </div>
        </div>

        {/* 底部操作按钮 */}
        <div className="mt-6 flex items-center justify-end gap-2.5 border-t border-line/60 pt-4">
          <button
            type="button"
            onClick={onClose}
            className="rounded-xl border border-line px-4 py-2 text-sm text-ink hover:bg-ink/5 transition-colors"
          >
            {tr.dangerCancel}
          </button>
          <button
            type="button"
            onClick={handleSave}
            className="rounded-xl bg-brand px-5 py-2 text-sm font-medium text-white shadow-sm hover:bg-[#06b057] transition-all"
          >
            {tr.submit}
          </button>
        </div>
      </div>
    </div>
  )
}

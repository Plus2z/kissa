import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { useSettings } from '../settings'
import { t } from '../i18n'

interface FuzzyMatch {
  cmd: string
  score: number
  indices: number[]
}

function fuzzyScore(query: string, target: string): { score: number; indices: number[] } | null {
  const q = query.trim().toLowerCase()
  if (!q) return { score: 0, indices: [] }

  const lower = target.toLowerCase()

  // 1. Substring fast-path with higher base score
  const subIdx = lower.indexOf(q)
  if (subIdx !== -1) {
    const indices = Array.from({ length: q.length }, (_, i) => subIdx + i)
    const prefixBonus = subIdx === 0 ? 40 : 0
    return { score: 100 + prefixBonus - target.length * 0.1, indices }
  }

  // 2. Subsequence fuzzy match
  const indices: number[] = []
  let qi = 0
  let consecutive = 0
  let score = 0
  for (let ti = 0; ti < lower.length && qi < q.length; ti++) {
    if (lower[ti] === q[qi]) {
      indices.push(ti)
      consecutive++
      score += 5 + consecutive * 4
      if (ti === 0 || /[\s/_-]/.test(lower[ti - 1]!)) {
        score += 6
      }
      qi++
    } else {
      consecutive = 0
    }
  }

  if (qi < q.length) return null
  return { score: score - target.length * 0.1, indices }
}

export function HistorySearchOverlay({
  history,
  initialQuery = '',
  onSelect,
  onClose,
}: {
  history: string[]
  initialQuery?: string
  onSelect: (cmd: string, execute: boolean) => void
  onClose: () => void
}) {
  const language = useSettings((s) => s.language)
  const tr = t(language)
  const [query, setQuery] = useState(initialQuery)
  const [sel, setSel] = useState(0)
  const inputRef = useRef<HTMLInputElement>(null)
  const listRef = useRef<HTMLDivElement>(null)

  const matches: FuzzyMatch[] = useMemo(() => {
    const reversed = [...history].reverse()
    const q = query.trim()
    if (!q) {
      return reversed.slice(0, 50).map((cmd) => ({ cmd, score: 0, indices: [] }))
    }
    const scored: FuzzyMatch[] = []
    reversed.forEach((cmd, recencyIdx) => {
      const m = fuzzyScore(q, cmd)
      if (m) {
        scored.push({
          cmd,
          score: m.score - recencyIdx * 0.05,
          indices: m.indices,
        })
      }
    })
    scored.sort((a, b) => b.score - a.score)
    return scored.slice(0, 50)
  }, [history, query])

  useEffect(() => {
    setSel(0)
  }, [query])

  useEffect(() => {
    requestAnimationFrame(() => inputRef.current?.focus())
  }, [])

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>('[data-sel="true"]')
    el?.scrollIntoView({ block: 'nearest' })
  }, [sel])

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault()
      onClose()
      return
    }
    if (e.key === 'ArrowUp' || (e.ctrlKey && e.key.toLowerCase() === 'p')) {
      e.preventDefault()
      if (matches.length > 0) {
        setSel((prev) => (prev - 1 + matches.length) % matches.length)
      }
      return
    }
    if (
      e.key === 'ArrowDown' ||
      (e.ctrlKey && (e.key.toLowerCase() === 'n' || e.key.toLowerCase() === 'r'))
    ) {
      e.preventDefault()
      if (matches.length > 0) {
        setSel((prev) => (prev + 1) % matches.length)
      }
      return
    }
    if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
      e.preventDefault()
      const chosen = matches[sel]
      if (chosen) {
        onSelect(chosen.cmd, e.ctrlKey || e.metaKey)
      } else {
        onClose()
      }
    }
  }

  return (
    <div className="absolute bottom-full left-0 z-20 mb-2 w-full overflow-hidden rounded-xl border border-line bg-panel shadow-xl shadow-black/15">
      <div className="flex items-center gap-2 border-b border-line/70 bg-bar/70 px-3 py-2">
        <span className="rounded bg-brand-bg px-1.5 py-0.5 text-[10px] font-semibold text-brand-deep">
          Ctrl+R
        </span>
        <span className="text-[11px] font-medium text-ink">{tr.historySearchTitle}</span>
        <input
          ref={inputRef}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder={tr.historySearchPlaceholder}
          spellCheck={false}
          autoComplete="off"
          className="font-mono-term term-fs min-w-0 flex-1 bg-transparent text-ink outline-none placeholder:text-ink-2"
        />
        <span className="hidden text-[10px] text-ink-2 sm:inline">{tr.historySearchHint}</span>
        <button
          onClick={onClose}
          className="rounded px-1.5 py-0.5 text-[11px] text-ink-2 hover:bg-ink/5 hover:text-ink"
          aria-label={tr.close}
        >
          ✕
        </button>
      </div>

      <div ref={listRef} className="max-h-56 overflow-y-auto py-1">
        {matches.length === 0 ? (
          <div className="px-3 py-4 text-center text-[12px] text-ink-2">{tr.historySearchEmpty}</div>
        ) : (
          matches.map((m, i) => {
            const hlSet = new Set(m.indices)
            return (
              <button
                key={`${i}-${m.cmd}`}
                type="button"
                data-sel={i === sel}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => onSelect(m.cmd, false)}
                className={
                  'font-mono-term flex w-full items-center gap-2 px-3 py-1.5 text-left text-[12px] transition-colors ' +
                  (i === sel ? 'bg-brand-bg text-brand-deep' : 'text-ink hover:bg-ink/5')
                }
              >
                <span className="shrink-0 opacity-60">❯</span>
                <span className="min-w-0 flex-1 truncate whitespace-pre">
                  {m.cmd.split('').map((ch, idx) =>
                    hlSet.has(idx) ? (
                      <mark
                        key={idx}
                        className="rounded-xs bg-brand/25 px-0.2 font-semibold text-brand-deep"
                      >
                        {ch}
                      </mark>
                    ) : (
                      <span key={idx}>{ch}</span>
                    ),
                  )}
                </span>
              </button>
            )
          })
        )}
      </div>
    </div>
  )
}

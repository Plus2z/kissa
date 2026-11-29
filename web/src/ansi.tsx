import { memo, type ReactNode } from 'react'

interface StyleState {
  fg?: string
  bg?: string
  bold?: boolean
  dim?: boolean
  italic?: boolean
  underline?: boolean
  inverse?: boolean
}

function get256Color(n: number): string {
  if (n < 16) {
    return `var(--term-color-${n})`
  }
  if (n >= 16 && n < 232) {
    // 6x6x6 color cube
    const idx = n - 16
    const b = idx % 6
    const g = Math.floor(idx / 6) % 6
    const r = Math.floor(idx / 36)
    const val = (c: number) => (c === 0 ? 0 : 55 + c * 40)
    return `rgb(${val(r)}, ${val(g)}, ${val(b)})`
  }
  if (n >= 232 && n <= 255) {
    // grayscale
    const gray = (n - 232) * 10 + 8
    return `rgb(${gray}, ${gray}, ${gray})`
  }
  return 'inherit'
}

/**
 * 剥离文本中的所有 ANSI 转义序列(OSC/DCS/字符集/CSI)与控制字符(保留换行与制表符)
 */
export function stripAllAnsi(text: string): string {
  return text
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?/g, '')
    .replace(/\x1b[PX^_][\s\S]*?\x1b\\/g, '')
    .replace(/\x1b[()][AB012]/g, '')
    .replace(/\x1b\[[\x30-\x3f]*[\x20-\x2f]*[\x40-\x7e]/g, '')
    .replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g, '')
}

/**
 * 清理非 SGR 的 ANSI 控制序列(保留 \x1b[...m 颜色/样式码),防止光标移动/清屏码漏进气泡
 */
function cleanNonSgrAnsi(text: string): string {
  return text
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?/g, '')
    .replace(/\x1b[PX^_][\s\S]*?\x1b\\/g, '')
    .replace(/\x1b[()][AB012]/g, '')
    .replace(/\x1b\[[\x30-\x3f]*[\x20-\x2f]*[\x40-\x6c\x6e-\x7e]/g, '')
    .replace(/[\x00-\x08\x0b\x0c\x0e-\x1a\x1c-\x1f\x7f]/g, '')
}

function parseSgrParams(paramsStr: string): number[] {
  if (paramsStr.length === 0) return [0]
  const params: number[] = []
  for (const seg of paramsStr.split(';')) {
    if (!seg.includes(':')) {
      params.push(Number(seg) || 0)
      continue
    }
    const sub = seg.split(':').map((p) => Number(p) || 0)
    const head = sub[0] ?? 0
    if ((head === 38 || head === 48) && sub[1] === 2) {
      if (sub.length >= 6) {
        params.push(head, 2, sub[3]!, sub[4]!, sub[5]!)
      } else if (sub.length >= 5) {
        params.push(head, 2, sub[2]!, sub[3]!, sub[4]!)
      }
    } else if ((head === 38 || head === 48) && sub[1] === 5 && sub.length >= 3) {
      params.push(head, 5, sub[2]!)
    } else if (head === 4) {
      params.push((sub[1] ?? 1) === 0 ? 24 : 4)
    } else {
      params.push(head)
    }
  }
  return params
}

/**
 * 将包含 ANSI SGR 转义码的字符串解析为带样式的 React 节点
 */
export function parseAnsiToReact(text: string): ReactNode[] {
  const cleaned = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(text) ? cleanNonSgrAnsi(text) : text
  if (!cleaned.includes('\x1b')) {
    return [cleaned]
  }

  const nodes: ReactNode[] = []
  const ansiRe = /\x1b\[([0-9;:]*)m/g
  let lastIndex = 0
  let currentStyle: StyleState = {}

  let match: RegExpExecArray | null
  let keyIndex = 0

  while ((match = ansiRe.exec(cleaned)) !== null) {
    const rawChunk = cleaned.slice(lastIndex, match.index)
    if (rawChunk.length > 0) {
      nodes.push(renderStyledSpan(rawChunk, currentStyle, keyIndex++))
    }
    lastIndex = ansiRe.lastIndex

    // 解析 SGR 参数(兼容分号与冒号子参数)
    const params = parseSgrParams(match[1] ?? '')

    let i = 0
    while (i < params.length) {
      const code = params[i]!
      if (code === 0) {
        currentStyle = {}
      } else if (code === 1) {
        currentStyle = { ...currentStyle, bold: true }
      } else if (code === 2) {
        currentStyle = { ...currentStyle, dim: true }
      } else if (code === 3) {
        currentStyle = { ...currentStyle, italic: true }
      } else if (code === 4) {
        currentStyle = { ...currentStyle, underline: true }
      } else if (code === 7) {
        currentStyle = { ...currentStyle, inverse: true }
      } else if (code === 22) {
        currentStyle = { ...currentStyle, bold: false, dim: false }
      } else if (code === 23) {
        currentStyle = { ...currentStyle, italic: false }
      } else if (code === 24) {
        currentStyle = { ...currentStyle, underline: false }
      } else if (code === 27) {
        currentStyle = { ...currentStyle, inverse: false }
      } else if (code >= 30 && code <= 37) {
        currentStyle = { ...currentStyle, fg: `var(--term-color-${code - 30})` }
      } else if (code === 38) {
        // 扩展前景色 (38;5;n 或 38;2;r;g;b)
        if (params[i + 1] === 5 && params[i + 2] !== undefined) {
          currentStyle = { ...currentStyle, fg: get256Color(params[i + 2]!) }
          i += 2
        } else if (
          params[i + 1] === 2 &&
          params[i + 2] !== undefined &&
          params[i + 3] !== undefined &&
          params[i + 4] !== undefined
        ) {
          currentStyle = {
            ...currentStyle,
            fg: `rgb(${params[i + 2]}, ${params[i + 3]}, ${params[i + 4]})`,
          }
          i += 4
        }
      } else if (code === 39) {
        currentStyle = { ...currentStyle, fg: undefined }
      } else if (code >= 40 && code <= 47) {
        currentStyle = { ...currentStyle, bg: `var(--term-color-${code - 40})` }
      } else if (code === 48) {
        // 扩展背景色
        if (params[i + 1] === 5 && params[i + 2] !== undefined) {
          currentStyle = { ...currentStyle, bg: get256Color(params[i + 2]!) }
          i += 2
        } else if (
          params[i + 1] === 2 &&
          params[i + 2] !== undefined &&
          params[i + 3] !== undefined &&
          params[i + 4] !== undefined
        ) {
          currentStyle = {
            ...currentStyle,
            bg: `rgb(${params[i + 2]}, ${params[i + 3]}, ${params[i + 4]})`,
          }
          i += 4
        }
      } else if (code === 49) {
        currentStyle = { ...currentStyle, bg: undefined }
      } else if (code >= 90 && code <= 97) {
        currentStyle = { ...currentStyle, fg: `var(--term-color-${code - 90 + 8})` }
      } else if (code >= 100 && code <= 107) {
        currentStyle = { ...currentStyle, bg: `var(--term-color-${code - 100 + 8})` }
      }
      i++
    }
  }

  const rest = cleaned.slice(lastIndex)
  if (rest.length > 0) {
    nodes.push(renderStyledSpan(rest, currentStyle, keyIndex++))
  }

  return nodes
}

function renderStyledSpan(text: string, style: StyleState, key: number): ReactNode {
  const hasStyle =
    style.fg ||
    style.bg ||
    style.bold ||
    style.dim ||
    style.italic ||
    style.underline ||
    style.inverse

  if (!hasStyle) {
    return text
  }

  const inlineStyle: React.CSSProperties = {}
  if (style.fg) inlineStyle.color = style.fg
  if (style.bg) inlineStyle.backgroundColor = style.bg
  if (style.bold) inlineStyle.fontWeight = 'bold'
  if (style.dim) inlineStyle.opacity = 0.6
  if (style.italic) inlineStyle.fontStyle = 'italic'
  if (style.underline) inlineStyle.textDecoration = 'underline'
  if (style.inverse) {
    const tmp = inlineStyle.color
    inlineStyle.color = inlineStyle.backgroundColor || 'var(--color-canvas)'
    inlineStyle.backgroundColor = tmp || 'var(--color-ink)'
  }

  return (
    <span key={key} style={inlineStyle}>
      {text}
    </span>
  )
}

export const AnsiText = memo(function AnsiText({ text }: { text: string }) {
  return <>{parseAnsiToReact(text)}</>
})

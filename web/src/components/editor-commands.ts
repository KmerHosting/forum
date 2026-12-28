// What the editor's buttons do to a text and its selection. Pure functions, so they are easy to test.
export type EditorState = { text: string; start: number; end: number }

const replace = (state: EditorState, start: number, end: number, insert: string) => state.text.slice(0, start) + insert + state.text.slice(end)

/** Puts marks around the selection, or takes them away when they are already there. */
export function wrap(state: EditorState, mark: string, placeholder: string): EditorState {
  const { text, start, end } = state
  const size = mark.length
  const selected = text.slice(start, end)
  // "*" inside "**bold**" is not italic.
  const outside = text.slice(start - size, start) === mark && text.slice(end, end + size) === mark && (mark !== '*' || (text[start - 2] !== '*' && text[end + 1] !== '*'))
  if (outside) return { text: replace(state, start - size, end + size, selected), start: start - size, end: end - size }
  if (selected.length > size * 2 && selected.startsWith(mark) && selected.endsWith(mark) && (mark !== '*' || !selected.startsWith('**'))) {
    const inner = selected.slice(size, -size)
    return { text: replace(state, start, end, inner), start, end: start + inner.length }
  }
  // Spaces at the ends stay outside: "** bold**" is not bold.
  const lead = selected.length - selected.trimStart().length
  const body = selected.trim() || placeholder
  const tail = selected.trim() ? selected.length - selected.trimEnd().length : 0
  const from = start + (selected.trim() ? lead : 0)
  const inserted = selected.slice(0, selected.trim() ? lead : 0) + mark + body + mark + selected.slice(selected.length - tail)
  return { text: replace(state, start, end, inserted), start: from + size, end: from + size + body.length }
}

function lineRange({ text, start, end }: EditorState) {
  const from = text.lastIndexOf('\n', start - 1) + 1
  // A selection that ends at the start of a line does not include that line.
  const last = end > start && text[end - 1] === '\n' ? end - 1 : end
  const to = text.indexOf('\n', last)
  return { from, to: to === -1 ? text.length : to }
}

const PREFIXES = { list: /^[-*] /, ordered: /^\d+\. /, quote: /^> ?/ }

/** Starts every selected line with "- ", "1. " or "> ", or takes it away from all of them. */
export function prefixLines(state: EditorState, kind: keyof typeof PREFIXES): EditorState {
  const { from, to } = lineRange(state)
  const lines = state.text.slice(from, to).split('\n')
  const pattern = PREFIXES[kind]
  const all = lines.every((line) => pattern.test(line) || (!line && lines.length > 1))
  let number = 0
  const next = lines.map((line) => {
    if (all) return line.replace(pattern, '')
    if (!line && lines.length > 1 && kind !== 'quote') return line
    // A list becomes the other kind of list, not a list in a list.
    const bare = kind === 'quote' ? line : line.replace(PREFIXES.list, '').replace(PREFIXES.ordered, '')
    number += 1
    return (kind === 'list' ? '- ' : kind === 'ordered' ? `${number}. ` : '> ') + bare
  })
  const joined = next.join('\n')
  const text = replace(state, from, to, joined)
  if (state.start === state.end) {
    const caret = Math.max(from, state.start + joined.length - (to - from))
    return { text, start: caret, end: caret }
  }
  return { text, start: from, end: from + joined.length }
}

/** `[text](address)`, with the part left to type selected. */
export function link(state: EditorState, placeholder: string): EditorState {
  const selected = state.text.slice(state.start, state.end)
  if (/^https?:\/\/\S+$/.test(selected)) {
    return { text: replace(state, state.start, state.end, `[${placeholder}](${selected})`), start: state.start + 1, end: state.start + 1 + placeholder.length }
  }
  const label = selected || placeholder
  const address = 'https://'
  const at = state.start + label.length + 3
  return { text: replace(state, state.start, state.end, `[${label}](${address})`), start: at, end: at + address.length }
}

/** Puts a block on its own lines, with an empty line before and after it. */
export function insertBlock(state: EditorState, block: string, selectFrom?: number, selectTo?: number): EditorState {
  const before = state.text.slice(0, state.start)
  const after = state.text.slice(state.end)
  const lead = !before || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n'
  const tail = !after ? '\n' : after.startsWith('\n\n') ? '' : after.startsWith('\n') ? '\n' : '\n\n'
  const at = before.length + lead.length
  const end = at + block.length
  return { text: before + lead + block + tail + after, start: selectFrom === undefined ? end : at + selectFrom, end: selectTo === undefined ? end : at + selectTo }
}

/** A fenced block. The fence is longer than any run of backticks in the code. */
export function codeBlock(state: EditorState, language: string): EditorState {
  const code = state.text.slice(state.start, state.end).replace(/^\n+|\n+$/g, '')
  const longest = Math.max(2, ...Array.from(code.matchAll(/`+/g), (run) => run[0].length))
  const fence = '`'.repeat(longest + 1)
  const open = `${fence}${language}\n`
  return insertBlock(state, `${open}${code}\n${fence}`, open.length, open.length + code.length)
}

export type QuoteSource = { author: string; position: number }

/** The quoted text of a post, then an empty line to answer under it. The server turns the header
 *  `[quote=name:position]` into a link to the post. */
export function quote(state: EditorState, text: string, from?: QuoteSource): EditorState {
  const header = from ? `> [quote=${from.author}:${from.position}]\n` : ''
  const quoted = header + text.trim().split('\n').map((line) => (line ? `> ${line}` : '>')).join('\n')
  const before = state.text.slice(0, state.end).replace(/\n+$/, '')
  const head = `${before ? `${before}\n\n` : ''}${quoted}\n\n`
  return { text: head + state.text.slice(state.end).replace(/^\n+/, ''), start: head.length, end: head.length }
}

/** Enter inside a list or a quote starts the next line the same way; on an empty one it ends it.
 *  Null: nothing special, the browser adds the line. */
export function newLine(state: EditorState): EditorState | null {
  if (state.start !== state.end) return null
  const from = state.text.lastIndexOf('\n', state.start - 1) + 1
  const line = state.text.slice(from, state.start)
  const match = /^(\s*)([-*] |(\d+)\. |> )(.*)$/.exec(line)
  if (!match) return null
  const [, indent, mark, number, content] = match
  if (!content.trim()) return { text: replace(state, from, state.start, ''), start: from, end: from }
  const next = `\n${indent}${number ? `${Number(number) + 1}. ` : mark}`
  const at = state.start + next.length
  return { text: replace(state, state.start, state.end, next), start: at, end: at }
}

/** The name being typed after an "@" at the caret, and where it starts. */
export function mentionAt(text: string, caret: number): { query: string; from: number } | null {
  const match = /(?:^|[\s(>])@([A-Za-z0-9][A-Za-z0-9_-]{0,29})$/.exec(text.slice(Math.max(0, caret - 40), caret))
  return match ? { query: match[1], from: caret - match[1].length - 1 } : null
}

/** The part that differs between two texts, so that the browser's own undo only covers it. */
export function changedRange(before: string, after: string) {
  let start = 0
  const shortest = Math.min(before.length, after.length)
  while (start < shortest && before[start] === after[start]) start += 1
  let end = 0
  while (end < shortest - start && before[before.length - 1 - end] === after[after.length - 1 - end]) end += 1
  return { start, end: before.length - end, insert: after.slice(start, after.length - end) }
}

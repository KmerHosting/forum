// The difference between two versions of a text: by lines, then by words inside a changed line.
export type Piece = { kind: 'same' | 'added' | 'removed'; text: string }
export type DiffLine = { kind: 'same' | 'added' | 'removed'; pieces: Piece[] }

/** Above this many comparisons the changed part is shown as removed then added, whole. */
const LIMIT = 1_000_000

/** Longest common subsequence of two lists, as runs of the same, removed and added items. */
function compare(before: string[], after: string[]): Array<{ kind: Piece['kind']; item: string }> {
  let head = 0
  while (head < before.length && head < after.length && before[head] === after[head]) head += 1
  let tail = 0
  while (tail < before.length - head && tail < after.length - head && before[before.length - 1 - tail] === after[after.length - 1 - tail]) tail += 1
  const old = before.slice(head, before.length - tail)
  const fresh = after.slice(head, after.length - tail)
  const out: Array<{ kind: Piece['kind']; item: string }> = before.slice(0, head).map((item) => ({ kind: 'same', item }))
  if (old.length * fresh.length > LIMIT) {
    out.push(...old.map((item) => ({ kind: 'removed' as const, item })), ...fresh.map((item) => ({ kind: 'added' as const, item })))
  } else {
    const width = fresh.length + 1
    const lengths = new Uint32Array((old.length + 1) * width)
    for (let i = old.length - 1; i >= 0; i -= 1) {
      for (let j = fresh.length - 1; j >= 0; j -= 1) {
        lengths[i * width + j] = old[i] === fresh[j] ? lengths[(i + 1) * width + j + 1] + 1 : Math.max(lengths[(i + 1) * width + j], lengths[i * width + j + 1])
      }
    }
    let i = 0
    let j = 0
    while (i < old.length || j < fresh.length) {
      if (i < old.length && j < fresh.length && old[i] === fresh[j]) {
        out.push({ kind: 'same', item: old[i] })
        i += 1
        j += 1
      } else if (i < old.length && (j === fresh.length || lengths[(i + 1) * width + j] >= lengths[i * width + j + 1])) {
        out.push({ kind: 'removed', item: old[i] })
        i += 1
      } else {
        out.push({ kind: 'added', item: fresh[j] })
        j += 1
      }
    }
  }
  out.push(...before.slice(before.length - tail).map((item) => ({ kind: 'same' as const, item })))
  return out
}

function join(items: Array<{ kind: Piece['kind']; item: string }>): Piece[] {
  const out: Piece[] = []
  for (const { kind, item } of items) {
    const last = out.at(-1)
    if (last?.kind === kind) last.text += item
    else out.push({ kind, text: item })
  }
  return out
}

const words = (text: string) => text.match(/\s+|[^\s]+/g) ?? []

export function diffLines(before: string, after: string): DiffLine[] {
  const lines = compare(before.split('\n'), after.split('\n'))
  const out: DiffLine[] = []
  for (let index = 0; index < lines.length;) {
    if (lines[index].kind === 'same') {
      out.push({ kind: 'same', pieces: [{ kind: 'same', text: lines[index].item }] })
      index += 1
      continue
    }
    const removed: string[] = []
    const added: string[] = []
    while (index < lines.length && lines[index].kind !== 'same') {
      (lines[index].kind === 'removed' ? removed : added).push(lines[index].item)
      index += 1
    }
    const left: DiffLine[] = []
    const right: DiffLine[] = []
    for (let pair = 0; pair < Math.max(removed.length, added.length); pair += 1) {
      const pieces = pair < removed.length && pair < added.length ? join(compare(words(removed[pair]), words(added[pair]))) : null
      // Two lines with nothing in common read better whole.
      const close = pieces?.some((piece) => piece.kind === 'same' && piece.text.trim())
      if (pair < removed.length) left.push({ kind: 'removed', pieces: close ? pieces!.filter((piece) => piece.kind !== 'added') : [{ kind: 'removed', text: removed[pair] }] })
      if (pair < added.length) right.push({ kind: 'added', pieces: close ? pieces!.filter((piece) => piece.kind !== 'removed') : [{ kind: 'added', text: added[pair] }] })
    }
    out.push(...left, ...right)
  }
  return out
}

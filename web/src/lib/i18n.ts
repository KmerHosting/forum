// Interface texts. web/messages/<locale>/<area>.json are merged by the build into
// dist/_messages/<locale>.json; the browser loads the file of the page's language before the
// islands start, the shell renderer sets the table itself. Keys are "area.name"; {placeholders}
// are replaced by values. No text depends on a number's plural form: write "Replies: {count}".
let table: Record<string, string> = {}

export function setMessages(next: Record<string, string>) {
  table = next
}

export function t(key: string, values?: Record<string, string | number>): string {
  let text = table[key] ?? key
  if (values) for (const [name, value] of Object.entries(values)) text = text.replaceAll(`{${name}}`, String(value))
  return text
}

/** The text of a key that may not exist (a category added by an administrator). */
export function tOr(key: string, fallback: string): string {
  return table[key] ?? fallback
}

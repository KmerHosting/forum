// Rules of the interface that no compiler checks (docs/CONTRACTS.md, section 8): run by
// `bun run audit`, which fails with the place of each problem.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import ts from 'typescript'
import { sources } from './files'
import { loadMessages } from './messages'

export type Problem = { file: string; line: number; text: string }

const EMOJI = /[\p{Extended_Pictographic}\u{1f1e6}-\u{1f1ff}]/u
const HEX = /#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})\b/i
const COLOUR_FUNCTION = /\b(?:rgba?|hsla?|oklch|oklab|lab|lch)\(/i
const PHYSICAL = /(?:^|[\s;{])(?:(?:margin|padding|border)-(?:left|right|top|bottom)|(?:min-|max-)?(?:width|height)|left|right|top|bottom|float)\s*:|text-align:\s*(?:left|right)\b/
const NATIVE_DIALOG = /(?<![\w.$])(?:window\.)?(?:alert|confirm|prompt)\s*\(/

/** Symbols that Unicode counts as pictures but that are ordinary text. */
const withoutMarks = (text: string) => text.replace(/[©®™]/g, '')

/** The same text with its comments blanked, so that line numbers stay right. */
export function withoutComments(text: string): string {
  return text.replace(/\/\*[\s\S]*?\*\/|(?<![:"'`\\])\/\/[^\n]*/g, (comment) => comment.replace(/[^\n]/g, ' '))
}

const lineOf = (text: string, index: number) => text.slice(0, index).split('\n').length

function each(file: string, text: string, check: (line: string) => string | null | false): Problem[] {
  return text.split('\n').flatMap((line, index) => {
    const problem = check(line)
    return problem ? [{ file, line: index + 1, text: `${problem}: ${line.trim().slice(0, 100)}` }] : []
  })
}

export function auditText(file: string, text: string): Problem[] {
  return each(file, withoutMarks(text), (line) => (EMOJI.test(line) && 'emoji') || (/\bindependent/i.test(line) && 'the word "independent"') || (/IBM\s*Plex/i.test(line) && 'IBM Plex'))
}

/** `shared`: a file kept the same as the dashboard's, with its shadows and one measured position. */
export function auditStyles(file: string, source: string, { brand = false, shared = false } = {}): Problem[] {
  const text = withoutComments(source)
  return [
    ...auditText(file, text),
    ...each(file, text, (line) => {
      if (brand) return null
      const colours = shared ? line.replace(/rgb\(0 0 0 \/ [\d.]+%?\)/g, '') : line.replace(/#\{[^}]*\}/g, '')
      return (HEX.test(colours) || COLOUR_FUNCTION.test(colours)) && 'raw colour outside _brand.scss'
    }),
    ...(shared ? [] : each(file, text, (line) => PHYSICAL.test(line) && 'physical property, use the logical one')),
  ]
}

/** Attributes that people read or hear. */
const SPOKEN = new Set(['aria-label', 'aria-description', 'aria-roledescription', 'title', 'placeholder', 'alt', 'label', 'labelText', 'helperText', 'invalidText', 'iconDescription', 'description', 'subtitle', 'modalHeading', 'primaryButtonText', 'secondaryButtonText', 'closeButtonLabel', 'text'])
/** Names, the same in every language. */
const NAMES = /^(?:KmerHosting|RSS|Markdown|Ctrl|Cmd|IBM)$/

const isWords = (text: string) => /\p{L}{2,}/u.test(text) && !NAMES.test(text.trim())

/** Texts of an expression that would be shown as they are: not the arguments of a call, not what a
 *  condition compares. */
function shownTexts(node: ts.Node): ts.Node[] {
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return isWords(node.text) ? [node] : []
  if (ts.isTemplateExpression(node)) return [node.head, ...node.templateSpans.map((span) => span.literal)].some((part) => isWords(part.text)) ? [node] : []
  if (ts.isParenthesizedExpression(node)) return shownTexts(node.expression)
  if (ts.isConditionalExpression(node)) return [...shownTexts(node.whenTrue), ...shownTexts(node.whenFalse)]
  if (ts.isBinaryExpression(node)) {
    const kind = node.operatorToken.kind
    if (kind === ts.SyntaxKind.QuestionQuestionToken || kind === ts.SyntaxKind.BarBarToken || kind === ts.SyntaxKind.PlusToken) return [...shownTexts(node.left), ...shownTexts(node.right)]
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken) return shownTexts(node.right)
  }
  return []
}

export function auditComponent(file: string, source: string): Problem[] {
  const tree = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
  const problems: Problem[] = []
  const add = (node: ts.Node, problem: string) => problems.push({ file, line: tree.getLineAndCharacterOfPosition(node.getStart(tree)).line + 1, text: `${problem}: ${node.getText(tree).trim().slice(0, 100)}` })
  const visit = (node: ts.Node) => {
    if (ts.isJsxText(node) && isWords(node.text)) add(node, 'text not translated')
    if (ts.isJsxExpression(node) && node.expression && !ts.isJsxAttribute(node.parent)) for (const text of shownTexts(node.expression)) add(text, 'text not translated')
    if (ts.isJsxAttribute(node) && SPOKEN.has(node.name.getText(tree)) && node.initializer) {
      const value = ts.isJsxExpression(node.initializer) ? node.initializer.expression : node.initializer
      if (value) for (const text of shownTexts(value)) add(text, 'text not translated')
    }
    ts.forEachChild(node, visit)
  }
  visit(tree)
  const text = withoutComments(source)
  return [
    ...problems,
    ...auditText(file, text),
    ...each(file, text, (line) => (NATIVE_DIALOG.test(line) && 'browser dialog, use confirmDialog or notify') || (/['"`]#(?:[0-9a-f]{6}|[0-9a-f]{3})['"`;]/i.test(line) && 'raw colour outside _brand.scss')),
  ]
}

/** Keys of `t('…')`, `tOr('…')` and the fixed start of `t(\`…${}\`)`. */
export function keysOfScript(source: string): Array<{ key: string; prefix: boolean; optional: boolean; line: number }> {
  const text = withoutComments(source)
  const out: Array<{ key: string; prefix: boolean; optional: boolean; line: number }> = []
  for (const call of text.matchAll(/(?<![\w.$])(?:t|tr)(Or)?\(\s*/g)) {
    const rest = text.slice(call.index + call[0].length)
    const line = lineOf(text, call.index)
    const optional = Boolean(call[1])
    const template = /^`([^`$]*)(\$\{)?/.exec(rest)
    if (template) {
      out.push({ key: template[1], prefix: Boolean(template[2]), optional, line })
      continue
    }
    // Every key the first argument may be: t(a ? 'x.y' : 'x.z').
    let depth = 0
    let end = 0
    while (end < rest.length && !(depth === 0 && /[,)]/.test(rest[end]))) {
      if ('([{'.includes(rest[end])) depth += 1
      if (')]}'.includes(rest[end])) depth -= 1
      end += 1
    }
    for (const literal of rest.slice(0, end).matchAll(/(['"])([a-z][\w-]*(?:\.[\w-]+)+)\1/g)) out.push({ key: literal[2], prefix: false, optional, line })
  }
  return out
}

/** Text keys written in Rust: a whole string that starts with the name of an area. */
export function keysOfServer(source: string, areas: Set<string>): Array<{ key: string; line: number }> {
  const text = withoutComments(source)
  const keys = Array.from(text.matchAll(/"([a-z]+)((?:\.[a-z0-9_-]+)+)"/g)).filter((match) => areas.has(match[1])).map((match) => ({ key: match[1] + match[2], line: lineOf(text, match.index) }))
  const codes = Array.from(text.matchAll(/ApiError::(?:(?:bad_request|forbidden)\(\s*|new\([^,()]+,\s*)"(\w+)"/g)).map((match) => ({ key: `error.${match[1]}`, line: lineOf(text, match.index) }))
  return [...keys, ...codes]
}

/** The tests of a Rust file come last and may use any text. */
const withoutTests = (source: string) => source.split(/\n#\[cfg\(test\)\]/)[0]

function run() {
  const root = resolve(import.meta.dir, '..')
  const server = join(root, '..', 'server', 'src')
  const name = (file: string) => relative(join(root, '..'), file)
  const read = (file: string) => readFileSync(file, 'utf8')
  const problems: Problem[] = []
  const messages = loadMessages(root, 'en')
  const areas = new Set(Object.keys(messages).map((key) => key.split('.')[0]))

  for (const locale of readdirSync(join(root, 'messages'))) {
    for (const file of sources(join(root, 'messages', locale), ['.json'])) problems.push(...auditText(name(file), read(file)))
  }
  for (const file of sources(join(root, 'src'), ['.scss', '.css'])) {
    problems.push(...auditStyles(name(file), read(file), { brand: file.endsWith('_brand.scss'), shared: /\/(?:smooth-ui|no-click-focus)\.scss$/.test(file) }))
  }
  const used = new Set<string>()
  const prefixes = new Set<string>()
  for (const file of sources(join(root, 'src'), ['.ts', '.tsx'])) {
    const source = read(file)
    // The shared list of languages holds their flags as characters; the interface shows pictures.
    if (!file.endsWith('/lib/locales.ts')) problems.push(...auditComponent(name(file), source))
    for (const { key, prefix, optional, line } of keysOfScript(source)) {
      if (prefix) prefixes.add(key)
      else used.add(key)
      const known = prefix ? Object.keys(messages).some((other) => other.startsWith(key)) : key in messages
      if (!known && !optional) problems.push({ file: name(file), line, text: `unknown text: ${key}${prefix ? '…' : ''}` })
    }
  }
  if (existsSync(server)) {
    for (const file of sources(server, ['.rs'])) {
      if (/_tests?\.rs$/.test(file)) continue
      const source = withoutTests(read(file))
      if (/content\/views\.rs$/.test(file)) problems.push(...auditText(name(file), withoutComments(source)))
      for (const { key, line } of keysOfServer(source, areas)) {
        used.add(key)
        if (!(key in messages)) problems.push({ file: name(file), line, text: `unknown text: ${key}` })
      }
    }
  }
  // Texts of this part that nothing shows any more.
  for (const key of Object.keys(messages)) {
    if (/^(?:ui|shell)\./.test(key) && !used.has(key) && ![...prefixes].some((prefix) => key.startsWith(prefix))) problems.push({ file: 'web/messages/en', line: 0, text: `unused text: ${key}` })
  }
  for (const problem of problems) console.error(`${problem.file}:${problem.line} ${problem.text}`)
  console.log(problems.length ? `audit: ${problems.length} problems` : `audit: no problem (${Object.keys(messages).length} texts)`)
  if (problems.length) process.exit(1)
}

if (import.meta.main) run()

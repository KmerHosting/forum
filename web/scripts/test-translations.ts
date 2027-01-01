// Checks web/messages/<locale>/<area>.json against the English texts: same files, same keys, same
// {placeholders}, nothing empty, nothing left in English. `--allow-missing` only counts what is not
// written yet and still fails on a wrong text.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { SUPPORTED_LOCALES } from '../src/lib/locales'

type Texts = Record<string, string>
export type Finding = { kind: 'missing' | 'extra' | 'empty' | 'placeholders' | 'english'; key: string; detail: string }

/** Names and technical words that stay the same in every language. */
const SAME = [
  'KmerHosting', 'Community', 'Markdown', 'RSS', 'VPS', 'VPS Hosting', 'Free VPS', 'KVM VPS', 'Shared Hosting', 'Reseller Hosting', 'Database Hosting', 'Email Hosting', 'SSH', 'DNS', 'SSL', 'root', 'snapshot',
  'API', 'REST API', 'SDK', 'CLI', 'MCP', 'MCP server', 'PostgreSQL', 'MariaDB', 'MongoDB', 'Redis', 'SQLite', 'cPanel', 'DirectAdmin', 'WordPress', 'Turnstile', 'Google', 'GitHub', 'Admin', 'Spam',
]
/** Short words that are spelled as in English in some languages. The languages are named, so that a
 *  forgotten text is still found in the others. */
const SAME_IN: Record<string, string[]> = {
  fr: ['Interactions', 'Affiliation', 'Questions', 'Question', 'Discussion', 'Discussions', 'Image', 'Citation', 'Notifications', 'Badges', 'Badge', 'Solutions', 'Solution', 'Type', 'Actions', 'Action', 'Pages', 'Page {page}', 'Documentation', 'Code', 'Message', 'Date', 'Description', 'Votes', 'Images', 'Sanction', 'Sanctions', 'Suspension', 'code', '{title}, page {page}'],
  es: ['Error', 'General', 'No', 'Idea', 'Ideas', 'Tutorial'],
  pt: ['Item', 'Status', 'Editor', 'Tags', 'Links', 'Tutorial'],
  de: ['Tags', 'Status', 'Text', 'Badges', 'Dashboard', 'Code', 'Links', 'Link', 'Name', 'Sprache', 'Administrator', 'Moderator', 'Website', 'System', 'Feedback', 'Reputation'],
  it: ['Tag', 'Badge', 'Link', 'Password', 'Home', 'Email', 'Dashboard', 'No', 'Post', 'Tutorial', 'Idea', 'Ban'],
  nl: ['Tags', 'Status', 'Type', 'Links', 'Link', 'Badges', 'Dashboard', 'Website', 'Discussie', 'Open', 'Code', 'Moderator', 'Reputatie', 'Privacy', 'Filters', 'Tutorial', 'Tag', 'Databases', 'Tutorials', 'code'],
  id: ['Live chat', 'Tag', 'Status', 'Dashboard', 'Moderator', 'Link', 'Tutorial', 'Filter', 'Edit', 'Edit {name}', 'Administrator'],
  pl: ['Status', 'Link', 'Moderator', 'Tag', 'Administrator'],
  tr: ['Site', 'Forum'],
  vi: ['Website', 'Email'],
}

const placeholders = (text: string) => Array.from(text.matchAll(/\{(\w+)\}/g), (match) => match[1]).sort().join(',')
const letters = (text: string) => text.replace(/\{\w+\}/g, '').replace(/[^\p{L}]/gu, '')

export function compare(english: Texts, other: Texts, locale: string): Finding[] {
  const same = new Set([...SAME, ...(SAME_IN[locale] ?? [])])
  const out: Finding[] = []
  for (const [key, text] of Object.entries(english)) {
    const translated = other[key]
    if (translated === undefined) out.push({ kind: 'missing', key, detail: text })
    else if (!translated.trim()) out.push({ kind: 'empty', key, detail: text })
    else if (placeholders(text) !== placeholders(translated)) out.push({ kind: 'placeholders', key, detail: `${text} | ${translated}` })
    else if (text === translated && letters(text) && !same.has(text)) out.push({ kind: 'english', key, detail: text })
  }
  for (const key of Object.keys(other)) if (!(key in english)) out.push({ kind: 'extra', key, detail: other[key] })
  return out
}

function run() {
  const root = join(resolve(import.meta.dir, '..'), 'messages')
  const allowMissing = process.argv.includes('--allow-missing')
  const read = (locale: string, area: string): Texts => {
    const file = join(root, locale, area)
    return existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Texts) : {}
  }
  const areas = readdirSync(join(root, 'en')).filter((name) => name.endsWith('.json')).sort()
  const seen = new Map<string, string>()
  let wrong = 0
  let missing = 0
  // Areas are merged into one table: a key in two files would hide one of its texts.
  for (const area of areas) {
    for (const [key, text] of Object.entries(read('en', area))) {
      if (seen.has(key)) { wrong += 1; console.error(`en/${area}: ${key} is also in ${seen.get(key)}`) }
      if (!text.trim()) { wrong += 1; console.error(`en/${area}: ${key} is empty`) }
      seen.set(key, area)
    }
  }
  for (const locale of SUPPORTED_LOCALES.filter((code) => code !== 'en')) {
    const counts: Record<Finding['kind'], number> = { missing: 0, extra: 0, empty: 0, placeholders: 0, english: 0 }
    const present = existsSync(join(root, locale)) ? readdirSync(join(root, locale)).filter((name) => name.endsWith('.json')) : []
    for (const area of new Set([...areas, ...present])) {
      for (const finding of compare(read('en', area), read(locale, area), locale)) {
        counts[finding.kind] += 1
        if (finding.kind !== 'missing') console.error(`${locale}/${area}: ${finding.kind} ${finding.key}: ${finding.detail.slice(0, 160)}`)
      }
    }
    const errors = counts.extra + counts.empty + counts.placeholders + counts.english
    wrong += errors
    missing += counts.missing
    console.log(`${locale.padEnd(8)} ${String(seen.size - counts.missing).padStart(5)} of ${seen.size} written${errors ? `, ${errors} wrong` : ''}`)
  }
  console.log(`translations: ${seen.size} texts in ${SUPPORTED_LOCALES.length - 1} languages, ${missing} missing, ${wrong} wrong`)
  if (wrong || (missing && !allowMissing)) process.exit(1)
}

if (import.meta.main) run()

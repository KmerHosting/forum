// Full build: browser bundle, shell renderer, the interface texts and one page shell per language.
// Output in dist/: assets, _messages/<locale>.json and _pages/<locale>.html, read by the server.
import { $ } from 'bun'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { loadMessages } from './messages'

const root = resolve(import.meta.dir, '..')
const dist = join(root, 'dist')

await $`bunx --bun vite build`.cwd(root)
await $`bunx --bun vite build --ssr src/shell.tsx`.cwd(root)

type Manifest = Record<string, { file: string; css?: string[]; isEntry?: boolean }>
const manifest = JSON.parse(readFileSync(join(dist, '.vite', 'manifest.json'), 'utf8')) as Manifest
const entry = Object.values(manifest).find((item) => item.isEntry)
if (!entry) throw new Error('No entry in the Vite manifest.')
const assets = [...(entry.css ?? []).map((file) => `<link rel="stylesheet" href="/${file}">`), `<script type="module" src="/${entry.file}"></script>`].join('')

const shell = await import(join(root, '.ssr', 'shell.js'))
mkdirSync(join(dist, '_messages'), { recursive: true })
mkdirSync(join(dist, '_pages'), { recursive: true })
for (const locale of shell.SUPPORTED_LOCALES as string[]) {
  const messages = loadMessages(root, locale)
  const text = JSON.stringify(messages)
  writeFileSync(join(dist, '_messages', `${locale}.json`), text)
  const version = createHash('sha256').update(text).digest('hex').slice(0, 12)
  writeFileSync(join(dist, '_pages', `${locale}.html`), shell.renderShell({ locale, messages, assets, messagesHref: `/_messages/${locale}.json?v=${version}` }))
}
console.log(`shells and texts written for ${shell.SUPPORTED_LOCALES.length} languages`)

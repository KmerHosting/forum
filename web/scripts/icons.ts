// Writes the icon tables from @carbon/icons: web/src/carbon/icons.ts (the names the interface
// imports) and server/src/content/icons.rs (the names the server's pages use). Run it after using a
// new icon: `bun scripts/icons.ts`. `--check` fails when a table is out of date.
import { readFileSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import { sources } from './files'

type Node = { elem: string; attrs: Record<string, string | number>; content?: Node[] }

const root = resolve(import.meta.dir, '..')
const icons = join(root, 'node_modules', '@carbon', 'icons', 'es')

/** Icons an administrator may give to a category or a badge, whatever the code uses. */
const CHOICES = [
  'Api', 'Application', 'Badge', 'Bullhorn', 'Catalog', 'Certificate', 'Chat', 'Checkmark', 'CheckmarkOutline', 'Cloud', 'Code', 'DataBase', 'Debug',
  'Development', 'Document', 'Earth', 'Education', 'Email', 'Favorite', 'Forum', 'Gift', 'Growth', 'Help', 'Idea', 'Partnership', 'Password', 'Rocket',
  'Security', 'Settings', 'Star', 'Terminal', 'ThumbsUp', 'Tools', 'Trophy', 'User', 'UserMultiple', 'VirtualMachine', 'Wikis', 'Reply', 'Light',
]

const modules = (await import(join(icons, 'index.js'))) as Record<string, Node>

const escape = (value: string | number) => String(value).replaceAll('&', '&amp;').replaceAll('"', '&quot;')
const markup = (node: Node): string =>
  `<${node.elem}${Object.entries(node.attrs).map(([name, value]) => ` ${name}="${escape(value)}"`).join('')}>${(node.content ?? []).map(markup).join('')}</${node.elem}>`

function glyphs(name: string) {
  const out: Record<string, [string, string]> = {}
  for (const size of ['32', '24', '20', '16']) {
    const data = modules[`${name}${size}`]
    if (data) out[size === '32' ? 'default' : size] = [String(data.attrs.viewBox), (data.content ?? []).map(markup).join('')]
  }
  out.default ??= out['24'] ?? out['20'] ?? out['16']
  if (!out.default) throw new Error(`@carbon/icons has no icon named ${name}`)
  return out
}

const used = new Set<string>()
for (const file of sources(join(root, 'src'), ['.ts', '.tsx'])) {
  for (const match of readFileSync(file, 'utf8').matchAll(/import\s*\{([^}]*)\}\s*from\s*['"](?:@\/carbon\/icons|\.\/icons)['"]/g)) {
    for (const name of match[1].split(',')) {
      const clean = name.replace(/\s+as\s+\w+/, '').trim()
      if (clean && !clean.startsWith('type ')) used.add(clean)
    }
  }
}
let script = `// Carbon icons as Solid components. Written by scripts/icons.ts from @carbon/icons: only the names\n// the interface imports. Sizes without a dedicated glyph use the 32px one.\nimport { createIcon } from './icon';\n\n`
for (const name of [...used].sort()) {
  const all = glyphs(name)
  const entries = Object.entries(all).filter(([size, glyph]) => size === 'default' || glyph[1] !== all.default[1])
  script += `export const ${name} = /* @__PURE__ */ createIcon({ ${entries.map(([size, glyph]) => `${size}: ${JSON.stringify(glyph)}`).join(', ')} });\n`
}

const server = join(root, '..', 'server', 'src', 'content')
const wanted = new Set(CHOICES)
wanted.add('Information') // page.rs, for an error
for (const match of readFileSync(join(server, 'views.rs'), 'utf8').matchAll(/\b(?:icon|stat|empty)\(\s*"(\w+)"/g)) wanted.add(match[1])
let rust = `//! Carbon icons used by the server's pages, and those an administrator may give to a category or a\n//! badge. Written by web/scripts/icons.ts from @carbon/icons.\n\n/// (name, view box, markup), sorted by name.\n#[rustfmt::skip]\npub const ICONS: &[(&str, &str, &str)] = &[\n`
for (const name of [...wanted].sort()) {
  const [box, inner] = glyphs(name).default
  rust += `    ("${name}", "${box}", r#"${inner}"#),\n`
}
rust += '];\n'

const check = process.argv.includes('--check')
let stale = false
for (const [file, text] of [[join(root, 'src', 'carbon', 'icons.ts'), script], [join(server, 'icons.rs'), rust]] as const) {
  let before = ''
  try { before = readFileSync(file, 'utf8') } catch { /* first run */ }
  if (before === text) continue
  if (check) { stale = true; console.error(`${relative(root, file)} is out of date: run bun scripts/icons.ts`) } else writeFileSync(file, text)
}
if (stale) process.exit(1)
console.log(`icons: ${used.size} in the interface, ${wanted.size} on the server`)

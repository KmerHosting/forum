import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

function read(directory: string): Record<string, string> {
  if (!existsSync(directory)) return {}
  return Object.assign({}, ...readdirSync(directory).filter((name) => name.endsWith('.json')).sort().map((name) => JSON.parse(readFileSync(join(directory, name), 'utf8'))))
}

/** The texts of a language over the English ones. */
export function loadMessages(root: string, locale: string): Record<string, string> {
  return { ...read(join(root, 'messages', 'en')), ...(locale === 'en' ? {} : read(join(root, 'messages', locale))) }
}

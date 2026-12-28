import { readdirSync } from 'node:fs'
import { join } from 'node:path'

/** Every file of a directory with one of these endings, tests left out unless asked for. */
export function sources(directory: string, endings: string[], tests = false): string[] {
  return readdirSync(directory, { recursive: true })
    .map((name) => join(directory, String(name)))
    .filter((file) => endings.some((ending) => file.endsWith(ending)) && (tests || !/\.test\.tsx?$/.test(file)))
    .sort()
}

import { expect, it } from 'vitest'
import { auditComponent, auditStyles, auditText, keysOfScript, keysOfServer } from './audit'
import { compare } from './test-translations'

const texts = (problems: Array<{ text: string }>) => problems.map((problem) => problem.text.split(':')[0])

it('finds pictures, forbidden words and fonts in texts', () => {
  expect(texts(auditText('a', '"Well done \u{1f389}"'))).toEqual(['emoji'])
  expect(texts(auditText('a', 'An independent company'))).toEqual(['the word "independent"'])
  expect(texts(auditText('a', 'font: IBM Plex Sans'))).toEqual(['IBM Plex'])
  expect(auditText('a', '© 2026 KmerHosting')).toEqual([])
})

it('finds raw colours and physical properties in styles', () => {
  expect(texts(auditStyles('a', 'a { color: #1a73e8; }'))).toEqual(['raw colour outside _brand.scss'])
  expect(texts(auditStyles('a', 'a { color: rgb(1 2 3); }'))).toEqual(['raw colour outside _brand.scss'])
  expect(texts(auditStyles('a', 'a {\n  margin-left: 1px;\n  width: 2px;\n  text-align: right;\n}'))).toHaveLength(3)
  expect(auditStyles('a', '// #fff and margin-left\n@media (min-width: 4rem) { a { margin-inline: 1px; vertical-align: top; color: var(--cds-link-primary); } }')).toEqual([])
})

it('finds texts that are not translated', () => {
  const found = (jsx: string) => auditComponent('a.tsx', `const a = () => ${jsx}`).length
  expect(found('<p>Hello there</p>')).toBe(1)
  expect(found('<p title="Hello">{x() ? "Yes" : t("a.b")}</p>')).toBe(2)
  expect(found('<p aria-label={props.label ?? "Close"} />')).toBe(1)
  expect(found('<p class="hello" dir="auto">{t("a.b")} KmerHosting {x() === "open"}</p>')).toBe(0)
  expect(found('<button onClick={() => confirm("Sure?")} />')).toBe(1)
  expect(found('<button onClick={() => dialog.confirm(x)} />')).toBe(0)
})

it('reads the keys a file asks for', () => {
  expect(keysOfScript("t('ui.a'); t(x ? 'ui.b' : 'ui.c', { n: 'ui.not' }); tOr(`badge.${slug}.name`, slug); at('ui.no')").map(({ key, prefix, optional }) => [key, prefix, optional])).toEqual([['ui.a', false, false], ['ui.b', false, false], ['ui.c', false, false], ['badge.', true, true]])
  expect(keysOfServer('ui.t("ui.a"); table("auth.sessions"); ApiError::bad_request("too_long")', new Set(['ui'])).map(({ key }) => key)).toEqual(['ui.a', 'error.too_long'])
})

it('compares a translation with the English text', () => {
  const english = { a: 'Save', b: 'Topics: {count}', c: 'SSH', d: 'Open' }
  expect(compare(english, { a: 'Enregistrer', b: 'Sujets : {count}', c: 'SSH', d: 'Ouvrir' }, 'fr')).toEqual([])
  expect(compare(english, { a: 'Save', b: 'Sujets', c: ' ', x: 'y' }, 'fr').map(({ kind, key }) => `${kind} ${key}`)).toEqual(['english a', 'placeholders b', 'empty c', 'missing d', 'extra x'])
  // A word that is the same in one language only.
  expect(compare({ d: 'Open' }, { d: 'Open' }, 'nl')).toEqual([])
  expect(compare({ d: 'Open' }, { d: 'Open' }, 'de')).toHaveLength(1)
})

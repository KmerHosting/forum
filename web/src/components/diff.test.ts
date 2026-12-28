import { expect, it } from 'vitest'
import { diffLines } from '@/components/diff'
import { changesOf } from '@/components/history-dialog'

const plain = (before: string, after: string) => diffLines(before, after).map((line) => `${{ same: ' ', added: '+', removed: '-' }[line.kind]}${line.pieces.map((piece) => (piece.kind === 'same' ? piece.text : `{${piece.text}}`)).join('')}`)

it('shows the words that changed inside a line', () => {
  expect(plain('one\nrun ls now\nend', 'one\nrun pwd now\nend')).toEqual([' one', '-run {ls} now', '+run {pwd} now', ' end'])
})
it('shows a line with nothing in common whole', () => {
  expect(plain('alpha', 'beta')).toEqual(['-{alpha}', '+{beta}'])
})
it('stays quick on very long texts', () => {
  const long = (word: string) => Array.from({ length: 4000 }, (_, index) => `${word} ${index}`).join('\n')
  expect(diffLines(long('a'), long('b'))).toHaveLength(8000)
})
it('compares each edit with what came after it, the newest first', () => {
  const editor = null
  const changes = changesOf([{ editor, createdAt: '2026-01-02T00:00:00Z', title: 'B', body: 'two' }, { editor, createdAt: '2026-01-01T00:00:00Z', title: 'A', body: 'one' }], { title: 'C', body: 'three' })
  expect(changes.map((change) => [change.before, change.after, change.titleBefore, change.titleAfter])).toEqual([['two', 'three', 'B', 'C'], ['one', 'two', 'A', 'B']])
})

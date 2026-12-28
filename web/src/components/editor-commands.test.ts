import { describe, expect, it } from 'vitest'
import { changedRange, codeBlock, insertBlock, link, mentionAt, newLine, prefixLines, quote, wrap, type EditorState } from '@/components/editor-commands'

/** "a [b] c" is the text "a b c" with "b" selected; "a | c" has only a caret. */
function at(marked: string): EditorState {
  const caret = marked.indexOf('|')
  if (caret >= 0) return { text: marked.replace('|', ''), start: caret, end: caret }
  const start = marked.indexOf('[')
  const end = marked.lastIndexOf(']') - 1
  return { text: marked.slice(0, start) + marked.slice(start + 1, end + 1) + marked.slice(end + 2), start, end }
}
const show = ({ text, start, end }: EditorState) => (start === end ? `${text.slice(0, start)}|${text.slice(start)}` : `${text.slice(0, start)}[${text.slice(start, end)}]${text.slice(end)}`)

describe('marks around words', () => {
  it('adds and removes them', () => {
    expect(show(wrap(at('make [this] bold'), '**', 'text'))).toBe('make **[this]** bold')
    expect(show(wrap(at('make **[this]** bold'), '**', 'text'))).toBe('make [this] bold')
    expect(show(wrap(at('make [**this**] bold'), '**', 'text'))).toBe('make [this] bold')
  })
  it('offers a word when nothing is selected', () => {
    expect(show(wrap(at('a | b'), '`', 'code'))).toBe('a `[code]` b')
  })
  it('keeps spaces outside, where Markdown wants them', () => {
    expect(show(wrap(at('a[ word ]b'), '**', 'text'))).toBe('a **[word]** b')
  })
  it('does not take the stars of bold for italic', () => {
    expect(show(wrap(at('**[word]**'), '*', 'text'))).toBe('***[word]***')
  })
})

describe('lines', () => {
  it('starts and ends a list on every selected line', () => {
    const list = prefixLines(at('x\n[one\ntwo]\ny'), 'list')
    expect(show(list)).toBe('x\n[- one\n- two]\ny')
    expect(show(prefixLines(list, 'list'))).toBe('x\n[one\ntwo]\ny')
  })
  it('numbers lines and turns one list into the other', () => {
    expect(prefixLines(at('[- one\n- two]'), 'ordered').text).toBe('1. one\n2. two')
  })
  it('keeps the caret in its line', () => {
    expect(show(prefixLines(at('a\nhel|lo'), 'quote'))).toBe('a\n> hel|lo')
  })
  it('does not reach the line after a selection that ends at its start', () => {
    expect(prefixLines({ text: 'one\ntwo', start: 0, end: 4 }, 'list').text).toBe('- one\ntwo')
  })
  it('goes on with a list at Enter and ends it on an empty item', () => {
    expect(show(newLine(at('- one|'))!)).toBe('- one\n- |')
    expect(show(newLine(at('9. one|'))!)).toBe('9. one\n10. |')
    expect(show(newLine(at('- one\n- |'))!)).toBe('- one\n|')
    expect(newLine(at('plain|'))).toBeNull()
  })
})

describe('links, code and quotes', () => {
  it('selects what is left to type', () => {
    expect(show(link(at('see [the guide] now'), 'text'))).toBe('see [the guide]([https://]) now')
    expect(show(link(at('[https://kmerhosting.com]'), 'text'))).toBe('[[text]](https://kmerhosting.com)')
  })
  it('puts a code block on its own lines with a fence longer than any inside', () => {
    expect(codeBlock(at('run [ls -l] now'), 'bash').text).toBe('run \n\n```bash\nls -l\n```\n\n now')
    expect(codeBlock(at('[```\nx\n```]'), '').text).toBe('````\n```\nx\n```\n````\n')
  })
  it('does not add empty lines that are already there', () => {
    expect(insertBlock(at('a\n\n|\n\nb'), 'X').text).toBe('a\n\nX\n\nb')
  })
  it('quotes with the author and leaves the caret under the quote', () => {
    expect(show(quote(at('|'), 'one\n\ntwo', { author: 'ada', position: 3 }))).toBe('> [quote=ada:3]\n> one\n>\n> two\n\n|')
    expect(show(quote(at('Hello.|'), 'one'))).toBe('Hello.\n\n> one\n\n|')
  })
})

it('finds the name being typed, never inside an address', () => {
  expect(mentionAt('hi @ad', 6)).toEqual({ query: 'ad', from: 3 })
  expect(mentionAt('mail ada@ad', 11)).toBeNull()
  expect(mentionAt('hi @ad and', 10)).toBeNull()
})

it('finds the smallest change between two texts', () => {
  expect(changedRange('hello world', 'hello big world')).toEqual({ start: 6, end: 6, insert: 'big ' })
  expect(changedRange('aaa', 'aa')).toEqual({ start: 2, end: 3, insert: '' })
})

// Where the caret of a textarea is on the screen: the same text in a hidden copy of the field.
const COPIED = ['boxSizing', 'width', 'borderTopWidth', 'borderRightWidth', 'borderBottomWidth', 'borderLeftWidth', 'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'fontStyle', 'fontWeight', 'fontSize', 'fontFamily', 'lineHeight', 'letterSpacing', 'textTransform', 'direction', 'tabSize'] as const

export function caretPosition(field: HTMLTextAreaElement, index: number): { left: number; top: number } {
  const copy = document.createElement('div')
  const style = getComputedStyle(field)
  for (const name of COPIED) copy.style[name] = style[name]
  Object.assign(copy.style, { position: 'absolute', visibility: 'hidden', whiteSpace: 'pre-wrap', overflowWrap: 'break-word', insetBlockStart: '0', height: 'auto' })
  copy.textContent = field.value.slice(0, index)
  const mark = document.createElement('span')
  mark.textContent = '.'
  copy.append(mark)
  document.body.append(copy)
  const position = { left: mark.offsetLeft - field.scrollLeft, top: mark.offsetTop + mark.offsetHeight - field.scrollTop }
  copy.remove()
  return position
}

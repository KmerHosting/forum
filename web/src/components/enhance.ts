// Small improvements of the server's HTML that need no component: dates and code blocks.
import { enhanceTimes } from '@/components/time'
import { t } from '@/lib/i18n'

/** A copy button on every code block, in the line that names its language. */
function enhanceCode(root: ParentNode) {
  for (const block of root.querySelectorAll<HTMLElement>('.kf-code')) {
    const pre = block.querySelector('pre')
    if (!pre || block.querySelector('.kf-code__copy')) continue
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'kf-code__copy'
    button.textContent = t('ui.code.copy')
    let timer = 0
    button.addEventListener('click', async () => {
      window.clearTimeout(timer)
      try {
        await navigator.clipboard.writeText(pre.textContent ?? '')
        button.textContent = t('ui.code.copied')
      } catch {
        button.textContent = t('ui.copy_failed')
      }
      timer = window.setTimeout(() => { button.textContent = t('ui.code.copy') }, 2000)
    })
    ;(block.querySelector('.kf-code-head') ?? block).append(button)
  }
}

export function enhance(root: ParentNode = document) {
  enhanceTimes(root)
  enhanceCode(root)
}

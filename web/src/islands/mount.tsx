// Mounts the islands of the page, and those of a reply added to it later.
import { render } from 'solid-js/web'
import { enhance } from '@/components/enhance'
import { islands } from '@/islands/registry'

type Field = HTMLInputElement | HTMLTextAreaElement

/** What the visitor typed in the server's own form before the component replaced it. */
function keepTyped(element: HTMLElement) {
  const fields = Array.from(element.querySelectorAll<Field>('input[name]:not([type="hidden"]), textarea[name]'))
  const values = fields.filter((field) => field.value !== field.defaultValue || field === document.activeElement).map((field) => ({ name: field.name, value: field.value, focused: field === document.activeElement }))
  return () => {
    for (const { name, value, focused } of values) {
      const field = element.querySelector<Field>(`[name="${CSS.escape(name)}"]`)
      if (!field) continue
      field.value = value
      field.dispatchEvent(new Event('input', { bubbles: true }))
      if (focused) field.focus()
    }
  }
}

export async function mountIslands(root: ParentNode = document) {
  enhance(root)
  const elements = Array.from(root.querySelectorAll<HTMLElement>('kh-island:not([data-mounted])'))
  await Promise.all(
    elements.map(async (element) => {
      element.dataset.mounted = ''
      const load = islands[element.dataset.name ?? '']
      if (!load) return
      try {
        const Comp = await load()
        const props = JSON.parse(element.dataset.props || '{}') as Record<string, unknown>
        const restore = keepTyped(element)
        element.replaceChildren()
        render(() => <Comp {...props} />, element)
        restore()
      } catch (error) {
        console.error(`Island ${element.dataset.name} failed to start`, error)
      }
    }),
  )
}

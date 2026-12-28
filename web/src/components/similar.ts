import { createSignal, onCleanup } from 'solid-js'
import { api } from '@/lib/api'
import type { TopicSummary } from '@/lib/types'

/** Topics like the title being typed. A new title stops the search of the old one. */
export function createSimilar(delay = 400) {
  const [topics, setTopics] = createSignal<TopicSummary[]>([])
  let timer = 0
  let request: AbortController | undefined
  let asked = ''
  const stop = () => {
    window.clearTimeout(timer)
    request?.abort()
  }
  const look = (title: string, language: string) => {
    const query = title.trim()
    const key = `${language}\n${query}`
    if (key === asked) return
    asked = key
    stop()
    if (query.length < 8) {
      setTopics([])
      return
    }
    timer = window.setTimeout(async () => {
      const mine = new AbortController()
      request = mine
      try {
        const answer = await api<TopicSummary[]>('GET', `/similar?title=${encodeURIComponent(query)}&language=${encodeURIComponent(language)}`, undefined, mine.signal)
        if (!mine.signal.aborted) setTopics(answer.slice(0, 5))
      } catch {
        // A help only: writing goes on without it.
        if (!mine.signal.aborted) setTopics([])
      }
    }, delay)
  }
  onCleanup(stop)
  return { topics, look }
}

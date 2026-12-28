import { href } from '@/lib/viewer'

/** A topic, or one of its posts: the server finds the page that holds it. */
export function topicHref(topic: { id: number; slug: string }, position?: number | null): string {
  const path = href(`/topics/${topic.id}/${topic.slug}`)
  return position && position > 1 ? `${path}?post=${position}#post-${position}` : path
}

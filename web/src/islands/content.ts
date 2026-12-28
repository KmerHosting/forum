import type { Loader } from '@/islands/registry'

/** Lists, topics and writing. */
export const contentIslands: Record<string, Loader> = {
  FollowButton: () => import('@/components/follow-button').then((module) => module.default),
  ListFilters: () => import('@/components/list-filters').then((module) => module.default),
  NewTopic: () => import('@/components/new-topic').then((module) => module.default),
  PostActions: () => import('@/components/post-actions').then((module) => module.default),
  ReplyComposer: () => import('@/components/reply-composer').then((module) => module.default),
  TopicActions: () => import('@/components/topic-actions').then((module) => module.default),
}

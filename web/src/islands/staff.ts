import type { Loader } from '@/islands/registry'

export const staffIslands: Record<string, Loader> = {
  StaffArea: async () => (await import('@/staff/area')).default,
  TopicModeration: async () => (await import('@/staff/topic-moderation')).default,
}

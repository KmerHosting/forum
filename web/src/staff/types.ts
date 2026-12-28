// The answers of /api/staff/... (docs/STAFF-API.md). Dates are RFC 3339 texts in UTC.
import type { Kind, Role } from '@/lib/types'

export type StaffMember = {
  handle: string; avatar: string | null; role: Role; trustLevel: number; reputation: number
  state: 'active' | 'suspended' | 'banned'; shadowBanned: boolean; imported: boolean
  topicCount: number; postCount: number; joinedAt: string; lastSeenAt: string
}
export type History = { approved: number; rejected: number; removed: number; upheldReports: number; sanctions: number }
export type StaffPost = {
  id: number; position: number; state: 'published' | 'held' | 'deleted'; bodyHtml: string; createdAt: string; editedAt: string | null
  topic: { id: number; slug: string; title: string; kind: Kind; state: string; language: string; category: { slug: string; name: string } }
}
export type Review = {
  id: number; reasons: string[]; createdAt: string; post: StaffPost; author: StaffMember; history: History
  reports: Array<{ reason: string; note: string }>
}
export type Reviews = { total: number; items: Review[] }
export type ReportState = 'open' | 'resolved' | 'dismissed'
export type Report = {
  id: number; reason: string; note: string; createdAt: string; handledAt: string | null
  reporter: string | null; reporterTrust: number | null; handledBy: string | null
}
export type ReportedPost = { cursor: number; post: StaffPost; author: StaffMember; history: History; reports: Report[] }
export type Reports = { total: number; items: ReportedPost[] }
export type Listed<T> = { total: number; page: number; pages: number; items: T[] }
export type SanctionKind = 'suspension' | 'ban' | 'shadow_ban'
export type Sanction = {
  id: number; kind: SanctionKind; reason: string; until: string | null; createdAt: string
  liftedAt: string | null; by: string | null; liftedBy: string | null
}
export type MemberDetails = StaffMember & {
  bio: string; solutionCount: number; history: History; canSanction: boolean; canSetRole: boolean; sanctions: Sanction[]
  posts: Array<{ id: number; position: number; state: string; createdAt: string; excerpt: string; topic: { id: number; slug: string; title: string } }>
}
export type StaffTopic = {
  id: number; slug: string; title: string; kind: Kind; state: string; language: string; replyCount: number; pinned: boolean; locked: boolean
  category: { slug: string; name: string }
  posts: Array<{ id: number; position: number; state: string; createdAt: string; author: string; excerpt: string }>
}
export type StaffCategory = {
  id: number; slug: string; name: string; description: string; icon: string; parent: string | null; position: number
  topicKinds: Kind[]; postRole: Role; docsUrl: string | null; prefersSupport: boolean; archived: boolean; topicCount: number; postCount: number
}
export type StaffTag = { slug: string; topicCount: number; blocked: boolean }
export type WordRule = { id: number; pattern: string; match: 'word' | 'contains' | 'domain'; action: 'hold' | 'block'; createdAt: string; by: string | null }
export type AddressBan = { name: string; reason: string; until: string | null; createdAt: string; by: string | null }
export type AuditLine = {
  id: number; action: string; targetType: string; targetId: string; reason: string; before: unknown; after: unknown
  createdAt: string; actor: string | null; post: { topicId: number; position: number } | null
}
export type Day = { day: string; topics: number; posts: number; newMembers: number; activeMembers: number; solved: number }
export type Overview = {
  reviews: number; oldestReviewAt: string | null; reports: number; topics: number; topicsBefore: number; unanswered: number
  medianFirstAnswerSeconds: number | null; activeMembers: number; newMembers: number; days: Day[]
}
export type Level = { posts: number; days: number; reputation?: number; upheld_reports?: number }
export type Limit = { minute?: number[]; hour?: number[]; day?: number[]; ipHour?: number; ipDay?: number }
export type Settings = {
  registration_open: boolean; embeddings_enabled: boolean; first_posts_to_review: number; rules_version: number
  trust: { '1': Level; '2': Level; '3': Level; report_days: number }
  reputation: Record<string, number>
  limits: Record<string, Limit | Array<number | null>>
}

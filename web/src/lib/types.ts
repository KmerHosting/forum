// Shapes sent by the server: the same as server/src/content/model.rs. Change both together.
// Dates are RFC 3339 texts, always UTC.
export type Kind = 'question' | 'discussion' | 'tutorial' | 'idea' | 'announcement'
export type IdeaStatus = 'open' | 'planned' | 'in_progress' | 'done' | 'declined'
export type ReactionKind = 'like' | 'helpful' | 'thanks' | 'insightful'
export type Role = 'member' | 'moderator' | 'admin'

export type Author = { handle: string; avatar: string | null; role: Role; trustLevel: number; reputation: number }
export type CategoryRef = { slug: string; name: string; icon: string }
export type Category = CategoryRef & {
  description: string; parent: string | null; topicKinds: Kind[]; canPost: boolean
  prefersSupport: boolean; docsUrl: string | null; topicCount: number; following: boolean; children: Category[]
}
export type TopicSummary = {
  id: number; slug: string; title: string; kind: Kind; language: string
  state: 'published' | 'held' | 'deleted' | 'merged'; ideaStatus: IdeaStatus | null
  category: CategoryRef; author: Author; tags: string[]; pinned: boolean; locked: boolean; solved: boolean
  score: number; replyCount: number; viewCount: number; createdAt: string; lastActivityAt: string
  lastAuthor: Author | null; excerpt: string
}
export type Reaction = { kind: ReactionKind; count: number; mine: boolean }
export type PostRights = { edit: boolean; delete: boolean; restore: boolean; vote: boolean; react: boolean; report: boolean; accept: boolean; history: boolean }
export type Post = {
  id: number; position: number; author: Author; bodyHtml: string; state: 'published' | 'held' | 'deleted'
  replyTo: number | null; score: number; myVote: -1 | 0 | 1; reactions: Reaction[]; isSolution: boolean
  editCount: number; editedAt: string | null; createdAt: string; can: PostRights
}
export type Paging = { page: number; pages: number; total: number }
export type TopicRights = { reply: boolean; replyRefusal: string | null; edit: boolean; moderate: boolean }
export type Topic = TopicSummary & {
  posts: Post[]; page: Paging; solutionPosition: number | null; bookmarked: boolean; following: boolean
  can: TopicRights; related: TopicSummary[]; docsUrl: string | null
}
export type Badge = { slug: string; icon: string; tier: 'bronze' | 'silver' | 'gold'; awardedAt: string }
export type Profile = Author & { bio: string; topicCount: number; postCount: number; solutionCount: number; badges: Badge[]; following: boolean; isMe: boolean; joinedAt: string }
export type SearchHit = { topic: TopicSummary; snippetHtml: string; position: number | null }

export type NotificationKind = 'reply' | 'mention' | 'quote' | 'solution' | 'reaction' | 'vote' | 'new_topic' | 'badge' | 'idea_status' | 'post_approved' | 'post_rejected' | 'report_handled' | 'sanction' | 'staff'
export type Notification = {
  id: number; kind: NotificationKind; actor: Author | null
  topic: { id: number; slug: string; title: string } | null; position: number | null
  data: Record<string, unknown>; read: boolean; createdAt: string
}
/** The member's own settings (GET and PUT /api/me/settings). */
export type Settings = { bio: string; avatar: string | null; digest: 'off' | 'daily' | 'weekly'; mutedKinds: NotificationKind[]; topicLanguages: string[] }
/** GET /api/drafts/<key> */
export type Draft = { key: string; payload: Record<string, unknown>; updatedAt: string }
export type Upload = { key: string; url: string; width: number; height: number; markdown: string }

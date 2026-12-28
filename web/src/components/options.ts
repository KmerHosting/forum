// Texts of the fixed lists: kinds, languages, idea statuses.
import { t } from '@/lib/i18n'
import { LOCALES } from '@/lib/locales'
import type { IdeaStatus, Kind } from '@/lib/types'

export const KINDS: Kind[] = ['question', 'discussion', 'tutorial', 'idea', 'announcement']

export const kindText = (kind: Kind) => t(`ui.kind.${kind}`)
export const ideaText = (status: IdeaStatus) => t(`ui.idea.${status}`)
export const languageOptions = () => LOCALES.map((entry) => ({ value: entry.code as string, text: entry.nativeLabel }))

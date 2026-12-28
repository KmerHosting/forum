// Calls to the forum's own API. Every write carries the session's token; an error keeps the
// server's code and its text in the visitor's language.
import { t } from '@/lib/i18n'
import { viewer } from '@/lib/viewer'

export class ApiFailure extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
    public data: Record<string, unknown> = {},
  ) {
    super(message)
  }
}

export async function api<T>(method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE', path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const headers: Record<string, string> = { 'x-kh-locale': viewer.locale, accept: 'application/json' }
  if (viewer.csrf && method !== 'GET') headers['x-csrf-token'] = viewer.csrf
  const form = body instanceof FormData
  if (body !== undefined && !form) headers['content-type'] = 'application/json'
  let response: Response
  try {
    response = await fetch(`/api${path}`, { method, headers, body: form ? body : body === undefined ? undefined : JSON.stringify(body), signal, credentials: 'same-origin' })
  } catch (error) {
    if (signal?.aborted) throw error
    throw new ApiFailure(0, 'offline', t('error.offline'))
  }
  if (response.status === 204) return undefined as T
  const data = (await response.json().catch(() => null)) as { error?: { code?: string; message?: string } } | null
  if (!response.ok) {
    const { code = 'unavailable', message = t('error.unavailable'), ...rest } = data?.error ?? {}
    throw new ApiFailure(response.status, code, message, rest)
  }
  return data as T
}

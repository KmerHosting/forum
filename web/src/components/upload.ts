// Sends an image. XMLHttpRequest, because fetch does not say how much has been sent.
import { ApiFailure } from '@/lib/api'
import { t } from '@/lib/i18n'
import { viewer } from '@/lib/viewer'

export const IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/webp', 'image/gif']

export const isImage = (file: File) => IMAGE_TYPES.includes(file.type)

export function uploadImage<T>(path: string, file: File, onProgress: (percent: number) => void): Promise<T> {
  return new Promise((resolve, reject) => {
    if (!isImage(file)) {
      reject(new ApiFailure(0, 'image_type', t('ui.editor.image_type')))
      return
    }
    const request = new XMLHttpRequest()
    request.open('POST', `/api${path}`)
    request.setRequestHeader('x-kh-locale', viewer.locale)
    request.setRequestHeader('accept', 'application/json')
    if (viewer.csrf) request.setRequestHeader('x-csrf-token', viewer.csrf)
    request.upload.addEventListener('progress', (event) => { if (event.lengthComputable) onProgress(Math.round((event.loaded / event.total) * 100)) })
    request.addEventListener('error', () => reject(new ApiFailure(0, 'offline', t('error.offline'))))
    request.addEventListener('load', () => {
      let data: { error?: { code?: string; message?: string } } | null = null
      try { data = JSON.parse(request.responseText) } catch { /* not JSON: a proxy's page */ }
      if (request.status >= 200 && request.status < 300 && data) resolve(data as T)
      else reject(new ApiFailure(request.status, data?.error?.code ?? 'unavailable', data?.error?.message ?? t('error.unavailable')))
    })
    const body = new FormData()
    body.append('file', file)
    request.send(body)
  })
}

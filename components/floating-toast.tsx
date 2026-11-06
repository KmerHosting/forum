'use client'

import { ToastNotification } from '@carbon/react'
import { useState } from 'react'

type ToastKind = 'error' | 'info' | 'success' | 'warning'

// A single floating toast (top right) for feedback such as request errors, so
// messages pop up instead of appearing as text in the page.
export function FloatingToast({ kind, title, subtitle, onClose }: { kind: ToastKind; title: string | null | undefined; subtitle?: string; onClose?: () => void }) {
  const [shown, setShown] = useState({ title, dismissed: false })
  // A new message resets the dismissed state (adjusting state during render).
  if (shown.title !== title) setShown({ title, dismissed: false })

  if (!title || shown.dismissed) return null
  return (
    <div className="floating-toast-region">
      <ToastNotification
        key={`${title}-${subtitle ?? ''}`}
        kind={kind}
        title={title}
        subtitle={subtitle}
        role={kind === 'error' ? 'alert' : 'status'}
        timeout={kind === 'error' ? 8000 : 5000}
        onClose={() => {
          setShown({ title, dismissed: true })
          onClose?.()
        }}
      />
    </div>
  )
}

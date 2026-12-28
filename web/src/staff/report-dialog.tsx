// The dialog of "Report" under a post. `openReport` can be called from any island: the dialog is a
// Solid root of its own, made the first time.
import { createSignal, Show } from 'solid-js'
import { render } from 'solid-js/web'
import { Modal, TextArea } from '@/carbon'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { signInHref, viewer } from '@/lib/viewer'
import { Failure, failureText, Radios, REASONS } from '@/staff/ui'

const [post, setPost] = createSignal<number>()
let started = false

function ReportDialog() {
  const [reason, setReason] = createSignal('')
  const [note, setNote] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const [error, setError] = createSignal('')
  const [sent, setSent] = createSignal(false)
  const close = () => {
    if (busy()) return
    setPost(undefined)
    setReason('')
    setNote('')
    setError('')
    setSent(false)
  }
  const complete = () => reason() !== '' && (reason() !== 'other' || note().trim().length >= 3)
  const send = async () => {
    if (sent()) return close()
    if (!complete() || busy()) return
    setBusy(true)
    setError('')
    try {
      await api('POST', '/reports', { postId: post(), reason: reason(), note: note().trim() })
      setSent(true)
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal
      open={post() !== undefined}
      size="sm"
      class="kf-staff-dialog"
      modalHeading={t('moderation.report.title')}
      aria-label={t('moderation.report.title')}
      primaryButtonText={sent() ? t('moderation.close') : t('moderation.report.send')}
      secondaryButtonText={sent() ? undefined : t('moderation.cancel')}
      closeButtonLabel={t('moderation.close')}
      primaryButtonDisabled={!sent() && (busy() || !complete())}
      onRequestSubmit={() => void send()}
      onRequestClose={close}
      selectorPrimaryFocus="input[type=radio]"
    >
      <Show when={post() !== undefined}>
        <Show when={!sent()} fallback={<p role="status">{t('moderation.report.sent')}</p>}>
          <div class="kf-staff-form">
            <p>{t('moderation.report.text')}</p>
            <Radios
              legend={t('moderation.report.reason')}
              name="kf-report-reason"
              value={reason()}
              onChange={setReason}
              options={REASONS.map((value) => ({ value, text: t(`moderation.reason.${value}`), help: t(`moderation.reason.${value}_text`) }))}
            />
            <TextArea
              id="kf-report-note"
              rows={3}
              maxlength={1000}
              labelText={reason() === 'other' ? t('moderation.report.note') : t('moderation.report.note_optional')}
              value={note()}
              onChange={(event) => setNote(event.currentTarget.value)}
            />
            <Failure text={error()} />
          </div>
        </Show>
      </Show>
    </Modal>
  )
}

/** Opens the report dialog for a post. Visitors go to the sign-in first. */
export function openReport(postId: number): void {
  if (!viewer.member) {
    location.assign(signInHref())
    return
  }
  if (!started) {
    started = true
    const host = document.createElement('div')
    document.body.append(host)
    render(() => <ReportDialog />, host)
  }
  setPost(postId)
}

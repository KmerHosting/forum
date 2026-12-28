// The page shell, rendered once per language by scripts/build.ts to dist/_pages/<locale>.html.
// The Rust server fills the <kh-slot>s (server/src/page.rs) and replaces %NONCE%.
import { renderToString } from 'solid-js/web'
import { setMessages, t } from '@/lib/i18n'
import { isRtl, type KmerLocale } from '@/lib/locales'

export { SUPPORTED_LOCALES } from '@/lib/locales'

const slot = (name: string) => `<kh-slot data-slot="${name}"></kh-slot>`

function Body() {
  return (
    <>
      <a class="kf-skip" href="#main-content">{t('shell.skip')}</a>
      <div innerHTML="<!--main-->" />
    </>
  )
}

export function renderShell(options: { locale: KmerLocale; messages: Record<string, string>; assets: string; messagesHref: string }): string {
  setMessages(options.messages)
  const { locale } = options
  const body = renderToString(() => <Body />).replace('<div><!--main--></div>', `${slot('viewer')}<main id="main-content" class="kf-main" tabindex="-1">${slot('breadcrumbs')}${slot('main')}</main>`)
  return `<!DOCTYPE html><html lang="${locale}" dir="${isRtl(locale) ? 'rtl' : 'ltr'}" data-carbon-theme="white"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">${slot('head')}<link rel="icon" href="/favicon.ico"><link rel="apple-touch-icon" href="/favicon_io/apple-touch-icon.png"><link rel="preload" as="fetch" crossorigin="anonymous" data-kh-messages href="${options.messagesHref}">${options.assets}</head><body>${body}</body></html>`
}

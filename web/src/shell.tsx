// The page shell, rendered once per language by scripts/build.ts to dist/_pages/<locale>.html.
// The Rust server fills the <kh-slot>s (server/src/page.rs) and replaces %NONCE%. Everything here
// works without JavaScript: the islands replace their content once the browser has loaded them.
import { For, Show, type JSX } from 'solid-js'
import { Dynamic, renderToString } from 'solid-js/web'
import { Search } from '@/carbon/icons'
import { setMessages, t } from '@/lib/i18n'
import { isRtl, LOCALES, type KmerLocale } from '@/lib/locales'

export { SUPPORTED_LOCALES } from '@/lib/locales'

const slot = (name: string) => `<kh-slot data-slot="${name}"></kh-slot>`

const SITE = 'https://kmerhosting.com'
const DASH = 'https://dash.kmerhosting.com'

type ShellLink = { label: string; href: string }

/** A link of the forum in the shell's language. */
function local(locale: KmerLocale, path: string) {
  if (locale === 'en') return path
  return path === '/' ? `/${locale}` : `/${locale}${path}`
}

const website = (locale: KmerLocale, path = '') => (locale === 'en' ? `${SITE}${path}` : `${SITE}/${locale}${path}`)

/** The documentation exists in English and Chinese. */
const docs = (locale: KmerLocale) => (locale === 'zh-Hans' || locale === 'zh-Hant' ? `${SITE}/docs/${locale}` : `${SITE}/docs`)

/** What `page::island` writes on the server: the browser replaces the content by the component. */
function Island(props: { name: string; children: JSX.Element }) {
  return <Dynamic component="kh-island" data-name={props.name} data-props="{}">{props.children}</Dynamic>
}

function Header(props: { locale: KmerLocale }) {
  const links = (): ShellLink[] => [
    { label: t('shell.topics'), href: local(props.locale, '/') },
    { label: t('shell.categories'), href: `${local(props.locale, '/')}#categories` },
    { label: t('shell.tags'), href: local(props.locale, '/tags') },
    { label: t('shell.ideas'), href: local(props.locale, '/ideas') },
    { label: t('shell.docs'), href: docs(props.locale) },
  ]
  return (
    <header class="kf-header">
      <div class="kf-header__bar">
        <a data-kh-track="header.home" class="kf-brand" href={local(props.locale, '/')} aria-label={t('site.name')}>
          <span class="kf-brand__logo" aria-hidden="true" />
          <span class="kf-brand__name">{t('shell.community')}</span>
        </a>
        <nav class="kf-nav" aria-label={t('shell.main_menu')}>
          <ul>
            <For each={links()}>{(link) => <li><a data-kh-track="header.nav_link" href={link.href}>{link.label}</a></li>}</For>
          </ul>
        </nav>
        <div class="kf-header__search">
          <Island name="SearchBox">
            <form class="kf-search" role="search" action={local(props.locale, '/search')} method="get">
              <label class="cds--visually-hidden" for="kf-search-shell">{t('shell.search')}</label>
              <Search class="kf-search__icon" />
              <input id="kf-search-shell" class="kf-search__input" type="search" name="q" maxLength={200} placeholder={t('shell.search')} autocomplete="off" />
            </form>
          </Island>
        </div>
        <div class="kf-header__actions">
          <a data-kh-track="header.search" class="kf-header__search-link" href={local(props.locale, '/search')} aria-label={t('shell.search')}><Search size={20} /></a>
          <Island name="HeaderActions">
            <span class="kf-header__fallback">
              <a data-kh-track="header.sign_in_link" class="kf-header__link" href="/auth/start">{t('shell.sign_in')}</a>
            </span>
          </Island>
        </div>
      </div>
    </header>
  )
}

function Footer(props: { locale: KmerLocale }) {
  const groups = (): Array<{ title: string; links: ShellLink[] }> => [
    {
      title: t('shell.community'),
      links: [
        { label: t('shell.topics'), href: local(props.locale, '/') },
        { label: t('shell.ideas'), href: local(props.locale, '/ideas') },
        { label: t('shell.tags'), href: local(props.locale, '/tags') },
        { label: t('shell.rules'), href: local(props.locale, '/rules') },
        { label: 'RSS', href: '/feed.xml' },
      ],
    },
    {
      title: 'KmerHosting',
      links: [
        { label: t('shell.website'), href: website(props.locale) },
        { label: t('shell.dashboard'), href: DASH },
        { label: t('shell.documentation'), href: docs(props.locale) },
        { label: t('shell.status'), href: 'https://status.kmerhosting.com' },
      ],
    },
    {
      title: t('shell.legal'),
      links: [
        { label: t('shell.terms'), href: website(props.locale, '/terms') },
        { label: t('shell.privacy'), href: website(props.locale, '/privacy') },
      ],
    },
  ]
  return (
    <footer class="kf-footer" aria-label={t('shell.footer')}>
      <div class="kf-footer__inner">
        <div class="kf-footer__brand">
          <a data-kh-track="footer.website" class="kf-brand" href={website(props.locale)} aria-label="KmerHosting"><span class="kf-brand__logo" aria-hidden="true" /></a>
          <p>{t('shell.about')}</p>
          <details class="kf-footer__languages">
            <summary data-kh-track="footer.languages">{t('shell.languages')}</summary>
            <ul>
              <For each={LOCALES}>
                {(entry) => <li><a data-kh-track="footer.language_choose" href={local(entry.code, '/')} lang={entry.code} dir={isRtl(entry.code) ? 'rtl' : 'ltr'}>{entry.nativeLabel}</a></li>}
              </For>
            </ul>
          </details>
        </div>
        <div class="kf-footer__groups">
          <For each={groups()}>
            {(group) => (
              <nav aria-label={group.title}>
                <p class="kf-footer__title">{group.title}</p>
                <ul>
                  <For each={group.links}>{(link) => <li><a data-kh-track="footer.link" href={link.href}>{link.label}</a></li>}</For>
                  <Show when={group.title === t('shell.legal')}><li><a data-kh-notrack="" data-kh-cookies="" href={website(props.locale, '/cookies')}>{t('privacy.manage_cookies')}</a></li></Show>
                </ul>
              </nav>
            )}
          </For>
        </div>
      </div>
      <p class="kf-footer__copyright">{t('shell.copyright', { year: new Date().getUTCFullYear() })}</p>
    </footer>
  )
}

function Body(props: { locale: KmerLocale }) {
  return (
    <>
      <a data-kh-track="header.skip" class="kf-skip" href="#main-content">{t('shell.skip')}</a>
      <Header locale={props.locale} />
      <noscript><p class="kf-noscript">{t('shell.no_script')}</p></noscript>
      <div innerHTML="<!--main-->" />
      <Footer locale={props.locale} />
    </>
  )
}

export function renderShell(options: { locale: KmerLocale; messages: Record<string, string>; assets: string; messagesHref: string }): string {
  setMessages(options.messages)
  const { locale } = options
  const main = `${slot('viewer')}<main id="main-content" class="kf-main" tabindex="-1">${slot('breadcrumbs')}${slot('main')}</main>`
  const body = renderToString(() => <Body locale={locale} />).replace('<div><!--main--></div>', () => main)
  return `<!DOCTYPE html><html lang="${locale}" dir="${isRtl(locale) ? 'rtl' : 'ltr'}" data-carbon-theme="white"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">${slot('head')}<link rel="icon" href="/favicon.ico"><link rel="apple-touch-icon" href="/favicon_io/apple-touch-icon.png"><link rel="preload" as="fetch" crossorigin="anonymous" data-kh-messages href="${options.messagesHref}">${options.assets}</head><body>${body}</body></html>`
}

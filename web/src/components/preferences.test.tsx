import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render } from 'solid-js/web'
import { openPage } from '@/components/testing'

const cookies: string[] = []
beforeEach(() => {
  cookies.length = 0
  vi.spyOn(document, 'cookie', 'set').mockImplementation((value) => { cookies.push(value) })
})

describe('theme', () => {
  it('changes the page at once and is kept in the cookie the server reads', async () => {
    await openPage({}, '', true)
    document.documentElement.dataset.carbonTheme = 'white'
    const { theme, toggleTheme } = await import('@/components/theme')
    toggleTheme()
    expect(theme()).toBe('g100')
    expect(document.documentElement.dataset.carbonTheme).toBe('g100')
    expect(cookies[0]).toMatch(/^kh_forum_theme=g100; Path=\/; Max-Age=31536000; SameSite=Lax/)
    toggleTheme()
    expect(document.documentElement.dataset.carbonTheme).toBe('white')
  })
  it('starts from the theme the server wrote', async () => {
    await openPage({ theme: 'g100' }, '', true)
    const { theme } = await import('@/components/theme')
    expect(theme()).toBe('g100')
  })
})

describe('language', () => {
  it('goes to the same page in the other language', async () => {
    await openPage({ locale: 'fr', path: '/topics/4/a-topic' })
    window.history.replaceState({}, '', '/fr/topics/4/a-topic?page=2#post-31')
    const { languageHref, rememberLanguage } = await import('@/components/language')
    expect(languageHref('en')).toBe('/topics/4/a-topic?page=2#post-31')
    expect(languageHref('zh-Hant')).toBe('/zh-Hant/topics/4/a-topic?page=2#post-31')
    rememberLanguage('de')
    expect(cookies[0]).toContain('kh_locale=de; Path=/')
  })
  it('lists the 26 languages by their own names, without leaving a visitor out', async () => {
    await openPage({ signedIn: false, member: null, csrf: null })
    const { default: HeaderActions } = await import('@/components/header-actions')
    const host = document.body.appendChild(document.createElement('div'))
    const dispose = render(() => <HeaderActions />, host)
    host.querySelector<HTMLButtonElement>('button[aria-label^="Language"]')!.click()
    const links = host.querySelectorAll<HTMLAnchorElement>('.kf-languages a')
    expect(links).toHaveLength(26)
    expect(host.querySelector('.kf-languages [aria-current]')?.textContent).toBe('English')
    expect(host.querySelector('a[href^="/auth/start?return_to="]')?.textContent).toBe('Sign in')
    // Escape closes the list and gives the focus back.
    links[0].dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    expect(host.querySelector('.kf-languages')).toBeNull()
    expect(document.activeElement?.getAttribute('aria-label')).toMatch(/^Language/)
    dispose()
  })
})

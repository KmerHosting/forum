import { Translate } from '@/carbon/icons'

// Square flag image (flag-icons, 1x1 set) for a language. The shared locale list stores the flag
// as an emoji; its two regional indicator letters are the country code.
export function flagCountry(emoji: string | undefined) {
  if (!emoji) return null
  const letters = Array.from(emoji, (char) => char.codePointAt(0) ?? 0)
    .filter((code) => code >= 0x1f1e6 && code <= 0x1f1ff)
    .map((code) => String.fromCharCode(code - 0x1f1e6 + 97))
  return letters.length === 2 ? letters.join('') : null
}

export function LanguageFlag(props: { emoji?: string }) {
  const country = () => flagCountry(props.emoji)
  return country()
    ? <span class={`kf-language-flag kf-language-flag--${country()}`} aria-hidden="true" />
    : <Translate size={20} aria-hidden="true" />
}

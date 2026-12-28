import { fullDate, shortDate } from '@/components/time'

export function DateText(props: { at: string }) {
  const at = () => new Date(props.at)
  return <time datetime={props.at} title={fullDate(at())}>{shortDate(at())}</time>
}

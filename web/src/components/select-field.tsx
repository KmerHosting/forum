import { createEffect, For, on } from 'solid-js'
import { Select, SelectItem, type SelectProps } from '@/carbon/form'

/** Carbon Select with its options as data. The value is set after the options exist: a select
 *  ignores a value it has no option for. */
export function SelectField(props: Omit<SelectProps, 'children' | 'value' | 'onChange' | 'ref'> & { value: string; options: Array<{ value: string; text: string }>; onChoose: (value: string) => void }) {
  let host!: HTMLDivElement
  createEffect(on(() => [props.value, props.options] as const, ([value]) => {
    const select = host.querySelector('select')
    if (select) select.value = value
  }))
  const { options: _options, onChoose: _onChoose, ...rest } = props
  return (
    <div ref={host} class="kf-field">
      <Select {...rest} value={undefined} disabled={props.disabled} invalid={props.invalid} invalidText={props.invalidText} onChange={(event) => props.onChoose(event.currentTarget.value)}>
        <For each={props.options}>{(option) => <SelectItem value={option.value} text={option.text} />}</For>
      </Select>
    </div>
  )
}

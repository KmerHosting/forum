import { t as tr } from "@/lib/i18n";
import { createEffect, createSignal, on, Show, splitProps, type JSX } from 'solid-js';
import { ChevronDown, Close, Search as SearchIcon, WarningAltFilled, WarningFilled } from './icons';
import { cx, uid } from './util';

/** The event shape ported handlers read: `event.target.value`, `event.currentTarget`. */
export type FieldEvent<T extends HTMLElement> = Event & { target: T; currentTarget: T };

type Validation = {
  invalid?: boolean;
  invalidText?: JSX.Element;
  warn?: boolean;
  warnText?: JSX.Element;
  readOnly?: boolean;
  disabled?: boolean;
};

function normalized(id: string, props: Validation) {
  const disabled = !props.readOnly && Boolean(props.disabled);
  const invalid = !props.readOnly && !props.disabled && Boolean(props.invalid);
  const warn = !props.readOnly && !props.invalid && !props.disabled && Boolean(props.warn);
  return { disabled, invalid, warn, invalidId: `${id}-error-msg`, warnId: `${id}-warn-msg`, helperId: `${id}-helper-text` };
}

function Requirement(props: { id: string; children: JSX.Element }) {
  return (
    <div class="cds--form-requirement" id={props.id}>
      {props.children}
    </div>
  );
}

export function Form(props: JSX.FormHTMLAttributes<HTMLFormElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return <form {...rest} class={cx('cds--form', local.class)} />;
}

export type TextInputProps = Validation &
  Omit<JSX.InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'size'> & {
    id: string;
    labelText?: JSX.Element;
    hideLabel?: boolean;
    helperText?: JSX.Element;
    size?: 'sm' | 'md' | 'lg';
    inline?: boolean;
    light?: boolean;
    enableCounter?: boolean;
    maxCount?: number;
    onChange?: (event: FieldEvent<HTMLInputElement>) => void;
    ref?: HTMLInputElement | ((el: HTMLInputElement) => void);
    /** A 16px icon drawn inside the field, before the text (KmerHosting addition). */
    leadingIcon?: JSX.Element;
  };

/** Carbon TextInput. `onChange` fires on every keystroke, like React's. */
export function TextInput(props: TextInputProps) {
  const [local, rest] = splitProps(props, [
    'id',
    'class',
    'labelText',
    'hideLabel',
    'helperText',
    'size',
    'inline',
    'light',
    'enableCounter',
    'maxCount',
    'invalid',
    'invalidText',
    'warn',
    'warnText',
    'readOnly',
    'disabled',
    'onChange',
    'type',
    'leadingIcon',
  ]);
  const state = () => normalized(local.id, local);
  const [count, setCount] = createSignal(String(rest.value ?? '').length);
  createEffect(on(() => rest.value, (value) => setCount(String(value ?? '').length)));
  const helper = () =>
    local.helperText ? (
      <div id={state().helperId} class={cx('cds--form__helper-text', { 'cds--form__helper-text--disabled': state().disabled, 'cds--form__helper-text--inline': local.inline })}>
        {local.helperText}
      </div>
    ) : null;
  const validation = () =>
    state().invalid ? (
      <Requirement id={state().invalidId}>{local.invalidText}</Requirement>
    ) : state().warn ? (
      <Requirement id={state().warnId}>{local.warnText}</Requirement>
    ) : null;
  const labelWrapper = () => (
    <div class="cds--text-input__label-wrapper">
      <Show when={local.labelText !== undefined && local.labelText !== null}>
        <label
          for={local.id}
          class={cx('cds--label', {
            'cds--visually-hidden': local.hideLabel,
            'cds--label--disabled': state().disabled,
            'cds--label--inline': local.inline,
            [`cds--label--inline--${local.size}`]: local.inline && Boolean(local.size),
          })}
        >
          {local.labelText}
        </label>
      </Show>
      <Show when={local.enableCounter && local.maxCount}>
        <div class={cx('cds--label', { 'cds--label--disabled': local.disabled }, 'cds--text-input__label-counter')}>
          {`${count()}/${local.maxCount}`}
        </div>
      </Show>
    </div>
  );
  return (
    <div
      class={cx('cds--form-item', local.class, 'cds--text-input-wrapper', {
        'kh-field--icon': Boolean(local.leadingIcon),
        'cds--text-input-wrapper--readonly': local.readOnly,
        'cds--text-input-wrapper--light': local.light,
        'cds--text-input-wrapper--inline': local.inline,
        'cds--text-input-wrapper--inline--invalid': local.inline && state().invalid,
      })}
    >
      <Show when={local.inline} fallback={labelWrapper()}>
        <div class="cds--text-input__label-helper-wrapper">{labelWrapper()}</div>
      </Show>
      <div class={cx('cds--text-input__field-outer-wrapper', { 'cds--text-input__field-outer-wrapper--inline': local.inline })}>
        <div class={cx('cds--text-input__field-wrapper', { 'cds--text-input__field-wrapper--warning': state().warn })} data-invalid={state().invalid || undefined}>
          <Show when={local.leadingIcon}>
            <span class="kh-field-icon" aria-hidden="true">{local.leadingIcon}</span>
          </Show>
          <input
            {...rest}
            id={local.id}
            type={local.type ?? 'text'}
            title={rest.placeholder}
            disabled={state().disabled}
            readOnly={local.readOnly}
            maxLength={local.enableCounter ? local.maxCount : rest.maxLength}
            class={cx('cds--text-input', {
              'cds--text-input--light': local.light,
              'cds--text-input--invalid': state().invalid,
              'cds--text-input--warning': state().warn,
              [`cds--text-input--${local.size}`]: Boolean(local.size),
              [`cds--layout--size-${local.size}`]: Boolean(local.size),
            })}
            data-invalid={state().invalid || undefined}
            aria-invalid={state().invalid || undefined}
            aria-describedby={state().invalid ? state().invalidId : state().warn ? state().warnId : local.helperText ? state().helperId : rest['aria-describedby']}
            onInput={(event) => {
              if (state().disabled) return;
              setCount(event.currentTarget.value.length);
              local.onChange?.(event as unknown as FieldEvent<HTMLInputElement>);
            }}
          />
          <Show when={state().invalid}>
            <WarningFilled class="cds--text-input__invalid-icon" />
          </Show>
          <Show when={state().warn}>
            <WarningAltFilled class="cds--text-input__invalid-icon cds--text-input__invalid-icon--warning" />
          </Show>
          <span class="cds--text-input__counter-alert" role="alert" aria-live="assertive" aria-atomic="true" />
        </div>
        <Show when={!local.inline}>{validation() || helper()}</Show>
      </div>
      <Show when={local.inline}>
        <div class="cds--text-input__label-helper-wrapper">{validation() || helper()}</div>
      </Show>
    </div>
  );
}

export type TextAreaProps = Validation &
  Omit<JSX.TextareaHTMLAttributes<HTMLTextAreaElement>, 'onChange'> & {
    id: string;
    labelText?: JSX.Element;
    hideLabel?: boolean;
    helperText?: JSX.Element;
    light?: boolean;
    enableCounter?: boolean;
    maxCount?: number;
    onChange?: (event: FieldEvent<HTMLTextAreaElement>) => void;
  };

export function TextArea(props: TextAreaProps) {
  const [local, rest] = splitProps(props, [
    'id',
    'class',
    'labelText',
    'hideLabel',
    'helperText',
    'light',
    'enableCounter',
    'maxCount',
    'invalid',
    'invalidText',
    'warn',
    'warnText',
    'readOnly',
    'disabled',
    'onChange',
    'rows',
    'cols',
  ]);
  const state = () => normalized(local.id, local);
  const [count, setCount] = createSignal(String(rest.value ?? '').length);
  createEffect(on(() => rest.value, (value) => setCount(String(value ?? '').length)));
  return (
    <div class={cx('cds--form-item', local.class)}>
      <div class="cds--text-area__label-wrapper">
        <Show when={local.labelText !== undefined && local.labelText !== null}>
          <label for={local.id} class={cx('cds--label', { 'cds--visually-hidden': local.hideLabel, 'cds--label--disabled': state().disabled })}>
            {local.labelText}
          </label>
        </Show>
        <Show when={local.enableCounter && local.maxCount}>
          <div class={cx('cds--label', { 'cds--label--disabled': state().disabled }, 'cds--text-area__label-counter')}>{`${count()}/${local.maxCount}`}</div>
        </Show>
      </div>
      <div
        class={cx('cds--text-area__wrapper', {
          'cds--text-area__wrapper--cols': Boolean(local.cols),
          'cds--text-area__wrapper--readonly': local.readOnly,
          'cds--text-area__wrapper--warn': state().warn,
        })}
        data-invalid={state().invalid || undefined}
      >
        <Show when={state().invalid}>
          <WarningFilled class="cds--text-area__invalid-icon" />
        </Show>
        <Show when={state().warn}>
          <WarningAltFilled class="cds--text-area__invalid-icon cds--text-area__invalid-icon--warning" />
        </Show>
        <textarea
          {...rest}
          id={local.id}
          rows={local.rows ?? 4}
          cols={local.cols}
          readOnly={local.readOnly}
          disabled={state().disabled}
          maxLength={local.enableCounter ? local.maxCount : rest.maxLength}
          class={cx('cds--text-area', { 'cds--text-area--light': local.light, 'cds--text-area--invalid': state().invalid, 'cds--text-area--warn': state().warn })}
          aria-invalid={state().invalid || undefined}
          aria-describedby={state().invalid ? state().invalidId : state().warn ? state().warnId : local.helperText ? state().helperId : undefined}
          onInput={(event) => {
            if (state().disabled) return;
            setCount(event.currentTarget.value.length);
            local.onChange?.(event as unknown as FieldEvent<HTMLTextAreaElement>);
          }}
        />
        <span class="cds--text-area__counter-alert" role="alert" aria-live="assertive" aria-atomic="true" />
      </div>
      <Show
        when={state().invalid || state().warn}
        fallback={
          <Show when={local.helperText}>
            <div id={state().helperId} class={cx('cds--form__helper-text', { 'cds--form__helper-text--disabled': state().disabled })}>
              {local.helperText}
            </div>
          </Show>
        }
      >
        <Requirement id={state().invalid ? state().invalidId : state().warnId}>{state().invalid ? local.invalidText : local.warnText}</Requirement>
      </Show>
    </div>
  );
}

export type SelectProps = Validation &
  Omit<JSX.SelectHTMLAttributes<HTMLSelectElement>, 'onChange' | 'size'> & {
    id: string;
    labelText?: JSX.Element;
    hideLabel?: boolean;
    helperText?: JSX.Element;
    inline?: boolean;
    light?: boolean;
    size?: 'sm' | 'md' | 'lg';
    onChange?: (event: FieldEvent<HTMLSelectElement>) => void;
    children?: JSX.Element;
  };

export function Select(props: SelectProps) {
  const [local, rest] = splitProps(props, [
    'id',
    'class',
    'labelText',
    'hideLabel',
    'helperText',
    'inline',
    'light',
    'size',
    'invalid',
    'invalidText',
    'warn',
    'warnText',
    'readOnly',
    'disabled',
    'onChange',
    'children',
  ]);
  const state = () => normalized(local.id, local);
  const input = () => (
    <>
      <select
        {...rest}
        id={local.id}
        class="cds--select-input"
        disabled={state().disabled}
        aria-invalid={state().invalid || undefined}
        aria-describedby={state().invalid ? state().invalidId : state().warn ? state().warnId : local.helperText ? state().helperId : undefined}
        aria-readonly={local.readOnly || undefined}
        onChange={(event) => {
          if (!state().disabled && !local.readOnly) local.onChange?.(event as unknown as FieldEvent<HTMLSelectElement>);
        }}
      >
        {local.children}
      </select>
      <ChevronDown class="cds--select__arrow" />
      <Show when={state().invalid}>
        <WarningFilled class="cds--select__invalid-icon" />
      </Show>
      <Show when={state().warn}>
        <WarningAltFilled class="cds--select__invalid-icon cds--select__invalid-icon--warning" />
      </Show>
    </>
  );
  const message = () =>
    state().invalid ? (
      <Requirement id={state().invalidId}>{local.invalidText}</Requirement>
    ) : state().warn ? (
      <Requirement id={state().warnId}>{local.warnText}</Requirement>
    ) : local.helperText ? (
      <div id={state().helperId} class={cx('cds--form__helper-text', { 'cds--form__helper-text--disabled': state().disabled })}>
        {local.helperText}
      </div>
    ) : null;
  return (
    <div class={cx('cds--form-item', local.class)}>
      <div
        class={cx('cds--select', {
          'cds--select--inline': local.inline,
          'cds--select--light': local.light,
          'cds--select--invalid': state().invalid,
          'cds--select--disabled': state().disabled,
          'cds--select--readonly': local.readOnly,
          'cds--select--warning': state().warn,
          [`cds--select--${local.size}`]: Boolean(local.size),
          [`cds--layout--size-${local.size}`]: Boolean(local.size),
        })}
      >
        <Show when={local.labelText !== undefined && local.labelText !== null}>
          <label for={local.id} class={cx('cds--label', { 'cds--visually-hidden': local.hideLabel, 'cds--label--disabled': state().disabled })}>
            {local.labelText}
          </label>
        </Show>
        <Show
          when={local.inline}
          fallback={
            <>
              <div class="cds--select-input__wrapper" data-invalid={state().invalid || undefined}>
                {input()}
              </div>
              {message()}
            </>
          }
        >
          <div class="cds--select-input--inline__wrapper">
            <div class="cds--select-input__wrapper" data-invalid={state().invalid || undefined}>
              {input()}
            </div>
            {message()}
          </div>
        </Show>
      </div>
    </div>
  );
}

export function SelectItem(props: { value: string | number; text: string; disabled?: boolean; hidden?: boolean; class?: string }) {
  return (
    <option class={cx('cds--select-option', props.class)} value={props.value} disabled={props.disabled} hidden={props.hidden}>
      {props.text}
    </option>
  );
}

export type CheckboxProps = Validation & {
  'data-kh-track'?: string;
  id: string;
  labelText: JSX.Element;
  hideLabel?: boolean;
  helperText?: JSX.Element;
  checked?: boolean;
  defaultChecked?: boolean;
  indeterminate?: boolean;
  name?: string;
  value?: string;
  title?: string;
  class?: string;
  onChange?: (event: Event, data: { checked: boolean; id: string }) => void;
};

export function Checkbox(props: CheckboxProps) {
  const state = () => normalized(props.id, props);
  let input!: HTMLInputElement;
  createEffect(() => {
    if (input) input.indeterminate = Boolean(props.indeterminate);
  });
  return (
    <div
      class={cx('cds--form-item', 'cds--checkbox-wrapper', props.class, {
        'cds--checkbox-wrapper--readonly': props.readOnly,
        'cds--checkbox-wrapper--invalid': state().invalid,
        'cds--checkbox-wrapper--warning': state().warn,
      })}
    >
      <input
        ref={input}
        type="checkbox"
        data-kh-track={props['data-kh-track']}
        class="cds--checkbox"
        id={props.id}
        name={props.name}
        value={props.value}
        checked={props.checked ?? props.defaultChecked ?? false}
        disabled={state().disabled}
        aria-readonly={props.readOnly || undefined}
        aria-describedby={props.helperText ? state().helperId : undefined}
        onChange={(event) => {
          if (props.readOnly) {
            event.currentTarget.checked = Boolean(props.checked);
            return;
          }
          props.onChange?.(event, { checked: event.currentTarget.checked, id: props.id });
          // Controlled: keep the box in the state the owner decides.
          if (props.checked !== undefined) event.currentTarget.checked = Boolean(props.checked);
        }}
      />
      <label for={props.id} class="cds--checkbox-label" title={props.title}>
        <span class={cx('cds--checkbox-label-text', { 'cds--visually-hidden': props.hideLabel })}>{props.labelText}</span>
      </label>
      <div class="cds--checkbox__validation-msg">
        <Show when={state().invalid}>
          <WarningFilled class="cds--checkbox__invalid-icon" />
          <div class="cds--form-requirement">{props.invalidText}</div>
        </Show>
        <Show when={state().warn}>
          <WarningAltFilled class="cds--checkbox__invalid-icon cds--checkbox__invalid-icon--warning" />
          <div class="cds--form-requirement">{props.warnText}</div>
        </Show>
      </div>
      <Show when={props.helperText && !state().invalid && !state().warn}>
        <div id={state().helperId} class="cds--form__helper-text">
          {props.helperText}
        </div>
      </Show>
    </div>
  );
}

type ToggleTrack = {
  'data-kh-track'?: string;
  'data-kh-notrack'?: boolean;
};
export type ToggleProps = ToggleTrack & {
  id: string;
  labelText?: JSX.Element;
  hideLabel?: boolean;
  labelA?: string;
  labelB?: string;
  toggled?: boolean;
  defaultToggled?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  size?: 'sm' | 'md';
  class?: string;
  'aria-labelledby'?: string;
  onToggle?: (checked: boolean) => void;
  onClick?: (event: MouseEvent) => void;
};

export function Toggle(props: ToggleProps) {
  const [inner, setInner] = createSignal(Boolean(props.defaultToggled));
  const checked = () => props.toggled ?? inner();
  const labelId = () => `${props.id}_label`;
  const isSm = () => props.size === 'sm';
  return (
    <div class={cx('cds--toggle', props.class, { 'cds--toggle--disabled': props.disabled, 'cds--toggle--readonly': props.readOnly })}>
      <button
        type="button"
        data-kh-track={props['data-kh-track']}
        data-kh-notrack={props['data-kh-notrack'] ? '' : undefined}
        id={props.id}
        class="cds--toggle__button"
        role="switch"
        aria-checked={checked()}
        aria-labelledby={props['aria-labelledby'] ?? (props.labelText ? labelId() : undefined)}
        disabled={props.disabled}
        onClick={(event) => {
          if (props.readOnly) return;
          const next = !checked();
          setInner(next);
          props.onToggle?.(next);
          props.onClick?.(event);
        }}
      />
      <label id={labelId()} for={props.id} class="cds--toggle__label">
        <Show when={props.labelText}>
          <span class={cx('cds--toggle__label-text', { 'cds--visually-hidden': props.hideLabel })}>{props.labelText}</span>
        </Show>
        <div class={cx('cds--toggle__appearance', { 'cds--toggle__appearance--sm': isSm() })}>
          <div class={cx('cds--toggle__switch', { 'cds--toggle__switch--checked': checked() })}>
            <Show when={isSm() && !props.readOnly}>
              <svg aria-hidden="true" version="1.1" viewBox="0 0 6 5" class="cds--toggle__check">
                <path d="M2.2 2.7L5 0 6 1 2.2 5 0 2.7 1 1.5z" />
              </svg>
            </Show>
          </div>
          <Show when={!(props.hideLabel && !props.labelA && !props.labelB) && (props.labelA ?? 'Off') !== ''}>
            <span class="cds--toggle__text" aria-hidden="true">
              {checked() ? props.labelB ?? tr('carbon.on') : props.labelA ?? tr('carbon.off')}
            </span>
          </Show>
        </div>
      </label>
    </div>
  );
}

export type SearchProps = Omit<JSX.InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'size'> & {
  labelText: JSX.Element;
  size?: 'sm' | 'md' | 'lg';
  light?: boolean;
  closeButtonLabelText?: string;
  onChange?: (event: FieldEvent<HTMLInputElement> | { target: { value: string } }) => void;
  onClear?: () => void;
};

export function Search(props: SearchProps) {
  const [local, rest] = splitProps(props, ['id', 'class', 'labelText', 'size', 'light', 'closeButtonLabelText', 'onChange', 'onClear', 'disabled', 'placeholder']);
  const id = local.id ?? uid('search');
  let input!: HTMLInputElement;
  const [empty, setEmpty] = createSignal(!String(rest.value ?? ''));
  createEffect(on(() => rest.value, (value) => setEmpty(!String(value ?? ''))));
  return (
    <div
      role="search"
      aria-label={typeof local.placeholder === 'string' ? local.placeholder : undefined}
      class={cx(
        {
          'cds--search': true,
          [`cds--search--${local.size ?? 'md'}`]: true,
          'cds--search--light': local.light,
          'cds--search--disabled': local.disabled,
        },
        local.class,
      )}
    >
      <div class="cds--search-magnifier" tabIndex={-1} onClick={() => input.focus()}>
        <SearchIcon class="cds--search-magnifier-icon" />
      </div>
      <label id={`${id}-search`} for={id} class="cds--label">
        {local.labelText}
      </label>
      <input
        {...rest}
        ref={input}
        role="searchbox"
        type="text"
        autocomplete="off"
        class="cds--search-input"
        id={id}
        placeholder={local.placeholder}
        disabled={local.disabled}
        onInput={(event) => {
          setEmpty(!event.currentTarget.value);
          local.onChange?.(event as unknown as FieldEvent<HTMLInputElement>);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && event.currentTarget.value) {
            event.stopPropagation();
            event.currentTarget.value = '';
            setEmpty(true);
            local.onChange?.({ target: { value: '' } });
            local.onClear?.();
          }
        }}
      />
      <button
        aria-label={local.closeButtonLabelText ?? tr('carbon.clear_search')}
        class={cx('cds--search-close', { 'cds--search-close--hidden': empty() })}
        disabled={local.disabled}
        type="button"
        onClick={() => {
          input.value = '';
          setEmpty(true);
          local.onChange?.({ target: { value: '' } });
          local.onClear?.();
          input.focus();
        }}
      >
        <Close />
      </button>
    </div>
  );
}

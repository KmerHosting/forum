import { t as tr } from "@/lib/i18n";
import { createContext, createEffect, createSignal, on, onCleanup, onMount, Show, splitProps, useContext, type JSX } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import type { CarbonIcon } from './icon';
import { CheckmarkFilled, Close, ErrorFilled } from './icons';
import { cx } from './util';

type DivProps = JSX.HTMLAttributes<HTMLDivElement>;

/* ---------- Tags, links, loading ---------- */

export type TagType = 'red' | 'magenta' | 'purple' | 'blue' | 'cyan' | 'teal' | 'green' | 'gray' | 'cool-gray' | 'warm-gray' | 'high-contrast' | 'outline';

export function DismissibleTag(props: {
  class?: string;
  'data-kh-track'?: string;
  text: string;
  type?: TagType;
  size?: 'sm' | 'md' | 'lg';
  disabled?: boolean;
  title?: string;
  dismissTooltipLabel?: string;
  renderIcon?: CarbonIcon;
  onClose?: (event: MouseEvent) => void;
}) {
  const label = () => props.title ?? tr('carbon.dismiss');
  return (
    <div
      class={cx('cds--tag', 'cds--tag--filter', props.class, {
        'cds--tag--disabled': props.disabled,
        [`cds--tag--${props.size}`]: Boolean(props.size),
        [`cds--layout--size-${props.size}`]: Boolean(props.size),
        [`cds--tag--${props.type}`]: Boolean(props.type),
      })}
    >
      <Show when={props.renderIcon && props.size !== 'sm'}>
        <div class="cds--tag__custom-icon">
          <Dynamic component={props.renderIcon!} />
        </div>
      </Show>
      <div class="cds--interactive--tag-children">
        <span title={props.text} class="cds--tag__label">
          {props.text}
        </span>
        <span class="cds--popover-container cds--popover--caret cds--popover--high-contrast cds--popover--bottom cds--tooltip cds--icon-tooltip cds--tag-label-tooltip">
          <div class="cds--tooltip-trigger__wrapper">
            <button
              type="button"
              data-kh-track={props['data-kh-track']}
              class="cds--tag__close-icon"
              disabled={props.disabled}
              aria-label={label()}
              onClick={(event) => {
                event.stopPropagation();
                props.onClose?.(event);
              }}
            >
              <Close />
            </button>
          </div>
        </span>
      </div>
    </div>
  );
}

export function Loading(props: { active?: boolean; class?: string; withOverlay?: boolean; small?: boolean; description?: string }) {
  const active = () => props.active ?? true;
  const description = () => props.description ?? tr('carbon.loading');
  const spinner = () => (
    <div aria-atomic="true" aria-live={active() ? 'assertive' : 'off'} class={cx(props.class, 'cds--loading', { 'cds--loading--small': props.small, 'cds--loading--stop': !active() })}>
      <svg class="cds--loading__svg" viewBox="0 0 100 100" role="img" aria-label={description()}>
        <title>{description()}</title>
        <Show when={props.small}>
          <circle class="cds--loading__background" cx="50%" cy="50%" r="42" />
        </Show>
        <circle class="cds--loading__stroke" cx="50%" cy="50%" r={props.small ? '42' : '44'} />
      </svg>
    </div>
  );
  return (
    <Show when={props.withOverlay ?? true} fallback={spinner()}>
      <div class={cx('cds--loading-overlay', { 'cds--loading-overlay--stop': !active() })}>{spinner()}</div>
    </Show>
  );
}

export function InlineLoading(props: DivProps & { status?: 'inactive' | 'active' | 'finished' | 'error'; description?: JSX.Element; iconDescription?: string; onSuccess?: () => void; successDelay?: number }) {
  const [local, rest] = splitProps(props, ['class', 'status', 'description', 'iconDescription', 'onSuccess', 'successDelay']);
  const status = () => local.status ?? 'active';
  let timer: number | undefined;
  onCleanup(() => window.clearTimeout(timer));
  createEffect(
    on(status, (value) => {
      window.clearTimeout(timer);
      if (value === 'finished') timer = window.setTimeout(() => local.onSuccess?.(), local.successDelay ?? 1500);
    }),
  );
  return (
    <div {...rest} class={cx('cds--inline-loading', local.class)} aria-live={rest['aria-live'] ?? (status() === 'inactive' ? 'off' : 'assertive')}>
      <Show when={status() !== 'inactive'}>
        <div class="cds--inline-loading__animation">
          <Show when={status() === 'error'}>
            <ErrorFilled class="cds--inline-loading--error" title={local.iconDescription ?? status()} />
          </Show>
          <Show when={status() === 'finished'}>
            <CheckmarkFilled class="cds--inline-loading__checkmark-container" title={local.iconDescription ?? status()} />
          </Show>
          <Show when={status() === 'active'}>
            <Loading small description={local.iconDescription ?? tr('carbon.loading')} withOverlay={false} active />
          </Show>
        </div>
      </Show>
      <Show when={local.description}>
        <div class="cds--inline-loading__text">{local.description}</div>
      </Show>
    </div>
  );
}

/* ---------- ContentSwitcher ---------- */

type SwitchEvent = { index: number; name?: string | number; text?: string; key?: string };
type SwitcherContextValue = { selected: () => number; choose: (event: SwitchEvent, fromKey: boolean) => void; count: () => number };
const SwitcherContext = createContext<SwitcherContextValue>();

export function ContentSwitcher(props: Omit<DivProps, 'onChange'> & { selectedIndex?: number; size?: 'sm' | 'md' | 'lg'; light?: boolean; lowContrast?: boolean; onChange: (event: SwitchEvent) => void }) {
  const [local, rest] = splitProps(props, ['class', 'selectedIndex', 'size', 'light', 'lowContrast', 'onChange', 'children']);
  const [selected, setSelected] = createSignal(local.selectedIndex ?? 0);
  createEffect(on(() => local.selectedIndex ?? 0, (value) => setSelected(value), { defer: true }));
  const current = selected;
  let container: HTMLDivElement | undefined;
  const buttons = () => (container ? Array.from(container.querySelectorAll<HTMLButtonElement>(':scope > .cds--content-switcher-btn')) : []);
  const choose = (event: SwitchEvent, fromKey: boolean) => {
    const all = buttons();
    if (fromKey && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
      const next = event.key === 'ArrowRight' ? (event.index + 1) % all.length : (event.index - 1 + all.length) % all.length;
      const target = all[next];
      target?.focus();
      setSelected(next);
      local.onChange({ ...event, index: next, name: target?.dataset.switchName, text: target?.dataset.switchText });
      return;
    }
    if (current() !== event.index && (!fromKey || event.key === 'Enter' || event.key === ' ')) {
      setSelected(event.index);
      all[event.index]?.focus();
      local.onChange(event);
    }
  };
  return (
    <div
      {...rest}
      ref={container}
      class={cx('cds--content-switcher', local.class, {
        'cds--content-switcher--light': local.light,
        [`cds--content-switcher--${local.size}`]: Boolean(local.size),
        [`cds--layout--size-${local.size}`]: Boolean(local.size),
        'cds--content-switcher--low-contrast': local.lowContrast,
      })}
      role="tablist"
    >
      <SwitcherContext.Provider value={{ selected: current, choose, count: () => buttons().length }}>{local.children}</SwitcherContext.Provider>
    </div>
  );
}

export function Switch(props: { name?: string | number; text?: string; disabled?: boolean; class?: string; children?: JSX.Element; onClick?: (event: SwitchEvent) => void }) {
  const switcher = useContext(SwitcherContext);
  let button: HTMLButtonElement | undefined;
  const [index, setIndex] = createSignal(-1);
  onMount(() => {
    if (button?.parentElement) setIndex(Array.from(button.parentElement.querySelectorAll(':scope > .cds--content-switcher-btn')).indexOf(button));
  });
  const selected = () => index() >= 0 && switcher?.selected() === index();
  return (
    <button
      ref={button}
      type="button"
      role="tab"
      tabIndex={selected() ? 0 : -1}
      aria-selected={selected()}
      data-switch-name={props.name === undefined ? undefined : String(props.name)}
      data-switch-text={props.text}
      class={cx(props.class, 'cds--content-switcher-btn', { 'cds--content-switcher--selected': selected() })}
      disabled={props.disabled}
      onClick={(event) => {
        event.preventDefault();
        const detail = { index: index(), name: props.name, text: props.text };
        switcher?.choose(detail, false);
        props.onClick?.(detail);
      }}
      onKeyDown={(event) => switcher?.choose({ index: index(), name: props.name, text: props.text, key: event.key }, true)}
    >
      <span class="cds--content-switcher__label" title={props.text}>
        {props.text !== undefined ? props.text : props.children}
      </span>
    </button>
  );
}

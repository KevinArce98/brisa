const root = document.documentElement;
const named: Record<string, string> = {
  Meta: 'cmd',
  Shift: 'shift',
  Alt: 'opt',
  Control: 'ctrl',
  Enter: 'return',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
  Escape: 'esc',
  ' ': 'space',
};
const held = new Set<string>();

function keyId(event: KeyboardEvent) {
  if (event.code.startsWith('Key')) return event.code.slice(3).toLowerCase();
  if (event.code.startsWith('Digit')) return event.code.slice(5);
  return named[event.key] ?? null;
}

function mirror(id: string, down: boolean) {
  document.querySelectorAll(`[data-key="${CSS.escape(id)}"]`).forEach((key) => key.classList.toggle('is-down', down));
}

function releaseAll() {
  held.forEach((id) => mirror(id, false));
  held.clear();
}

function isTyping(target: EventTarget | null) {
  return target instanceof HTMLElement && target.matches('input, textarea, [contenteditable]');
}

function blocks() {
  return [...document.querySelectorAll<HTMLElement>('main > [id]')];
}

function jump(direction: 1 | -1) {
  const list = blocks();
  const line = innerHeight * 0.35;
  const current = list.findLastIndex((block) => block.getBoundingClientRect().top <= line);
  const target = list[Math.max(0, Math.min(list.length - 1, current + direction))];
  target?.scrollIntoView();
}

export function setTheme(id: string, origin?: Element | null) {
  if (root.dataset.theme === id) return;
  const apply = () => {
    root.dataset.theme = id;
    localStorage.setItem('brisa-theme', id);
    syncControls();
    document.dispatchEvent(new CustomEvent('brisa:theme', { detail: id }));
  };
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (!document.startViewTransition || still) return apply();
  const box = origin?.getBoundingClientRect();
  const x = box ? box.left + box.width / 2 : innerWidth / 2;
  const y = box ? box.top + box.height / 2 : innerHeight / 2;
  const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  root.classList.add('theme-switch');
  const transition = document.startViewTransition(apply);
  transition.ready.then(() => {
    root.animate(
      { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${radius}px at ${x}px ${y}px)`] },
      { duration: 850, easing: 'cubic-bezier(0.16, 1, 0.3, 1)', pseudoElement: '::view-transition-new(root)' },
    );
  });
  transition.finished.finally(() => root.classList.remove('theme-switch'));
}

function setCursor(shape: string) {
  root.dataset.cursor = shape;
  localStorage.setItem('brisa-cursor', shape);
  syncControls();
}

function syncControls() {
  const theme = root.dataset.theme ?? 'bruma';
  const cursor = root.dataset.cursor ?? 'bar';
  document.querySelectorAll<HTMLElement>('[data-action^="theme:"][aria-pressed]').forEach((control) => {
    control.setAttribute('aria-pressed', String(control.dataset.action === `theme:${theme}`));
  });
  document.querySelectorAll<HTMLElement>('[data-action^="cursor:"]').forEach((control) => {
    control.setAttribute('aria-pressed', String(control.dataset.action === `cursor:${cursor}`));
  });
}

interface PaletteElement extends HTMLElement {
  toggle(): void;
  isOpen: boolean;
}

function palette() {
  return document.querySelector<PaletteElement>('brisa-palette');
}

export function run(action: string, origin?: Element | null) {
  const [name, value = ''] = action.split(/:(.*)/);
  if (name === 'palette') palette()?.toggle();
  if (name === 'goto') document.querySelector(value)?.scrollIntoView();
  if (name === 'theme') setTheme(value, origin);
  if (name === 'cursor') setCursor(value);
  if (name === 'split') {
    const stage = document.querySelector('brisa-panes');
    if (!stage) return;
    const box = stage.getBoundingClientRect();
    if (box.top > innerHeight * 0.6 || box.bottom < innerHeight * 0.4) document.querySelector('#panes')?.scrollIntoView();
    stage.dispatchEvent(new CustomEvent('brisa:split', { detail: value }));
  }
}

document.addEventListener('keydown', (event) => {
  const id = keyId(event);
  if (id && !held.has(id)) {
    held.add(id);
    mirror(id, true);
  }
  if (!event.metaKey || event.altKey || event.ctrlKey) return;
  if (event.shiftKey && event.code === 'KeyP') {
    event.preventDefault();
    run('palette');
  } else if (event.code === 'KeyD') {
    event.preventDefault();
    palette()?.isOpen && palette()?.toggle();
    run(event.shiftKey ? 'split:down' : 'split:right');
  } else if (!event.shiftKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown') && !isTyping(event.target) && !palette()?.isOpen) {
    event.preventDefault();
    jump(event.key === 'ArrowDown' ? 1 : -1);
  }
});

document.addEventListener('keyup', (event) => {
  if (event.key === 'Meta') return releaseAll();
  const id = keyId(event);
  if (!id) return;
  held.delete(id);
  mirror(id, false);
});

addEventListener('blur', releaseAll);

document.addEventListener('click', (event) => {
  const control = (event.target as Element).closest<HTMLElement>('[data-action]');
  if (!control) return;
  control.querySelectorAll('.chord .key').forEach((key) => {
    key.classList.add('is-down');
    setTimeout(() => key.classList.remove('is-down'), 160);
  });
  run(control.dataset.action!, control);
});

document.addEventListener('astro:page-load', syncControls);

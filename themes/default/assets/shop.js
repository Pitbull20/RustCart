// Everything works without this file. It only saves reloading the page and a few clicks.

/** The page that is being asked for. A newer request makes the older one needless. */
let asked;
/** Takes the same page from another address and replaces only the parts that differ, so that nothing jumps. */
async function swap(url) {
  asked?.abort();
  asked = new AbortController();
  const answer = await fetch(url, { headers: { accept: 'text/html' }, signal: asked.signal });
  if (!answer.ok) throw new Error(String(answer.status));
  const page = new DOMParser().parseFromString(await answer.text(), 'text/html');
  const parts = [...document.querySelectorAll('[data-swap]')].map((old) => [old, page.querySelector(`[data-swap="${old.dataset.swap}"]`)]);
  if (!parts.length || parts.some(([, fresh]) => !fresh)) throw new Error('the page is different');
  const back = holdFocus();
  replacing = true;
  for (const [old, fresh] of parts) {
    // The announced element has to stay, or a screen reader would not notice that something has changed.
    const live = old.querySelector('[aria-live]');
    const next = fresh.querySelector('[aria-live]');
    if (live && next) {
      if (live.innerHTML !== next.innerHTML) live.innerHTML = next.innerHTML;
      next.replaceWith(live);
    }
    keepGallery(old, fresh);
    keepFilters(old, fresh);
    old.replaceWith(fresh);
  }
  replacing = false;
  document.title = page.title;
  back();
}
/** Browsers say that a field has been changed and left when it is taken away together with its part of the page. */
let replacing = false;
/** Where the visitor is now, not when they have asked: while the answer was on its way, they may have gone on typing. */
function holdFocus() {
  const was = document.activeElement;
  const field = was?.closest('.filters') && was.name ? was : null;
  if (!field) {
    // A chip that has been taken away leaves its place to the next one, or to the button that opens filters.
    const inside = was?.closest('[data-swap="listing"]');
    return () => inside && document.querySelector('.chips a, .order a')?.focus({ preventScroll: true });
  }
  const { name, value, type } = field;
  const typed = type !== 'checkbox' && value !== field.defaultValue;
  const place = type === 'checkbox' ? null : [field.selectionStart, field.selectionEnd];
  return () => {
    const same = [...document.querySelectorAll('.filters input')].find((i) => i.name === name && (i.type !== 'checkbox' || i.value === value));
    if (!same) return;
    if (typed) same.value = value;
    same.focus({ preventScroll: true });
    if (place) same.setSelectionRange(...place);
  };
}
/** The same first photo: the gallery stays where the visitor has scrolled it. */
function keepGallery(old, fresh) {
  const [was, now] = [old.querySelector('.gallery'), fresh.querySelector('.gallery')];
  if (was && now && was.querySelector('.stage img')?.getAttribute('src') === now.querySelector('.stage img')?.getAttribute('src')) now.replaceWith(was);
}
/** What is open stays open. */
function keepFilters(old, fresh) {
  const [was, now] = [old.querySelector('.filters'), fresh.querySelector('.filters')];
  if (!was || !now) return;
  now.classList.toggle('open', was.matches('.open, :target'));
  for (const d of was.querySelectorAll('details[data-group]')) {
    const same = now.querySelector(`details[data-group="${CSS.escape(d.dataset.group)}"]`);
    if (same) same.open = d.open;
  }
}
const leave = (url) => (error) => error.name === 'AbortError' || location.assign(url);

/** Another variant of a product. */
async function choose(link) {
  const spoken = link.textContent.trim();
  await swap(link.href);
  history.replaceState(null, '', link.href);
  [...document.querySelectorAll('[data-choice]')].find((a) => a.textContent.trim() === spoken)?.focus({ preventScroll: true });
}

/** Another order or other filters. */
let shown = location.pathname + location.search;
async function list(url, remember = true) {
  document.querySelector('[data-swap="listing"]')?.setAttribute('aria-busy', 'true');
  await swap(url);
  if (remember) history.pushState(null, '', url);
  shown = location.pathname + location.search;
}
/** Without empty fields. */
function address(form) {
  const all = new URLSearchParams([...new FormData(form)].filter(([, v]) => v.trim()));
  return form.action.split('?')[0] + (all.size ? `?${all}` : '');
}
addEventListener('popstate', () => {
  const listing = document.querySelector('[data-swap="listing"]');
  if (!listing) return;
  // What has been asked for before is of a page that has just been left.
  asked?.abort();
  listing.removeAttribute('aria-busy');
  if (location.pathname + location.search !== shown) list(location.href, false).catch(leave(location.href));
});
const apply = (form) => list(address(form)).catch(leave(address(form)));
document.addEventListener('change', (e) => {
  if (!replacing && e.target.matches?.('.filters [type="checkbox"]')) apply(e.target.form);
});
// A number is applied when it has been typed to the end. `change` does not notice what has been typed before the
// part of the page was replaced.
document.addEventListener('focusout', (e) => {
  const field = e.target;
  if (!replacing && field.matches?.('.filters [inputmode="decimal"]') && field.value.trim() !== field.defaultValue) apply(field.form);
});
document.addEventListener('submit', (e) => {
  if (!e.target.matches('.filters')) return;
  e.preventDefault();
  e.target.classList.remove('open');
  const url = address(e.target);
  const done = url === location.href.split('#')[0] ? Promise.resolve() : list(url);
  done.then(() => document.querySelector('.found')?.scrollIntoView({ block: 'start' }), leave(url));
});

/** Suggestions while somebody is typing. */
function hints(form) {
  const [field, box] = [form.elements.namedItem('q'), form.querySelector('.hints')];
  let [timer, last, turn] = [0, '', null];
  const close = () => {
    box.hidden = true;
  };
  const ask = async () => {
    const text = field.value.trim();
    if (text === last) return void (box.hidden = !box.childElementCount);
    last = text;
    turn?.abort();
    if (text.length < 2) return box.replaceChildren(), close();
    turn = new AbortController();
    const answer = await fetch(`${form.action}/suggest?${new URLSearchParams({ q: text })}`, { signal: turn.signal });
    if (!answer.ok) return box.replaceChildren(), close();
    const page = new DOMParser().parseFromString(await answer.text(), 'text/html');
    box.replaceChildren(...page.body.children);
    box.hidden = !box.childElementCount || !form.contains(document.activeElement);
  };
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(() => ask().catch(() => {}), 120);
  };
  field.addEventListener('input', soon);
  field.addEventListener('focus', soon);
  form.addEventListener('focusout', (e) => form.contains(e.relatedTarget) || close());
  // Safari does not give focus to a link that is pressed, so the field would lose it to nobody, and the list would
  // close before the click.
  box.addEventListener('mousedown', (e) => e.preventDefault());
  form.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !box.hidden) {
      e.preventDefault();
      field.focus();
      clearTimeout(timer);
      return close();
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step || box.hidden) return;
    const all = [field, ...box.querySelectorAll('a')];
    e.preventDefault();
    all[(all.indexOf(document.activeElement) + step + all.length) % all.length].focus();
  });
}
document.querySelectorAll('.search').forEach(hints);

document.addEventListener('click', (e) => {
  const plain = e.button === 0 && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey;
  const link = plain && e.target.closest?.('a');
  if (link?.matches('[data-choice]')) {
    e.preventDefault();
    choose(link).catch(leave(link.href));
  } else if (link?.matches('[data-list]')) {
    e.preventDefault();
    list(link.href).catch(leave(link.href));
  } else if (link?.matches('.open-filters')) {
    e.preventDefault();
    const filters = document.querySelector('.filters');
    if (filters.classList.toggle('open')) filters.querySelector('input:not([type="hidden"])')?.focus();
  }
  const photo = link && link.closest('.thumbs') && document.querySelector(link.hash);
  if (photo) {
    e.preventDefault();
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    photo.scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'nearest', inline: 'start' });
  }
  const slide = link?.matches('[data-slide]') && document.querySelector(link.hash);
  if (slide) {
    e.preventDefault();
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    slide.scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'nearest', inline: 'start' });
  }
  // An open menu closes when something else is touched.
  for (const d of document.querySelectorAll('details.drop[open]')) if (!d.contains(e.target)) d.open = false;
});
document.addEventListener('keydown', (e) => {
  const open = e.key === 'Escape' && document.querySelector('details.drop[open]');
  if (!open) return;
  open.open = false;
  open.querySelector('summary')?.focus();
});

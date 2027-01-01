// Everything works without this file. It only saves reloading the page and a few clicks.

/** Blocks of modules may have any classes, so nothing inside of them is taken for a part of the shop. */
const all = (selector, root = document) => [...root.querySelectorAll(selector)].filter((e) => !e.closest('.guest'));
const one = (selector, root) => all(selector, root)[0];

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
    const live = one('[aria-live]', old);
    const next = one('[aria-live]', fresh);
    if (live && next) {
      if (live.innerHTML !== next.innerHTML) live.innerHTML = next.innerHTML;
      next.replaceWith(live);
    }
    keepGallery(old, fresh);
    keepFilters(old, fresh);
    old.replaceWith(fresh);
  }
  replacing = false;
  chosen.show();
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
    return () => inside && one('.chips a, .order a')?.focus({ preventScroll: true });
  }
  const { name, value, type } = field;
  const typed = type !== 'checkbox' && value !== field.defaultValue;
  const place = type === 'checkbox' ? null : [field.selectionStart, field.selectionEnd];
  return () => {
    const same = all('.filters input').find((i) => i.name === name && (i.type !== 'checkbox' || i.value === value));
    if (!same) return;
    if (typed) same.value = value;
    same.focus({ preventScroll: true });
    if (place) same.setSelectionRange(...place);
  };
}
/** The same first photo: the gallery stays where the visitor has scrolled it. */
function keepGallery(old, fresh) {
  const [was, now] = [one('.gallery', old), one('.gallery', fresh)];
  if (was && now && was.querySelector('.stage img')?.getAttribute('src') === now.querySelector('.stage img')?.getAttribute('src')) now.replaceWith(was);
}
/** What is open stays open. */
function keepFilters(old, fresh) {
  const [was, now] = [one('.filters', old), one('.filters', fresh)];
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
  const many = () => document.querySelector('.buy input[name="qty"]');
  const typed = many()?.value !== many()?.defaultValue && many()?.value;
  await swap(link.href);
  if (typed && many()) many().value = typed;
  recount().catch(() => {});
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
  done.then(() => one('.found')?.scrollIntoView({ block: 'start' }), leave(url));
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
    const stops = [field, ...box.querySelectorAll('a')];
    e.preventDefault();
    stops[(stops.indexOf(document.activeElement) + step + stops.length) % stops.length].focus();
  });
}
all('.search').forEach(hints);

document.addEventListener('click', (e) => {
  const plain = e.button === 0 && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey;
  const near = plain && e.target.closest?.('a');
  const link = near && !near.closest('.guest') ? near : null;
  if (link?.matches('[data-choice]')) {
    e.preventDefault();
    choose(link).catch(leave(link.href));
  } else if (link?.matches('[data-list]')) {
    e.preventDefault();
    list(link.href).catch(leave(link.href));
  } else if (link?.matches('.open-filters')) {
    e.preventDefault();
    const filters = one('.filters');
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

/** Products to be put side by side. They are remembered only in this browser. */
const chosen = {
  bar: one('.chosen'),
  most: 4,
  get ids() {
    try {
      const ids = JSON.parse(localStorage.getItem('compare') ?? '[]');
      return Array.isArray(ids) ? ids.filter((id) => typeof id === 'string').slice(0, this.most) : [];
    } catch {
      return [];
    }
  },
  set ids(ids) {
    try {
      localStorage.setItem('compare', JSON.stringify(ids));
    } catch {
      // A private window may refuse. Links still work one by one.
    }
    this.show();
  },
  address: (ids) => `${chosen.bar.querySelector('a').href.split('?')[0]}${ids.length ? `?${ids.map((id) => `p=${id}`).join('&')}` : ''}`,
  toggle(id) {
    const { ids } = this;
    const there = ids.includes(id);
    if (!there && ids.length >= this.most) return void (this.bar.querySelector('[role="status"]').textContent = this.bar.dataset.most);
    this.ids = there ? ids.filter((x) => x !== id) : [...ids, id];
  },
  show() {
    if (!this.bar) return;
    const { ids } = this;
    for (const link of document.querySelectorAll('[data-compare]')) {
      const on = ids.includes(link.dataset.compare);
      link.toggleAttribute('data-chosen', on);
      link.querySelector('.say').textContent = on ? link.dataset.on : link.dataset.off;
    }
    // On the page of the comparison itself it would only repeat what is there.
    this.bar.hidden = !ids.length || !!one('.versus');
    this.bar.querySelector('.count').textContent = String(ids.length);
    this.bar.querySelector('a').href = this.address(ids);
    this.bar.querySelector('[role="status"]').textContent = '';
  },
};
if (chosen.bar) {
  const { pathname } = new URL(chosen.bar.querySelector('a').href);
  const asked = (url) => new URLSearchParams(url.search).getAll('p');
  // Without products in the address it is a page for the own list. With them it may be a link from somebody else, and
  // the own list stays as it is.
  if (pathname === location.pathname && !asked(location).length && chosen.ids.length) location.replace(chosen.address(chosen.ids));
  chosen.show();
  chosen.bar.querySelector('button').addEventListener('click', () => {
    chosen.ids = [];
  });
  document.addEventListener('click', (e) => {
    const link = e.target.closest?.('a');
    if (link?.matches('[data-compare]')) {
      if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      chosen.toggle(link.dataset.compare);
    } else if (link && pathname === location.pathname && link.pathname === pathname && link.origin === location.origin) {
      // Links on the page of the comparison lead to the same one with a product more or less.
      const [now, next, mine] = [asked(location), asked(link), chosen.ids];
      const more = next.filter((id) => !now.includes(id) && !mine.includes(id));
      chosen.ids = [...mine.filter((id) => !now.includes(id) || next.includes(id)), ...more].slice(0, chosen.most);
    }
  });
  addEventListener('storage', () => chosen.show());
}

/** Forms of the cart. The answer is the page with the cart, and only what has changed is taken from it. */
document.documentElement.classList.add('quick');
const parsed = (html) => new DOMParser().parseFromString(html, 'text/html');
const sign = (root = document) => root.querySelector('[data-swap="sign"]');
const till = (root = document) => root.querySelector('[data-swap="cart"]');
/** The last of what is being sent, how much of it there is, and where to go if an answer has been lost. */
let [counting, waiting, lost] = [Promise.resolve(), 0, ''];
/** The field in which somebody is typing: not sent yet, even if it says the same as before. */
let typing;
document.addEventListener('input', (e) => {
  typing = e.target;
});
const busy = () => typing && typing === document.activeElement && typing.isConnected;
/** An answer that came at that time. */
let late;
document.addEventListener('focusout', () => setTimeout(() => late && !waiting && !busy() && show(late)));
/** A button that is taken away while it is pressed down is never clicked. */
let pressed = Promise.resolve();
addEventListener('pointerdown', () => {
  pressed = new Promise((up) => {
    for (const end of ['pointerup', 'pointercancel']) addEventListener(end, () => setTimeout(up), { once: true });
    setTimeout(up, 1000);
  });
});
async function send(form) {
  const sent = new FormData(form);
  const answer = await fetch(form.action, { method: 'POST', body: new URLSearchParams(sent), headers: { accept: 'text/html' } });
  const page = parsed(await answer.text());
  const cart = till(page);
  if (!answer.ok || !cart) {
    lost = answer.redirected ? answer.url : form.action;
    return;
  }
  if (sign(page)) sign()?.replaceWith(sign(page));
  const words = one('.said', page)?.textContent.trim() ?? '';
  const here = till();
  if (!here) return tell(one('.said'), words, answer.url.split('?')[0]);
  const said = one('.said');
  if (said) said.textContent = words;
  // A code with a mistake stays in its field, to be corrected. One that works does not.
  const code = one('#code', here);
  if (code && sent.get('do') === 'code' && !words && !(busy() && typing === code)) code.value = '';
  // Something newer is on its way already, and the next answer will know about it.
  if (waiting > 1) return;
  // What is being typed stays where it is. If it is sent afterwards, the answer to that will be newer than this one.
  if (busy() && here.contains(typing)) late = cart;
  else await show(cart);
}
async function show(cart) {
  late = undefined;
  await pressed;
  const here = till();
  const was = here.contains(document.activeElement) ? document.activeElement : null;
  const at = was?.closest('form')?.elements;
  const row = was?.closest('.goods > li');
  const next = row?.nextElementSibling ?? row?.previousElementSibling;
  const beside = next?.querySelector('input[name="line"]')?.value;
  const [old, code] = [one('#code', here), one('#code', cart)];
  if (old && code) code.value = old.value;
  here.replaceWith(cart);
  // Whoever does not see the receipt has to hear what it comes to.
  const [heard, sum] = [one('[data-hear="total"]'), one('[data-total]', cart)];
  if (heard) heard.textContent = sum ? [...sum.children].map((e) => e.textContent).join(' ') : '';
  // Who has worked with the keyboard goes on from the same place, or from the nearest one.
  const of = (line) => line && all('input[name="line"]', cart).find((i) => i.value === line)?.form.closest('li');
  const field = of(at?.line?.value)?.querySelector('input[type="number"]') ?? of(beside)?.querySelector('input[type="number"], button');
  if (at?.code) code?.focus({ preventScroll: true });
  else if (at?.line) (field ?? one('h1'))?.focus({ preventScroll: true });
}
/** A page from the memory of the browser, or one that was asked for before the cart has changed, has an old number. */
async function recount() {
  const now = document.cookie.match(/(?:^|; )cart_items=(\d+)/)?.[1] ?? '0';
  if (!sign()?.dataset.items || sign().dataset.items === now) return;
  const fresh = sign(parsed(await (await fetch(sign().href)).text()));
  if (fresh) sign().replaceWith(fresh);
}
addEventListener('pageshow', (e) => {
  if (e.persisted && till()) location.reload();
  else recount().catch(() => {});
});
function tell(said, note, url) {
  if (!said) return;
  const link = document.createElement('a');
  link.href = url;
  link.textContent = said.dataset.go;
  said.replaceChildren(note || said.dataset.added, ' ', link);
}
document.addEventListener('submit', (e) => {
  const form = e.target;
  if (!form.matches('[data-cart]')) return;
  e.preventDefault();
  form.setAttribute('aria-busy', 'true');
  waiting += 1;
  if (form.contains(typing)) typing = undefined;
  // One after another: two quick clicks are two pieces. If an answer is lost, nobody knows whether it has been done, and
  // sending it again could do it twice. The cart itself knows, when there is nothing else on its way.
  counting = counting
    .then(() => send(form))
    .catch(() => {
      lost = form.action;
    })
    .finally(() => {
      waiting -= 1;
      form.removeAttribute('aria-busy');
      if (lost && !waiting) location.assign(lost);
    });
});
document.addEventListener('change', (e) => {
  if (e.target.matches?.('.qty input[type="number"]')) e.target.form.requestSubmit();
});

/** The checkout. Another country or another way of delivery costs something else, and the page is asked about it. */
const order = (root = document) => root.querySelector('[data-order]');
let ordering = false;
/** What has been typed stays as it is now: the answer knows only what was there when it was asked for. */
function graft(page) {
  const [here, there] = [order(), order(page)];
  for (const part of all('[data-swap]', there)) {
    const old = one(`[data-swap="${part.dataset.swap}"]`, here);
    if (!old || old.isEqualNode(part)) continue;
    const at = old.contains(document.activeElement) ? document.activeElement : null;
    for (const field of all('input:not([type="radio"], [type="hidden"]), select, textarea', part)) {
      const typed = here.elements[field.name];
      if (!typed || typed === field) continue;
      if (field.type === 'checkbox') field.checked = typed.checked;
      else if (field.tagName !== 'SELECT' || [...field.options].some((o) => o.value === typed.value)) field.value = typed.value;
    }
    old.replaceWith(part);
    if (!at) continue;
    const same = at.id ? document.getElementById(at.id) : all(`input[name="${at.name}"]`, part).find((i) => i.value === at.value);
    (same ?? one('input:checked, input, select', part))?.focus({ preventScroll: true });
  }
  // Another way of delivery asks for other things, so what was wrong with the old ones does not matter.
  for (const a of all('.wrong a')) {
    if (one(a.hash)?.getAttribute('aria-invalid') !== 'true') corrected(a);
  }
}
function corrected(link) {
  const list = link?.closest('ul');
  link?.closest('li').remove();
  if (list && !list.children.length) list.closest('.wrong').remove();
}
async function ask() {
  const sent = new URLSearchParams(new FormData(order()));
  sent.set('do', 'count');
  const answer = await fetch(order().action, { method: 'POST', body: sent, headers: { accept: 'text/html' } });
  const page = parsed(await answer.text());
  // It has become something else meanwhile: an empty cart, or an order.
  if (!answer.ok || !order(page)) return location.assign(answer.url);
  if (waiting > 1) return;
  await pressed;
  // Something else may have been chosen while the button was down.
  if (waiting > 1) return;
  const before = one('[data-total]')?.textContent;
  graft(page);
  const sum = one('[data-total]');
  const heard = one('[data-hear="total"]');
  if (heard && sum.textContent !== before) heard.textContent = [...sum.children].map((e) => e.textContent).join(' ');
}
document.addEventListener('change', (e) => {
  if (!e.target.matches?.('[data-order] [data-recount]')) return;
  const slip = one('[data-swap="slip"]');
  slip.setAttribute('aria-busy', 'true');
  waiting += 1;
  // Without an answer the button still works: the shop counts everything again by itself.
  counting = counting
    .then(ask)
    .catch(() => {})
    .finally(() => {
      waiting -= 1;
      one('[data-swap="slip"]')?.removeAttribute('aria-busy');
    });
});
document.addEventListener('submit', async (e) => {
  const form = e.target;
  if (!form.matches('[data-order]')) return;
  if (ordering) return e.preventDefault();
  const button = e.submitter;
  if (button?.value !== 'place') return;
  if (!waiting) {
    ordering = true;
    button.setAttribute('aria-busy', 'true');
    return;
  }
  // Something is being counted right now. If it comes to another sum, the customer has to see it first.
  e.preventDefault();
  const sum = one('[data-total]').textContent;
  await counting;
  if (one('[data-total]').textContent === sum) order().requestSubmit(one('.place', order()));
  else one('.said').textContent = one('[data-total]').textContent.trim();
});
// What has been corrected is not complained about any more. The shop looks at it again with the order.
document.addEventListener('input', (e) => {
  const field = e.target;
  if (field.getAttribute?.('aria-invalid') !== 'true') return;
  document.getElementById(field.getAttribute('aria-describedby'))?.remove();
  field.removeAttribute('aria-invalid');
  field.removeAttribute('aria-describedby');
  corrected(one(`.wrong a[href="#${field.id}"]`));
});
// Somebody has come back to it: the button works again.
addEventListener('pageshow', () => {
  ordering = false;
});
if (one('.wrong')) one('.wrong a')?.focus();

/** The page between the shop and the bank sends its form by itself, but not when somebody has come back to it. */
const leaving = one('form[data-leave]');
if (leaving && performance.getEntriesByType('navigation')[0]?.type !== 'back_forward') leaving.submit();

/** The customer may be back before the money. For a minute or two the page asks whether it has come. */
async function watchMoney(times) {
  const now = one('[data-money]')?.dataset.money;
  if (!now || !times) return;
  await new Promise((later) => setTimeout(later, 11_000));
  if (document.hidden) return watchMoney(times);
  const answer = await fetch(location.pathname, { headers: { accept: 'text/html' } });
  if (!answer.ok) return;
  const page = new DOMParser().parseFromString(await answer.text(), 'text/html');
  if (one('[data-money]', page)?.dataset.money !== now) return location.replace(location.pathname);
  return watchMoney(times - 1);
}
watchMoney(10).catch(() => {});

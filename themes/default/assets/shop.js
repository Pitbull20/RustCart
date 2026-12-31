// Everything works without this file. It only saves reloading the page and a few clicks.

/** Another variant: the same link, but only the part that differs is replaced, and the page does not jump. */
async function choose(link) {
  const answer = await fetch(link.href, { headers: { accept: 'text/html' } });
  if (!answer.ok) throw new Error(String(answer.status));
  const page = new DOMParser().parseFromString(await answer.text(), 'text/html');
  const parts = [...document.querySelectorAll('[data-swap]')].map((old) => [old, page.querySelector(`[data-swap="${old.dataset.swap}"]`)]);
  if (!parts.length || parts.some(([, fresh]) => !fresh)) throw new Error('the page is different');
  const spoken = link.textContent.trim();
  const photo = document.querySelector('.stage img')?.src;
  for (const [old, fresh] of parts) {
    // The announced element has to stay, or a screen reader would not notice that the price has changed.
    const live = old.querySelector('[aria-live]');
    const next = fresh.querySelector('[aria-live]');
    if (live && next) {
      if (live.innerHTML !== next.innerHTML) live.innerHTML = next.innerHTML;
      next.replaceWith(live);
    }
    // The same first photo: the gallery stays where the visitor has scrolled it.
    const [gallery, other] = [old.querySelector('.gallery'), fresh.querySelector('.gallery')];
    if (gallery && other && other.querySelector('.stage img')?.src === photo) other.replaceWith(gallery);
    old.replaceWith(fresh);
  }
  document.title = page.title;
  history.replaceState(null, '', link.href);
  [...document.querySelectorAll('[data-choice]')].find((a) => a.textContent.trim() === spoken)?.focus({ preventScroll: true });
}

document.addEventListener('click', (e) => {
  const plain = e.button === 0 && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey;
  const choice = e.target.closest?.('a[data-choice]');
  if (choice && plain) {
    e.preventDefault();
    choose(choice).catch(() => location.assign(choice.href));
  }
  const thumb = e.target.closest?.('.thumbs a');
  const photo = thumb && plain && document.querySelector(thumb.hash);
  if (photo) {
    e.preventDefault();
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    photo.scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'nearest', inline: 'start' });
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

import { CircleUserRound, LogOut, Menu, Search, X } from "lucide-react";
import { Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import * as api from "../api/client.gen";
import { useI18n } from "../i18n";
import { useAction } from "../lib/action";
import { Link, match, navigate, useLocation } from "../lib/router";
import { Wordmark } from "../ui/Bits";
import { Button, IconButton } from "../ui/Button";
import { Loading, Message, NotFound } from "../ui/Page";
import { allows, useCan, useMe } from "./access";
import { CommandPalette } from "./CommandPalette";
import { ErrorBoundary } from "./ErrorBoundary";
import { LanguageSelect } from "./LanguageSelect";
import css from "./Shell.module.css";
import { type PageProps, personal, type SectionPage, sections } from "./sections";

export function Shell({ onSignedOut }: { onSignedOut: () => void }) {
  const { t } = useI18n();
  const { path } = useLocation();
  const main = useRef<HTMLElement>(null);
  const [searching, setSearching] = useState(false);
  const [menu, setMenu] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // By position on the keyboard, so that it works with the Ukrainian layout as well.
      if (e.code !== "KeyK" || !(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      e.preventDefault();
      // Under an open dialog there is nowhere to go before it is closed.
      if (!document.querySelector("dialog[open]")) setSearching(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: closes on every move to another page
  useEffect(() => setMenu(false), [path]);

  return (
    <div className={css.layout}>
      <button type="button" className={css.skip} onClick={() => main.current?.focus()}>
        {t.shell.skip}
      </button>
      <header className={css.bar}>
        <IconButton label={t.shell.openMenu} icon={Menu} onClick={() => setMenu(true)} />
        <Link to="/">
          <Wordmark />
        </Link>
        <IconButton label={t.shell.search} icon={Search} onClick={() => setSearching(true)} />
      </header>
      <header className={css.side}>
        <Side onSearch={() => setSearching(true)} onSignedOut={onSignedOut} />
      </header>
      {menu && (
        <Drawer onClose={() => setMenu(false)}>
          <Side onClose={() => setMenu(false)} onSignedOut={onSignedOut} />
        </Drawer>
      )}
      <main id="main" className={css.main} ref={main} tabIndex={-1}>
        <CurrentPage key={path} path={path} />
      </main>
      {searching && <CommandPalette onClose={() => setSearching(false)} />}
    </div>
  );
}

function CurrentPage({ path }: { path: string }) {
  const { t } = useI18n();
  const can = useCan();
  const known = [...sections.filter((s) => can(s.needs)).flatMap((s) => Object.entries(s.pages)), ...Object.entries(personal)];
  for (const [pattern, page] of known) {
    const params = match(pattern, path);
    if (!params) continue;
    return (
      <ErrorBoundary fallback={<Broken />}>
        <Suspense fallback={<Loading />}>
          <Open page={page} params={params} />
        </Suspense>
      </ErrorBoundary>
    );
  }
  const closed = sections.some((s) => Object.keys(s.pages).some((pattern) => match(pattern, path)));
  if (!closed) return <NotFound />;
  return <Message title={t.common.noAccessTitle} text={t.common.noAccessText} />;
}

/**
 * A page that has been fetched already is drawn at once. Through `lazy` even such a page would begin with "Loading…",
 * and React does not take that away sooner than in 300 ms.
 */
function Open({ page, params }: { page: SectionPage } & PageProps) {
  // Chosen once: another component in the middle of the work would lose everything that has been typed.
  const [Page] = useState(() => page.ready ?? page.Lazy);
  return <Page params={params} />;
}

function Broken() {
  const { t } = useI18n();
  return (
    <Message title={t.common.crashTitle} text={t.common.crashText}>
      <Button onClick={() => location.reload()}>{t.common.reload}</Button>
    </Message>
  );
}

function Side({ onSearch, onClose, onSignedOut }: { onSearch?: () => void; onClose?: () => void; onSignedOut: () => void }) {
  const { t } = useI18n();
  const me = useMe();
  const { path } = useLocation();
  const signOut = useAction(async () => {
    if (!(await navigate("/"))) return;
    await api.signOut();
    onSignedOut();
  });
  const mac = navigator.platform.startsWith("Mac");
  return (
    <div className={css.plate}>
      <div className={css.brand}>
        <Link to="/">
          <Wordmark />
        </Link>
        {onClose && <IconButton label={t.common.close} icon={X} onClick={onClose} />}
      </div>
      {onSearch && (
        <button type="button" className={css.search} onClick={onSearch} aria-keyshortcuts="Control+K Meta+K">
          <Search size={16} aria-hidden="true" />
          {t.shell.search}
          <kbd>{mac ? "⌘K" : "Ctrl K"}</kbd>
        </button>
      )}
      <nav className={css.nav} aria-label={t.shell.mainMenu}>
        {(["catalog", "sales", "look", "shop", "team", "system"] as const).map((group) => {
          const mine = sections.filter((s) => s.group === group && allows(me, s.needs));
          if (!mine.length) return null;
          return (
            <div key={group}>
              <h2>{t.shell.groups[group]}</h2>
              <ul>
                {mine.map(({ id, path: to, icon: Icon, pages }) => (
                  <li key={id}>
                    <Link
                      to={to}
                      onPointerEnter={() => void pages[to]?.prepare().catch(() => {})}
                      aria-current={path === to ? "page" : path.startsWith(`${to}/`) ? "true" : undefined}
                    >
                      <Icon size={18} aria-hidden="true" />
                      {t.shell.sections[id]}
                    </Link>
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </nav>
      <div className={css.foot}>
        <Link to="/profile" className={css.person} aria-current={path === "/profile" ? "page" : undefined}>
          <CircleUserRound size={26} strokeWidth={1.5} aria-hidden="true" />
          <span>
            <span className="strong">{me.name}</span>
            <small>{me.email}</small>
          </span>
        </Link>
        <div className={css.footRow}>
          <LanguageSelect className={css.lang} />
          <button type="button" onClick={() => signOut.start()}>
            <LogOut size={16} aria-hidden="true" />
            {t.shell.signOut}
          </button>
        </div>
      </div>
    </div>
  );
}

function Drawer({ onClose, children }: { onClose: () => void; children: React.ReactNode }) {
  const { t } = useI18n();
  const element = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const d = element.current;
    d?.showModal();
    return () => d?.close();
  }, []);
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: Escape does the same, and there is a button
    <dialog
      ref={element}
      className={css.drawer}
      aria-label={t.shell.menu}
      onCancel={onClose}
      onClick={(e) => {
        if (e.target === element.current) onClose();
      }}
    >
      {children}
    </dialog>
  );
}

import css from "./Progress.module.css";

export function Progress({ label, done, all }: { label: string; done: number; all: number }) {
  return <progress className={css.bar} aria-label={label} value={done} max={Math.max(all, 1)} />;
}

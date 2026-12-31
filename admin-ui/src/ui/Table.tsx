// biome-ignore-all lint/a11y/noRedundantRoles: not redundant once CSS changes `display`, see below
import type { ReactNode } from "react";
import css from "./Table.module.css";

export interface Column<T> {
  head: string;
  cell: (row: T) => ReactNode;
  /** Buttons at the end of the row: the heading is for screen readers only. */
  actions?: boolean;
  /** Numbers that are compared from line to line. */
  end?: boolean;
}
export interface Selection<T> {
  chosen: ReadonlySet<string>;
  onChange: (keys: string[], on: boolean) => void;
  nameOf: (row: T) => string;
  /** For the box in the heading, which stands for all lines. */
  label: string;
}

/** The name of a line that opens what the line stands for, where there is no page of its own to link to. */
export function RowButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" className={css.open} onClick={onClick}>
      {children}
    </button>
  );
}

interface Props<T> {
  label: string;
  rows: T[];
  rowKey: (row: T) => string;
  columns: Column<T>[];
  select?: Selection<T>;
}

/**
 * The first column names the row. The roles repeat what the tags already mean, because browsers forget the meaning
 * of a table as soon as its `display` is changed, and on narrow screens it is.
 */
export function Table<T>(p: Props<T>) {
  const { select } = p;
  const keys = p.rows.map(p.rowKey);
  const chosen = keys.filter((k) => select?.chosen.has(k)).length;
  return (
    <div className={css.wrap}>
      <table className={css.table} role="table" aria-label={p.label}>
        <thead role="rowgroup">
          <tr role="row">
            {select && (
              <th role="columnheader" scope="col" className={css.select}>
                <input
                  type="checkbox"
                  aria-label={select.label}
                  checked={chosen > 0 && chosen === keys.length}
                  ref={(box) => {
                    if (box) box.indeterminate = chosen > 0 && chosen < keys.length;
                  }}
                  onChange={(e) => select.onChange(keys, e.target.checked)}
                />
              </th>
            )}
            {p.columns.map((c) => (
              <th key={c.head} role="columnheader" scope="col" className={c.end ? css.number : undefined}>
                {c.actions ? <span className="sr-only">{c.head}</span> : c.head}
              </th>
            ))}
          </tr>
        </thead>
        <tbody role="rowgroup">
          {p.rows.map((row) => (
            <tr key={p.rowKey(row)} role="row" data-chosen={select?.chosen.has(p.rowKey(row)) || undefined}>
              {select && (
                <td role="cell" className={css.select}>
                  <input
                    type="checkbox"
                    aria-label={select.nameOf(row)}
                    checked={select.chosen.has(p.rowKey(row))}
                    onChange={(e) => select.onChange([p.rowKey(row)], e.target.checked)}
                  />
                </td>
              )}
              {p.columns.map((c, i) =>
                i === 0 ? (
                  <th key={c.head} role="rowheader" scope="row">
                    {c.cell(row)}
                  </th>
                ) : (
                  <td
                    key={c.head}
                    role="cell"
                    data-label={c.actions ? undefined : c.head}
                    className={c.actions ? css.end : c.end ? css.number : undefined}
                  >
                    <div>{c.cell(row)}</div>
                  </td>
                ),
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

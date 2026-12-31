// biome-ignore-all lint/a11y/noRedundantRoles: not redundant once CSS changes `display`, see below
import type { ReactNode } from "react";
import css from "./Table.module.css";

export interface Column<T> {
  head: string;
  cell: (row: T) => ReactNode;
  /** Buttons at the end of the row: the heading is for screen readers only. */
  actions?: boolean;
}

/**
 * The first column names the row. The roles repeat what the tags already mean, because browsers forget the meaning
 * of a table as soon as its `display` is changed, and on narrow screens it is.
 */
export function Table<T>(p: { label: string; rows: T[]; rowKey: (row: T) => string; columns: Column<T>[] }) {
  return (
    <div className={css.wrap}>
      <table className={css.table} role="table" aria-label={p.label}>
        <thead role="rowgroup">
          <tr role="row">
            {p.columns.map((c) => (
              <th key={c.head} role="columnheader" scope="col">
                {c.actions ? <span className="sr-only">{c.head}</span> : c.head}
              </th>
            ))}
          </tr>
        </thead>
        <tbody role="rowgroup">
          {p.rows.map((row) => (
            <tr key={p.rowKey(row)} role="row">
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
                    className={c.actions ? css.end : undefined}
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

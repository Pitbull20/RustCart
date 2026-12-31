import { useI18n } from "../../../i18n";
import { named } from "../../../lib/describe";
import { Link } from "../../../lib/router";
import { Button } from "../../../ui/Button";
import { Callout, Problem } from "../../../ui/Callout";
import { DialogActions } from "../../../ui/Dialog";
import { Progress } from "../../../ui/Progress";
import css from "./Bulk.module.css";
import type { BulkRun } from "./useBulk";

const SHOWN = 50;
interface Props {
  run: BulkRun;
  titles: Map<string, string>;
  deleting: boolean;
  stop: () => void;
  onClose: () => void;
}
export function Result({ run, titles, deleting, stop, onClose }: Props) {
  const { t, f } = useI18n();
  const b = t.products.bulk;
  const working = b.working(f.number(run.done), f.number(run.all));
  if (run.state === "running") {
    return (
      <div className="stack">
        <Progress label={working} done={run.done} all={run.all} />
        <p role="status" className="nums">
          {working}
        </p>
        <div>
          <Button onClick={stop}>{b.stop}</Button>
        </div>
      </div>
    );
  }
  return (
    <div className="stack">
      {run.state === "stopped" && <Callout tone="warn">{b.stopped}</Callout>}
      {run.state === "broken" && (
        <>
          <Callout tone="warn">{b.broken}</Callout>
          <Problem error={run.error} />
        </>
      )}
      <ul role="status">
        <li className="strong">{deleting ? b.deleted(run.changed) : b.changed(run.changed)}</li>
        {run.unchanged > 0 && <li>{b.unchanged(run.unchanged)}</li>}
      </ul>
      {run.failed.length > 0 && (
        <Callout tone="bad" title={b.failed(run.failed.length)}>
          <ul className={css.failures}>
            {run.failed.slice(0, SHOWN).map((x) => (
              <li key={x.id}>
                {x.title ? (
                  <Link to={`/products/${x.id}`} onClick={onClose}>
                    {x.title}
                  </Link>
                ) : (
                  // It is gone, but it may still be on the screen under the dialog.
                  (titles.get(x.id) ?? x.id)
                )}
                {" — "}
                {named(t.codes.errors, x.code)}
              </li>
            ))}
          </ul>
          {run.failed.length > SHOWN && <p>{b.failedMore(f.number(run.failed.length - SHOWN))}</p>}
        </Callout>
      )}
      <DialogActions>
        <Button look="main" onClick={onClose}>
          {t.common.done}
        </Button>
      </DialogActions>
    </div>
  );
}

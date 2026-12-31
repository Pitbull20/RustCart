import { useState } from "react";
import { exportProductsUrl } from "../../api/client.gen";
import type { ProductsAsked } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Dialog } from "../../ui/Dialog";
import { CheckField } from "../../ui/Field";
import css from "./ExportDialog.module.css";

interface Props {
  conditions: ProductsAsked;
  count: string;
  onClose: () => void;
}
export function ExportDialog({ conditions, count, onClose }: Props) {
  const { t } = useI18n();
  const e = t.products.exporting;
  const [full, setFull] = useState(false);
  const ways = [
    { name: e.excel, about: e.excelHint, semicolon: true },
    { name: e.csv, about: e.csvHint, semicolon: false },
  ];
  return (
    <Dialog title={e.title} onClose={onClose}>
      <div className="stack">
        <p>{e.text(count)}</p>
        <CheckField
          label={e.descriptions}
          hint={full ? `${e.descriptionsHint} ${e.tooLarge}` : e.descriptionsHint}
          value={full}
          onChange={setFull}
        />
        <ul className={css.ways}>
          {ways.map((w) => (
            <li key={w.name}>
              {/* An ordinary link: the browser saves the file by itself, however large it is. */}
              <a href={exportProductsUrl({ ...conditions, semicolon: w.semicolon, brief: !full })} download onClick={onClose}>
                <span className="strong">{w.name}</span>
                <span className="small soft">{w.about}</span>
              </a>
            </li>
          ))}
        </ul>
      </div>
    </Dialog>
  );
}

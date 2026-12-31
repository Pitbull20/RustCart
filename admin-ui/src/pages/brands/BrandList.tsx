import { useQuery } from "@tanstack/react-query";
import { Award, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { brandsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { Link } from "../../lib/router";
import { changed } from "../../lib/same";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { ask, Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Card, Empty, Form, Loaded, PageHeader } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";
import { PictureField } from "../files/PictureField";
import css from "./BrandList.module.css";

const SHOWN = 100;

export default function BrandList() {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const editable = useCan()("catalog.write");
  const brands = useQuery(brandsQuery);
  const [open, setOpen] = useState<api.BrandView | "new" | null>(null);
  const [text, setText] = useState("");
  const [shown, setShown] = useState(SHOWN);
  const columns: Column<api.BrandView>[] = [
    {
      head: b.name,
      cell: (x) => (
        <span className={css.brand}>
          <Picture id={x.media_id} />
          {editable ? (
            <button type="button" className={css.name} onClick={() => setOpen(x)}>
              {x.name}
            </button>
          ) : (
            <span className="strong">{x.name}</span>
          )}
        </span>
      ),
    },
    {
      head: b.products,
      cell: (x) => (x.products ? <Link to={`/products?brand=${x.id}`}>{t.catalog.productCount(x.products)}</Link> : "0"),
    },
  ];
  const create = editable && (
    <Button look="main" icon={Plus} onClick={() => setOpen("new")}>
      {b.create}
    </Button>
  );
  return (
    <>
      <PageHeader title={b.title} intro={b.intro}>
        {brands.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={brands}>
          {(all) => {
            if (!all.length) {
              return (
                <Empty icon={Award} title={b.empty}>
                  <p>{b.emptyText}</p>
                  {create}
                </Empty>
              );
            }
            const list = all.filter((x) => x.name.toLocaleLowerCase().includes(text.trim().toLocaleLowerCase()));
            return (
              <>
                {all.length > 10 && (
                  <div className={css.tools}>
                    <TextField
                      label={b.find}
                      hideLabel
                      placeholder={b.find}
                      type="search"
                      autoComplete="off"
                      value={text}
                      onChange={setText}
                    />
                  </div>
                )}
                {list.length ? (
                  <Table label={b.title} rows={list.slice(0, shown)} rowKey={(x) => x.id} columns={columns} />
                ) : (
                  <p className={css.tools}>{t.controls.nothingFound}</p>
                )}
                {list.length > shown && (
                  <div className={css.tools}>
                    <Button onClick={() => setShown(shown + SHOWN)}>{t.common.loadMore}</Button>
                  </div>
                )}
              </>
            );
          }}
        </Loaded>
      </Card>
      {open && <BrandDialog brand={open === "new" ? null : open} onClose={() => setOpen(null)} />}
    </>
  );
}

function BrandDialog({ brand, onClose }: { brand: api.BrandView | null; onClose: () => void }) {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const form = useForm({
    initial: { name: brand?.name ?? "", media_id: brand?.media_id ?? null },
    required: ["name"],
    submit: async (v, base) => {
      if (brand) await api.updateBrand({ id: brand.id, body: changed(v, base) });
      else await api.createBrand({ body: v });
    },
    done() {
      toast({ kind: "ok", text: brand ? b.saved : b.created });
      onClose();
    },
  });
  const remove = useAction(
    async () => {
      if (!brand) return;
      const question = { title: b.deleteTitle(brand.name), text: b.deleteText, action: t.common.delete, danger: true };
      if (!(await ask(question))) return;
      await api.deleteBrand({ id: brand.id });
      toast({ kind: "ok", text: b.deleted });
      onClose();
    },
    undefined,
    { inline: true },
  );
  return (
    <Dialog title={brand ? b.edit(brand.name) : b.create} onClose={onClose}>
      <Form
        form={form}
        action={brand ? t.common.save : b.create}
        always={!brand}
        extra={
          brand && (
            <>
              <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
                {t.common.delete}
              </Button>
              <HistoryLink kind="brand" id={brand.id} />
            </>
          )
        }
      >
        <TextField label={b.name} autoComplete="off" {...form.field("name")} />
        <PictureField label={b.logo} {...form.field("media_id")} />
        <Problem error={remove.problem} />
      </Form>
    </Dialog>
  );
}

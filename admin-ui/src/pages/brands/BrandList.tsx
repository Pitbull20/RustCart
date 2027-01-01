import { useQuery } from "@tanstack/react-query";
import { Award, Plus } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { brandsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { Link, navigate } from "../../lib/router";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Card, Empty, Form, Loaded, PageHeader } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";
import { PictureField } from "../files/PictureField";
import css from "./BrandList.module.css";

const SHOWN = 100;

export default function BrandList() {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const editable = useCan()("catalog.write");
  const brands = useQuery(brandsQuery);
  const [creating, setCreating] = useState(false);
  const [text, setText] = useState("");
  const [shown, setShown] = useState(SHOWN);
  const columns: Column<api.BrandView>[] = [
    {
      head: b.name,
      cell: (x) => (
        <span className={css.brand}>
          <Picture id={x.media_id} />
          <Link className="strong" to={`/brands/${x.id}`}>
            {x.name}
          </Link>
        </span>
      ),
    },
    {
      head: b.products,
      cell: (x) => (x.products ? <Link to={`/products?brand=${x.id}`}>{t.catalog.productCount(x.products)}</Link> : "0"),
    },
  ];
  const create = editable && (
    <Button look="main" icon={Plus} onClick={() => setCreating(true)}>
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
      {creating && <NewBrand onClose={() => setCreating(false)} />}
    </>
  );
}

/** Only what is needed to begin with. Everything else is on the page of the brand. */
function NewBrand({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const form = useForm({
    initial: { name: "", media_id: null as string | null },
    required: ["name"],
    submit: (v) => api.createBrand({ body: v }),
    async done({ id }) {
      toast({ kind: "ok", text: b.created });
      await navigate(`/brands/${id}`);
    },
  });
  return (
    <Dialog title={b.create} onClose={onClose}>
      <Form form={form} action={b.create} always>
        <TextField label={b.name} autoComplete="off" {...form.field("name")} />
        <PictureField label={b.logo} {...form.field("media_id")} />
      </Form>
    </Dialog>
  );
}

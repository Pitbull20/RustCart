import { useQuery } from "@tanstack/react-query";
import { type ProductsAsked, productsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { ANY, addressOf } from "../products/filter";

/** «3 товари», with a way to see them. `id` is an option, a characteristic or a value of either of them. */
export function UsesLink({ id, count }: { id: string; count: number }) {
  const { t } = useI18n();
  const text = t.catalog.productCount(count);
  return count ? <Link to={addressOf({ ...ANY, uses: id })}>{text}</Link> : <span className="soft">{text}</span>;
}

/** Whom to ask when something cannot be removed: those of the things that products really have. */
export function UsedBy({ things }: { things: { id: string; name: string }[] }) {
  const { t } = useI18n();
  return (
    <div className="stack-s">
      <p>{t.catalog.usedBy}</p>
      <ul>
        {things.map((x) => (
          <User key={x.id} {...x} />
        ))}
      </ul>
    </div>
  );
}
function User({ id, name }: { id: string; name: string }) {
  const { t } = useI18n();
  const count = (asked: ProductsAsked) => ({ ...productsQuery({ uses: id, limit: 1, ...asked }), staleTime: 0 });
  const sold = useQuery(count({})).data?.total ?? 0;
  // The list does not show archived products by itself, but they are in the way just the same.
  const archived = useQuery(count({ status: "archived" })).data?.total ?? 0;
  if (!sold && !archived) return null;
  return (
    <li>
      {name}:{" "}
      <Link to={addressOf({ ...ANY, uses: id, status: sold ? "" : "archived" })}>{t.catalog.productCount(sold + archived)}</Link>
    </li>
  );
}

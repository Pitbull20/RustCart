import { useQuery } from "@tanstack/react-query";
import { Plus, X } from "lucide-react";
import type { RoleGrant } from "../../api/client.gen";
import { rolesQuery, storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { type Messages, useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { FieldError, SelectField } from "../../ui/Field";
import { roleName } from "../roles/names";
import css from "./GrantsEditor.module.css";

interface Props {
  name: string;
  value: RoleGrant[];
  onChange: (value: RoleGrant[]) => void;
  error?: string;
  errorOf: (path: string) => string | undefined;
}

/** A line without a role is a mistake, not a wish to give nothing. */
export const checkGrants = (grants: RoleGrant[], t: Messages): FieldErrors =>
  Object.fromEntries(grants.flatMap((g, i) => (g.role_id ? [] : [[`grants.${i}`, t.team.staff.pickRole]])));

/** Roles of a person: which one and where it works. */
export function GrantsEditor({ value, onChange, error, errorOf }: Props) {
  const { t } = useI18n();
  const can = useCan();
  const roles = useQuery(rolesQuery);
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });
  const put = (i: number, g: Partial<RoleGrant>) => onChange(value.map((x, j) => (j === i ? { ...x, ...g } : x)));
  return (
    <fieldset className="stack">
      <legend className="strong">{t.team.staff.rolesTitle}</legend>
      <p className="small soft">{t.team.staff.rolesHint}</p>
      {value.map((g, i) => {
        const role = roles.data?.find((r) => r.id === g.role_id);
        const unknownStore = g.store_id && !stores.data?.some((s) => s.id === g.store_id);
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: lines have nothing of their own to tell them apart
          <div key={i} className={css.row}>
            <SelectField
              label={t.team.staff.role}
              value={g.role_id}
              error={errorOf(`grants.${i}`)}
              onChange={(role_id) => put(i, { role_id })}
            >
              {!g.role_id && <option value="">{t.common.choose}</option>}
              {roles.data?.map((r) => (
                <option key={r.id} value={r.id}>
                  {roleName(r, t)}
                </option>
              ))}
            </SelectField>
            <SelectField
              label={t.team.staff.where}
              value={g.store_id ?? ""}
              hint={g.vendor_id ? t.team.staff.vendorOnly : undefined}
              onChange={(id) => put(i, { store_id: id || null })}
            >
              <option value="">{t.common.everywhere}</option>
              {unknownStore && <option value={g.store_id ?? ""}>{t.common.unknownStore}</option>}
              {stores.data?.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
            </SelectField>
            <IconButton
              label={t.team.staff.removeRole(role && roleName(role, t))}
              icon={X}
              onClick={() => onChange(value.filter((_, j) => j !== i))}
            />
          </div>
        );
      })}
      <div>
        <Button icon={Plus} onClick={() => onChange([...value, { role_id: "", store_id: null, vendor_id: null }])}>
          {t.team.staff.addRole}
        </Button>
      </div>
      <FieldError>{error}</FieldError>
    </fieldset>
  );
}

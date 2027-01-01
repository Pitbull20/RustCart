import { Plus, X } from "lucide-react";
import { useId, useState } from "react";
import { useI18n } from "../../i18n";
import { Button, IconButton } from "../../ui/Button";
import { AreaField, CheckField, FieldError, PasswordField, SelectField, TextField } from "../../ui/Field";
import css from "./SettingsForm.module.css";
import { type Draft, hintOf, join, kindOf, propertiesOf, type Schema, titleOf, toDraft } from "./schema";

interface Props {
  schema: Schema;
  /** Shown if the author has not given the field a title. */
  name: string;
  path: string;
  value: Draft;
  onChange: (value: Draft) => void;
  errorOf: (path: string) => string | undefined;
  required?: boolean;
  hideLabel?: boolean;
  /** For a secret: the server already has a value. */
  saved?: boolean;
}

/** One field of the settings of a module, whatever it is. Fields inside of fields are drawn by the same component. */
export function SchemaField({ schema, name, path, value, onChange, errorOf, required, hideLabel, saved }: Props) {
  const { t, lang, f } = useI18n();
  const id = useId();
  const label = titleOf(schema, name, lang);
  const error = errorOf(path);
  const common = { label, error, required, optional: !required, hideLabel, name: path };
  const bounds =
    schema.minimum !== undefined && schema.maximum !== undefined
      ? t.modules.between(f.number(schema.minimum), f.number(schema.maximum))
      : undefined;
  const hint = hintOf(schema, lang) ?? bounds;
  switch (kindOf(schema)) {
    case "secret":
      return (
        <SecretField
          {...common}
          hint={hint}
          saved={saved ?? false}
          value={value as string | null | undefined}
          onChange={onChange}
        />
      );
    case "flag":
      return <CheckField label={label} hint={hint} error={error} name={path} value={value === true} onChange={onChange} />;
    case "choice":
      return (
        <SelectField {...common} hint={hint} value={value as string} onChange={onChange}>
          {(!required || !value) && <option value="">{required ? t.common.choose : t.modules.notChosen}</option>}
          {schema.enum?.map((x) => (
            <option key={String(x)} value={String(x)}>
              {String(x)}
            </option>
          ))}
        </SelectField>
      );
    case "number":
      return (
        <TextField {...common} hint={hint} inputMode="decimal" autoComplete="off" value={value as string} onChange={onChange} />
      );
    case "text":
      if (schema["x-multiline"]) return <AreaField {...common} wide hint={hint} value={value as string} onChange={onChange} />;
      return <TextField {...common} hint={hint} autoComplete="off" value={value as string} onChange={onChange} />;
    case "json":
      return (
        <AreaField
          {...common}
          wide
          mono
          spellCheck={false}
          hint={hint ?? t.modules.json}
          value={value as string}
          onChange={onChange}
        />
      );
    case "group":
      return (
        <fieldset className={css.item} aria-labelledby={id}>
          <p id={id} className="strong">
            {label}
          </p>
          {hint && <p className="small soft">{hint}</p>}
          <Group {...{ schema, path, value, onChange, errorOf }} />
          <FieldError>{error}</FieldError>
        </fieldset>
      );
    case "list":
      return <List {...{ schema, path, value, onChange, errorOf }} label={label} hint={hint} />;
  }
}

type Inner = Pick<Props, "schema" | "path" | "value" | "onChange" | "errorOf">;
function Group({ schema, path, value, onChange, errorOf }: Inner) {
  const have = value as Record<string, Draft>;
  return (
    <div className={css.columns}>
      {propertiesOf(schema).map(([k, p]) => (
        <SchemaField
          key={k}
          schema={p}
          name={k}
          path={join(path, k)}
          value={have[k]}
          onChange={(v) => onChange({ ...have, [k]: v })}
          errorOf={errorOf}
          required={schema.required?.includes(k)}
        />
      ))}
    </div>
  );
}

function List({ schema, path, value, onChange, errorOf, label, hint }: Inner & { label: string; hint?: string }) {
  const { t } = useI18n();
  const items = value as Draft[];
  const item = schema.items ?? {};
  const simple = ["text", "number", "choice"].includes(kindOf(item));
  return (
    <fieldset className="stack-s">
      <legend className="strong">{label}</legend>
      {hint && <p className="small soft">{hint}</p>}
      <div className={simple ? css.short : "stack"}>
        {items.map((v, i) => (
          <Item
            // biome-ignore lint/suspicious/noArrayIndexKey: items have no identity besides their place
            key={i}
            title={t.modules.item(label, i + 1)}
            schema={item}
            path={join(path, i)}
            value={v}
            onChange={(x) => onChange(items.map((old, j) => (j === i ? x : old)))}
            onRemove={() => onChange(items.filter((_, j) => j !== i))}
            errorOf={errorOf}
          />
        ))}
      </div>
      <div>
        <Button icon={Plus} onClick={() => onChange([...items, toDraft(item)])}>
          {t.modules.addItem(label)}
        </Button>
      </div>
      <FieldError>{errorOf(path)}</FieldError>
    </fieldset>
  );
}

function Item({ title, onRemove, ...inner }: Inner & { title: string; onRemove: () => void }) {
  const { t } = useI18n();
  const id = useId();
  const remove = <IconButton label={t.modules.removeItem(title)} icon={X} onClick={onRemove} />;
  if (kindOf(inner.schema) !== "group") {
    return (
      <div className={css.one}>
        <SchemaField
          {...inner}
          schema={{ ...inner.schema, title: inner.schema.title ?? title }}
          name={title}
          required
          hideLabel
        />
        {remove}
      </div>
    );
  }
  return (
    <fieldset className={css.item} aria-labelledby={id}>
      <div className={css.itemHead}>
        <p id={id} className="strong">
          {title}
        </p>
        {remove}
      </div>
      <Group {...inner} />
      <FieldError>{inner.errorOf(inner.path)}</FieldError>
    </fieldset>
  );
}

export interface SecretProps {
  label: string;
  name: string;
  hint?: string;
  error?: string;
  required?: boolean;
  saved: boolean;
  /** `undefined` — not touched, `null` — to be removed. */
  value: string | null | undefined;
  onChange: (value: string | null | undefined) => void;
}
/** A value that can be replaced or removed, but never seen. */
export function SecretField({ label, name, hint, error, required, saved, value, onChange }: SecretProps) {
  const { t } = useI18n();
  const [replacing, setReplacing] = useState(false);
  if (saved && !replacing) {
    const going = value === null;
    return (
      <div className="stack-s">
        <span className="strong">{label}</span>
        <div className={css.secret}>
          <span className="soft">{going ? t.modules.secretWillGo : t.modules.secretSaved}</span>
          {going ? (
            <Button onClick={() => onChange(undefined)}>{t.modules.secretKeep}</Button>
          ) : (
            <>
              <Button onClick={() => setReplacing(true)}>
                {t.modules.secretReplace}
                <span className="sr-only"> {label}</span>
              </Button>
              {!required && (
                <Button look="quiet" onClick={() => onChange(null)}>
                  {t.modules.secretRemove}
                  <span className="sr-only"> {label}</span>
                </Button>
              )}
            </>
          )}
        </div>
        <FieldError>{error}</FieldError>
      </div>
    );
  }
  return (
    <div className="stack-s">
      <PasswordField
        {...{ label, name, hint, error, required }}
        autoComplete="off"
        value={value ?? ""}
        onChange={(v) => onChange(v || undefined)}
      />
      {saved && (
        <div>
          <Button
            look="quiet"
            onClick={() => {
              setReplacing(false);
              onChange(undefined);
            }}
          >
            {t.modules.secretKeep}
          </Button>
        </div>
      )}
    </div>
  );
}

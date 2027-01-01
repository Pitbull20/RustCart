import type { UseQueryResult } from "@tanstack/react-query";
import type { Choice } from "../../api/client.gen";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { CopyField } from "../../ui/Bits";
import { Callout, Problem } from "../../ui/Callout";
import { SelectField } from "../../ui/Field";
import { providerOf } from "./summary";

/** It only pretends to take money, and it is not a module. */
const TRIAL = "core.trial";

interface Props {
  providers: UseQueryResult<Choice[]>;
  provider: string;
  method: string;
  onChange: (provider: string, method: string) => void;
  error?: string;
}
/** Who takes the money online, and what has to be done for that to work. */
export function ProviderFields({ providers, provider, method, onChange, error }: Props) {
  const { t, lang } = useI18n();
  const x = t.selling.payments;
  const can = useCan();
  const all = providers.data;
  const { choice, name } = providerOf({ provider, method }, all, lang);
  // Neither of the two may have a slash in it.
  const value = provider ? `${provider}/${method}` : "";
  const ways = (all ?? []).flatMap((c) =>
    Object.keys(c.methods).map((m) => ({
      value: `${c.id}/${m}`,
      name: providerOf({ provider: c.id, method: m }, all, lang).name,
    })),
  );
  const known = ways.some((w) => w.value === value);
  return (
    <>
      <SelectField
        label={x.provider}
        value={value}
        onChange={(chosen) => {
          const [p = "", m = ""] = chosen.split("/");
          onChange(p, m);
        }}
        error={error}
      >
        {!value && <option value="">{t.common.choose}</option>}
        {/* What has been chosen before stays in sight, even if it cannot be chosen now. */}
        {value && !known && <option value={value}>{name}</option>}
        {ways.map((w) => (
          <option key={w.value} value={w.value}>
            {w.name}
          </option>
        ))}
      </SelectField>
      {providers.isError && <Problem error={providers.error} />}
      {/* Always on the page: screen readers notice only what appears inside of a region they already know. */}
      <div className="stack" aria-live="polite">
        {all && provider && !known && <Callout tone="warn">{x.gone(provider)}</Callout>}
        {provider === TRIAL && <Callout tone="warn">{x.trialAbout}</Callout>}
        {choice?.trouble && (
          <Callout tone="warn" title={x.trouble}>
            <p>{choice.trouble}</p>
            {choice.id !== TRIAL && can("module.read") && (
              <p>
                {/* In a new tab: what has been typed in this window would be lost otherwise. */}
                <Link to={`/modules/${choice.id}${can("setting.read") ? "/settings" : ""}`} target="_blank">
                  {x.moduleSettings}
                </Link>
              </p>
            )}
          </Callout>
        )}
        {all?.every((c) => c.id === TRIAL) && (
          <Callout tone="info">
            <p>{x.noModules}</p>
            {can("module.read") && (
              <p>
                <Link to="/modules" target="_blank">
                  {x.toModules}
                </Link>
              </p>
            )}
          </Callout>
        )}
      </div>
      {choice?.listens && (
        <div className="stack-s">
          <p className="strong">{x.hook}</p>
          <CopyField label={x.hook} value={choice.hook} />
          <p className="small soft">{x.hookHint}</p>
        </div>
      )}
    </>
  );
}

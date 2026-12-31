import { ShieldCheck } from "lucide-react";
import { useMemo, useState } from "react";
import { encode } from "uqr";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { CopyButton, CopyField } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Callout, Problem } from "../../ui/Callout";
import { Form } from "../../ui/Page";
import { CodeField, cleanCode } from "../auth/CodeField";
import css from "./TwoFactorSetup.module.css";

interface Props {
  intro: string;
  start?: string;
  /** The recovery codes are on the screen: they are shown once, so nothing may hide them by accident. */
  onCodes?: () => void;
  onDone: () => void;
}

/** Works on the profile page and in the dialog that appears when an action needs the second factor. */
export default function TwoFactorSetup({ intro, start, onCodes, onDone }: Props) {
  const { t } = useI18n();
  const [offer, setOffer] = useState<api.TotpOffer | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);
  const begin = useAction(() => api.offerTotp(), setOffer, { inline: true });
  if (codes) return <RecoveryCodes codes={codes} onDone={onDone} />;
  if (offer) {
    return (
      <Scan
        offer={offer}
        onCodes={(c) => {
          onCodes?.();
          setCodes(c);
        }}
      />
    );
  }
  return (
    <div className="stack">
      <p>{intro}</p>
      <Problem error={begin.problem} />
      <div>
        <Button look="main" icon={ShieldCheck} busy={begin.busy} onClick={() => begin.start()}>
          {start ?? t.profile.mfaStart}
        </Button>
      </div>
    </div>
  );
}

function Scan({ offer, onCodes }: { offer: api.TotpOffer; onCodes: (codes: string[]) => void }) {
  const { t } = useI18n();
  const form = useForm({
    initial: { code: "" },
    required: ["code"],
    guard: false,
    submit: ({ code }) => api.enableTotp({ body: { offer: offer.offer, code: cleanCode(code) } }),
    done: (r) => onCodes(r.codes),
  });
  return (
    <Form form={form} action={t.profile.mfaConfirm} always>
      <p>{t.profile.mfaScan}</p>
      <QrCode text={offer.uri} label={t.profile.mfaQr} />
      <div className="stack-s">
        <p className="small soft">{t.profile.mfaManual}</p>
        <CopyField label={t.profile.mfaManual} value={offer.secret} />
      </div>
      <p>{t.profile.mfaEnter}</p>
      <CodeField {...form.field("code")} />
    </Form>
  );
}

function QrCode({ text, label }: { text: string; label: string }) {
  const { path, size } = useMemo(() => {
    // Four empty modules around the code: scanners expect them.
    const { data, size } = encode(text, { ecc: "M", border: 4 });
    const path = data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : []))).join("");
    return { path, size };
  }, [text]);
  return (
    <svg className={css.qr} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <path d={path} fill="#000000" />
    </svg>
  );
}

function RecoveryCodes({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  const { t } = useI18n();
  return (
    <div className="stack">
      <Callout tone="warn" title={t.profile.codesTitle}>
        {t.profile.codesText}
      </Callout>
      <ul className={css.codes}>
        {codes.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
      <div className="row">
        <CopyButton text={codes.join("\n")} label={t.profile.codesCopy} />
        <Button look="main" onClick={onDone}>
          {t.profile.codesSaved}
        </Button>
      </div>
    </div>
  );
}

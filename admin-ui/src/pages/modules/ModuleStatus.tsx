import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Badge, type Tone } from "../../ui/Bits";

const tones: Record<string, Tone> = {
  installed: "info",
  active: "good",
  degraded: "bad",
  disabled: "neutral",
  uninstalled: "neutral",
};
export function ModuleStatus({ state }: { state: string }) {
  const { t } = useI18n();
  return <Badge tone={tones[state] ?? "neutral"}>{named(t.modules.states, state)}</Badge>;
}

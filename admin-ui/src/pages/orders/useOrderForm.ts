import { useQueryClient } from "@tanstack/react-query";
import type { OrderView } from "../../api/client.gen";
import { type ApiError, Cancelled, isCode } from "../../api/http";
import { orderQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { type FieldErrors, useForm } from "../../lib/form";
import { toast } from "../../ui/Toasts";
import { type Act, allowed } from "./state";

export interface ActProps {
  /** As it was when the dialog was opened: whatever the person decides is about that, even if the page has changed since. */
  order: OrderView;
  onClose: () => void;
  /** Somebody else has been quicker, and this is what the order is like now. */
  onStale: (now: OrderView) => void;
}
interface Options<V> extends ActProps {
  act: Act;
  initial: V;
  check?: (values: V) => FieldErrors;
  run: (values: V, version: number) => Promise<unknown>;
  fieldOf?: (e: ApiError) => string | undefined;
  /** What is said afterwards. A function if that depends on what has been chosen. */
  done: string | (() => string);
}
/**
 * One step with an order. Two people may have the same order open, so every step says which state of it the person has
 * seen. If that is not true any more, the order is read again and nothing is done behind anybody's back.
 */
export function useOrderForm<V extends object>({ order, act, initial, check, run, fieldOf, done, onClose, onStale }: Options<V>) {
  const { t } = useI18n();
  const queries = useQueryClient();
  return useForm({
    initial,
    check,
    fieldOf,
    messages: { stale: t.orders.stale },
    async submit(values: V) {
      try {
        await run(values, order.version);
      } catch (e) {
        if (isCode(e, "stale")) {
          const now = await queries.fetchQuery({ ...orderQuery(order.id), staleTime: 0 });
          onStale(now);
          if (!allowed(now)[act]) throw new Cancelled();
        }
        throw e;
      }
    },
    done() {
      toast({ kind: "ok", text: typeof done === "function" ? done() : done });
      onClose();
    },
  });
}

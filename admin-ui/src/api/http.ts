import type { Problem } from "./client.gen";

/** `code` is stable and gets translated; `detail` is English and is shown only as a technical detail. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    readonly detail: string,
    readonly field?: string,
    /** Seconds to wait before the next attempt. */
    readonly retryAfter?: number,
    /** Finds the request in the server log. */
    readonly requestId?: string,
  ) {
    super(detail || code);
  }
}
export const isCode = (e: unknown, code: string) => e instanceof ApiError && e.code === code;
/** The person has changed their mind. Not a failure, so nothing is shown. */
export class Cancelled extends Error {}

/**
 * Answers that a person can fix without starting over. The handler shows a dialog and resolves to `true` when the
 * same request should be sent again. Being here, it works for every request, and no screen can forget about it.
 */
type Remedy = () => Promise<boolean>;
const remedies = new Map<string, Remedy>();
export function onProblem(code: "confirm_required" | "mfa_setup_required", remedy: Remedy) {
  // Several requests may stumble at once; they all wait for one dialog.
  let pending: Promise<boolean> | undefined;
  const shared = () => {
    pending ??= remedy().finally(() => {
      pending = undefined;
    });
    return pending;
  };
  remedies.set(code, shared);
  return () => {
    if (remedies.get(code) === shared) remedies.delete(code);
  };
}

let sessionLost: (() => void) | undefined;
export function onSessionLost(handler: () => void) {
  sessionLost = handler;
}

interface Extra {
  query?: Record<string, string | number | boolean | null | undefined>;
  body?: unknown;
  form?: object;
  signal?: AbortSignal;
}

export function address(path: string, query: Extra["query"] = {}) {
  const q = new URLSearchParams(Object.entries(query).flatMap(([k, v]) => (v == null ? [] : [[k, String(v)]])));
  return `/api/admin/v1${path}${q.size ? `?${q}` : ""}`;
}

function payload({ body, form }: Extra): { headers?: HeadersInit; body?: BodyInit } {
  if (form) {
    const data = new FormData();
    for (const [name, value] of Object.entries(form)) if (value != null) data.append(name, value);
    return { body: data };
  }
  return body === undefined ? {} : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) };
}

async function failure(r: Response): Promise<ApiError> {
  const id = r.headers.get("x-request-id") ?? undefined;
  const wait = Number(r.headers.get("retry-after")) || undefined;
  // A proxy in front of the server may answer with its own HTML page.
  const p: Partial<Problem> = await r.json().catch(() => ({}));
  const code = p.code ?? (r.status === 413 ? "too_large" : r.status >= 502 ? "unavailable" : "unexpected");
  return new ApiError(r.status, code, p.detail ?? `HTTP ${r.status}`, p.field ?? undefined, wait, id);
}

export async function send<T>(method: string, path: string, extra: Extra): Promise<T> {
  for (;;) {
    let r: Response;
    try {
      r = await fetch(address(path, extra.query), { method, signal: extra.signal, ...payload(extra) });
    } catch (e) {
      if (extra.signal?.aborted) throw e;
      throw new ApiError(0, "network", String(e));
    }
    if (r.ok) return (r.status === 204 ? undefined : await r.json()) as T;
    const error = await failure(r);
    if (error.code === "unauthenticated") sessionLost?.();
    const remedy = remedies.get(error.code);
    if (!remedy) throw error;
    if (!(await remedy())) throw new Cancelled();
  }
}

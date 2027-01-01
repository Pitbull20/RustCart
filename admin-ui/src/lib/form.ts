import { useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { ApiError, Cancelled } from "../api/http";
import { useI18n } from "../i18n";
import { describe } from "./describe";
import { useUnsaved } from "./router";
import { same } from "./same";

type Name<V> = keyof V & string;
export type FieldErrors = Record<string, string>;

interface Options<V, R> {
  /** The saved state. When it changes on the server and there are no edits here, the form follows. */
  initial: V;
  required?: Name<V>[];
  /** Mistakes that can be seen without the server, by field. */
  check?: (values: V) => FieldErrors;
  /** `base` is what the edits started from. */
  submit: (values: V, base: V) => Promise<R>;
  /** The form is already clean here, so it is fine to leave the page. `now` may have more than what has been sent. */
  done?: (result: R, now: V) => void | Promise<void>;
  /** Texts for codes that mean something special in this form. */
  messages?: Record<string, string>;
  /** `false` for passwords and codes: there is nothing to regret when leaving. */
  guard?: boolean;
  /** A better text for an error, if there is one. */
  explain?: (e: ApiError) => string | undefined;
  /** Where to show an error whose field is called differently here. */
  fieldOf?: (e: ApiError) => string | undefined;
  /** Before the mistakes are shown: a chance to open the place where they are. */
  failed?: (fields: FieldErrors) => void;
  /** What is known to be wrong from the start: the server has found it in what this form had made before. */
  mistakes?: FieldErrors;
}

export function useForm<V extends object, R>(o: Options<V, R>) {
  const { t } = useI18n();
  const queries = useQueryClient();
  const [base, setBase] = useState(o.initial);
  const [values, setValues] = useState(o.initial);
  const [seen, setSeen] = useState(o.initial);
  const [errors, setErrors] = useState<FieldErrors>(o.mistakes ?? {});
  const [problem, setProblem] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [failures, setFailures] = useState(o.mistakes ? 1 : 0);
  const element = useRef<HTMLFormElement>(null);
  const shown = useRef(new Set<string>());
  const zones = useRef(new Set<string>());
  const dirty = !same(values, base);
  const unsaved = useRef(false);
  const latest = useRef(values);

  if (!same(o.initial, seen)) {
    setSeen(o.initial);
    if (!dirty) {
      setBase(o.initial);
      setValues(o.initial);
    }
  }
  useEffect(() => {
    unsaved.current = dirty;
    latest.current = values;
  }, [dirty, values]);
  useUnsaved(() => o.guard !== false && unsaved.current);

  useEffect(() => {
    if (!failures) return;
    const wrong = element.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-problem]');
    wrong?.focus();
  }, [failures]);

  const fail = (fields: FieldErrors, rest: unknown = null) => {
    o.failed?.(fields);
    setErrors(fields);
    setProblem(rest);
    setFailures((n) => n + 1);
  };
  /** The field on the screen that an error belongs to: `zones` also answers for `zones.0.price` if that one is not shown. */
  const placeOf = (field: string | undefined): string | undefined =>
    !field || shown.current.has(field) || [...zones.current].some((z) => field.startsWith(`${z}.`))
      ? field
      : placeOf(field.slice(0, Math.max(0, field.lastIndexOf("."))));

  async function onSubmit(e?: FormEvent) {
    e?.preventDefault();
    e?.stopPropagation();
    if (busy) return;
    const empty = (o.required ?? []).filter((name) => {
      const v = values[name];
      return typeof v === "string" ? !v.trim() : v == null;
    });
    const local = { ...o.check?.(values), ...Object.fromEntries(empty.map((name) => [name, t.codes.errors.required])) };
    if (Object.keys(local).length) return fail(local);
    setErrors({});
    setProblem(null);
    setBusy(true);
    try {
      const result = await o.submit(values, base);
      setBase(values);
      unsaved.current = false;
      await o.done?.(result, latest.current);
      void queries.invalidateQueries();
    } catch (e) {
      if (e instanceof Cancelled) return;
      if (e instanceof ApiError) {
        // The sign-in page is already shown; what was typed here waits underneath.
        if (e.code === "unauthenticated") return;
        const field = placeOf(o.fieldOf?.(e) ?? e.field);
        const text = o.explain?.(e) ?? o.messages?.[e.code] ?? describe(e, t);
        if (field) return fail({ [field]: text });
      }
      fail({}, e);
    } finally {
      setBusy(false);
    }
  }

  // A corrected field should not keep complaining.
  const forgive = useCallback((path: string) => {
    setErrors((all) => {
      const left = Object.entries(all).filter(([k]) => k !== path && !k.startsWith(`${path}.`));
      return left.length === Object.keys(all).length ? all : Object.fromEntries(left);
    });
  }, []);
  /** `at` is the part that has really been edited, if the field is a large one: mistakes of the rest stay. */
  const update = useCallback(
    <K extends Name<V>>(name: K, next: (value: V[K]) => V[K], at: string = name) => {
      setValues((v) => ({ ...v, [name]: next(v[name]) }));
      forgive(at);
    },
    [forgive],
  );
  const set = useCallback(<K extends Name<V>>(name: K, value: V[K]) => update(name, () => value), [update]);
  /** The mistake of a field, and a promise that it is going to be shown next to it. */
  const error = (path: string): string | undefined => {
    shown.current.add(path);
    return errors[path];
  };

  /** A promise that whatever is wrong inside of `path` is going to be shown there, however deep it is. */
  const zone = (path: string) => {
    zones.current.add(path);
  };

  return {
    values,
    base,
    dirty,
    busy,
    errors,
    problem,
    messages: o.messages,
    element,
    onSubmit,
    set,
    update,
    error,
    zone,
    setProblem,
    /** Everything a field component needs. */
    field: <K extends Name<V>>(name: K) => ({
      name,
      value: values[name],
      onChange: (value: V[K]) => set(name, value),
      error: error(name),
      required: o.required?.includes(name) ?? false,
    }),
    /** Starts again from other saved values, with some edits on top if needed. */
    restart(from: V, edits: Partial<V> = {}) {
      setSeen(from);
      setBase(from);
      setValues({ ...from, ...edits });
      setErrors({});
      setProblem(null);
    },
  };
}
export type FormOf<V extends object> = ReturnType<typeof useForm<V, unknown>>;
export type Form = Pick<
  ReturnType<typeof useForm<object, unknown>>,
  "element" | "onSubmit" | "busy" | "dirty" | "problem" | "messages"
>;

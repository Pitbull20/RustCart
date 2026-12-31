import { afterEach, expect, test, vi } from "vitest";
import { ApiError, Cancelled, onProblem, onSessionLost, send } from "./http";

const refuse = (status: number, body: object, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers });
const server = (...answers: (() => Response)[]) => {
  const fetch = vi.fn(async (_url: string, _init: RequestInit) => {
    const answer = answers.shift();
    if (!answer) throw new TypeError("no more answers");
    return answer();
  });
  vi.stubGlobal("fetch", fetch);
  return fetch;
};
const confirm = () => refuse(403, { status: 403, code: "confirm_required", detail: "" });
const ok = () => new Response('{"id":"1"}');
const post = () => send<{ id: string }>("POST", "/staff", { body: { name: "A" } });
afterEach(() => vi.unstubAllGlobals());

test("after the password the very same request is sent again", async () => {
  const fetch = server(confirm, ok);
  const off = onProblem("confirm_required", async () => true);
  expect(await post()).toEqual({ id: "1" });
  expect(fetch.mock.calls[1]).toEqual(fetch.mock.calls[0]);
  off();
});
test("several requests wait for one dialog", async () => {
  server(confirm, confirm, ok, ok);
  const dialog = vi.fn(async () => true);
  const off = onProblem("confirm_required", dialog);
  await Promise.all([post(), post()]);
  expect(dialog).toHaveBeenCalledTimes(1);
  off();
});
test("changing one's mind is not an error of the server", async () => {
  const fetch = server(confirm);
  const off = onProblem("confirm_required", async () => false);
  await expect(post()).rejects.toBeInstanceOf(Cancelled);
  expect(fetch).toHaveBeenCalledTimes(1);
  off();
  server(confirm);
  await expect(post()).rejects.toMatchObject({ code: "confirm_required" });
});
test("everything the server says about an error is kept", async () => {
  server(() =>
    refuse(429, { status: 429, code: "too_many_attempts", detail: "wait" }, { "retry-after": "30", "x-request-id": "r1" }),
  );
  await expect(post()).rejects.toMatchObject({ code: "too_many_attempts", retryAfter: 30, requestId: "r1" });
  server(() => refuse(422, { status: 422, code: "bad_name", detail: "", field: "name" }));
  await expect(post()).rejects.toMatchObject({ code: "bad_name", field: "name" });
});
test("answers that are not from our server", async () => {
  server(() => new Response("<h1>Bad gateway</h1>", { status: 502 }));
  await expect(post()).rejects.toMatchObject({ code: "unavailable" });
  server();
  const error = await post().catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiError);
  expect(error).toMatchObject({ code: "network" });
});
test("the end of the session is noticed in any request", async () => {
  server(() => refuse(401, { status: 401, code: "unauthenticated", detail: "" }));
  const lost = vi.fn();
  onSessionLost(lost);
  await expect(post()).rejects.toMatchObject({ status: 401 });
  expect(lost).toHaveBeenCalled();
});
test("parameters that are not given are not sent", async () => {
  const fetch = server(ok);
  await send("GET", "/audit", { query: { before: undefined, target_kind: null, target_id: "a b" } });
  expect(fetch.mock.calls[0]?.[0]).toBe("/api/admin/v1/audit?target_id=a+b");
});

import { expect, test } from "vitest";
import { parseCron, writeCron } from "./cron";

test("simple schedules survive the way there and back", () => {
  for (const cron of ["30 3 * * *", "5 0 * * 0", "0 23 * * 6", ""]) {
    const simple = parseCron(cron);
    expect(simple && writeCron(simple), cron).toBe(cron);
  }
  expect(parseCron("5 7 * * *")).toEqual({ mode: "daily", time: "07:05" });
});
test("everything else is left to people who know cron", () => {
  for (const cron of ["*/5 * * * *", "0 3 1 * *", "0 3 * * 1-5", "0 3 * * MON", "61 3 * * *", "0 24 * * *", "daily"]) {
    expect(parseCron(cron), cron).toBeNull();
  }
});

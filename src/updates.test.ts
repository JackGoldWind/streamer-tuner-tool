import { expect, it } from "vitest";
import { dueCheck } from "./updates";

const HOUR = 3600 * 1000;
it("solo pregunta si está activado y como mucho una vez al día", () => {
  const now = 1000 * HOUR;
  expect(dueCheck(false, null, now)).toBe(false);
  expect(dueCheck(true, null, now)).toBe(true);
  expect(dueCheck(true, String(now - HOUR), now)).toBe(false);
  expect(dueCheck(true, String(now - 25 * HOUR), now)).toBe(true);
  expect(dueCheck(true, String(now + HOUR), now)).toBe(true);
  expect(dueCheck(true, "basura", now)).toBe(true);
});

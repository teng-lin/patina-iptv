import { expect, open, test } from "nsh/test";

test("organization slots and optional text follow placement", async () => {
  const app = await open("./App.tsx", { width: 640, height: 360, clock: { time: 0 } });
  expect(app.count("id:tsx-organization-header")).toBe(1);
  expect(app.count("id:tsx-organization-controls")).toBe(1);
  const labels = ["Groups", "Select", "No rows", "Hidden"];
  for (const label of labels) expect(app.texts()).toContain(label);
  await app.press("id:close");
  expect(app.texts()).toContain("inline");
  expect(app.count("id:close")).toBe(0);
  for (const label of labels) expect(app.texts().includes(label)).toBe(false);
  await app.press("id:panel-button");
  expect(app.texts()).toContain("panel");
  await app.press("id:screen-button");
  expect(app.texts()).toContain("screen");
  expect(app.count("id:close")).toBe(1);
});

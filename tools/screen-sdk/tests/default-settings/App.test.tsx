import { expect, open, test } from "nsh/test";

test("Settings keeps playlist actions separate and respects disabled controls", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 720, height: 480 });
  for (const id of ["row-list", "section", "active-example", "plain-toggle"]) {
    expect(app.count("id:" + id)).toBe(1);
  }
  expect(app.texts().includes("Sample note")).toBe(true);
  expect(app.texts().includes("✓ Online")).toBe(true);
  for (const id of ["locked", "more-locked", "delete-locked"]) {
    expect(app.enabled("id:" + id)).toBe(false);
  }
  expect(app.texts().includes("idle")).toBe(true);
  expect(app.accessibility("id:section")?.role).toBe("header");
  expect(app.accessibility("id:example")?.checked).toBe("true");
  expect(app.accessibility("id:more-example")?.selected).toBe(true);
  expect(app.accessibility("id:delete-example")?.label).toBe("Remove");
  expect(app.accessibility("id:toggle")?.role).toBe("switch");
  await app.rightClick("id:example");
  expect(app.texts().includes("hold example")).toBe(true);
  await app.longPress("id:toggle");
  expect(app.texts().includes("hold toggle")).toBe(true);
  for (const [id, result] of [
    ["example", "press example"], ["more-example", "more example"],
    ["delete-example", "remove example"], ["toggle", "press toggle"],
  ]) {
    await app.press("id:" + id);
    expect(app.texts().includes(result)).toBe(true);
  }
});

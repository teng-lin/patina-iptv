import { expect, open, test } from "nsh/test";

test("chooser preserves checked text, moves focus and invokes the selected action", async () => {
  const app = await open("./App.tsx", { width: 480, height: 320, clock: { time: 0 } });
  expect(app.count("id:tsx-chooser-focused >> text:✓  Garden")).toBe(1);
  expect(app.count("id:tsx-chooser-row")).toBe(2);
  await app.press("id:tsx-chooser-focused");
  expect(app.texts()).toContain("Selected");
  expect(app.count("id:tsx-chooser-focused >> text:Close")).toBe(1);
  await app.press("id:tsx-chooser-focused");
  expect(app.texts()).toContain("Closed");
  expect(app.count("id:tsx-chooser-focused")).toBe(0);
});

test("chooser exposes option and action roles and blocks disabled input", async () => {
  const app = await open("./App.tsx", { width: 480, height: 320, clock: { time: 0 } });
  expect(app.count("role:option[Garden]")).toBe(1);
  expect(app.count("role:button[Close]")).toBe(1);
  expect(app.accessibility("role:option[Garden]")).toMatchObject({ selected: true, checked: "true" });
  expect(app.accessibility("role:option[Unavailable]")?.disabled).toBe(true);
  await expect(app.press("role:option[Unavailable]")).rejects.toMatchObject({
    code: "ERR_NSH_TEST_DISABLED",
  });
  expect(app.texts()).toContain("Choose");
});

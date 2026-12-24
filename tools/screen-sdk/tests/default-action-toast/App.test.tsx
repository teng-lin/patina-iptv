import { expect, open, test } from "nsh/test";

test("the toast button exposes Undo and activates once per press", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 640, height: 360 });
  expect(app.shows("Removed Cedar")).toBe(true);
  expect(app.count("id:toast-bubble >> id:toast-action")).toBe(1);
  expect(app.shows("label:Undo")).toBe(true);
  expect(app.accessibility("id:toast-action")).toMatchObject({ role: "button", label: "Undo", selected: true });
  expect(app.layout("id:toast-action")!.height).toBeGreaterThanOrEqual(48);
  expect(app.shows("Presses 0")).toBe(true);
  await app.press("id:toast-action");
  expect(app.shows("Presses 1")).toBe(true);
});

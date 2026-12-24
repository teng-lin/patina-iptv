import { expect, open, test } from "nsh/test";

test("header, shift controls, destructive rows and backdrop", async () => {
  const app = await open("./App.tsx", {width: 1000, height: 720, clock: {time: 0}});
  expect(app.texts()).toContain("Fixture guide");
  expect(app.count("id:guide-sources-notice")).toBe(1);
  expect(app.texts()).not.toContain("Close");
  const arrow = app.layout("id:guide-sources-close")!;
  expect(arrow).toMatchObject({ width: 48, height: 48 });
  expect(app.layout("text:Fixture guide")!.x).toBe(arrow.x + 60);
  await app.press("id:guide-sources-close");
  expect(app.count("id:guide-source-actions-scroll")).toBe(1);
  expect(app.texts()).toContain("Origin");
  expect(app.texts()).toContain("Current");
  await app.press("id:shift-minus");
  expect(app.count("id:guide-source-clear")).toBe(1);
  expect(app.count("id:guide-source-actions-scroll")).toBe(0);
  expect(app.count("text:Origin")).toBe(0);
  expect(app.texts()).toContain("Continue?");
  await app.press("id:remove");
  await app.press("id:shift-plus");
  expect(app.count("id:guide-source-confirm")).toBe(1);
  expect(app.count("id:remove-plus")).toBe(0);
  await app.press("id:guide-sources-backdrop", { position: { x: 20, y: 20 } });
  expect(app.count("id:guide-sources-modal-root")).toBe(0);
  expect(app.count("id:guide-sources-close")).toBe(1);
});

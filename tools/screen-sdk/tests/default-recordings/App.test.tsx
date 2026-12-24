import { expect, open, test } from "nsh/test";

test("header, sections and bound controls", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:recordings-pilot-focused");
  expect(app.enabled("id:play")).toBe(false);
  expect(app.accessibility("id:delete")?.selected).toBe(true);
  for (const label of ["Two saved", "Slot content", "Offline", "Retired", "Past schedules", "Hill"])
    expect(app.texts()).toContain(label);
  expect(app.count("id:recording-return-icon")).toBe(1);
  await app.press("role:button[Return]");
  expect(app.texts()).toContain("Returned");
  expect(app.texts()).not.toContain("Exit");
  expect(app.layout("role:button[Exit]")).toMatchObject({ x: 20, y: 16 + (app.layout("id:recordings-pilot-header")?.y ?? 0), width: 48, height: 48 });
  await app.press("role:button[Exit]");
  expect(app.texts()).toContain("Closed");
});

test("confirmation replaces controls and cancel restores them", async () => {
  const app = await open("./App.tsx");
  await app.press("role:button[Delete]");
  await app.waitFor("id:recording-delete-confirmation");
  expect(app.accessibility("id:recording-delete-cancel")?.selected).toBe(true);
  expect(app.accessibility("id:recording-delete-confirm")?.selected).toBe(false);
  expect(app.texts()).toContain("In use");
  for (const id of ["recordings-pilot-header", "recording-return-to-player", "retired-schedules"])
    expect(app.count("id:" + id)).toBe(0);
  await app.press("role:button[Keep]");
  await app.waitFor("id:delete");
  expect(app.count("id:recording-delete-confirmation")).toBe(0);
  await app.press("id:delete");
  await app.press("role:button[Remove]");
  expect(app.texts()).toContain("Removed");
});

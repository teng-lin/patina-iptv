import { expect, open, test } from "nsh/test";

test("Game check moves from dialog to hint and expanded matchday choices", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  expect(app.shows("River v Hill")).toBe(true);
  expect(app.accessibility("Yes")?.selected).toBe(true);
  expect(app.viewStyle("Yes")?.backgroundColor).toBe("#c8ddebff");
  expect(app.layout("Later")?.y).toBe(app.layout("Yes")?.y);
  await app.press("Later");
  expect(app.shows("Wrong channel?")).toBe(true);
  expect(app.shows("River v Hill")).toBe(false);
  await app.press("Wrong channel? Change channel");
  expect(app.shows("Start Later Expand")).toBe(true);
  expect(app.layout("Keep watching")?.x).toBe(app.layout("Confirm channel")?.x);
  expect(app.layout("Find")?.height).toBe(48);
  await app.press("Confirm channel");
  await app.press("No");
  await app.press("Find");
  expect(app.shows("Start Later Expand Yes No Find")).toBe(true);
});

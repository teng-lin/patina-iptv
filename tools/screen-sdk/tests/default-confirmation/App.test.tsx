import { expect, open, test } from "nsh/test";

test("Default confirmation keeps the final action separate and preserves selection", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  expect(app.shows("Leave room?")).toBe(true);
  expect(app.shows("Return to the lobby.")).toBe(true);
  expect(app.accessibility("Leave")?.role).toBe("button");
  expect(app.accessibility("Leave")?.selected).toBe(true);
  expect(app.accessibility("Wait")?.disabled).toBe(true);
  expect(app.viewStyle("Leave")?.backgroundColor).toBe("#123456ff");
  expect(app.layout("Leave")?.height).toBe(48);
  expect(app.layout("Stay")?.y).toBe(app.layout("Leave")!.y + 56);
  await app.press("Stay");
  expect(app.shows("Start S")).toBe(true);
  await app.press("Leave");
  expect(app.shows("Start S L")).toBe(true);
});

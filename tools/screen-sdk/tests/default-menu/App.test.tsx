import { expect, open, test } from "nsh/test";

test("menu, game sheet and recording use only the supplied offers", async () => {
  const app = await open("./App.tsx", {width:540, height:1100, platform:"linux", clock:{time:0}});
  expect(app.texts()).toContain("Options");
  expect(app.texts()).toContain("Match");
  expect(app.texts()).toContain("Replay");
  expect(app.texts()).not.toContain("Hidden");
  expect(app.enabled("Unavailable")).toBe(false);
  expect(app.accessibility("North · Local")?.role).toBe("checkbox");
  await app.press("North · Local");
  expect(app.texts()).toContain("_P");
  await app.rightClick("North · Local");
  expect(app.texts()).toContain("_PC");
  await app.longPress("North · Local");
  expect(app.texts()).toContain("_PCC");
  await app.press("South · Local · Listed");
  await app.press("id:sports-sheet-back");
  await app.press("Record");
  expect(app.texts()).toContain("_PCCSBR");
});

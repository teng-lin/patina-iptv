import { expect, open, test } from "nsh/test";

test("agenda offers group selection, options and scores", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("role:tab[Pool A]");
  await app.press("id:group");
  expect(app.texts()).toContain("group");
  await app.longPress("id:group");
  expect(app.texts()).toContain("Options group");
  await app.press("role:switch[Scores]");
  expect(app.texts()).toContain("scores");
});

test("desktop group context menu invokes details", async () => {
  const app = await open("./App.tsx", { platform: "linux" });
  await app.waitFor("id:group");
  await app.rightClick("id:group");
  expect(app.texts()).toContain("Options group");
});

test("schedule, preview and both rail sections keep distinct targets", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:No games");
  for (const label of ["Fixtures", "Delayed", "Game A"]) expect(app.texts()).toContain(label);
  expect(app.count("id:tsx-sports-preview")).toBe(1);
  expect(app.count("id:tsx-sports-rail")).toBe(1);
  expect(app.count("id:sports-header")).toBe(1);
  for (const [target, result] of [
    ["id:sports-next-schedule", "Next"], ["id:sports-preview", "Opened"],
    ["id:sports-corner-back", "Returned"], ["role:tab[Cup]", "Tab Cup"],
    ["role:tab[More]", "Tab More"],
  ] as const) {
    await app.press(target);
    expect(app.texts()).toContain(result);
  }
});

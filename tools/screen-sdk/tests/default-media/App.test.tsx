import { expect, open, test } from "nsh/test";

test("detail separates season and suppresses hidden panels", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:vod-pilot-title");
  expect(app.count("id:vod-pilot-title")).toBe(1);
  expect(app.count("id:vod-pilot-actions >> id:vod-season")).toBe(0);
  expect(app.count("id:vod-season")).toBe(1);
  expect(app.count("id:off")).toBe(1);
  expect(app.enabled("id:off")).toBe(false);
  expect(app.enabled("id:play")).toBe(true);
  await app.press("role:button[Play]");
  await app.press("id:vod-season");
  expect(app.texts()).toContain("Idle play season");
});

test("browse preserves catalog, rail and individual actions", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:tsx-vod-browse-nav");
  expect(app.texts()).toContain("Nothing here");
  expect(app.texts()).toContain("Catalog");
  await app.press("role:button[Movies]");
  await app.press("role:button[Local]");
  await app.press("id:tsx-vod-browse-tools >> role:button[Sort]");
  await app.press("role:tab[Shows]");
  expect(app.accessibility("id:vod-nav-close")?.name).toBe("Close");
  const nav = app.layout("id:tsx-vod-browse-nav"), close = app.layout("id:vod-nav-close");
  expect([close!.x - nav!.x, close!.y - nav!.y]).toEqual([20, 16]);
  await app.press("id:vod-nav-close");
  expect(app.texts()).toContain("Idle movies local sort shows close");
});

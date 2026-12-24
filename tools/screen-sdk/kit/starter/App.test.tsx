import { expect, open, test } from "nsh/test";

test("API 5 snapshot selection", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:API 5");
  await app.press("id:legacy >> role:button[Garden · Morning]");
  expect(app.texts()).toContain("Selected Garden");
});

test("a reused position selects its current offer and disappears under cover", async () => {
  const app = await open("./App.tsx");
  const slot = "id:live >> id:station-0";
  await app.press("id:live >> role:button[River · Morning]");
  expect(app.texts()).toContain("Selected River");
  await app.press("id:advance");
  await app.press("id:live >> role:button[Hill · Morning]");
  expect(app.texts()).toContain("Selected Hill");
  await app.press("id:advance");
  expect(app.count(slot)).toBe(0);
  expect(app.count("id:legacy >> id:station-0")).toBe(1);
  await app.press("id:advance");
  expect(app.texts()).toContain("No scheduled channels");
  expect(app.count(slot)).toBe(0);
  await app.press("id:advance");
  await app.press(slot);
  expect(app.texts()).toContain("Selected River");
});

test("pointer hides the key ring and the next key restores it on the same station", async () => {
  const app = await open("./App.tsx");
  const ring = "id:live >> id:station-0-focus";
  await app.waitFor(ring);
  await app.press("id:mode");
  expect(app.count(ring)).toBe(0);
  expect(app.count("id:live >> role:button[River · Morning]")).toBe(1);
  await app.press("id:mode");
  await app.waitFor(ring);
  expect(app.texts()).toContain("No selection");
});

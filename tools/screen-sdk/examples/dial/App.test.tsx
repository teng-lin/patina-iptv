import { expect, open, test } from "nsh/test";

test("API 5 snapshot selection", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:API 5");
  await app.press("id:legacy >> role:button[Garden · Morning]");
  expect(app.texts()).toContain("Selected Garden");
});

test("a reused position selects its current offer and disappears under cover", async () => {
  const app = await open("./App.tsx");
  const slot = "id:live >> id:trial-select-0";
  await app.press("id:live >> role:button[River · Morning]");
  expect(app.texts()).toContain("Selected River");
  await app.press("id:advance");
  await app.press("id:live >> role:button[Hill · Morning]");
  expect(app.texts()).toContain("Selected Hill");
  await app.press("id:advance");
  expect(app.count(slot)).toBe(0);
  expect(app.count("id:legacy >> id:trial-select-0")).toBe(1);
  await app.press("id:advance");
  expect(app.texts()).toContain("No scheduled channels");
  expect(app.count(slot)).toBe(0);
  await app.press("id:advance");
  await app.press(slot);
  expect(app.texts()).toContain("Selected River");
});

test("next listing and independent options follow the new channel", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:API 5");
  const menu = "id:live >> id:trial-options-0";
  expect(app.texts()).toContain("Midday");
  await app.press(menu);
  expect(app.texts()).toContain("Options for River");
  await app.press("id:advance");
  await app.press(menu);
  expect(app.texts()).toContain("Options for Hill");
  await app.press("id:advance");
  expect(app.count(menu)).toBe(0);
});

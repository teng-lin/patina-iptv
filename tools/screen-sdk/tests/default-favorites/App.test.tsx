import { expect, open, test } from "nsh/test";

test("bound Favorites controls cancel and confirm with different outcomes", async () => {
  const app = await open("./App.tsx", { width: 640, height: 360, clock: { time: 0 } });
  expect(app.texts()).toContain("Favorites");
  expect(app.texts()).toContain("2 of 2");
  expect(app.count("id:clear")).toBe(1);
  expect(app.count("id:confirm")).toBe(0);
  await app.press("id:clear");
  expect(app.texts()).toContain("Clear favorites?");
  expect(app.texts()).toContain("This removes both channels.");
  expect(app.count("id:cancel")).toBe(1);
  expect(app.count("id:confirm")).toBe(1);
  await app.press("id:cancel");
  expect(app.count("id:clear")).toBe(1);
  expect(app.texts()).toContain("2 of 2");
  await app.press("id:clear");
  expect(app.count("id:confirm")).toBe(1);
  await app.press("id:confirm");
  expect(app.texts()).toContain("0 of 2");
  expect(app.count("id:clear")).toBe(0);
  expect(app.count("id:confirm")).toBe(0);
});

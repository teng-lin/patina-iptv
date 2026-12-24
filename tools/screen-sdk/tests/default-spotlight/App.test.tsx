import { expect, open, test } from "nsh/test";

test("expanded navigation covers the left edge without resizing sports", async () => {
  const app = await open("./App.tsx", { width: 640, height: 360, clock: { time: 0 } });
  expect(app.count("id:rail")).toBe(0);
  expect(app.layout("id:fixture")!.width).toBe(640);
  await app.press("id:fixture");
  expect(app.count("id:rail")).toBe(1);
  const rail = app.layout("id:rail")!;
  expect(rail.x).toBe(0);
  expect(rail.y).toBe(0);
  expect(rail.width).toBe(124);
  expect(rail.height).toBe(360);
  expect(app.layout("id:fixture")!.width).toBe(640);
  expect(app.layout("id:fixture")!.height).toBe(360);
  await app.press("id:rail");
  expect(app.count("id:rail")).toBe(0);
  expect(app.texts()).toContain("North field");
});

import { expect, open, test } from "nsh/test";

test("list preview shows times, swipe replaces the copy and hides times", async () => {
  const app = await open("./App.tsx", { width: 390, height: 600, clock: { time: 0 } });
  function checkList() {
    expect(app.count("id:tsx-channel-preview")).toBe(1);
    expect(app.count("id:channel-preview-channel")).toBe(1);
    expect(app.count("id:swipe-preview-channel")).toBe(0);
    expect(app.texts()).toEqual(["Field 1", "Singles", "10:00 – 11:00", "Switch mode"]);
  }
  checkList();
  await app.press("id:switch-mode");
  expect(app.count("id:tsx-channel-preview")).toBe(1);
  expect(app.count("id:swipe-preview-channel")).toBe(1);
  expect(app.count("id:channel-preview-channel")).toBe(0);
  expect(app.texts()).toEqual(["Field 2", "Doubles", "Switch mode"]);
  await app.press("id:switch-mode");
  checkList();
});

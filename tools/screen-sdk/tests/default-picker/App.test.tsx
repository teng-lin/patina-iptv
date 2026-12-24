import { expect, open, test } from "nsh/test";

test("Picker distinguishes guide assignment from channel focus and blocks unavailable actions", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const text of ["Guide", "River", "Choose a listing", "Local", "Assigned", "Channels"]) {
    expect(app.shows(text)).toBe(true);
  }
  expect(app.shows("Hidden")).toBe(false);
  expect(app.shows("Unused")).toBe(false);
  expect(app.accessibility("Hill")?.role).toBe("option");
  expect(app.accessibility("Hill")?.selected).toBe(true);
  expect(app.layout("Hill")?.height).toBe(50);
  expect(app.accessibility("Valley")?.selected).toBe(false);
  expect(app.accessibility("Valley")?.disabled).toBe(true);
  expect(app.accessibility("Clear")?.role).toBe("button");
  expect(app.accessibility("Clear")?.selected).toBe(true);
  expect(app.layout("Clear")?.height).toBe(48);
  expect(app.accessibility("Close")?.disabled).toBe(true);
  await app.press("Hill");
  expect(app.shows("Start H")).toBe(true);
  await app.press("Clear");
  expect(app.shows("Start H C")).toBe(true);
});

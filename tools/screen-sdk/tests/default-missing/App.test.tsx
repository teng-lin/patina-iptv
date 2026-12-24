import { expect, open, test } from "nsh/test";

test("Default missing favorites keeps review and dismiss distinct and respects disabled and compact states", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 640, height: 360 });
  expect(app.shows("Two unavailable")).toBe(true);
  for (const label of ["Review", "Dismiss"]) {
    expect(app.accessibility(label)?.role).toBe("button");
    expect(app.layout(label)?.height).toBe(54);
  }
  expect(app.shows("×")).toBe(true);
  expect(app.accessibility("Pending")?.disabled).toBe(true);
  expect(app.layout("Pending")?.height).toBe(36);
  expect(app.viewStyle("Pending")?.opacity).toBe(0.5);
  expect(app.shows("Compact")).toBe(true);
  expect(app.shows("Hidden")).toBe(false);
  await app.press("Review");
  expect(app.shows("Start R")).toBe(true);
  await app.press("Dismiss");
  expect(app.shows("Start R D")).toBe(true);
});

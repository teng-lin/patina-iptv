import { expect, open, test } from "nsh/test";

test("Player panel keeps dimmed explanations pressable alongside retry", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const label of ["Controls", "Tiles", "Retry"]) {
    expect(app.accessibility(label)?.role).toBe("button");
    expect(app.accessibility(label)?.selected).toBe(label !== "Tiles");
  }
  expect(app.viewStyle("Controls")?.backgroundColor).toBe("#123456ff");
  expect(app.viewStyle("Retry")?.backgroundColor).toBe("#112233ff");
  for (const text of ["Cast done", "Waiting", "Interrupted", "Try again", "Sample detail"]) {
    expect(app.shows(text)).toBe(true);
  }
  await app.press("Tiles");
  expect(app.shows("Start T")).toBe(true);
  await app.press("Controls");
  await app.press("Retry");
  expect(app.shows("Start T C R")).toBe(true);
});

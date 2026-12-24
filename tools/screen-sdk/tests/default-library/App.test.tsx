import { expect, open, test } from "nsh/test";

test("Default library shows the focused row, warning and independent actions", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 840, height: 480 });
  for (const text of ["Setup", "Library", "Choose items", "Local list", "12", "Included", "Check selection"]) {
    expect(app.shows(text)).toBe(true);
  }
  expect(app.accessibility("Channels")?.selected).toBe(true);
  expect(app.accessibility("Clear")?.disabled).toBe(true);
  expect(app.accessibility("Save")?.role).toBe("button");
  expect(app.layout("Save")?.height).toBe(44);
  await app.press("Channels");
  expect(app.shows("Start row")).toBe(true);
  await app.press("Save");
  expect(app.shows("Start row save")).toBe(true);
});

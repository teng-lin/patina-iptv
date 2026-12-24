import { expect, open, test } from "nsh/test";

test("Inspect keeps status text and separate Back and Close targets", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const label of ["Inspect", "Today", "Sample only", "Checking",
    "Missing listing", "One channel", "No samples"]) {
    expect(app.shows(label)).toBe(true);
  }
  expect(app.accessibility("Back")?.role).toBe("button");
  expect(app.accessibility("Close")?.role).toBe("button");
  const back = app.layout("Back")!;
  expect(back.height).toBe(48);
  expect(app.layout("Close")?.x).toBe(back.x + back.width + 12);
  await app.press("Back");
  expect(app.shows("Start back")).toBe(true);
  await app.press("Close");
  expect(app.shows("Start back close")).toBe(true);
});

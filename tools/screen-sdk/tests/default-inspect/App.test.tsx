import { expect, open, test } from "nsh/test";

test("Inspect keeps status text and one corner arrow, Back before Close", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const label of ["Inspect", "Today", "Sample only", "Checking",
    "Missing listing", "One channel", "No samples"]) {
    expect(app.shows(label)).toBe(true);
  }
  const corner = { x: 20, y: 16, width: 48, height: 48 };
  expect(app.accessibility("Back")?.role).toBe("button");
  expect(app.layout("Back")).toMatchObject(corner);
  expect(app.count("id:guide-inspect-close")).toBe(0);
  await app.press("Back");
  expect(app.shows("Start back")).toBe(true);
  expect(app.accessibility("Close")?.role).toBe("button");
  expect(app.layout("Close")).toMatchObject(corner);
  await app.press("Close");
  expect(app.shows("Start back close")).toBe(true);
  for (const word of ["Back", "Close"]) expect(app.texts()).not.toContain(word);
});

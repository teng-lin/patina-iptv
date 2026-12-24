import { expect, open, test } from "nsh/test";

test("Default rail keeps selected and collapsed tabs independently actionable", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const [label, selected, fill] of [
    ["River", true, "#123456"], ["Hill", false, "#654321"],
  ] as const) {
    expect(app.accessibility(label)?.role).toBe("tab");
    expect(app.layout(label)?.height).toBe(48);
    expect(app.layout(label)?.x).toBe(6);
    expect(app.accessibility(label)?.selected).toBe(selected);
    expect(app.viewStyle(label)?.backgroundColor).toBe(fill + "ff");
  }
  expect(app.viewStyle("text:River")?.opacity).toBe(1);
  expect(app.viewStyle("text:Hill")?.opacity).toBe(0);
  await app.press("Hill");
  expect(app.shows("Start H")).toBe(true);
  await app.press("River");
  expect(app.shows("Start H R")).toBe(true);
});

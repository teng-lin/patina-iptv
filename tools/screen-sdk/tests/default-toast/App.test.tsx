import { expect, open, test } from "nsh/test";

test("Passive toast keeps both IDs and scales padding independently of text size", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  const regular = "id:toast-bubble";
  const large = "id:tsx-exit-confirmation";
  expect(app.shows("Saved")).toBe(true);
  for (const id of [regular, large]) {
    expect(app.viewStyle(id)?.backgroundColor).toBe("#000000c0");
  }
  expect(app.layout(large)!.width - app.layout(regular)!.width).toBe(36);
  expect(app.layout(large)!.height - app.layout(regular)!.height).toBe(24);
});

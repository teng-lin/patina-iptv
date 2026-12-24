import { expect, open, test } from "nsh/test";

test("Default recovery preserves focus, action spacing, alerts and press targets", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  expect(app.accessibility("Retry")?.role).toBe("button");
  expect(app.accessibility("Retry")?.selected).toBe(true);
  expect(app.accessibility("Details")?.selected).toBe(false);
  expect(app.accessibility("Working")?.disabled).toBe(true);
  expect(app.accessibility("Working")?.busy).toBe(true);
  expect(app.accessibility("Details")?.expanded).toBe(false);
  expect(app.accessibility("id:store-recovery-error")?.role).toBe("alert");
  expect(app.layout("Retry")?.height).toBe(48);
  expect(app.layout("Details")?.x).toBe(app.layout("Retry")!.width + 8);
  expect(app.viewStyle("Retry")?.backgroundColor).toBe("#123456ff");
  expect(app.shows("Retry failed")).toBe(true);
  expect(app.shows("Library unavailable")).toBe(true);
  await app.press("Details");
  expect(app.shows("Start details")).toBe(true);
  await app.press("Retry");
  expect(app.shows("Start details retry")).toBe(true);
});

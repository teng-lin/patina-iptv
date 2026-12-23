import { expect, open, test } from "nsh/test";
const preview = (width = 800) => open("./App.tsx", { width, height: 600, clock: { time: 0 } });

test("explicit duplicate group selection, paging and tune authority", async () => {
  const app = await preview();
  expect(app.texts()).toContain("Playing · Forum");
  expect(app.count("id:watch-0")).toBe(0);
  await app.press("id:news-strip >> id:group-1");
  await app.press("id:watch-0");
  expect(app.texts()).toContain("Watch Studio0");
  await app.press("id:open");
  await app.press("id:news-page >> id:next");
  await app.press("id:watch-0");
  expect(app.texts()).toContain("Watch Studio1");
  await app.press("id:previous");
  await app.press("id:groups");
  await app.press("id:group-0");
  await app.press("id:deny");
  expect(app.count("id:watch-0")).toBe(0);
  expect(app.count("id:preview-0")).toBe(0);
  expect(app.count("id:record-0")).toBe(0);
  expect(app.texts()).toContain("Garden");
  expect(app.texts()).toContain("Watch Studio1");
  await app.press("id:cover");
  expect(app.count("id:channel-0")).toBe(0);
  expect(app.count("id:home")).toBe(0);
});

test("page and strip can be withdrawn and restored independently", async () => {
  const app = await preview();
  await app.press("id:page");
  expect(app.count("id:open")).toBe(0);
  await app.press("id:news-strip >> id:group-1");
  await app.press("id:page");
  await app.press("id:strip");
  expect(app.count("id:news-strip")).toBe(0);
  await app.press("id:open");
  await app.press("id:news-page >> id:watch-0");
  expect(app.texts()).toContain("Watch Studio0");
  await app.press("id:page");
  expect(app.count("id:watch-0")).toBe(0);
  await app.press("id:home");
  expect(app.count("id:news-strip")).toBe(0);
  await app.press("id:strip");
  expect(app.count("id:news-strip >> id:watch-0")).toBe(1);
});

for (const entry of ["mounted", "snapshot"])
  test(entry + " handles withdrawal, missing service and host Back", async () => {
    const app = await preview(360);
    await app.press("id:" + entry);
    await app.press("id:group-0");
    await app.press("id:expired");
    expect(app.count("id:watch-0")).toBe(0);
    await app.press("id:news-strip >> id:select-0");
    expect(app.texts()).toContain("Manual selection");
    await app.press("id:missing");
    await app.press("id:open");
    await app.press("id:news-page >> id:groups");
    expect(app.count("id:select-0")).toBe(0);
    await app.press("id:close");
    await app.press("id:home");
    await app.press("id:open");
    await app.press("id:back");
    expect(app.count("id:news-strip")).toBe(1);
    await app.press("id:live");
    expect(app.count("id:watch-0")).toBe(1);
    const before = app.viewStyle("id:composed")?.backgroundColor;
    await app.press("id:theme");
    expect(app.viewStyle("id:composed")?.backgroundColor === before).toBe(false);
  });

test("a held Watch cannot transfer across offers in the same slot", async () => {
  const app = await preview(360);
  await app.press("id:group-0");
  const bounds = app.layout("id:watch-0")!;
  expect(bounds.clipped).toBe(false);
  expect(bounds.width >= 44 && bounds.height >= 44).toBe(true);
  await app.press("id:renew");
  await app.dragAndHold("id:watch-0", { x: 0, y: 0 }, { hold: 0 });
  try {
    expect(app.texts()).toContain("Edition 0");
    await app.clock!.runFor(300);
    expect(app.texts()).toContain("Edition 1");
  } finally {
    await app.drop();
  }
  expect(app.texts()).toContain("Idle");
  await app.dragAndHold("id:watch-0", { x: 0, y: 0 }, { hold: 80 });
  await app.drop();
  expect(app.texts()).toContain("Watch Garden1");
});

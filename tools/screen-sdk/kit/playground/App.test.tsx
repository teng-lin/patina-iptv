import { expect, open, test } from "nsh/test";
import { createLab } from "./model";

test("guide scenarios and reactive controls", async () => {
  const app = await open("./App.tsx");

  await app.waitFor("id:lab-data");
  await app.waitFor("text:Generated · 640×360 · Dark · Cedar 1 · Ready");

  const viewport = () => app.layout("id:lab-viewport");
  expect(viewport()?.width).toBe(640);
  expect(viewport()?.height).toBe(360);
  await app.press("id:lab-next");
  await app.waitFor("text:Generated · 640×360 · Dark · Glasshouse 2 · Ready");

  await app.press("id:lab-theme");
  await app.waitFor("text:Generated · 640×360 · Light · Glasshouse 2 · Ready");

  await app.press("id:lab-size");
  await app.waitFor("text:Generated · 390×600 · Light · Glasshouse 2 · Ready");

  expect(viewport()?.width).toBe(390);
  expect(viewport()?.height).toBe(600);
  await app.press("id:lab-data");
  await app.waitFor("text:Empty · 390×600 · Light · Empty · Ready");

  await app.press("id:lab-data");
  await app.waitFor("text:Degraded · 390×600 · Light · Cedar 1 · Ready");

  await app.press("id:lab-data");
  await app.waitFor("text:Large · 390×600 · Light · Cedar 1 · Ready");
  await app.press("id:lab-last");
  await app.waitFor("text:Large · 390×600 · Light · Kite 10000 · Ready");

  await app.press("id:lab-cover");
  await app.waitFor("text:Large · 390×600 · Light · Covered · Ready");

  await app.press("id:lab-prev");
  await app.press("id:lab-cover");

  await app.waitFor("text:Large · 390×600 · Light · Kite 10000 · Ready");
  await app.press("id:lab-size");
  await app.waitFor("text:Large · 1280×720 · Light · Kite 10000 · Ready");
  expect(viewport()?.width).toBe(1280);
  expect(viewport()?.height).toBe(720);
});

test("only current offers can select and the large guide keeps nine slots", () => {
  const lab = createLab(() => {});
  const press = (id: string) => lab.controls.find(c => c.id === id)!.run();
  const read = lab.read;
  expect(read().emptyMessage).toBe("");
  const retired = read().rows[0].select!;
  press("next");
  retired();
  expect(read().channel).toBe("Glasshouse 2");
  read().rows[2].select!();
  expect(read().channel).toBe("Summit 3");
  expect(read().rows[2].playing).toBe(true);
  press("cover");
  expect(typeof read().rows[2].select).toBe("undefined");
  press("data");
  expect(read().rows.length).toBe(0);
  expect(read().emptyMessage).toBe("No scheduled channels");
  read().emptyAction.run!();
  expect(read().channel).toBe("Cedar 1");
  press("data");
  press("data");
  expect(read().rows[0].title).toBe("");
  expect(typeof read().rows[1].select).toBe("undefined");
  press("data");
  press("last");
  expect(read().rows.length).toBe(9);
  expect(read().rows[8].channel).toBe("Kite 10000");
  press("later");
  expect(read().rows[8].startOffsetMinutes).toBe(-30);
  expect(read().rows[8].next.startOffsetMinutes).toBe(60);
  for (let i = 1; i < 12; i++) press("later");
  expect(read().time).toBe("00:00");
});

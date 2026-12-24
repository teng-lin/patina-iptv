import { expect, open, test } from "nsh/test";

test("PiP keeps the sound badge when closed and delivers each open control once", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  expect(app.layout("Muted")?.width).toBe(24);
  expect(app.layout("Muted")?.x).toBe(8);
  expect(app.layout("Muted")?.y).toBe(368);
  expect(app.shows("id:closed >> id:pip-play")).toBe(false);
  expect(app.layout("Play")?.x).toBe(171);
  expect(app.layout("Close")?.x).toBe(350);
  let history = "Start";
  for (const label of ["Return", "Previous", "Play", "Next", "Listen", "Close"]) {
    expect(app.accessibility(label)?.role).toBe("button");
    expect(app.layout(label)?.height).toBe(label === "Play" ? 48 : 32);
    await app.press(label);
    history += " " + label;
    expect(app.shows(history)).toBe(true);
  }
});

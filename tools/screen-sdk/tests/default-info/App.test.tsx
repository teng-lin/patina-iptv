import { expect, open, test } from "nsh/test";

test("DefaultInfo prioritizes the header and retains hidden badge space", async () => {
  const app = await open("./App.tsx", { platform: "linux", width: 390, height: 600 });
  for (const label of ["Field 2", "Doubles", "East vs West", "Starts soon",
                       "Next singles", "24 fps", "Field 3", "Relay"]) {
    expect(app.shows(label)).toBe(true);
  }
  expect(app.shows("Suppressed")).toBe(false);
  expect(app.viewStyle("text:HD")?.opacity).toBe(1);
  expect(app.viewStyle("text:UHD")?.opacity).toBe(0);
  expect((app.layout("text:UHD")?.height ?? 0) > 0).toBe(true);
  expect(app.accessibility("id:player-card-next")?.role).toBe("text");
});

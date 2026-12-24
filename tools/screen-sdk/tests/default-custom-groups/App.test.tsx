import { expect, open, test } from "nsh/test";

test("custom groups keeps row actions distinct and blocks covered actions", async () => {
  const app = await open("./App.tsx", { width: 390, height: 600, clock: { time: 0 } });
  expect(app.count("id:tsx-custom-groups")).toBe(1);
  for (const label of ["Groups", "Organize", "Ready", "Two groups", "East", "West"]) {
    expect(app.texts()).toContain(label);
  }
  expect(app.accessibility("id:group-West")?.selected).toBe(true);
  expect(app.accessibility("id:group-East")?.selected).toBe(false);
  expect(app.accessibility("id:custom-groups-close")?.name).toBe("Close");
  expect(app.texts()).not.toContain("Close");
  expect(app.layout("id:custom-groups-close")).toMatchObject({ x: 20, y: 16, width: 48, height: 48 });
  await app.press("id:group-West");
  expect(app.texts()).toContain("Selected West");
  await app.press("id:group-East");
  expect(app.texts()).toContain("Selected East");
  await app.press("id:custom-groups-close");
  expect(app.texts()).toContain("Closed");
  expect(app.count("id:custom-groups-close")).toBe(0);
  expect(app.accessibility("id:group-West")?.disabled).toBe(true);
  let rejected = false;
  try {
    await app.press("id:group-West");
  } catch (error) {
    rejected = String(error).includes("is disabled");
  }
  expect(rejected).toBe(true);
  expect(app.texts()).toContain("Closed");
});

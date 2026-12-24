import { expect, open, test } from "nsh/test";

test("Search exposes each offered action and invokes its own callback once", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:wide >> id:tsx-search-status");
  for (const text of ["Find", "Enter words", "Recent", "Two matches"]) {
    expect(app.texts()).toContain(text);
  }
  expect(app.count("id:tsx-search-close")).toBe(1);
  expect(app.accessibility("id:tsx-search-close")?.name).toBe("Close");
  expect(app.texts()).not.toContain("Close");
  const arrow = app.layout("id:tsx-search-close")!;
  expect(arrow).toMatchObject({ width: 48, height: 48 });
  expect(app.layout("text:Find")!.x).toBe(arrow.x + 60);
  await app.press("id:wide >> id:tsx-search-clear");
  await app.press("id:tsx-search-close");
  await app.press("role:tab[River]");
  await app.press("role:tab[Hill]");
  await app.press("id:search-filter-past");
  expect(app.texts()).toContain("Pressed Clear Close River Hill Past");
});

test("Search omits unavailable controls and empty status in compact results", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:compact >> id:tsx-search-results >> role:tab[Lake]");
  for (const id of ["tsx-search-status", "search-filter-past"]) {
    expect(app.count("id:compact >> id:" + id)).toBe(0);
  }
  await app.press("id:compact >> id:tsx-search-clear");
  expect(app.texts()).toContain("Pressed Erase");
});

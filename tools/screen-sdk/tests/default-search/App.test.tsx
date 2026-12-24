import { expect, open, test } from "nsh/test";

test("Search exposes each offered action and invokes its own callback once", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:wide >> id:tsx-search-status");
  for (const text of ["Find", "Enter words", "Recent", "Two matches"]) {
    expect(app.texts()).toContain(text);
  }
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
  for (const id of ["tsx-search-close", "tsx-search-status", "search-filter-past"]) {
    expect(app.count("id:compact >> id:" + id)).toBe(0);
  }
  await app.press("id:compact >> id:tsx-search-clear");
  expect(app.texts()).toContain("Pressed Erase");
});

test("Search rows paint only the colors, sizes and copy the host resolved", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:row-program >> text:Harbor News");
  const badge = app.spanStyle("id:row-program >> text:On now");
  expect(badge.color).toBe("#f2ce8cff");
  expect(badge.fontSize).toBe(15);
  expect(app.spanStyle("id:row-program >> text:Harbor News").fontFamily).toContain("Condensed");
  expect(app.spanStyle("id:row-channel >> text:Pier 9").color).toBe("#171c20ff");
  expect(app.viewStyle("id:row-channel >> id:tsx-search-row")?.backgroundColor).toBe("#c8ddebff");
  // Recent searches have neither a second line nor a badge.
  expect(app.count("id:row-history >> text:/./")).toBe(1);
  expect(app.count("id:row-channel >> text:/./")).toBe(2);
  expect(app.layout("id:row-program >> id:tsx-search-row")?.height).toBe(52);
  expect(app.spanStyle("id:row-movie >> text:7.4").color).toBe("#f2ce8cff");
});

test("A long sports title wraps and grows its row, and has no badge", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:row-long-sports >> text:/^River Town Rowing/");
  const title = (id: string) => app.layout("id:row-" + id + " >> text:/^River Town/")!.height;
  const height = (id: string) => app.layout("id:row-" + id + " >> id:tsx-search-row")!.height;
  expect(title("long-sports")).toBeGreaterThan(title("sports") * 1.5);
  expect(height("long-sports")).toBeGreaterThan(height("sports"));
  expect(app.count("id:row-long-sports >> text:/./")).toBe(2);
});

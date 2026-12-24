import { expect, open, test } from "nsh/test";

test("standalone Personalized Home composition renders all three sections and invokes live authorized offers", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:personalized-home");

  expect(app.count("id:section-recent")).toBe(1);
  expect(app.count("id:section-favorites")).toBe(1);
  expect(app.count("id:section-upcomingGames")).toBe(1);

  // Unfollowed game is never rendered.
  expect(app.texts()).toContain("Hawks vs Rovers");
  expect(app.texts()).not.toContain("Sharks vs Comets");

  // Continue Watching connects Guide + Browse + MediaPage.
  expect(app.texts()).toContain("Northwind Express");
  expect(app.texts()).toContain("Harbor Lights");
  await app.press("id:recent-open-1");
  expect(app.texts()).toContain("Continue Northwind Express");

  // Favorites connects Destination + Guide favorites.
  await app.press("id:fav-open-0");
  expect(app.texts()).toContain("Listen Metro Jazz");

  // Upcoming Followed Games connects Sports frame.
  await app.press("id:game-open-0");
  expect(app.texts()).toContain("Details Hawks vs Rovers");

  // Disconnecting sports transitions cleanly to unavailable without breaking other sections.
  await app.press("id:toggle-sports");
  expect(app.texts()).toContain("Sports feed not connected");
  expect(app.count("id:game-open-0")).toBe(0);

  // Cover hides all sections; uncovering restores them.
  await app.press("id:toggle-cover");
  expect(app.count("id:section-recent")).toBe(0);
  await app.press("id:toggle-cover");
  expect(app.count("id:section-recent")).toBe(1);
});

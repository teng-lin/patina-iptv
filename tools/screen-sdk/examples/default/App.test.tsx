import { expect, open, test } from "nsh/test";
import { api, presentation } from "./Plugin";

test("API 7 exports exactly the 52 Default renderers", () => {
  const roles = [
    "DefaultChannelPreview",
    "DefaultChooser",
    "DefaultCustomGroups",
    "DefaultFavoritesHeader",
    "DefaultFavoritesMenu",
    "DefaultActionToast",
    "DefaultRemoteEditor",
    "DefaultGuideSourcesHeader",
    "DefaultGuideSourcesModal",
    "DefaultOrganizationHeader",
    "DefaultOrganizationControls",
    "DefaultSpotlight",
    "DefaultConfirmation",
    "DefaultGameCheck",
    "DefaultInfo",
    "DefaultMissing",
    "DefaultMultiviewControls",
    "DefaultMultiviewMenu",
    "DefaultPip",
    "DefaultPlayerPanels",
    "DefaultRecovery",
    "DefaultStatus",
    "DefaultToast",
    "DefaultLibrary",
    "DefaultPickerTitle",
    "DefaultPickerActions",
    "DefaultPlaylistsHeader",
    "DefaultPlaylistsModal",
    "DefaultInspect",
    "DefaultGuideHeader",
    "DefaultGuideRuler",
    "DefaultGuideEmpty",
    "DefaultMediaBrowse",
    "DefaultMediaDetail",
    "DefaultMenu",
    "DefaultDescription",
    "DefaultPlayBar",
    "DefaultPlayBarHeader",
    "DefaultRailItem",
    "DefaultRecordings",
    "DefaultSearchTitle",
    "DefaultSearchHint",
    "DefaultSearchHistoryHeading",
    "DefaultSearchControls",
    "DefaultSearchResultsChrome",
    "DefaultSearchRow",
    "renderDefaultSettingsRow",
    "renderDefaultSettingsRows",
    "DefaultSportsBody",
    "DefaultSportsPreview",
    "DefaultSportsRail",
    "DefaultSports",
  ] as const;
  expect(api).toBe(7);
  expect(Object.keys(presentation).sort()).toEqual([...roles].sort());
  for (const role of roles) expect(typeof presentation[role]).toBe("function");
});

test("open a film from an empty Guide and return from Media", async () => {
  const app = await open("./App.tsx", { width: 640, height: 360, clock: { time: 0 } });
  expect(app.texts()).toContain("No listings available");
  expect(app.count("id:back-to-guide")).toBe(0);
  await app.press("id:guide-empty-action");
  expect(app.count("id:guide-empty-action")).toBe(0);
  expect(app.texts()).toContain("Night Garden");
  await app.press("id:back-to-guide");
  expect(app.count("id:vod-pilot-detail-header")).toBe(0);
  expect(app.count("id:guide-empty-action")).toBe(1);
  expect(app.texts()).toContain("No listings available");
});

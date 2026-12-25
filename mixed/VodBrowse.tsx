import { browseView } from "./FullViews";
import { action, palette, screen, slotSender } from "./ScreenSlot";
import { catalogSlot } from "./SurfaceSlot";
import { presentation } from "./Presentation";
import { railItems } from "./Rail";
import { Image, nativeModule, View } from "nsh";

import type { VodBrowseFrame } from "./native";

const { VodBrowsePilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

// VOD browse non-virtualized controls (navigation rail, category heading,
// source cycler, search/sort tools) and localized empty copy. Virtualized
// category/poster lists, search input, VOD detail, and policy remain native.
// This and more ask for the titles from that place on (`Browse.grid`).
const TITLES_FROM = 2147483648;

export function vodBrowseText(value: VodBrowseFrame) {
  const { surface, mount, version, scale } = value;
  const send = (action: number) => {
    if (mount && version && action) {
      VodBrowsePilot.send({ surface, mount, version, action });
    }
  };

  if (value.part === "screen") return browseView(value, send, (first) => {
    // Reads only. Its own stamp holds for every frame of this page.
    if (mount && value.grid.version) VodBrowsePilot.send({ surface, mount, version: value.grid.version, action: TITLES_FROM + first });
  });

  if (value.part === "shelf") {
    const kind = value.catalog[0]?.isSeries ? "shows" : "movies";
    const shelfSend = slotSender(kind, send);
    return screen(kind, (draw) =>
      draw(
        Object.freeze({
          kind,
          theme: palette,
          offset: value.catalogOffset,
          total: value.catalogTotal,
          columns: value.columns,
          hasMore: value.hasMore,
          previousPage: action(shelfSend, value.previousPage),
          nextPage: action(shelfSend, value.nextPage),
          cards: Object.freeze(
            value.catalog.map(
              ({
                title,
                isSeries,
                focused,
                completed,
                positionSecs,
                durationSecs,
                action: code,
              }) =>
                Object.freeze({
                  title,
                  isSeries,
                  focused,
                  completed,
                  positionSecs,
                  durationSecs,
                  select: action(shelfSend, code),
                }),
            ),
          ),
        }),
      ),
    );
  }

  const { part, fontFamily, fontSize, color, touchSize, radius } = value;
  if (part === "empty") {
    return presentation().DefaultMediaBrowse({ part, fontFamily, fontSize, color, text: value.text });
  }
  if (part === "heading") {
    return presentation().DefaultMediaBrowse({
      part, fontFamily, fontSize, color, touchSize, radius,
      text: value.text,
      onPress: () => send(value.action),
    });
  }

  const controls = {
    fontFamily, fontSize, color, touchSize, radius, scale,
    focusedColor: value.focusedColor,
    focusedBg: value.focusedBg,
  };
  if (part === "source") {
    return presentation().DefaultMediaBrowse({
      ...controls,
      part,
      sourceLabel: value.sourceLabel,
      sourceFocused: value.sourceFocused,
      onPress: () => send(value.sourceAction),
    });
  }
  if (part === "tools") {
    return presentation().DefaultMediaBrowse({
      ...controls,
      part,
      renderCatalog: () => catalogSlot(value, send),
      tools: value.tools.map(({ id, label, icon, focused, action }) => ({
        id, label, icon, focused, onPress: () => send(action),
      })),
    });
  }
  if (part === "navigation") {
    return (
      <View
        testID="tsx-vod-browse-nav"
        style={{
          width: value.navWidth,
          height: "100%",
          flexShrink: 0,
          overflow: "hidden",
          backgroundColor: value.panelBg,
          paddingVertical: 8,
        }}
      >
        {value.showClose ? closeButton(value, send) : null}
        {railItems(value.rail, send)}
      </View>
    );
  }
  return null;
}

/** The ‹ that closes the page, above the panel's items and over their icons. */
function closeButton(value: VodBrowseFrame, send: (action: number) => void) {
  const size = 48;
  return (
    <View
      testID="vod-nav-close"
      accessible
      role="button"
      accessibilityLabel={value.closeLabel}
      onPress={() => send(value.closeAction)}
      style={{
        width: size,
        height: size,
        marginHorizontal: 4,
        marginTop: 8,
        marginBottom: value.rail.margin,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: size / 2,
        backgroundColor: "rgba(255, 255, 255, 0.086)",
      }}
    >
      <Image
        src={value.closeIcon}
        style={{ width: 26, height: 26, tintColor: "#FFFFFF" }}
      />
    </View>
  );
}

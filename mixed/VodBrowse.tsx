import { browseView } from "./FullViews";
import { action, palette, screen, slotSender } from "./ScreenSlot";
import { catalogSlot } from "./SurfaceSlot";
import { presentation } from "./Presentation";
import { nativeModule } from "nsh";

import type { VodBrowseFrame } from "./native";

const { VodBrowsePilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

// VOD browse non-virtualized controls (navigation rail, category heading,
// source cycler, search/sort tools) and localized empty copy. Virtualized
// category/poster lists, search input, VOD detail, and policy remain native.
export function vodBrowseText(value: VodBrowseFrame) {
  const { surface, mount, version, scale } = value;
  const send = (action: number) => {
    if (mount && version && action) {
      VodBrowsePilot.send({ surface, mount, version, action });
    }
  };

  if (value.part === "screen") return browseView(value, send);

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
    return presentation().DefaultMediaBrowse({
      ...controls,
      part,
      navWidth: value.navWidth,
      navExpanded: value.navExpanded,
      panelBg: value.panelBg,
      showClose: value.showClose,
      closeLabel: value.closeLabel,
      closeIcon: value.closeIcon,
      onClose: () => send(value.closeAction),
      tabs: value.tabs.map(({ id, label, icon, focused, selected, action }) => ({
        id, label, icon, focused, selected, onPress: () => send(action),
      })),
    });
  }
  return null;
}

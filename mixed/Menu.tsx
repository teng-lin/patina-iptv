import { nativeModule, View, type JSX } from "nsh";
import type {
  DescriptionCommand,
  DescriptionFrame,
  MenuCommand,
  MenuFrame,
} from "./native";
import { presentation } from "./Presentation";
import { popups, withdrawPopup } from "./ScreenSlot";

const { MenuPilot } = nativeModule<typeof import("./native")>("patina/desktop");

type SendMenu = (command: MenuCommand) => void;
type RecordDescription = (command: DescriptionCommand) => void;

export function MenuBody(frame: MenuFrame, send: SendMenu) {
  if (!frame.open || frame.mount === 0) return null;
  const bind = (action: number, context = false) => () =>
    send({ surface: frame.surface, mount: frame.mount, version: frame.version, action, context });

  if (frame.plain) return plainMenu(frame, bind);
  return stockMenu(frame, bind);
}

type Bind = (action: number, context?: boolean) => () => void;

// Patina's panel is clear behind a layout's own menu.
function plainMenu(frame: MenuFrame, bind: Bind) {
  const draw = popups()?.menu;
  if (draw) {
    let drawn: JSX.Element | null = null;
    try {
      drawn = draw(Object.freeze({
        title: frame.fixedHeading,
        back: bind(0),
        rows: Object.freeze(frame.rows.map((row) => Object.freeze({
          kind: row.isHeading ? "heading" : row.info ? "info" : "item",
          title: row.title,
          detail: row.subtitle,
          focused: row.focused,
          checked: row.hasCheckbox ? row.checked : undefined,
          run: row.hasAction && row.enabled ? bind(row.action) : undefined,
          more: row.hasContext && row.hasAction ? bind(row.action, true) : undefined,
        } as const))),
      }));
    } catch {
      // Do not log private frame values.
    }
    if (drawn) return drawn;
    withdrawPopup("menu", draw);
  }
  return <View style={{ flex: 1, minHeight: 0, backgroundColor: "#141C21" }}>{stockMenu(frame, bind)}</View>;
}

function stockMenu(frame: MenuFrame, bind: Bind) {
  return presentation().DefaultMenu({
    game: frame.game,
    league: frame.league,
    gameState: frame.gameState,
    score: frame.score,
    backLabel: frame.backLabel,
    onBack: bind(0),
    fixedHeading: frame.fixedHeading,
    scale: frame.scale,
    titleTextSize: frame.titleTextSize,
    sectionTextSize: frame.sectionTextSize,
    itemTextSize: frame.itemTextSize,
    captionTextSize: frame.captionTextSize,
    altBg: frame.altBg,
    accent: frame.accent,
    rows: frame.rows.map((row) => ({
      well: row.well,
      evidence: row.evidence,
      tentative: row.tentative,
      isHeading: row.isHeading,
      info: row.info,
      enabled: row.enabled,
      focused: row.focused,
      hasCheckbox: row.hasCheckbox,
      checked: row.checked,
      wraps: row.wraps,
      title: row.title,
      subtitle: row.subtitle,
      onPress: row.hasAction ? bind(row.action) : undefined,
      onContext: row.hasContext && (frame.game || row.hasAction) ? bind(row.action, true) : undefined,
    })),
  });
}

export function DescriptionBody(frame: DescriptionFrame, record: RecordDescription) {
  if (!frame.open || frame.mount === 0) return null;
  return presentation().DefaultDescription({
    title: frame.title,
    subtitle: frame.subtitle,
    body: frame.body,
    recordLabel: frame.recordLabel,
    scale: frame.scale,
    titleTextSize: frame.titleTextSize,
    subtitleTextSize: frame.subtitleTextSize,
    bodyTextSize: frame.bodyTextSize,
    buttonTextSize: frame.buttonTextSize,
    panelBg: frame.panelBg,
    onRecord: frame.canRecord
      ? () => record({ surface: frame.surface, mount: frame.mount, version: frame.version })
      : undefined,
  });
}

// Rust places each Menu, PlaylistMenu, and Description renderer with the frame
// of the active window and mount.
export function menuChromeRenderers() {
  const sendMenu: SendMenu = (command) => MenuPilot.sendMenu(command);
  const sendPlaylistMenu: SendMenu = (command) => MenuPilot.sendPlaylistMenu(command);
  const recordDescription: RecordDescription = (command) => MenuPilot.recordDescription(command);
  return {
    menu: (frame: MenuFrame) => (
      <View testID="tsx-menu" style={{ flex: 1, minHeight: 0 }}>
        {MenuBody(frame, sendMenu)}
      </View>
    ),
    playlistMenu: (frame: MenuFrame) => (
      <View testID="tsx-playlist-menu" style={{ flex: 1, minHeight: 0 }}>
        {MenuBody(frame, sendPlaylistMenu)}
      </View>
    ),
    description: (frame: DescriptionFrame) => (
      <View testID="tsx-description" style={{ width: "100%" }}>
        {DescriptionBody(frame, recordDescription)}
      </View>
    ),
  };
}

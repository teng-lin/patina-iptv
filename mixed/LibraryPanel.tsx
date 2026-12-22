/**
 * Reusable two-column library-panel TSX layout for ordinary Settings subviews
 * (Backup, Playlists, Guide Sources, Custom Groups, Device Sync, Wizard).
 *
 * Contract:
 * - Rust owns state, file pickers, OS dialogs, credentials, and raw paths.
 * - TSX receives only localized display strings, focus/disabled flags, and
 *   projection-scoped numeric action IDs.
 * - Reusing this layout for another subview requires only a feature-local
 *   model projecting into `LibraryPanelRow[]` + `LibraryPanelAction[]`.
 */
import { Scroll, Text, View, type ScrollRef } from "nsh";

import { revealAfterLayout } from "./SettingsPageView";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";

type PanelScrollState = {
  mount: number;
  y: number;
  scrollSeq: number;
};

const panelScrollStates = new Map<string, PanelScrollState>();

function panelScrollStateFor(key: string, mount: number): PanelScrollState {
  let state = panelScrollStates.get(key);
  if (!state || state.mount !== mount) {
    state = { mount, y: 0, scrollSeq: 0 };
    panelScrollStates.set(key, state);
  }
  return state;
}

export interface LibraryPanelRow {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string;
  readonly value: string;
  readonly note: string;
  readonly focused: boolean;
  readonly disabled: boolean;
  readonly action: number;
}

export interface LibraryPanelAction {
  readonly id: string;
  readonly title: string;
  readonly primary: boolean;
  readonly focused: boolean;
  readonly disabled: boolean;
  readonly action: number;
}

export interface LibraryPanelProps {
  readonly testID: string;
  readonly scrollKey?: string;
  readonly scrollMount?: number;
  readonly scrollSeq?: number;
  readonly scrollDir?: number;
  readonly revealFocus?: boolean;
  readonly kicker: string;
  readonly title: string;
  readonly subtitle: string;
  readonly warning?: string;
  readonly warningTestID?: string;
  readonly rows: readonly LibraryPanelRow[];
  readonly actions: readonly LibraryPanelAction[];
  readonly panelBg?: string;
  readonly altBg?: string;
  readonly accentLight?: string;
  readonly textFactor?: number;
  readonly onAction: (action: number) => void;
}

export function LibraryPanel(props: LibraryPanelProps) {
  const scale = props.textFactor && props.textFactor > 0 ? props.textFactor : 1;
  const bg = props.panelBg || "#111820";
  const cardBg = props.altBg || "#1B2631";
  const accent = props.accentLight || PATINA_THEME.brightText;
  const revealFocus = props.revealFocus ?? true;
  const scrollState = panelScrollStateFor(
    props.scrollKey ?? props.testID,
    props.scrollMount ?? 0,
  );
  if (props.scrollSeq && props.scrollSeq !== scrollState.scrollSeq) {
    scrollState.scrollSeq = props.scrollSeq;
    scrollState.y = Math.max(0, scrollState.y + (props.scrollDir ?? 0) * 96 * scale);
  }

  return (
    <View
      testID={props.testID}
      style={{
        flex: 1,
        backgroundColor: bg,
        paddingHorizontal: 28,
        paddingVertical: 20,
        gap: 16,
      }}
    >
      {props.kicker ? (
        <Text style={{ fontSize: 13 * scale, color: PATINA_THEME.secondaryText }}>
          {props.kicker}
        </Text>
      ) : null}

      <Scroll
        testID="setup-scroll"
        ref={(node: ScrollRef | null) => {
          if (node && (scrollState.y > 0 || scrollState.scrollSeq > 0)) {
            node.scrollTo({ y: scrollState.y, animated: false });
          }
        }}
        onScroll={(e) => {
          scrollState.y = e.offset.y;
        }}
        style={{ flex: 1 }}
        contentStyle={{ gap: 20 }}
      >
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 28 }}>
          <View style={{ flex: 1, minWidth: 240, maxWidth: 340, gap: 8 }}>
            <Text style={{ fontSize: 24 * scale, fontWeight: "600", color: PATINA_THEME.brightText }}>
              {props.title}
            </Text>
            {props.subtitle ? (
              <Text style={{ fontSize: 15 * scale, color: PATINA_THEME.secondaryText }}>
                {props.subtitle}
              </Text>
            ) : null}
          </View>

          <View style={{ flex: 2, minWidth: 280, gap: 14 }}>
            {props.rows.map((row) => {
              const interactive = row.action > 0 && !row.disabled;
              const reveal = revealAfterLayout(revealFocus && row.focused ? "nearest" : undefined);
              const fg = row.focused
                ? PATINA_THEME.focusedText
                : row.disabled
                  ? PATINA_THEME.disabledText
                  : PATINA_THEME.listText;
              const subFg = row.focused
                ? PATINA_THEME.focusedSecondary
                : PATINA_THEME.secondaryText;
              return (
                <View
                  ref={reveal.ref}
                  onLayout={reveal.onLayout}
                  testID={row.id}
                  accessible={interactive || undefined}
                  role={interactive ? "button" : undefined}
                  accessibilityLabel={interactive ? row.title : undefined}
                  accessibilityState={
                    interactive ? { selected: row.focused, disabled: row.disabled } : undefined
                  }
                  disabled={interactive ? row.disabled : undefined}
                  onPress={interactive ? () => props.onAction(row.action) : undefined}
                  style={{
                    borderRadius: SETTINGS_LAYOUT.rowRadius,
                    padding: 14,
                    backgroundColor: row.focused ? PATINA_THEME.focusedCell : cardBg,
                    gap: 4,
                  }}
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
                    <Text style={{ flex: 1, fontSize: 16 * scale, fontWeight: "500", color: fg }}>
                      {row.title}
                    </Text>
                    {row.value ? (
                      <Text style={{ fontSize: 14 * scale, color: row.focused ? fg : accent }}>
                        {row.value}
                      </Text>
                    ) : null}
                  </View>
                  {row.subtitle ? (
                    <Text style={{ fontSize: 13 * scale, color: subFg }}>{row.subtitle}</Text>
                  ) : null}
                  {row.note ? (
                    <Text style={{ fontSize: 13 * scale, color: subFg }}>{row.note}</Text>
                  ) : null}
                </View>
              );
            })}

            {props.warning ? (
              <Text
                testID={props.warningTestID}
                style={{ fontSize: 15 * scale, color: PATINA_THEME.listText }}
              >
                {props.warning}
              </Text>
            ) : null}

            {props.actions.length > 0 ? (
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12 }}>
                {props.actions.map((act) => {
                  const highlighted = act.focused;
                  const reveal = revealAfterLayout(
                    revealFocus && act.focused ? "nearest" : undefined,
                  );
                  const bgCol = highlighted
                    ? PATINA_THEME.focusedCell
                    : act.primary
                      ? cardBg
                      : PATINA_THEME.restingBg;
                  const textCol = highlighted
                    ? PATINA_THEME.focusedText
                    : act.disabled
                      ? PATINA_THEME.disabledText
                      : PATINA_THEME.listText;
                  return (
                    <View
                      ref={reveal.ref}
                      onLayout={reveal.onLayout}
                      testID={act.id}
                      accessible
                      role="button"
                      accessibilityLabel={act.title}
                      accessibilityState={{ selected: act.focused, disabled: act.disabled }}
                      disabled={act.disabled}
                      onPress={() => props.onAction(act.action)}
                      style={{
                        minHeight: 44,
                        justifyContent: "center",
                        paddingHorizontal: 18,
                        paddingVertical: 10,
                        borderRadius: SETTINGS_LAYOUT.rowRadius,
                        backgroundColor: bgCol,
                      }}
                    >
                      <Text style={{ fontSize: 15 * scale, fontWeight: "500", color: textCol }}>
                        {act.title}
                      </Text>
                    </View>
                  );
                })}
              </View>
            ) : null}
          </View>
        </View>
      </Scroll>
    </View>
  );
}

import { Scroll, Text, View, type ScrollRef, type ViewRef } from "nsh";

import { PATINA_THEME, SETTINGS_LAYOUT } from "./DefaultTheme";

interface LibraryControl {
  readonly id: string;
  readonly title: string;
  readonly focused: boolean;
  readonly disabled: boolean;
  readonly ref?: (node: ViewRef | null) => void;
  readonly onLayout?: () => void;
  readonly onPress?: () => void;
}

export interface DefaultLibraryRow extends LibraryControl {
  readonly subtitle: string;
  readonly value: string;
  readonly note: string;
}

export interface DefaultLibraryAction extends LibraryControl {
  readonly primary: boolean;
}

export interface DefaultLibraryProps {
  readonly testID: string;
  readonly scrollRef?: (node: ScrollRef | null) => void;
  readonly onScroll?: (y: number) => void;
  readonly kicker: string;
  readonly title: string;
  readonly subtitle: string;
  readonly warning?: string;
  readonly warningTestID?: string;
  readonly rows: readonly DefaultLibraryRow[];
  readonly actions: readonly DefaultLibraryAction[];
  readonly panelBg?: string;
  readonly altBg?: string;
  readonly accentLight?: string;
  readonly textFactor?: number;
}

export function DefaultLibrary(props: DefaultLibraryProps) {
  const scale = props.textFactor && props.textFactor > 0 ? props.textFactor : 1;
  const bg = props.panelBg || "#111820";
  const cardBg = props.altBg || "#1B2631";
  const accent = props.accentLight || PATINA_THEME.brightText;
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
        ref={props.scrollRef}
        onScroll={(e) => props.onScroll?.(e.offset.y)}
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
              const interactive = !!row.onPress && !row.disabled;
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
                  ref={row.ref}
                  onLayout={row.onLayout}
                  testID={row.id}
                  accessible={interactive || undefined}
                  role={interactive ? "button" : undefined}
                  accessibilityLabel={interactive ? row.title : undefined}
                  accessibilityState={
                    interactive ? { selected: row.focused, disabled: row.disabled } : undefined
                  }
                  disabled={interactive ? row.disabled : undefined}
                  onPress={interactive ? row.onPress : undefined}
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
                      ref={act.ref}
                      onLayout={act.onLayout}
                      testID={act.id}
                      accessible
                      role="button"
                      accessibilityLabel={act.title}
                      accessibilityState={{ selected: act.focused, disabled: act.disabled }}
                      disabled={act.disabled}
                      onPress={act.disabled ? undefined : act.onPress}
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

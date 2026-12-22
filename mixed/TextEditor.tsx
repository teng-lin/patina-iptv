import { type InputRef, type JSX, cleanup, computed, effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import type { Frame, SettingsBridgeModule } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { VpnLinkSheet } from "./Vpn";

// One input per open editor. Live keystrokes stay in the local draft signal so
// fast typing never drops characters or remounts the input; commit sends the
// full draft atomically to Rust, avoiding any revision-latch wedge on repeated
// invalid submits or no-op frames.
export function editorFor(read: () => Frame, api: SettingsBridgeModule, render: (panel: Frame) => JSX.Element, pages: (read: () => Frame) => JSX.Element) {
  const editing = computed(() => {
    const p = read();
    return p.form === "text" ? JSON.stringify([p.surface, p.mount, p.subject]) : "";
  });
  const vpnLink = computed(() => {
    const p = read();
    return p.form === "vpn-link" ? JSON.stringify([p.surface, p.mount, p.subject]) : "";
  });
  // Keep the tab list mounted through new revisions and device changes.
  const pageMount = computed(() => read().form === "pages" ? String(read().mount) : "");
  return () => editing() ? <TextSheet read={read} api={api} />
    : vpnLink() ? <VpnLinkSheet read={read} api={api} />
    : pageMount() ? pages(read) : render(read());
}

function TextSheet(props: { read: () => Frame; api: SettingsBridgeModule }) {
  const read = () => props.read();
  const opened = read();
  const draft = signal(opened.initial);
  const editedAfterSubmit = signal(false);
  let input: InputRef | null = null;
  let seenCommit = opened.commitRequest;
  let live = true;
  cleanup(() => { live = false; });

  function matches(p: Frame) {
    return (
      live &&
      p.form === "text" &&
      p.surface === opened.surface &&
      p.mount === opened.mount &&
      p.subject === opened.subject
    );
  }

  function send(kind: "commit" | "dismiss", input = "", submit = false) {
    const p = read();
    if (!matches(p)) return;
    const action = p[kind];
    if (!action) return;
    (submit ? props.api.submit : props.api.send)({ surface: p.surface, mount: p.mount, version: p.version, action, input });
  }

  function onChange(value: string) {
    if (!matches(read())) return;
    draft.set(value);
    editedAfterSubmit.set(true);
  }

  function onCommit(submit: boolean) {
    if (!matches(read())) return;
    editedAfterSubmit.set(false);
    send("commit", draft(), submit);
  }

  effect(() => {
    const p = read();
    if (!matches(p)) return;
    const req = p.commitRequest;
    if (req !== seenCommit) {
      seenCommit = req;
      onCommit(true);
    }
  });

  function onDismiss() {
    send("dismiss");
  }

  const errorMessage = () => (editedAfterSubmit() ? "" : read().message);
  const scale = () => read().textFactor || 1;
  return (
    <View
      testID="settings-editor"
      style={{
        flex: 1,
        alignItems: "center",
        paddingTop: 40,
        paddingHorizontal: 16,
      }}
    >
      <View
        testID="editor-backdrop"
        style={{
          position: "absolute",
          top: 0,
          right: 0,
          bottom: 0,
          left: 0,
          backgroundColor: PATINA_THEME.scrim,
        }}
        onPress={onDismiss}
      />
      <View
        testID="text-editor-card"
        onPress={() => input?.blur()}
        style={{
          width: 720,
          maxWidth: "92%",
          padding: 20,
          gap: 14,
          borderRadius: SETTINGS_LAYOUT.rowRadius,
          backgroundColor: read().panelBg || "#111820",
        }}
      >
        <Text
          style={{
            color: PATINA_THEME.brightText,
            fontSize: 20 * scale(),
            fontWeight: "600",
          }}
        >
          {read().subject}
        </Text>
        <Input
          testID="edit"
          ref={(node) => { input = node; }}
          autoFocus
          autoCapitalize="none"
          autoCorrect={false}
          accessibilityLabel={read().subject}
          value={draft()}
          onChange={({ value }) => onChange(value)}
          onSubmit={() => onCommit(true)}
          style={{
            height: 48,
            paddingHorizontal: 12,
            borderRadius: SETTINGS_LAYOUT.rowRadius,
            borderWidth: 1,
            borderColor: read().accentLight || PATINA_THEME.focusedCell,
            fontSize: 17 * scale(),
            color: PATINA_THEME.listText,
            backgroundColor: read().altBg || "#1B2631",
          }}
        />
        {errorMessage() ? (
          <Text
            testID="editor-error"
            style={{
              color: PATINA_THEME.error,
              fontSize: 14 * scale(),
            }}
          >
            {errorMessage()}
          </Text>
        ) : null}
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: 12 }}>
          <View
            testID="cancel"
            accessible
            role="button"
            accessibilityLabel={read().cancel}
            onPress={onDismiss}
            style={{
              backgroundColor: PATINA_THEME.restingBg,
              paddingHorizontal: 16,
              paddingVertical: 10,
              borderRadius: SETTINGS_LAYOUT.rowRadius,
            }}
          >
            <Text style={{ color: PATINA_THEME.listText, fontSize: 16 * scale() }}>
              {read().cancel}
            </Text>
          </View>
          <View
            testID="save"
            accessible
            role="button"
            accessibilityLabel={read().save}
            onPress={() => onCommit(false)}
            style={{
              backgroundColor: read().altBg || PATINA_THEME.restingBg,
              paddingHorizontal: 16,
              paddingVertical: 10,
              borderRadius: SETTINGS_LAYOUT.rowRadius,
            }}
          >
            <Text style={{ color: PATINA_THEME.listText, fontSize: 16 * scale() }}>
              {read().save}
            </Text>
          </View>
        </View>
      </View>
    </View>
  );
}

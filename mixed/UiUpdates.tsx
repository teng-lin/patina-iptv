import { cleanup, effect, signal, Text, untracked, View } from "nsh";
import { checkForPackage, downloadPackage, runningPackage, shellInfo } from "nsh/updater";
import { PATINA_THEME as colors, SETTINGS_LAYOUT } from "./settingsTheme";

export const uiUpdatesAvailable = () => shellInfo().packages;

type State = {
  action: "check" | "download" | "busy" | "done";
  message: string;
};

// NSH downloads the last offer it checked. Keep one operation and offer
// across Settings mounts, including while the viewer leaves the page.
const state = signal<State>({ action: "check", message: "Not checked yet." });

async function run(offer: State) {
  if (offer !== state()) return;
  if (offer.action === "check") {
    state.set({ action: "busy", message: "Checking for UI updates…" });
    try {
      const update = await checkForPackage();
      state.set(update
        ? { action: "download", message: `UI ${update.version} (build ${update.build}) available` }
        : { action: "check", message: "No UI update available." });
    } catch {
      state.set({ action: "check", message: "Could not check for UI updates. Try again." });
    }
  } else if (offer.action === "download") {
    state.set({ action: "busy", message: "Downloading UI update…" });
    try {
      await downloadPackage();
      state.set({ action: "done", message: "Downloaded. Try the new UI the next time you launch Patina." });
    } catch {
      state.set({ action: "check", message: "Download failed. Check again to retry." });
    }
  }
}

// The host owns arrow keys and OK in Settings, so it says when its focus is
// here and counts presses. Native focus still serves Tab and screen readers.
export function UiUpdates(host: { focused: () => boolean; request: () => number }) {
  if (!uiUpdatesAvailable()) return null;
  let seen = untracked(host.request);
  effect(() => {
    const request = host.request();
    if (request === seen) return;
    seen = request;
    untracked(() => { void run(state()); });
  });
  const resting = () => state().action === "busy" || state().action === "done";
  const pkg = runningPackage();
  const running = pkg ? `Running UI ${pkg.version} (build ${pkg.build})` : "Running built-in UI";

  function button(offer: State) {
    if (offer.action === "done" || offer.action === "busy") return null;
    const label = offer.action === "check" ? "Check for UI updates" : "Download UI update";
    const focused = signal(false);
    const lit = () => focused() || host.focused();
    let live = true;
    cleanup(() => { live = false; });
    return <View testID={"ui-updates-" + offer.action} accessible role="button" focusable
      accessibilityLabel={label} onFocus={() => focused.set(true)} onBlur={() => focused.set(false)}
      onPress={() => { if (live) void run(offer); }}
      style={{minHeight:48,justifyContent:"center",paddingHorizontal:12,borderRadius:SETTINGS_LAYOUT.rowRadius,
        backgroundColor:lit() ? colors.focusedCell : colors.restingBg}}>
      <Text testID={(lit() ? "focused-" : "plain-") + "ui-updates-" + offer.action}
        style={{fontSize:16,color:lit() ? colors.focusedText : colors.brightText}}>{label}</Text>
    </View>;
  }

  return <View testID="ui-updates" style={{gap:6}}>
    <Text testID="ui-updates-running" accessible accessibilityLabel={running}
      style={{fontSize:16,color:colors.brightText}}>{running}</Text>
    <Text testID="ui-updates-status" accessible accessibilityLiveRegion="polite" accessibilityLabel={state().message}
      accessibilityState={{busy:state().action === "busy"}}
      style={{fontSize:15,borderRadius:SETTINGS_LAYOUT.rowRadius,
        backgroundColor:resting() && host.focused() ? colors.focusedCell : "transparent",
        color:resting() && host.focused() ? colors.focusedText : colors.secondaryText}}>{state().message}</Text>
    {() => button(state())}
  </View>;
}

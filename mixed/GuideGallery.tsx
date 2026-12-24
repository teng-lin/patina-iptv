import { signal, Storage, Scroll, Text, View } from "nsh";
import { PATINA_THEME as colors } from "./settingsTheme";
import type { Hooks } from "./PluginReload";

type Entry = Readonly<{ id: string; title: string; installed: boolean }>;
type Install = (module: unknown, hooks?: Hooks) => void;
type Load = (id: string, local?: boolean) => Promise<unknown>;
const key = "patina.guide-gallery.v1";
const builtin = { id: "builtin", title: "Built-in", installed: true };
const entries = signal<readonly Entry[]>([]);
const active = signal(builtin.id);
const busy = signal("");
const status = signal("");
let change: (entry: Entry) => Promise<void>;
export const available = () => entries().length > 0;

// Only the opted-in desktop development host answers these imports.
// The host owns the catalog, network, integrity checks and private cache.
export async function startGallery(load: Load, install: Install) {
  const index = await load("index") as { entries: Entry[] };
  if (!Array.isArray(index.entries)) return;
  type Choice = { id: string; module: unknown };
  const original: Choice = { id: builtin.id, module: {api: 0} };
  let confirmed = original;
  let revision = 0;
  let write = Promise.resolve();
  const remember = (id: string) => {
    write = write.then(() => Storage.setItem(key, id)).catch(() => {
      status.set("Could not save this choice for next time.");
    });
  };
  function apply(choice: Choice, fallback: Choice) {
    const prior = revision;
    const mine = ++revision;
    let accepted = false;
    const drawn = () => {
      if (revision !== mine || accepted) return;
      accepted = true;
      confirmed = choice;
      remember(choice.id);
    };
    const failed = () => {
      if (revision !== mine) return;
      confirmed = fallback;
      try {
        apply(fallback, original);
      } catch {
        apply(original, original);
      }
      remember(confirmed.id);
      status.set("Guide could not display. Previous guide restored.");
    };
    try {
      install(choice.module, choice === original ? undefined : {drawn, failed});
    } catch (error) {
      if (revision === mine) revision = prior;
      throw error;
    }
    if (revision !== mine) return false;
    if (choice === original) drawn();
    active.set(choice.id);
    return true;
  }
  change = async (entry) => {
    if (busy() || active() === entry.id) return;
    busy.set(entry.id);
    status.set(entry.installed ? "Applying guide…" : "Downloading and verifying guide…");
    let loaded = false;
    try {
      const module = entry === builtin ? original.module : await load(entry.id, entry.installed);
      loaded = true;
      if (entry !== builtin && (module as {api?: number})?.api !== 5) throw Error("Invalid guide");
      if (!apply(entry === builtin ? original : {id: entry.id, module}, confirmed)) return;
      entries.set(entries().map(e => e.id === entry.id ? {...e, installed: true} : e));
      status.set(entry.id.endsWith("-news")
        ? "Close Settings. Press Esc until the left menu opens, then click Pressroom and choose a group."
        : entry.title + " is active. Close Settings to view it.");
    } catch {
      if (!loaded && entry.installed)
        entries.set(entries().map(e => e.id === entry.id ? {...e, installed: false} : e));
      status.set("Could not load the verified guide. Check your connection and try again.");
    } finally {
      busy.set("");
    }
  };
  const saved = await Storage.getItem(key).catch(() => null);
  const restore = index.entries.find(e => e.installed && e.id === saved);
  entries.set(index.entries);
  if (restore) await change(restore);
}

function row(entry: Entry) {
  const chosen = () => active() === entry.id;
  const action = () => chosen() ? "Active" : busy() === entry.id ? "Working…" :
    entry.installed ? "Apply" : "Download & apply";
  const details = entry === builtin ? "Restore the original Patina interface" :
    entry.id === "default-news" ? "Keeps the default guide. Open Pressroom in the left menu to save this choice." :
    entry.id.endsWith("-news") ? "Guide, library and recordings. Open Pressroom in the left menu." :
    entry.id === "cinema" || entry.id === "uhf" ? "Guide, movies, shows and recordings" :
    "Live TV guide";
  return (
    <View accessible role="button" testID={"gallery-" + entry.id}
      accessibilityLabel={entry.title + " · " + details + " · " + action()}
      disabled={chosen() || !!busy()} onPress={() => void change(entry)}
      style={{flexDirection:"row", alignItems:"center", padding:14, gap:12,
        borderRadius:9, backgroundColor:chosen() ? colors.focusedCell : colors.restingBg}}>
      <View style={{flex:1, gap:4}}>
        <Text style={{fontSize:17,fontWeight:"600",color:chosen()?colors.focusedText:colors.brightText}}>{entry.title}</Text>
        <Text style={{fontSize:13,color:chosen()?colors.focusedSecondary:colors.secondaryText}}>{details}</Text>
      </View>
      <Text style={{fontSize:14,fontWeight:"600",color:chosen()?colors.focusedText:colors.focusedCell}}>{action()}</Text>
    </View>
  );
}

export function Gallery() {
  return <View style={{flex:1,gap:10}} testID="guide-gallery">
    <Text style={{fontSize:20,fontWeight:"700",color:colors.brightText}}>Guide plugins</Text>
    <Text style={{fontSize:13,color:colors.secondaryText}}>Trusted plugins run with app access.</Text>
    <Text style={{fontSize:14,color:colors.secondaryText}}>
      {status() || "Choose a verified Patina guide."}
    </Text>
    {row(builtin)}
    <Scroll style={{flex:1,minHeight:0}} contentStyle={{gap:6}}>
      {entries().map(row)}
    </Scroll>
  </View>;
}

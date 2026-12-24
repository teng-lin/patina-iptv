// The viewer's choice to show News in the rail. Settings imports only this.
import { signal, Storage } from "nsh";

const KEY = "patina.news-rail.v1";
const available = signal(false);
const enabled = signal(false);
let chosen = false;
let saving: Promise<unknown> = Promise.resolve();

/** Whether this build offers News. Only then show its switch in Settings. */
export const newsAvailable = () => available();

/** Whether the viewer asked for News in the rail. Off until they do. */
export const newsEnabled = () => enabled();

/** Rejects if the choice could not be saved. It still holds for this session. */
export function setNews(on: boolean): Promise<void> {
  chosen = true;
  enabled.set(on);
  const saved = saving.then(() => Storage.setItem(KEY, on ? "on" : "off"));
  saving = saved.catch(() => {});
  return saved;
}

/** Call once at startup, only where Settings can turn News off again: the
 * desktop guide gallery. A choice made meanwhile wins. */
export async function restoreNews() {
  available.set(true);
  const saved = await Storage.getItem(KEY).catch(() => null);
  if (!chosen) enabled.set(saved === "on");
}

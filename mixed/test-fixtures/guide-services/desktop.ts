import { host } from "nsh";

export function nativeModule<T>(name: string): T {
  if (name !== "patina/desktop") throw Error(name);
  const pilot = (lane: string) => ({ send: (data: unknown) => host.post(lane, data) });
  return { CatalogPilot: pilot("channels"), MediaCatalogPilot: pilot("media") } as T;
}

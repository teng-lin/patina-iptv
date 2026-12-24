// Stands in for the native modules. run.py points the staged mixed sources here.
// App.tsx imports this first. Every retry card command reaches `onStatus`.
import type { PlayerStatusFrame } from "./native";

export type StatusStamp = Pick<PlayerStatusFrame, "surface" | "mount" | "version">;
let receive: (stamp: StatusStamp) => void = () => {};
export const onStatus = (next: (stamp: StatusStamp) => void) => { receive = next; };

Object.assign(globalThis, {
  patinaDesktop: {
    PlayerPanelsPilot: { sendStatus: (stamp: StatusStamp) => receive(stamp) },
  },
});

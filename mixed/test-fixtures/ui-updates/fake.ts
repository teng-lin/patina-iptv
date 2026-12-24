import { signal } from "nsh";

export const enabled = signal(false);
export const calls = signal("");
export const packaged = signal(false);
export const shellInfo = () => ({ packages: enabled() });
export const runningPackage = () => packaged() ? { version: "1.1", build: 11 } : null;
const offer = { version: "1.2", build: 12 };
export let finish = (_result: string) => {};

function pending(action: string) {
  calls.set(calls() + action);
  return new Promise<string>((resolve, reject) => {
    finish = result => result === "fail" ? reject(Error("private detail")) : resolve(result);
  });
}

export async function checkForPackage() {
  return await pending("C") === "none" ? null : offer;
}

export async function downloadPackage() {
  await pending("D");
}

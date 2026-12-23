import { cleanup } from "nsh";

type SendCommand = (code: number) => void;

// A native command stamp can outlive the layout that offered it.
export function liveSender(send: SendCommand, current: () => boolean): SendCommand {
  let live = true;
  cleanup(() => { live = false; });
  return (code) => {
    if (live && current()) send(code);
  };
}

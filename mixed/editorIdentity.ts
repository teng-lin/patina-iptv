import { cleanup } from "nsh";
import type { Frame } from "./native";

// A validation error may advance the version while the same draft is open.
// A retained callback must never borrow a different editor's command stamp.
export function editorIdentity({ form, surface, mount, subject }: Frame) {
  let live = true;
  cleanup(() => { live = false; });
  return (p: Frame) => live && p.form === form && p.surface === surface &&
    p.mount === mount && p.subject === subject;
}

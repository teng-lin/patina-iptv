// The pages of App.tsx over a host that answers later.
import { mount } from "nsh";
import { Host } from "./Host";
import { plain } from "./plain";

mount(() => <Host {...plain} later />);

// test_navigation.py puts patina-sdk here.
import { mount } from "nsh";
import { Host } from "./Host";
import { plain } from "./plain";

mount(() => <Host {...plain} />);

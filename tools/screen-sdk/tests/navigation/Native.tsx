// The same host with the pages in a native NavStack, as Patina's own shell may do.
import { mount } from "nsh";
import { createNavStack, NavPage, NavStack } from "nsh/base";
import type { Page } from "./patina-sdk/navigation";
import { Host, type Draw } from "./Host";

mount(() => {
  const stack = createNavStack<Page<string>>([]);
  const render: Draw["render"] = (_, page) => (
    <NavStack state={stack} style={{ height: 300 }}>
      {(item) => <NavPage popOnBack={false}>{page(item)}</NavPage>}
    </NavStack>
  );
  return <Host stack={stack} render={render} later />;
});

// The frame and send closure must belong to the projection that made the offer.
// This adapter never reads a newer frame and never queues a second command.
export function wheelRows(
  full: { wheelRows?: readonly number[]; rowUp: number; rowDown: number; covered: boolean; active: boolean },
  send: (action: number) => void,
): ((steps: number) => void) | undefined {
  const { wheelRows: table, rowUp, rowDown } = full;
  if (!full.active || full.covered || !Array.isArray(table) || table.length !== 19 ||
      table[9] !== 0 || table[8] !== rowUp || table[10] !== rowDown || (!rowUp && !rowDown)) {
    return undefined;
  }
  const grants = table.slice();
  return (steps: number) => {
    if (!Number.isSafeInteger(steps) || !steps || !(steps > 0 ? rowDown : rowUp)) return;
    const action = grants[9 + Math.max(-9, Math.min(9, steps))];
    if (Number.isInteger(action) && action > 0 && action <= 0xffffffff) send(action);
  };
}

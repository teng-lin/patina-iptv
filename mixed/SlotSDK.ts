export type Game = Readonly<{
  slotRow: number;
  slotCol: number;
  id: string;
  title: string;
  competition: string;
  active: boolean;
  live: boolean;
  followed: boolean;
  feedCount: number;
  startLabel: string;
  watch: () => void;
  details: () => void;
}>;
export type Screen = Readonly<{
  games: readonly Game[];
  width: number;
  height: number;
  columns: number;
  accent: string;
  main: string;
  background: string;
  panel: string;
  back: () => void;
}>;

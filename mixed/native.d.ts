import type { ComponentHostProps, JSX } from "nsh";

/** A value Rust owns, read by calling it (tracked). */
export interface Accessor<T> {
  (): T;
}

export interface Command {
  surface: number;
  mount: number;
  version: number;
  action: number;
  input: string;
}

export interface Frame {
  surface: number;
  version: number;
  close: number;
  commit: number;
  change: number;
  dismiss: number;
  plus: number;
  minus: number;
  mount: number;
  pages: (Item)[];
  rows: (Item)[];
  options: (Item)[];
  title: string;
  hint: string;
  closeLabel: string;
  subject: string;
  cancel: string;
  amount: string;
  form: string;
  initial: string;
  message: string;
  range: string;
  save: string;
}

export interface Item {
  id: string;
  title: string;
  value: string;
  note: string;
  swatch: string;
  label: string;
  moreLabel: string;
  deleteLabel: string;
  active: boolean;
  focused: boolean;
  focusedMore: boolean;
  focusedDelete: boolean;
  heading: boolean;
  disabled: boolean;
  playlist: boolean;
  toggle: boolean;
  action: number;
  more: number;
  delete: number;
}

export interface SearchClearFrame {
  mount: number;
  revision: number;
  label: string;
}

export interface MixedRootProps extends ComponentHostProps {
  channels?: JSX.Element;
  settings?: JSX.Element;
  peerSettings?: JSX.Element;
  searchClear?: JSX.Element;
}

export declare const MixedRoot: ((props: MixedRootProps) => JSX.Element);

export interface NativeChannelListProps extends ComponentHostProps {
}

export declare const NativeChannelList: ((props: NativeChannelListProps) => JSX.Element);

export interface SearchPilotModule {
  frame(): Promise<Accessor<SearchClearFrame>>;
  clear(mount: number, revision: number): void;
}

export declare const SearchPilot: SearchPilotModule;

export interface SettingsPilotModule {
  frame(surface: number): Promise<Accessor<Frame>>;
  send(command: Command): void;
}

export declare const SettingsPilot: SettingsPilotModule;

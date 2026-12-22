import type { ComponentHostProps, JSX } from "nsh";

/** A value Rust owns, read by calling it (tracked). */
export interface Accessor<T> {
  (): T;
}

export interface BackupAction {
  id: string;
  title: string;
  primary: boolean;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface BackupCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface BackupFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  reveal: boolean;
  scrollSeq: number;
  scrollDir: number;
  kicker: string;
  title: string;
  subtitle: string;
  warning: string;
  panelBg: string;
  altBg: string;
  accentLight: string;
  textFactor: number;
  rows: (BackupRow)[];
  actions: (BackupAction)[];
}

export interface BackupRow {
  id: string;
  title: string;
  subtitle: string;
  value: string;
  note: string;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface CastPairingFrame {
  mount: number;
  revision: number;
  open: boolean;
  title: string;
  body: string;
  cancelLabel: string;
  submitLabel: string;
  scale: number;
  titleTextSize: number;
  bodyTextSize: number;
  buttonTextSize: number;
}

export interface Command {
  surface: number;
  mount: number;
  version: number;
  action: number;
  input: string;
}

export interface Frame {
  panelBg: string;
  altBg: string;
  accentLight: string;
  accentMain: string;
  textFactor: number;
  surface: number;
  version: number;
  close: number;
  commit: number;
  commitRequest: number;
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

export interface GuideInspectCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface GuideInspectFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  title: string;
  windowLabel: string;
  disclaimer: string;
  busy: boolean;
  busyLabel: string;
  error: string;
  currentSummary: string;
  emptySamples: string;
  closeLabel: string;
  close: number;
  backLabel: string;
  back: number;
}

export interface GuideRepairAction {
  id: string;
  title: string;
  primary: boolean;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface GuideRepairCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface GuideRepairFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  covered: boolean;
  kicker: string;
  title: string;
  subtitle: string;
  warning: string;
  rows: (GuideRepairRow)[];
  actions: (GuideRepairAction)[];
}

export interface GuideRepairRow {
  id: string;
  title: string;
  subtitle: string;
  value: string;
  note: string;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface GuideSourcesActionItem {
  id: string;
  title: string;
  focused: boolean;
  destructive: boolean;
  action: number;
  stepDown: number;
  stepUp: number;
}

export interface GuideSourcesCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface GuideSourcesFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  headerHidden: boolean;
  title: string;
  hint: string;
  notice: string;
  closeLabel: string;
  close: number;
  modalKind: string;
  modalTitle: string;
  modalSubtitle: string;
  modalStatus: string;
  modalBody: string;
  dismiss: number;
  actions: (GuideSourcesActionItem)[];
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
  hold: number;
  more: number;
  delete: number;
}

export interface MultiviewCommand {
  mount: number;
  version: number;
  action: number;
}

export interface MultiviewMenuFrame {
  mount: number;
  version: number;
  labels: (string)[];
  focused: number;
  rowHeight: number;
  rowGap: number;
  rowInset: number;
  radius: number;
  textSize: number;
}

export interface ParentalChromeFrame {
  mount: number;
  revision: number;
  open: boolean;
  heading: string;
  cancelLabel: string;
  cancelFocused: boolean;
  cancelDisabled: boolean;
  scale: number;
  headingTextSize: number;
  buttonTextSize: number;
}

export interface PlayBarFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  buttonSize: number;
  buttonGap: number;
  groupGap: number;
  textSize: number;
  leadingWidth: number;
  trailingWidth: number;
  groups: (PlayBarGroup)[];
}

export interface PlayBarGroup {
  items: (PlayBarItem)[];
}

export interface PlayBarItem {
  id: string;
  title: string;
  action: number;
  width: number;
  iconMarkup: string;
  textLabel?: string | null;
  opacity: number;
  borderColor: string;
  background: string;
  selected: boolean;
  disabled: boolean;
  busy: boolean;
  pressed?: boolean | null;
  expanded?: boolean | null;
  hasPopup: boolean;
  description?: string | null;
  volume: boolean;
}

export interface PlayBarSelection {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface PlayerPanelAction {
  action: number;
  label: string;
  description?: string | null;
  focused: boolean;
  disabled: boolean;
}

export interface PlayerPanelCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface PlayerPanelFrame {
  surface: number;
  mount: number;
  version: number;
  actions: (PlayerPanelAction)[];
  focusBorder: string;
  focusFill: string;
}

export interface PlaylistsActionItem {
  id: string;
  title: string;
  active: boolean;
  focused: boolean;
  destructive: boolean;
  disabled: boolean;
  action: number;
}

export interface PlaylistsCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface PlaylistsDetailField {
  id: string;
  label: string;
  value: string;
  error: string;
  focused: boolean;
  action: number;
}

export interface PlaylistsFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  covered: boolean;
  title: string;
  statusSummary: string;
  hint: string;
  closeLabel: string;
  close: number;
  playlistCount: number;
  refreshingCount: number;
  actions: (PlaylistsActionItem)[];
  sheetKind: string;
  sheetTestId: string;
  sheetSidePanel: boolean;
  sheetTitle: string;
  sheetSubtitle: string;
  sheetDetail: string;
  sheetNotice: string;
  sheetNoticeError: boolean;
  sheetWarning: string;
  sheetDismiss: number;
  sheetFields: (PlaylistsDetailField)[];
  sheetActions: (PlaylistsActionItem)[];
}

export interface RecordingsActionItem {
  id: string;
  title: string;
  disabled: boolean;
  destructive: boolean;
  selected: boolean;
  action: number;
}

export interface RecordingsCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface RecordingsFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  close: number;
  total: number;
  active: number;
  statusSummary: string;
  error: string;
  focusedTitle: string;
  focusedStatus: string;
  focusedBusy: boolean;
  actions: (RecordingsActionItem)[];
}

export interface SearchChoice {
  action: number;
  label: string;
  selected: boolean;
  focused: boolean;
}

export interface SearchCommand {
  surface: number;
  mount: number;
  revision: number;
  action: number;
}

export interface SearchHeaderFrame {
  surface: number;
  mount: number;
  revision: number;
  title: string;
  hint: string;
  history: string;
  clear?: SearchChoice | null;
  close?: SearchChoice | null;
  tabs: (SearchChoice)[];
  filter?: SearchChoice | null;
  status: string;
  scale: number;
  buttonTextSize: number;
  captionTextSize: number;
  titleTextSize: number;
  sectionTextSize: number;
  compact: boolean;
  accent: string;
}

export interface SportsCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface SportsFrame {
  surface: number;
  mount: number;
  version: number;
  visible: boolean;
  title: string;
  league: string;
  focusedTitle: string;
  eventTime: string;
  watchState: string;
  okHint: string;
  fixtureStatus: string;
  emptyMessage: string;
  scoresVisible: boolean;
  back: number;
  groups: (SportsItem)[];
  controls: (SportsItem)[];
  events: (SportsItem)[];
}

export interface SportsItem {
  id: string;
  title: string;
  subtitle: string;
  score: string;
  active: boolean;
  isSwitch: boolean;
  checked: boolean;
  action: number;
  detailsAction: number;
}

export interface UpdatesNotesFrame {
  mount: number;
  revision: number;
  notes: string;
  fontSize: number;
  fontFamily: string;
  color: string;
}

export interface WizardAction {
  id: string;
  title: string;
  primary: boolean;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface WizardCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface WizardFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  screenId: string;
  kicker: string;
  title: string;
  subtitle: string;
  panelBg: string;
  altBg: string;
  accentLight: string;
  textFactor: number;
  rows: (WizardRow)[];
  actions: (WizardAction)[];
}

export interface WizardRow {
  id: string;
  title: string;
  subtitle: string;
  value: string;
  note: string;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface MixedRootProps extends ComponentHostProps {
  guide?: JSX.Element;
  channels?: JSX.Element;
  sports?: JSX.Element;
  guideInspect?: JSX.Element;
  peerGuideInspect?: JSX.Element;
  peerGuideInspect2?: JSX.Element;
  peerGuideInspect3?: JSX.Element;
  guideSources?: JSX.Element;
  guideSourcesModal?: JSX.Element;
  peerGuideSources?: JSX.Element;
  peerGuideSourcesModal?: JSX.Element;
  peerGuideSources2?: JSX.Element;
  peerGuideSourcesModal2?: JSX.Element;
  peerGuideSources3?: JSX.Element;
  peerGuideSourcesModal3?: JSX.Element;
  multiviewMenu?: JSX.Element;
  recordings?: JSX.Element;
  peerRecordings?: JSX.Element;
  peerRecordings2?: JSX.Element;
  peerRecordings3?: JSX.Element;
  playBar?: JSX.Element;
  peerPlayBar?: JSX.Element;
  peerPlayBar2?: JSX.Element;
  peerPlayBar3?: JSX.Element;
  settings?: JSX.Element;
  peerSettings?: JSX.Element;
  peerSettings2?: JSX.Element;
  peerSettings3?: JSX.Element;
  backup?: JSX.Element;
  searchTitle?: JSX.Element;
  searchControls?: JSX.Element;
  searchHint?: JSX.Element;
  searchHistory?: JSX.Element;
  searchResults?: JSX.Element;
  peerSearchTitle?: JSX.Element;
  peerSearchControls?: JSX.Element;
  peerSearchHint?: JSX.Element;
  peerSearchHistory?: JSX.Element;
  peerSearchResults?: JSX.Element;
  peerSearchTitle2?: JSX.Element;
  peerSearchControls2?: JSX.Element;
  peerSearchHint2?: JSX.Element;
  peerSearchHistory2?: JSX.Element;
  peerSearchResults2?: JSX.Element;
  peerSearchTitle3?: JSX.Element;
  peerSearchControls3?: JSX.Element;
  peerSearchHint3?: JSX.Element;
  peerSearchHistory3?: JSX.Element;
  peerSearchResults3?: JSX.Element;
  updatesNotes?: JSX.Element;
  guideRepair?: JSX.Element;
  playlists?: JSX.Element;
  wizard?: JSX.Element;
  castPairing?: JSX.Element;
  parental?: JSX.Element;
  playerPanel?: JSX.Element;
  peerPlayerPanel?: JSX.Element;
  peerPlayerPanel2?: JSX.Element;
  peerPlayerPanel3?: JSX.Element;
}

export declare const MixedRoot: ((props: MixedRootProps) => JSX.Element);

export interface NativeCastPinInputProps extends ComponentHostProps {
}

export declare const NativeCastPinInput: ((props: NativeCastPinInputProps) => JSX.Element);

export interface NativeChannelListProps extends ComponentHostProps {
}

export declare const NativeChannelList: ((props: NativeChannelListProps) => JSX.Element);

export interface NativeGuideGridProps extends ComponentHostProps {
}

export declare const NativeGuideGrid: ((props: NativeGuideGridProps) => JSX.Element);

export interface NativeParentalBodyProps extends ComponentHostProps {
}

export declare const NativeParentalBody: ((props: NativeParentalBodyProps) => JSX.Element);

export interface NativePlayBarVolumeProps extends ComponentHostProps {
  surface: number;
}

export declare const NativePlayBarVolume: ((props: NativePlayBarVolumeProps) => JSX.Element);

export interface BackupPilotModule {
  frame(surface: number): Promise<Accessor<BackupFrame>>;
  send(command: BackupCommand): void;
}

export declare const BackupPilot: BackupPilotModule;

export interface CastPairingPilotModule {
  frame(): Promise<Accessor<CastPairingFrame>>;
  cancel(mount: number, revision: number): void;
  submit(mount: number, revision: number): void;
}

export declare const CastPairingPilot: CastPairingPilotModule;

export interface GuideInspectPilotModule {
  frame(surface: number): Promise<Accessor<GuideInspectFrame>>;
  send(command: GuideInspectCommand): void;
}

export declare const GuideInspectPilot: GuideInspectPilotModule;

export interface GuideRepairPilotModule {
  frame(surface: number): Promise<Accessor<GuideRepairFrame>>;
  send(command: GuideRepairCommand): void;
}

export declare const GuideRepairPilot: GuideRepairPilotModule;

export interface GuideSourcesPilotModule {
  frame(surface: number): Promise<Accessor<GuideSourcesFrame>>;
  send(command: GuideSourcesCommand): void;
}

export declare const GuideSourcesPilot: GuideSourcesPilotModule;

export interface MultiviewPilotModule {
  frame(): Promise<Accessor<MultiviewMenuFrame>>;
  send(command: MultiviewCommand): Promise<boolean>;
}

export declare const MultiviewPilot: MultiviewPilotModule;

export interface ParentalPilotModule {
  frame(): Promise<Accessor<ParentalChromeFrame>>;
  cancel(mount: number, revision: number): void;
}

export declare const ParentalPilot: ParentalPilotModule;

export interface PlayBarPilotModule {
  frame(surface: number): Promise<Accessor<PlayBarFrame>>;
  send(selection: PlayBarSelection): Promise<boolean>;
}

export declare const PlayBarPilot: PlayBarPilotModule;

export interface PlayerPanelsPilotModule {
  frame(surface: number): Promise<Accessor<PlayerPanelFrame>>;
  send(command: PlayerPanelCommand): Promise<boolean>;
}

export declare const PlayerPanelsPilot: PlayerPanelsPilotModule;

export interface PlaylistsPilotModule {
  frame(surface: number): Promise<Accessor<PlaylistsFrame>>;
  send(command: PlaylistsCommand): void;
}

export declare const PlaylistsPilot: PlaylistsPilotModule;

export interface RecordingsPilotModule {
  frame(surface: number): Promise<Accessor<RecordingsFrame>>;
  send(command: RecordingsCommand): void;
}

export declare const RecordingsPilot: RecordingsPilotModule;

export interface SearchPilotModule {
  frame(surface: number): Promise<Accessor<SearchHeaderFrame>>;
  send(command: SearchCommand): void;
}

export declare const SearchPilot: SearchPilotModule;

export interface SettingsBridgeModule {
  frame(surface: number): Promise<Accessor<Frame>>;
  send(command: Command): void;
  submit(command: Command): void;
}

export declare const SettingsBridge: SettingsBridgeModule;

export interface SportsPilotModule {
  frame(surface: number): Promise<Accessor<SportsFrame>>;
  send(command: SportsCommand): void;
}

export declare const SportsPilot: SportsPilotModule;

export interface UpdatesPilotModule {
  frame(): Promise<Accessor<UpdatesNotesFrame>>;
}

export declare const UpdatesPilot: UpdatesPilotModule;

export interface WizardPilotModule {
  frame(surface: number): Promise<Accessor<WizardFrame>>;
  send(command: WizardCommand): void;
}

export declare const WizardPilot: WizardPilotModule;

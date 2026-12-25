import type { ComponentHostProps, ImageAsset, JSX } from "nsh";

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

export interface BrowserGroup {
  name: string;
  expanded?: boolean | null;
  options: boolean;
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

export interface CatalogCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface CatalogFrame {
  surface: number;
  mount: number;
  version: number;
  visible: boolean;
  groups: (CatalogGroup)[];
  group: string;
  rows: (CatalogRow)[];
  previous: number;
  next: number;
  back: number;
}

export interface CatalogGroup {
  label: string;
  action: number;
}

export interface CatalogRow {
  channel: string;
  state: string;
  title: string;
  startOffsetMinutes?: number | null;
  endOffsetMinutes?: number | null;
  nextTitle: string;
  tune: number;
  preview: number;
  record: number;
}

/** Already localized and privacy-filtered text. There is no command or content ID. */
export interface ChannelPreviewFrame {
  channel: string;
  title: string;
  times: string;
  swipe: boolean;
  channelSize: number;
  titleSize: number;
  textColor: string;
  secondaryColor: string;
  fontFamily: string;
}

export interface ChannelRowFrame {
  part: string;
  heading: string;
  detail: string;
  focused: boolean;
  current: boolean;
  overlay: boolean;
  leading: number;
  trailing: number;
  headingSize: number;
  detailSize: number;
}

export interface ChooserChoice {
  index: number;
  label: string;
  checked: boolean;
  disabled: boolean;
  focused: boolean;
  isAction: boolean;
}

export interface ChooserCommand {
  surface: number;
  mount: number;
  revision: number;
  index: number;
  leave: boolean;
}

export interface ChooserFrame {
  surface: number;
  mount: number;
  revision: number;
  rows: (ChooserChoice)[];
  rowHeight: number;
  rowGap: number;
  rowInset: number;
  fontSize: number;
}

export interface Command {
  surface: number;
  mount: number;
  version: number;
  action: number;
  input: string;
}

export interface CustomGroupsAction {
  action: number;
  id: string;
  label: string;
  focused: boolean;
  background: string;
  color: string;
}

export interface CustomGroupsCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface CustomGroupsFrame {
  surface: number;
  mount: number;
  version: number;
  title: string;
  caption: string;
  status: string;
  summary: string;
  close?: string | null;
  font: string;
  titleSize: number;
  captionSize: number;
  bodySize: number;
  summarySize: number;
  itemSize: number;
  buttonSize: number;
  gap: number;
  rowHeight: number;
  rowMargin: number;
  rowPadding: number;
  actionsHeight: number;
  closeHeight: number;
  closePadding: number;
  closeBackground: string;
  radius: number;
  text: string;
  secondary: string;
  actions: (CustomGroupsAction)[];
}

export interface DescriptionCommand {
  surface: number;
  mount: number;
  version: number;
}

export interface DescriptionFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  title: string;
  subtitle: string;
  body: string;
  canRecord: boolean;
  recordLabel: string;
  scale: number;
  titleTextSize: number;
  subtitleTextSize: number;
  bodyTextSize: number;
  buttonTextSize: number;
  panelBg: string;
}

export interface DeviceSyncAction {
  id: string;
  title: string;
  primary: boolean;
  focused: boolean;
  disabled: boolean;
  action: number;
}

export interface DeviceSyncCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface DeviceSyncFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  covered: boolean;
  kicker: string;
  title: string;
  subtitle: string;
  warning: string;
  warningTestId: string;
  rows: (DeviceSyncRow)[];
  actions: (DeviceSyncAction)[];
  panelBg: string;
  altBg: string;
  accentLight: string;
  textFactor: number;
}

export interface DeviceSyncRow {
  id: string;
  title: string;
  subtitle: string;
  value: string;
  note: string;
  focused: boolean;
  disabled: boolean;
  action: number;
}

/** Presentation shared by the mixed confirmation bodies. */
export interface DialogButton {
  id: string;
  label: string;
  background: string;
  color: string;
  focused: boolean;
  disabled: boolean;
}

export interface DialogCommand {
  mount: number;
  version: number;
  action: number;
}

export interface DialogFrame {
  mount: number;
  version: number;
  title: string;
  body: string;
  fontFamily: string;
  titleSize: number;
  titleColor: string;
  titleMedium: boolean;
  bodySize: number;
  bodyColor: string;
  buttonSize: number;
  buttonHeight: number;
  buttonPadding: number;
  buttonRadius: number;
  gap: number;
  actionGap: number;
  actionTop: number;
  buttons: (DialogButton)[];
}

export interface DisplayRow {
  role: string;
  title: string;
  detail: string;
  badge: string;
  focused: boolean;
  selected: boolean;
  disabled: boolean;
  destructive: boolean;
  fontSize: number;
  detailSize: number;
}

export interface FavoritesButton {
  action: number;
  label: string;
  focused: boolean;
}

export interface FavoritesCommand {
  surface: number;
  mount: number;
  revision: number;
  action: number;
}

export interface FavoritesConfirmation {
  title: string;
  message: string;
  buttons: (FavoritesButton)[];
}

export interface FavoritesFrame {
  surface: number;
  mount: number;
  revision: number;
  title: string;
  hint: string;
  toolbar: (FavoritesButton)[];
  confirmation?: FavoritesConfirmation | null;
  scale: number;
  titleSize: number;
  bodySize: number;
  captionSize: number;
  buttonSize: number;
}

export interface Frame {
  panelBg: string;
  altBg: string;
  accentLight: string;
  accentMain: string;
  textFactor: number;
  footerHeight: number;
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
  /** The keys are on the UI update control below the pages and rows. */
  updatesFocused: boolean;
  /** Changes when OK presses that control. */
  updatesRequest: number;
  /** Counts picks in General → Layout. The bundle applies `layoutChoice` once for each new count. 0 before the first pick. */
  layoutRequest: number;
  /** The layout picked last: `builtin`, `cinema` or `uhf`. */
  layoutChoice: string;
}

export interface GameCheckCommand {
  mount: number;
  revision: number;
  answer: string;
}

export interface GameCheckFrame {
  hint: boolean;
  matchday: boolean;
  findLabel: string;
  mount: number;
  revision: number;
  visible: boolean;
  stacked: boolean;
  caption: string;
  question: string;
  explanation: string;
  listing: string;
  saveNote: string;
  laterLabel: string;
  yesLabel: string;
  noLabel: string;
  focus: string;
  showFocus: boolean;
  width: number;
  maxWidth: number;
  marginRight: number;
  marginBottom: number;
}

export interface GroupBrowserFrame {
  surface: number;
  mount: number;
  version: number;
  player: boolean;
  selected: number;
  title: string;
  closeLabel: string;
  optionsLabel: string;
  rows: (BrowserGroup)[];
  inputs: (GroupInput)[];
}

export interface GroupBrowserKey {
  surface: number;
  mount: number;
}

export interface GroupCommand {
  surface: number;
  mount: number;
  version: number;
  index: number;
  options: boolean;
  close: boolean;
  keyboard: boolean;
}

export interface GroupInput {
  sequence: number;
  step: number;
  page: boolean;
  choose: boolean;
  options: boolean;
}

/** Display only. The virtual tab resolves its live entry on every gesture. */
export interface GroupRowFrame {
  name: string;
  focused: boolean;
  current: boolean;
  disclosure?: string | null;
  inset: number;
  gap: number;
  fontSize: number;
  arrowSize: number;
}

/** What a layout for the whole browsing screen needs beside the header and the lineup. The view fills the guide from the window's top left, and the video lies behind it. An action of 0 is not offered. */
export interface GuideFullFrame {
  active: boolean;
  /** `ready`, `loading` or `empty`. */
  state: string;
  /** A native prompt or menu is open over the guide. No action is offered. */
  covered: boolean;
  listName: string;
  /** Where the player shows. Leave it clear. */
  previewX: number;
  previewY: number;
  previewWidth: number;
  previewHeight: number;
  playing: boolean;
  previewFocused: boolean;
  /** The native rail or groups are open over the left edge. */
  columnsOpen: boolean;
  columnsWidth: number;
  openPlayer: number;
  /** Leaves an open game guide first. */
  openGroups: number;
  favoritesLabel: string;
  openFavorites: number;
  timeline: boolean;
  switchPage: number;
  pageVersion: number;
  home: number;
  addPlaylist: number;
  addLabel: string;
  addFocused: boolean;
  /** One-based rail row, or zero outside the destination list. */
  destinationFocus: number;
  listFocus: boolean;
  allLabel: string;
  openAll: number;
  openRail: number;
  closeColumns: number;
  rowUp: number;
  rowDown: number;
  /** Signed wheel grants at index 9 + delta. Empty when disabled. */
  wheelRows: (number)[];
  rowsUp: number;
  rowsDown: number;
  earlier: number;
  later: number;
  /** Stamps the request for the rows a page scrolls to. 0 when not offered. */
  windowVersion: number;
  rowCount: number;
  /** The focused row's place in the list. */
  rowFocus: number;
  /** Each lineup row's place in the list. */
  rowPlaces: (number)[];
  /** How many of them, from the first, lie around the focus. The others are those of the window the page asked for. */
  rowsBeside: number;
}

export interface GuideHeaderCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface GuideHeaderFrame {
  surface: number;
  mount: number;
  version: number;
  visible: boolean;
  accentColor: string;
  rulerDateColor: string;
  gameTitle: string;
  gameNotice: string;
  channelName: string;
  favorite: boolean;
  programTitle: string;
  sourceLabel: string;
  timeSpan: string;
  timeLeft: string;
  live: boolean;
  progressPct: number;
  description: string;
  menuLabel: string;
  openMenu: number;
  programTarget: number;
  rulerDateTime: string;
  rulerNowLabel: string;
  rulerNow: number;
  empty: boolean;
  emptyMessage: string;
  emptyActionId: string;
  emptyActionLabel: string;
  emptyActionFocused: boolean;
  emptyAction: number;
  /** Whether keys move in the guide now, and not in the groups or the rail. */
  lineupKeys: boolean;
  /** The guide cursor's time, over `lineup`. */
  lineupTime: string;
  lineupNext: GuideLineupNext;
  /** The focused row and the visible rows beside it at that time, in list order. Only a full-screen layout gets actions on them. */
  lineup: (GuideLineupRow)[];
  full: GuideFullFrame;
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

/** The programme after a row's own. Empty when it is not known. */
export interface GuideLineupNext {
  startOffsetMinutes?: number | null;
  endOffsetMinutes?: number | null;
  title: string;
  timeSpan: string;
}

/** One channel at the cursor's minute. */
export interface GuideLineupRow {
  /** Empty means no reuse. Scoped to this binding, never a command. */
  rowKey: string;
  channel: string;
  /** Empty when `state` is `hidden`. */
  title: string;
  timeSpan: string;
  /** `title`, `gap`, `loading`, `hidden` (a score the viewer keeps hidden) or `unavailable` (the focused row of a full-screen layout, when its channel is refused). */
  state: string;
  /** Airing now, which can differ from the cursor's minute. */
  live: boolean;
  playing: boolean;
  focused: boolean;
  startOffsetMinutes?: number | null;
  endOffsetMinutes?: number | null;
  next: GuideLineupNext;
  /** Every known programme near the cursor, in order, with the row's own and `next`: from half an hour before it to three hours after. Empty outside a full-screen layout. */
  airings: (GuideLineupNext)[];
  /** Plays the row or opens its details. On an `unavailable` row it asks for the PIN or says it is blocked. 0 outside a full-screen layout. */
  select: number;
  /** Focuses the row and opens its menu. */
  menu: number;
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

/** The lease passed to the renderer stays equal while the Guide frame repaints. The mounted TSX view reads the frame for this surface separately. */
export interface GuideSurface {
  surface: number;
  mount: number;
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

export interface MediaCatalogCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface MediaCatalogFrame {
  surface: number;
  mount: number;
  version: number;
  /** False in the empty frame of a service that is off. */
  visible: boolean;
  movies: MediaSection;
  shows: MediaSection;
  recordings: MediaRecordings;
}

/** Read-only VOD or recording card. The sibling quick actions keep their existing player identity, focus and command validation. */
export interface MediaInfoFrame {
  title: string;
  channel?: string | null;
  startLabel: string;
  endLabel: string;
  progress: number;
  seek: boolean;
  scale: number;
  titleSize: number;
  channelSize: number;
  timeSize: number;
}

export interface MediaRecording {
  title: string;
  channel: string;
  startUnix: number;
  endUnix: number;
  status: string;
  /** Plays the recording. Zero while it cannot be played. */
  resume: number;
}

export interface MediaRecordings {
  /** `ready` or `unavailable`. */
  state: string;
  items: (MediaRecording)[];
}

export interface MediaSection {
  /** `loading`, `ready` or `unavailable`. */
  state: string;
  items: (MediaTitle)[];
  /** Zero without more titles. */
  more: number;
  /** Zero unless the last read failed. */
  retry: number;
}

export interface MediaTitle {
  title: string;
  year?: number | null;
  ratingX10?: number | null;
  durationSecs?: number | null;
  /** Plays a movie. Always zero for a show, which needs an episode. */
  resume: number;
}

export interface MenuCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
  context: boolean;
}

export interface MenuFrame {
  game: boolean;
  league: string;
  gameState: string;
  score: string;
  backLabel: string;
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  playlist: boolean;
  /** The panel behind it is clear: the layout draws the whole menu. Action 0 then goes back, as it does on a game's sheet. */
  plain: boolean;
  fixedHeading: string;
  rows: (MenuRowFrame)[];
  scale: number;
  titleTextSize: number;
  sectionTextSize: number;
  itemTextSize: number;
  captionTextSize: number;
  altBg: string;
  accent: string;
}

export interface MenuRowFrame {
  well: string;
  evidence: string;
  tentative: boolean;
  action: number;
  hasAction: boolean;
  hasContext: boolean;
  isHeading: boolean;
  info: boolean;
  enabled: boolean;
  focused: boolean;
  hasCheckbox: boolean;
  checked: boolean;
  wraps: boolean;
  title: string;
  subtitle: string;
}

export interface MessageStyle {
  scale: number;
  bodySize: number;
  fontFamily: string;
  textColor: string;
  radius: number;
}

export interface MissingFavoritesBannerFrame {
  surface: number;
  mount: number;
  version: number;
  visible: boolean;
  scale: number;
  textScale: number;
  summary: string;
  showActions: boolean;
  reviewLabel: string;
  dismissLabel: string;
  reviewAction: number;
  dismissAction: number;
}

export interface MissingFavoritesCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface MultiviewCommand {
  mount: number;
  version: number;
  action: number;
}

export interface MultiviewControlButton {
  id: string;
  label: string;
  text: string;
  icon: string;
  action: number;
}

export interface MultiviewControlsFrame {
  mount: number;
  version: number;
  buttons: (MultiviewControlButton)[];
  limit: string;
  hint: string;
  size: number;
  textSize: number;
  radius: number;
  background: string;
  mutedText: string;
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

export interface NotificationButton {
  label: string;
  focusable: boolean;
  selected: boolean;
  background: string;
  foreground: string;
  hover: string;
}

export interface NotificationFrame {
  surface: number;
  mount: number;
  revision: number;
  text: string;
  button?: NotificationButton | null;
  style: MessageStyle;
  targetSize: number;
}

export interface OrganizationCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
  input: string;
  edited: boolean;
}

export interface OrganizationControl {
  label: string;
  action: number;
  focused: boolean;
}

export interface OrganizationFrame {
  surface: number;
  mount: number;
  version: number;
  placement: string;
  title: string;
  caption: string;
  scope: string;
  empty: string;
  visibility: string;
  close?: OrganizationControl | null;
  controls: (OrganizationControl)[];
  modal: string;
  modalTitle: string;
  choices: (OrganizationControl)[];
  dismiss: number;
  initial: string;
  nameGeneration: string;
  placeholder: string;
  nameSave?: OrganizationControl | null;
  nameCancel?: OrganizationControl | null;
  commitRequest: number;
  panelBg: string;
  altBg: string;
  accent: string;
  scale: number;
  titleSize: number;
  captionSize: number;
  buttonSize: number;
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

/** Passive toast content only. Rust owns the alert, placement and lifetime. */
export interface PassiveToastFrame {
  text: string;
  style: MessageStyle;
}

export interface PickerAction {
  action: number;
  title: string;
  detail: string;
  current: boolean;
  focused: boolean;
  disabled: boolean;
}

export interface PickerChromeCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface PickerChromeFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  scale: number;
  textScale: number;
  accent: string;
  title: string;
  info: string;
  hint: string;
  currentLabel: string;
  actions: (PickerAction)[];
}

export interface PictureModeFrame {
  mount: number;
  revision: number;
  trialId: string;
  title: string;
  detail: string;
  revert: string;
  keep: string;
  focus: number;
  showFocus: boolean;
  style: MessageStyle;
  titleSize: number;
  buttonSize: number;
  targetSize: number;
  panel: string;
  detailColor: string;
  restingColor: string;
  focusColor: string;
  focusText: string;
}

export interface PipControlCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface PipControlsFrame {
  /** Whether the hover controls are open. The badge follows the mount. */
  open: boolean;
  surface: number;
  mount: number;
  version: number;
  soundBadgeId: string;
  soundBadgeLabel: string;
  soundBadgeIcon: string;
  backLabel: string;
  backIcon: string;
  closeLabel: string;
  closeIcon: string;
  listenVisible: boolean;
  listenLabel: string;
  listenIcon: string;
  zappable: boolean;
  previousLabel: string;
  previousIcon: string;
  playLabel: string;
  playIcon: string;
  nextLabel: string;
  nextIcon: string;
  scrimBg: string;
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

export interface PlayBarHeaderFrame {
  channel: string;
  separator: boolean;
  title: string;
  next?: string | null;
  status?: string | null;
  statusBackground: string;
  pausedVerification?: string | null;
  resolution?: string | null;
  fps?: string | null;
  titleSize: number;
  detailSize: number;
  badgeSize: number;
  secondaryColor: string;
  badgeBackground: string;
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

/** Approved display strings only. A game has a status even when its wording is empty. The native card owns the timeline, remote hints and lifetime. */
export interface PlayerBannerFrame {
  channel: string;
  title: string;
  gameStatus?: string | null;
  textSize: number;
  detailSize: number;
}

/** Passive content only. A strip item has no command or position in JS. */
export interface PlayerChromeFrame {
  part: string;
  label: string;
  group: string;
  clock: string;
  sleep: string;
  paused: boolean;
  focused: boolean;
  hovered: boolean;
  dim: boolean;
  textSize: number;
  detailSize: number;
  badgeSize: number;
}

export interface PlayerInfoFooter {
  next?: string | null;
  rates?: string | null;
}

/** Read-only copy from the window's Panels store. The logo loader and the transport-driven timeline stay in the native card between these sections. */
export interface PlayerInfoFrame {
  header?: PlayerInfoHeader | null;
  footer?: PlayerInfoFooter | null;
  detailSize: number;
  titleSize: number;
  badgeSize: number;
}

export interface PlayerInfoHeader {
  channel: string;
  channelLines: number;
  title: string;
  titleLines: number;
  game?: string | null;
  kickoff?: string | null;
  badges: (string)[];
  showBadges: boolean;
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

export interface PlayerStatusCommand {
  surface: number;
  mount: number;
  version: number;
}

export interface PlayerStatusFrame {
  open: boolean;
  surface: number;
  mount: number;
  version: number;
  compact: boolean;
  panelBg: string;
  textColor: string;
  secondaryColor: string;
  castEnded?: string | null;
  castBottom: number;
  castPx: number;
  castPy: number;
  castFontSize: number;
  waiting?: string | null;
  waitingPx: number;
  waitingPy: number;
  waitingFontSize: number;
  cardTitle?: string | null;
  cardMessage: string;
  cardDetail?: string | null;
  cardGap: number;
  cardPx: number;
  cardPy: number;
  cardTitleSize: number;
  cardMessageSize: number;
  cardDetailSize: number;
  actionLabel?: string | null;
  actionSelected: boolean;
  actionDisabled: boolean;
  actionBg: string;
  actionBorder: string;
  actionFontSize: number;
  radius: number;
  radiusLarge: number;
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

export interface RailCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface RailFrame {
  surface: number;
  mount: number;
  version: number;
  destination: number;
  canNavigate: boolean;
  expanded: boolean;
  /** On a phone the rows above Settings scroll. */
  scrolls: boolean;
  gap: number;
  margin: number;
  padding: number;
  radius: number;
  iconSize: number;
  textSize: number;
  fontFamily: string;
  rows: (RailRow)[];
}

export interface RailRow {
  action: number;
  label: string;
  icon: string | ImageAsset;
  bottom: boolean;
  /** A page of the app, not Search, Settings or a shelf of titles. */
  section: boolean;
  focused: boolean;
  selected: boolean;
  color: string;
  background: string;
  height: number;
  sideMargin: number;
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

export interface RecordingsDeleteConfirm {
  title: string;
  recordingTitle: string;
  playingWarning: string;
  cancelLabel: string;
  confirmLabel: string;
  cancelAction: number;
  confirmAction: number;
  confirmSelected: boolean;
}

export interface RecordingsFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  fullScreen: boolean;
  title: string;
  close: number;
  closeLabel: string;
  total: number;
  active: number;
  statusSummary: string;
  emptyMessage: string;
  requirementsText: string;
  error: string;
  focusedTitle: string;
  focusedStatus: string;
  focusedBusy: boolean;
  itemsOffset: number;
  items: (RecordingsItem)[];
  prevPage: number;
  nextPage: number;
  actions: (RecordingsActionItem)[];
  confirm?: RecordingsDeleteConfirm | null;
  nowPlaying?: RecordingsNowPlaying | null;
  retiredNotice?: RecordingsRetiredNotice | null;
  sectionStyle: RecordingsSectionStyle;
}

export interface RecordingsItem {
  title: string;
  channelName: string;
  statusKind: string;
  statusLabel: string;
  dateLabel: string;
  timeSpan: string;
  durationSecs: number;
  capturedMib?: number | null;
  reason: string;
  focused: boolean;
  busy: boolean;
  playing: boolean;
  action: number;
  optionsAction: number;
}

export interface RecordingsNowPlaying {
  title: string;
  returnLabel: string;
  action: number;
}

export interface RecordingsRetiredNotice {
  title: string;
  description: string;
  lines: string;
}

/** Visual facts for the two native-equivalent library sections. Only the paint pass reads them, independently of semantic command identity. */
export interface RecordingsSectionStyle {
  actionHeight: number;
  horizontalInset: number;
  playingGap: number;
  playingIconSize: number;
  retiredVerticalInset: number;
  retiredGap: number;
  fontFamily: string;
  bodySize: number;
  labelSize: number;
  captionSize: number;
  panelColor: string;
  windowColor: string;
  textColor: string;
  secondaryColor: string;
  playIconMarkup: string;
}

export interface RecoveryButton {
  id: string;
  label: string;
  background: string;
  color: string;
  focused: boolean;
  disabled: boolean;
  busy: boolean;
  expanded?: boolean | null;
}

export interface RecoveryCommand {
  mount: number;
  version: number;
  action: number;
}

export interface RecoveryFrame {
  open: boolean;
  mount: number;
  version: number;
  fontFamily: string;
  bodySize: number;
  errorColor: string;
  buttonSize: number;
  buttonHeight: number;
  buttonPadding: number;
  buttonRadius: number;
  gap: number;
  actionGap: number;
  buttons: (RecoveryButton)[];
  retryFailed?: string | null;
  notice?: string | null;
}

export interface RemoteEditorCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface RemoteEditorFrame {
  surface: number;
  mount: number;
  version: number;
  open: boolean;
  title: string;
  closeLabel: string;
  closeAction: number;
  caption: string;
  status: string;
  rows: (RemoteEditorRowFrame)[];
  confirmOpen: boolean;
  confirmQuestion: string;
  confirmCancelLabel: string;
  confirmAcceptLabel: string;
  confirmAcceptFocused: boolean;
  confirmCancelAction: number;
  confirmAcceptAction: number;
  scale: number;
  titleTextSize: number;
  bodyTextSize: number;
  captionTextSize: number;
  rowTextSize: number;
}

export interface RemoteEditorRowFrame {
  id: string;
  label: string;
  focused: boolean;
  action: number;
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

export interface SearchEdit {
  surface: number;
  mount: number;
  revision: number;
  event: string;
  value: string;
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

export interface SearchInputFrame {
  mount: number;
  revision: number;
  value: string;
  label: string;
  editing: boolean;
  highlighted: boolean;
  fontSize: number;
  scale: number;
  padY: number;
  radius: number;
}

export interface SearchInputKey {
  surface: number;
  mount: number;
}

/** Display-only content of one mounted list cell. The list owns its position, accessibility and activation. No query, channel key or command crosses here. The host resolves the colors and corner radius against the window that owns the cell. Colors are `#RRGGBBAA`, sizes are logical points. */
export interface SearchRowFrame {
  kind: string;
  title: string;
  detail: string;
  badge: string;
  live: boolean;
  focused: boolean;
  scale: number;
  minHeight: number;
  inset: number;
  titleSize: number;
  detailSize: number;
  badgeSize: number;
  background: string;
  radius: number;
  titleColor: string;
  detailColor: string;
  /** Already accounts for `live` and `focused`. */
  badgeColor: string;
}

export interface SettingsSurface {
  surface: number;
}

export interface SportsBodyStyle {
  scale: number;
  titleSize: number;
  controlSize: number;
  controlHeight: number;
  fontFamily: string;
  controlBackground: string;
  controlColor: string;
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
  agenda: boolean;
  title: string;
  league: string;
  focusedTitle: string;
  eventTime: string;
  watchState: string;
  okHint: string;
  fixtureStatus: string;
  emptyMessage: string;
  nextSchedule?: SportsScheduleLine | null;
  /** Set only when the existing Sports renderer is placed above the native grid. */
  bodyStyle?: SportsBodyStyle | null;
  spotlight?: SportsSpotlight | null;
  tabsFocused: boolean;
  cardsFocused: boolean;
  hourLabels: (string)[];
  scoresVisible: boolean;
  back: number;
  home: number;
  preview: SportsPreview;
  rail: SportsRail;
  groups: (SportsItem)[];
  controls: (SportsItem)[];
  events: (SportsItem)[];
  dialog?: DialogFrame | null;
  /** Always false: a press on a live game asks no question. It stays for screens written when one did. */
  dialogWatch: boolean;
}

export interface SportsItem {
  sides: (SportsSide)[];
  followed: boolean;
  feedCount: number;
  startsIn?: number | null;
  endsIn?: number | null;
  startLabel: string;
  slotRow: number;
  slotCol: number;
  focusAction: number;
  live: boolean;
  competition: string;
  phase: string;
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

export interface SportsPreview {
  width: number;
  height: number;
  playing: boolean;
  canOpen: boolean;
  openLabel: string;
  openAction: number;
  idleLabel: string;
  idleBackground: string;
  caption: string;
  captionFontFamily: string;
  captionFontSize: number;
  captionPadX: number;
  captionPadY: number;
  backShown: boolean;
  backLabel: string;
  backAction: number;
  backBackground: string;
  backIcon: string | ImageAsset;
  backLeft: number;
  backTop: number;
  backSize: number;
}

export interface SportsRail {
  visible: boolean;
  expanded: boolean;
  scrolls: boolean;
  width: number;
  background: string;
  gap: number;
  margin: number;
  padding: number;
  radius: number;
  iconSize: number;
  textSize: number;
  fontFamily: string;
  rows: (SportsRailItem)[];
}

export interface SportsRailItem {
  action: number;
  label: string;
  icon: string | ImageAsset;
  bottom: boolean;
  selected: boolean;
  focused: boolean;
  color: string;
  background: string;
  height: number;
  sideMargin: number;
}

export interface SportsScheduleLine {
  label: string;
  action: number;
  selected: boolean;
}

export interface SportsSide {
  name: string;
  initials: string;
  badge?: string | ImageAsset | null;
  identity: string;
}

export interface SportsSpotlight {
  columns: number;
  matchday: boolean;
  timeline: boolean;
  board: string;
  inset: number;
  width: number;
  height: number;
  scale: number;
  accent: string;
  main: string;
  window: string;
  panel: string;
  alt: string;
  fontFamily: string;
}

/** Mount-time paint for native hit targets. No coordinates, visibility, action ownership or text from the host cross this boundary. */
export interface SurfaceColors {
  panel: number;
  focus: number;
  accent: number;
  radius: number;
}

/** Decorative surfaces only. Neither player identity nor command handles cross this renderer. The native parent remains mounted throughout a drag. */
export interface TransportFrame {
  part: string;
  label: string;
  end: string;
  fraction: number;
  focused: boolean;
  hovered: boolean;
  disabled: boolean;
  size: number;
}

export interface UpdatesButton {
  action: number;
  actionVersion: number;
  label: string;
  enabled: boolean;
  focused: boolean;
}

export interface UpdatesCommand {
  surface: number;
  mount: number;
  actionVersion: number;
  action: number;
}

export interface UpdatesFrame {
  surface: number;
  mount: number;
  version: number;
  title: string;
  status: string;
  details: string;
  notesTitle: string;
  notes: string;
  buttons: (UpdatesButton)[];
  layout: UpdatesLayout;
  promptOpen: boolean;
  covered: boolean;
  panelBg: string;
  fontFamily: string;
  textColor: string;
  secondaryColor: string;
  buttonBg: string;
  focusedBg: string;
  focusedText: string;
  buttonRadius: number;
}

export interface UpdatesLayout {
  width: number;
  height: number;
  padding: number;
  paddingY: number;
  gap: number;
  radius: number;
  headingMargin: number;
  titleSize: number;
  statusSize: number;
  bodySize: number;
  headingSize: number;
  buttonSize: number;
  buttonHeight: number;
  buttonPadding: number;
  buttonGap: number;
}

export interface VodActionItem {
  id: string;
  title: string;
  selected: boolean;
  highlighted: boolean;
  action: number;
}

export interface VodBrowseCard {
  title: string;
  isSeries: boolean;
  focused: boolean;
  positionSecs?: number | null;
  durationSecs?: number | null;
  completed: boolean;
  action: number;
}

export interface VodBrowseCommand {
  surface: number;
  mount: number;
  version: number;
  action: number;
}

export interface VodBrowseFrame {
  part: string;
  surface: number;
  mount: number;
  version: number;
  text: string;
  sourceLabel: string;
  fontFamily: string;
  fontSize: number;
  color: string;
  focusedColor: string;
  focusedBg: string;
  panelBg: string;
  touchSize: number;
  radius: number;
  scale: number;
  action: number;
  sourceAction: number;
  sourceFocused: boolean;
  showClose: boolean;
  closeLabel: string;
  closeIcon: string | ImageAsset;
  closeAction: number;
  /** `rail.expanded`. It stays for the rollback bundle, which reads it. */
  navExpanded: boolean;
  navWidth: number;
  /** The pages of `rail`. They stay for the rollback bundle, which reads them. */
  tabs: (VodBrowseTab)[];
  rail: RailFrame;
  tools: (VodBrowseTool)[];
  catalog: (VodBrowseCard)[];
  catalogOffset: number;
  catalogTotal: number;
  hasMore: boolean;
  columns: number;
  previousPage: number;
  nextPage: number;
  isSeries: boolean;
  loading: boolean;
  empty: boolean;
  searchVisible: boolean;
  categoryFocused: boolean;
  retryFocused: boolean;
  emptyFocused: boolean;
  heroTitle: string;
  heroMetadata: string;
  status: string;
  emptyText: string;
  emptyLabel: string;
  retryLabel: string;
  loadMoreLabel: string;
  previousCategory: number;
  nextCategory: number;
  retryAction: number;
  emptyAction: number;
  loadMoreAction: number;
  grid: VodBrowseGrid;
}

/** Every title by its place, for a page that scrolls posters by itself. */
export interface VodBrowseGrid {
  /** Stamps the requests for other titles. They outlive a frame. */
  version: number;
  /** Titles in a row, as Up and Down count them. 0 without a grid. */
  columns: number;
  /** The place of the first of `titles`. */
  first: number;
  titles: (VodBrowseTitle)[];
  /** The place of the selected title, if any. */
  focus?: number | null;
  groups: (VodBrowseGroup)[];
}

/** A category of the screen, `Continue watching` and all titles first. */
export interface VodBrowseGroup {
  label: string;
  selected: boolean;
  action: number;
}

/** A page of `VodBrowseFrame::rail` as earlier screens read it. */
export interface VodBrowseTab {
  id: string;
  label: string;
  icon: string | ImageAsset;
  selected: boolean;
  focused: boolean;
  action: number;
}

export interface VodBrowseTitle {
  card: VodBrowseCard;
  /** The year and the rating, as far as the provider gave them. */
  note: string;
  /** Names the title for `NativeVodPoster`. 0 without a poster. */
  poster: number;
}

export interface VodBrowseTool {
  id: string;
  label: string;
  icon: string | ImageAsset;
  focused: boolean;
  action: number;
}

export interface VodCommand {
  surface: number;
  mount: number;
  action: number;
}

/** An episode of the shown season. `select` only moves the native focus; `play` does what a press on the native row does. */
export interface VodEpisodeItem {
  index: number;
  number: number;
  title: string;
  completed: boolean;
  positionSecs?: number | null;
  durationSecs?: number | null;
  selected: boolean;
  highlighted: boolean;
  select: number;
  play: number;
}

export interface VodFrame {
  surface: number;
  mount: number;
  version: number;
  visible: boolean;
  title: string;
  metadata: string;
  plot: string;
  titleSize: number;
  bodySize: number;
  gap: number;
  titlePaddingRight: number;
  buttonHeight: number;
  buttonPaddingX: number;
  buttonRadius: number;
  buttonTextSize: number;
  isSeries: boolean;
  seasonOnly: boolean;
  actions: (VodActionItem)[];
  /** The renderer owns the whole page. The fields below are empty otherwise. */
  fullScreen: boolean;
  /** The input in use expects a visible Close. `back` works either way. */
  showBack: boolean;
  back: number;
  status: string;
  /** `loading`, `error`, `notice` or empty. */
  statusKind: string;
  /** Where the arrow keys are: `actions`, `seasons` or `episodes`. */
  focusArea: string;
  /** A movie's own progress. A series reports it per episode. */
  completed: boolean;
  positionSecs?: number | null;
  durationSecs?: number | null;
  seasons: (VodSeasonItem)[];
  seasonsOffset: number;
  seasonsTotal: number;
  previousSeason: number;
  nextSeason: number;
  episodes: (VodEpisodeItem)[];
  episodesOffset: number;
  episodesTotal: number;
  previousEpisodes: number;
  nextEpisodes: number;
}

export interface VodSeasonItem {
  number: number;
  title: string;
  selected: boolean;
  highlighted: boolean;
  action: number;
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
  status: string;
  warning: string;
  percent: number;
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
  renderCustomGroups?: (value: CustomGroupsFrame) => JSX.Element;
  guide?: JSX.Element;
  renderGuideLineup?: (value: GuideSurface) => JSX.Element;
  renderGuideHeader?: (value: GuideSurface) => JSX.Element;
  renderGuideRuler?: (value: GuideSurface) => JSX.Element;
  renderGuideEmpty?: (value: GuideSurface) => JSX.Element;
  channels?: JSX.Element;
  rail?: JSX.Element;
  peerRail?: JSX.Element;
  peerRail2?: JSX.Element;
  peerRail3?: JSX.Element;
  supportsSportsSchedule?: boolean | null;
  supportsSportsDialogs?: boolean | null;
  renderSports?: (value: SportsFrame) => JSX.Element;
  renderSportsPreview?: (value: SportsFrame) => JSX.Element;
  renderSportsRail?: (value: SportsFrame) => JSX.Element;
  renderGuideInspect?: (value: GuideInspectFrame) => JSX.Element;
  renderMissingFavoritesBanner?: (value: MissingFavoritesBannerFrame) => JSX.Element;
  renderExitConfirmation?: (value: PassiveToastFrame) => JSX.Element;
  renderPlayerStatus?: (value: PlayerStatusFrame) => JSX.Element;
  renderChannelPreview?: (value: ChannelPreviewFrame) => JSX.Element;
  renderPlayerInfo?: (value: PlayerInfoFrame) => JSX.Element;
  renderTransport?: (value: TransportFrame) => JSX.Element;
  renderChannelRow?: (value: ChannelRowFrame) => JSX.Element;
  renderSetupSteps?: (value: WizardFrame) => JSX.Element;
  renderMediaInfo?: (value: MediaInfoFrame) => JSX.Element;
  renderPlayerChrome?: (value: PlayerChromeFrame) => JSX.Element;
  renderGroupBrowser?: (value: GroupBrowserKey) => JSX.Element;
  renderGroupRow?: (value: GroupRowFrame) => JSX.Element;
  surfaceColors?: SurfaceColors | null;
  /** Colors for the native rows of a page that opens for the layout. */
  popupColors?: SurfaceColors | null;
  renderDisplayRow?: (value: DisplayRow) => JSX.Element;
  renderSearchInput?: (value: SearchInputKey) => JSX.Element;
  renderSearchRow?: (value: SearchRowFrame) => JSX.Element;
  renderPlayerBanner?: (value: PlayerBannerFrame) => JSX.Element;
  renderPipControls?: (value: PipControlsFrame) => JSX.Element;
  /** The renderer handles passive badge frames while the hover controls are closed. */
  supportsPipSoundBadge?: boolean | null;
  guideSources?: JSX.Element;
  guideSourcesModal?: JSX.Element;
  peerGuideSources?: JSX.Element;
  peerGuideSourcesModal?: JSX.Element;
  peerGuideSources2?: JSX.Element;
  peerGuideSourcesModal2?: JSX.Element;
  peerGuideSources3?: JSX.Element;
  peerGuideSourcesModal3?: JSX.Element;
  multiviewMenu?: JSX.Element;
  renderMultiviewControls?: (value: MultiviewControlsFrame) => JSX.Element;
  customSurfaces?: string | null;
  supportsRecordingSections?: boolean | null;
  renderRecordings?: (value: RecordingsFrame) => JSX.Element;
  renderGuideAssignTitle?: (value: PickerChromeFrame) => JSX.Element;
  renderGuideAssignActions?: (value: PickerChromeFrame) => JSX.Element;
  renderChannelPickerTitle?: (value: PickerChromeFrame) => JSX.Element;
  renderChannelPickerActions?: (value: PickerChromeFrame) => JSX.Element;
  playBar?: JSX.Element;
  peerPlayBar?: JSX.Element;
  peerPlayBar2?: JSX.Element;
  peerPlayBar3?: JSX.Element;
  renderPlayBarHeader?: (value: PlayBarHeaderFrame) => JSX.Element;
  renderSettings?: (value: SettingsSurface) => JSX.Element;
  /** The primary Settings shows a UI update control that follows `updatesFocused` and `updatesRequest`. Older bundles have none. */
  supportsUiUpdates?: boolean | null;
  /** The layout in use, when this bundle offers a choice in General → Layout and follows `layoutRequest`: `builtin`, `cinema` or `uhf`. */
  layout?: string | null;
  /** What last happened to a choice: empty, or `busy`, `unavailable`, `failed`, `paused` or `unsaved`, then `:` and the layout. */
  layoutNotice?: string | null;
  /** Mobile entries bind Settings and surface-indexed slots only on the primary surface. */
  primarySettingsOnly?: boolean | null;
  renderBackup?: (value: BackupFrame) => JSX.Element;
  deviceSync?: JSX.Element;
  favoritesHeader?: JSX.Element;
  favoritesMenu?: JSX.Element;
  peerFavoritesHeader?: JSX.Element;
  peerFavoritesMenu?: JSX.Element;
  peerFavoritesHeader2?: JSX.Element;
  peerFavoritesMenu2?: JSX.Element;
  peerFavoritesHeader3?: JSX.Element;
  peerFavoritesMenu3?: JSX.Element;
  renderSearchTitle?: (value: SearchHeaderFrame) => JSX.Element;
  renderSearchControls?: (value: SearchHeaderFrame) => JSX.Element;
  renderSearchHint?: (value: SearchHeaderFrame) => JSX.Element;
  renderSearchHistory?: (value: SearchHeaderFrame) => JSX.Element;
  renderSearchResults?: (value: SearchHeaderFrame) => JSX.Element;
  chooserItems?: JSX.Element;
  leaveItems?: JSX.Element;
  peerChooserItems?: JSX.Element;
  peerLeaveItems?: JSX.Element;
  peerChooserItems2?: JSX.Element;
  peerLeaveItems2?: JSX.Element;
  peerChooserItems3?: JSX.Element;
  peerLeaveItems3?: JSX.Element;
  updates?: JSX.Element;
  peerUpdates?: JSX.Element;
  peerUpdates2?: JSX.Element;
  peerUpdates3?: JSX.Element;
  renderVodDetail?: (value: VodFrame) => JSX.Element;
  renderVodBrowse?: (value: VodBrowseFrame) => JSX.Element;
  renderGuideRepair?: (value: GuideRepairFrame) => JSX.Element;
  renderPlaylists?: (value: PlaylistsFrame) => JSX.Element;
  renderPlaylistsModal?: (value: PlaylistsFrame) => JSX.Element;
  renderRemoteEditor?: (value: RemoteEditorFrame) => JSX.Element;
  renderWizard?: (value: WizardFrame) => JSX.Element;
  quitDialog?: JSX.Element;
  recoveryDialog?: JSX.Element;
  renderStartupRecovery?: (value: RecoveryFrame) => JSX.Element;
  organizationHeader?: JSX.Element;
  organizationControls?: JSX.Element;
  organizationModal?: JSX.Element;
  peerOrganizationHeader?: JSX.Element;
  peerOrganizationControls?: JSX.Element;
  peerOrganizationModal?: JSX.Element;
  peerOrganizationHeader2?: JSX.Element;
  peerOrganizationControls2?: JSX.Element;
  peerOrganizationModal2?: JSX.Element;
  peerOrganizationHeader3?: JSX.Element;
  peerOrganizationControls3?: JSX.Element;
  peerOrganizationModal3?: JSX.Element;
  renderMenu?: (value: MenuFrame) => JSX.Element;
  renderPlaylistMenu?: (value: MenuFrame) => JSX.Element;
  renderDescription?: (value: DescriptionFrame) => JSX.Element;
  castPairing?: JSX.Element;
  parental?: JSX.Element;
  playerPanel?: JSX.Element;
  peerPlayerPanel?: JSX.Element;
  peerPlayerPanel2?: JSX.Element;
  peerPlayerPanel3?: JSX.Element;
  gameCheck?: JSX.Element;
  toast?: JSX.Element;
  peerToast?: JSX.Element;
  peerToast2?: JSX.Element;
  peerToast3?: JSX.Element;
  rateMatchWarning?: JSX.Element;
  pictureModeTrial?: JSX.Element;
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

export interface NativeGuideLogoProps extends ComponentHostProps {
  surface: number;
  mount: number;
  version: number;
  index: number;
}

export declare const NativeGuideLogo: ((props: NativeGuideLogoProps) => JSX.Element);

export interface NativeParentalBodyProps extends ComponentHostProps {
}

export declare const NativeParentalBody: ((props: NativeParentalBodyProps) => JSX.Element);

export interface NativePlayBarVolumeProps extends ComponentHostProps {
  surface: number;
  mount: number;
}

export declare const NativePlayBarVolume: ((props: NativePlayBarVolumeProps) => JSX.Element);

export interface NativeUpdatesScrollProps extends ComponentHostProps {
  surface: number;
  mount: number;
  notes?: JSX.Element;
}

export declare const NativeUpdatesScroll: ((props: NativeUpdatesScrollProps) => JSX.Element);

export interface NativeVodPosterProps extends ComponentHostProps {
  surface: number;
  mount: number;
  /** The title's place in the list, and the name its frame gave its poster. */
  place: number;
  poster: number;
}

/** A title's poster. The page never learns its address. */
export declare const NativeVodPoster: ((props: NativeVodPosterProps) => JSX.Element);

export interface NativeWizardFieldsProps extends ComponentHostProps {
  surface: number;
  mount: number;
}

export declare const NativeWizardFields: ((props: NativeWizardFieldsProps) => JSX.Element);

export interface BackupPilotModule {
  send(command: BackupCommand): void;
}

export declare const BackupPilot: BackupPilotModule;

export interface CastPairingPilotModule {
  frame(): Promise<Accessor<CastPairingFrame>>;
  cancel(mount: number, revision: number): void;
  submit(mount: number, revision: number): void;
}

export declare const CastPairingPilot: CastPairingPilotModule;

export interface CatalogPilotModule {
  frame(surface: number): Promise<Accessor<CatalogFrame>>;
  send(command: CatalogCommand): void;
}

export declare const CatalogPilot: CatalogPilotModule;

export interface ChooserPilotModule {
  frame(surface: number, leave: boolean): Promise<Accessor<ChooserFrame>>;
  select(command: ChooserCommand): void;
}

export declare const ChooserPilot: ChooserPilotModule;

export interface CustomGroupsPilotModule {
  send(command: CustomGroupsCommand): void;
}

export declare const CustomGroupsPilot: CustomGroupsPilotModule;

export interface DeviceSyncPilotModule {
  frame(surface: number): Promise<Accessor<DeviceSyncFrame>>;
  send(command: DeviceSyncCommand): void;
}

export declare const DeviceSyncPilot: DeviceSyncPilotModule;

export interface DialogPilotModule {
  quitFrame(): Promise<Accessor<DialogFrame>>;
  recoveryFrame(): Promise<Accessor<DialogFrame>>;
  sendQuit(command: DialogCommand): void;
  sendRecovery(command: DialogCommand): void;
}

export declare const DialogPilot: DialogPilotModule;

export interface FavoritesPilotModule {
  frame(surface: number): Promise<Accessor<FavoritesFrame>>;
  send(command: FavoritesCommand): void;
}

export declare const FavoritesPilot: FavoritesPilotModule;

export interface GameCheckPilotModule {
  frame(): Promise<Accessor<GameCheckFrame>>;
  send(command: GameCheckCommand): void;
}

export declare const GameCheckPilot: GameCheckPilotModule;

export interface GroupBrowserPilotModule {
  frame(surface: number): Promise<Accessor<GroupBrowserFrame>>;
  send(command: GroupCommand): void;
}

export declare const GroupBrowserPilot: GroupBrowserPilotModule;

export interface GuideHeaderPilotModule {
  frame(surface: number): Promise<Accessor<GuideHeaderFrame>>;
  send(command: GuideHeaderCommand): void;
}

export declare const GuideHeaderPilot: GuideHeaderPilotModule;

export interface GuideInspectPilotModule {
  send(command: GuideInspectCommand): void;
}

export declare const GuideInspectPilot: GuideInspectPilotModule;

export interface GuideRepairPilotModule {
  send(command: GuideRepairCommand): void;
}

export declare const GuideRepairPilot: GuideRepairPilotModule;

export interface GuideSourcesPilotModule {
  frame(surface: number): Promise<Accessor<GuideSourcesFrame>>;
  send(command: GuideSourcesCommand): void;
}

export declare const GuideSourcesPilot: GuideSourcesPilotModule;

export interface MediaCatalogPilotModule {
  frame(surface: number): Promise<Accessor<MediaCatalogFrame>>;
  send(command: MediaCatalogCommand): void;
}

export declare const MediaCatalogPilot: MediaCatalogPilotModule;

export interface MenuPilotModule {
  sendMenu(command: MenuCommand): void;
  sendPlaylistMenu(command: MenuCommand): void;
  recordDescription(command: DescriptionCommand): void;
}

export declare const MenuPilot: MenuPilotModule;

export interface MissingFavoritesPilotModule {
  send(command: MissingFavoritesCommand): void;
}

export declare const MissingFavoritesPilot: MissingFavoritesPilotModule;

export interface MultiviewPilotModule {
  frame(): Promise<Accessor<MultiviewMenuFrame>>;
  send(command: MultiviewCommand): Promise<boolean>;
  sendControl(command: MultiviewCommand): Promise<boolean>;
}

export declare const MultiviewPilot: MultiviewPilotModule;

export interface NotificationsPilotModule {
  toast(surface: number): Promise<Accessor<NotificationFrame>>;
  warning(): Promise<Accessor<NotificationFrame>>;
  trial(): Promise<Accessor<PictureModeFrame>>;
  activateToast(surface: number, mount: number, revision: number): void;
  revertPictureMode(mount: number, revision: number): void;
  keepPictureMode(mount: number, revision: number): void;
}

export declare const NotificationsPilot: NotificationsPilotModule;

export interface OrganizationPilotModule {
  frame(surface: number): Promise<Accessor<OrganizationFrame>>;
  send(command: OrganizationCommand): void;
  submit(command: OrganizationCommand): void;
}

export declare const OrganizationPilot: OrganizationPilotModule;

export interface ParentalPilotModule {
  frame(): Promise<Accessor<ParentalChromeFrame>>;
  cancel(mount: number, revision: number): void;
}

export declare const ParentalPilot: ParentalPilotModule;

export interface PickerChromeModule {
  guideSend(command: PickerChromeCommand): void;
  channelSend(command: PickerChromeCommand): void;
}

export declare const PickerChrome: PickerChromeModule;

export interface PipControlsPilotModule {
  send(command: PipControlCommand): void;
}

export declare const PipControlsPilot: PipControlsPilotModule;

export interface PlayBarPilotModule {
  frame(surface: number): Promise<Accessor<PlayBarFrame>>;
  volumeLevel(surface: number): Promise<Accessor<number>>;
  setVolume(surface: number, mount: number, version: number, level: number): Promise<boolean>;
  send(selection: PlayBarSelection): Promise<boolean>;
}

export declare const PlayBarPilot: PlayBarPilotModule;

export interface PlayerPanelsPilotModule {
  frame(surface: number): Promise<Accessor<PlayerPanelFrame>>;
  send(command: PlayerPanelCommand): Promise<boolean>;
  sendStatus(command: PlayerStatusCommand): Promise<boolean>;
}

export declare const PlayerPanelsPilot: PlayerPanelsPilotModule;

export interface PlaylistsPilotModule {
  send(command: PlaylistsCommand): void;
}

export declare const PlaylistsPilot: PlaylistsPilotModule;

export interface RailPilotModule {
  frame(surface: number): Promise<Accessor<RailFrame>>;
  openDestination(command: RailCommand): void;
  closeDestination(command: RailCommand): void;
  navigate(command: RailCommand): void;
  press(command: RailCommand): void;
}

export declare const RailPilot: RailPilotModule;

export interface RecordingsPilotModule {
  send(command: RecordingsCommand): void;
}

export declare const RecordingsPilot: RecordingsPilotModule;

export interface RecoveryPilotModule {
  send(command: RecoveryCommand): void;
}

export declare const RecoveryPilot: RecoveryPilotModule;

export interface RemoteEditorPilotModule {
  send(command: RemoteEditorCommand): void;
}

export declare const RemoteEditorPilot: RemoteEditorPilotModule;

export interface SearchPilotModule {
  inputFrame(surface: number): Promise<Accessor<SearchInputFrame>>;
  edit(command: SearchEdit): Promise<number>;
  send(command: SearchCommand): void;
}

export declare const SearchPilot: SearchPilotModule;

export interface SettingsBridgeModule {
  frame(surface: number): Promise<Accessor<Frame>>;
  /** Whether this device offers a choice of layouts: `null` until its form is known, and `false` on a TV, which has the built-in layout only. */
  layoutsOffered(): Promise<Accessor<boolean | null>>;
  send(command: Command): void;
  submit(command: Command): void;
}

export declare const SettingsBridge: SettingsBridgeModule;

export interface SportsPilotModule {
  send(command: SportsCommand): void;
}

export declare const SportsPilot: SportsPilotModule;

export interface UpdatesPilotModule {
  frame(surface: number): Promise<Accessor<UpdatesFrame>>;
  send(command: UpdatesCommand): void;
}

export declare const UpdatesPilot: UpdatesPilotModule;

export interface VodBrowsePilotModule {
  send(command: VodBrowseCommand): void;
}

export declare const VodBrowsePilot: VodBrowsePilotModule;

export interface VodPilotModule {
  send(command: VodCommand): void;
}

export declare const VodPilot: VodPilotModule;

export interface WizardPilotModule {
  send(command: WizardCommand): void;
}

export declare const WizardPilot: WizardPilotModule;

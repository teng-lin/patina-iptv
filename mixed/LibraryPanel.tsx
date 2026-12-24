/**
 * Reusable two-column library-panel TSX layout for ordinary Settings subviews
 * (Backup, Playlists, Guide Sources, Custom Groups, Device Sync, Wizard).
 *
 * Contract:
 * - Rust owns state, file pickers, OS dialogs, credentials, and raw paths.
 * - TSX receives only localized display strings, focus/disabled flags, and
 *   projection-scoped numeric action IDs.
 * - Reusing this layout for another subview requires only a feature-local
 *   model projecting into `LibraryPanelRow[]` + `LibraryPanelAction[]`.
 */
import { presentation } from "./Presentation";

import { revealAfterLayout } from "./SettingsPageView";

type PanelScrollState = {
  mount: number;
  y: number;
  scrollSeq: number;
};

const panelScrollStates = new Map<string, PanelScrollState>();

function panelScrollStateFor(key: string, mount: number): PanelScrollState {
  let state = panelScrollStates.get(key);
  if (!state || state.mount !== mount) {
    state = { mount, y: 0, scrollSeq: 0 };
    panelScrollStates.set(key, state);
  }
  return state;
}

export interface LibraryPanelRow {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string;
  readonly value: string;
  readonly note: string;
  readonly focused: boolean;
  readonly disabled: boolean;
  readonly action: number;
}

export interface LibraryPanelAction {
  readonly id: string;
  readonly title: string;
  readonly primary: boolean;
  readonly focused: boolean;
  readonly disabled: boolean;
  readonly action: number;
}

export interface LibraryPanelProps {
  readonly testID: string;
  readonly scrollKey?: string;
  readonly scrollMount?: number;
  readonly scrollSeq?: number;
  readonly scrollDir?: number;
  readonly revealFocus?: boolean;
  readonly kicker: string;
  readonly title: string;
  readonly subtitle: string;
  readonly warning?: string;
  readonly warningTestID?: string;
  readonly rows: readonly LibraryPanelRow[];
  readonly actions: readonly LibraryPanelAction[];
  readonly panelBg?: string;
  readonly altBg?: string;
  readonly accentLight?: string;
  readonly textFactor?: number;
  readonly onAction: (action: number) => void;
}

export function LibraryPanel(props: LibraryPanelProps) {
  const scale = props.textFactor && props.textFactor > 0 ? props.textFactor : 1;
  const revealFocus = props.revealFocus ?? true;
  const scrollState = panelScrollStateFor(
    props.scrollKey ?? props.testID,
    props.scrollMount ?? 0,
  );
  if (props.scrollSeq && props.scrollSeq !== scrollState.scrollSeq) {
    scrollState.scrollSeq = props.scrollSeq;
    scrollState.y = Math.max(0, scrollState.y + (props.scrollDir ?? 0) * 96 * scale);
  }

  const { onAction } = props;
  function control({ id, title, focused, disabled, action }: LibraryPanelRow | LibraryPanelAction) {
    const reveal = revealAfterLayout(revealFocus && focused ? "nearest" : undefined);
    return {
      id, title, focused, disabled,
      ref: reveal.ref,
      onLayout: reveal.onLayout,
      onPress: action > 0 && !disabled ? () => onAction(action) : undefined,
    };
  }

  return presentation().DefaultLibrary({
    testID: props.testID,
    kicker: props.kicker,
    title: props.title,
    subtitle: props.subtitle,
    warning: props.warning,
    warningTestID: props.warningTestID,
    panelBg: props.panelBg,
    altBg: props.altBg,
    accentLight: props.accentLight,
    textFactor: scale,
    scrollRef: (node) => {
      if (node && (scrollState.y > 0 || scrollState.scrollSeq > 0)) {
        node.scrollTo({ y: scrollState.y, animated: false });
      }
    },
    onScroll: (y) => { scrollState.y = y; },
    rows: props.rows.map(row => ({
      ...control(row),
      subtitle: row.subtitle,
      value: row.value,
      note: row.note,
    })),
    actions: props.actions.map(act => ({ ...control(act), primary: act.primary })),
  });
}

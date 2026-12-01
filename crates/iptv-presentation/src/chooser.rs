//! Portable chooser state and the values associated with each rendered row.
use crate::i18n::Language;
use crate::play_bar::Control;
use crate::player_options::Chooser;
use crate::tracks::{entries_in, link_label_in, links};
use iptv_core::tracks::Kind as Track;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Cast,
    AirPlay,
    CastEnded,
    More,
    Volume,
    Sleep,
    Track(Track),
    AudioDelay,
    /// The recently watched channels.
    History,
    /// No or Yes before leaving the app.
    Leave,
    /// Keep or Remove before removing the favorites missing from their
    /// playlists' latest updates (the removal's value names them).
    RemoveMissing,
}

/// The open chooser.
#[derive(Clone, Debug, PartialEq)]
pub struct Open<W> {
    pub kind: Kind,
    pub labels: Vec<String>,
    /// What each entry sets, for tracks (a track id, `auto`, `off`) and
    /// history (a channel key).
    pub values: Vec<String>,
    /// Snapshot behind both the translated labels and their opaque pick values.
    pub tracks: Option<iptv_core::tracks::Tracks>,
    pub receivers: Vec<iptv_core::cast::Receiver>,
    // Preserve action identity for a press and keep the originating desktop window.
    pub more: Option<More<W>>,
    pub list: Chooser,
}

#[derive(Clone, Debug, PartialEq)]
pub struct More<W> {
    pub controls: Vec<Control>,
    pub window: Option<W>,
}

impl<W> Open<W> {
    pub fn for_tracks(kind: Track, tracks: iptv_core::tracks::Tracks, language: &Language) -> Self {
        let labels = track_labels(&tracks, kind, language);
        let values = track_values(&tracks, kind, labels.len());
        Self {
            kind: Kind::Track(kind),
            list: Chooser::new(labels.len(), tracks.selected_entry(kind)),
            labels,
            values,
            tracks: Some(tracks),
            receivers: Vec::new(),
            more: None,
        }
    }

    /// Follows the player's `tracks` while the chooser is open (#486): its
    /// rows, their values and the marked choice come from them, as when it
    /// opened, so a stream whose tracks arrive late updates in place. The
    /// focus stays on the same row by identity (the track, Off or
    /// Automatic, or a link's chooser), else goes to the choice in effect.
    /// Other choosers are left as they are.
    pub fn retrack(&mut self, tracks: iptv_core::tracks::Tracks, language: &Language) {
        let Kind::Track(kind) = self.kind else {
            return;
        };
        let focused = self
            .tracks
            .as_ref()
            .and_then(|before| track_rows(before, kind).into_iter().nth(self.list.focus));
        let rows = track_rows(&tracks, kind);
        let mut list = Chooser::new(rows.len(), tracks.selected_entry(kind));
        if let Some(at) = focused.and_then(|row| rows.iter().position(|r| *r == row)) {
            list.focus = at;
        }
        self.labels = track_labels(&tracks, kind, language);
        self.values = track_values(&tracks, kind, rows.len());
        self.list = list;
        self.tracks = Some(tracks);
    }

    /// The kind whose chooser row `index` opens, if it is a link row
    /// ([`links`]) rather than a track.
    pub fn track_link(&self, index: usize) -> Option<Track> {
        let (Kind::Track(kind), Some(tracks)) = (self.kind, self.tracks.as_ref()) else {
            return None;
        };
        let own = entries_in(tracks, kind, &crate::i18n::LANGUAGES[0]).len();
        links(tracks, kind).get(index.checked_sub(own)?).copied()
    }

    pub fn track_labels_in(&self, language: &Language) -> Vec<String> {
        match (self.kind, self.tracks.as_ref()) {
            (Kind::Track(kind), Some(tracks)) => track_labels(tracks, kind, language),
            _ => Vec::new(),
        }
    }
}

/// What each of a track chooser's `len` rows sets. A link row sets
/// nothing: [`Open::track_link`] says what it opens.
fn track_values(tracks: &iptv_core::tracks::Tracks, kind: Track, len: usize) -> Vec<String> {
    (0..len)
        .map(|i| tracks.pick(kind, i).unwrap_or_default())
        .collect()
}

/// A track chooser row's identity, which keeps the focus on it while the
/// tracks change: the value it sets, or the chooser a link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TrackRow {
    Sets(String),
    Opens(Track),
}

fn track_rows(tracks: &iptv_core::tracks::Tracks, kind: Track) -> Vec<TrackRow> {
    let own = entries_in(tracks, kind, &crate::i18n::LANGUAGES[0]).len();
    (0..own)
        .map(|i| TrackRow::Sets(tracks.pick(kind, i).unwrap_or_default()))
        .chain(links(tracks, kind).into_iter().map(TrackRow::Opens))
        .collect()
}

/// A track chooser's rows: its own entries, then its links.
fn track_labels(
    tracks: &iptv_core::tracks::Tracks,
    kind: Track,
    language: &Language,
) -> Vec<String> {
    let mut labels = entries_in(tracks, kind, language);
    labels.extend(
        links(tracks, kind)
            .into_iter()
            .map(|other| link_label_in(tracks, other, language)),
    );
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::tracks::{AudioTrack, TextTrack, Tracks};

    fn two_audio() -> Vec<AudioTrack> {
        ["a1", "a2"]
            .map(|id| AudioTrack {
                id: id.into(),
                ..AudioTrack::default()
            })
            .to_vec()
    }

    #[test]
    fn subtitles_without_tracks_open_with_a_note_and_a_link_to_audio() {
        let english = &crate::i18n::LANGUAGES[0];
        let tracks = Tracks {
            audio: two_audio(),
            selected_audio: Some("a2".into()),
            ..Tracks::default()
        };
        let open: Open<()> = Open::for_tracks(Track::Text, tracks, english);
        assert_eq!(open.labels, ["No subtitles available", "Audio"]);
        assert_eq!(open.track_labels_in(english), open.labels);
        assert_eq!(open.list.len, 2);
        assert_eq!(open.list.selected, 0);
        assert_eq!(open.values, ["off", ""], "a link sets no track");
        assert_eq!(open.track_link(0), None);
        assert_eq!(open.track_link(1), Some(Track::Audio));
        assert_eq!(open.track_link(2), None);
    }

    fn text(id: &str, language: &str) -> TextTrack {
        TextTrack {
            id: id.into(),
            language: language.into(),
            ..TextTrack::default()
        }
    }

    #[test]
    fn late_tracks_replace_the_placeholder_and_keep_the_focus_on_its_row() {
        let english = &crate::i18n::LANGUAGES[0];
        let mut open: Open<()> = Open::for_tracks(Track::Text, Tracks::default(), english);
        assert_eq!(open.labels, ["No subtitles available"]);
        let late = Tracks {
            audio: two_audio(),
            text: vec![text("t1", "eng")],
            ..Tracks::default()
        };
        open.retrack(late.clone(), english);
        assert_eq!(open.labels, ["Off", "English", "Audio"]);
        assert_eq!(open.values, ["off", "t1", ""]);
        assert_eq!(open.track_labels_in(english), open.labels);
        assert_eq!(
            (open.list.len, open.list.focus, open.list.selected),
            (3, 0, 0)
        );
        assert_eq!(open.track_link(2), Some(Track::Audio));
        assert_eq!(open.tracks.as_ref(), Some(&late));
    }

    #[test]
    fn retracking_keeps_the_focused_track_or_link_by_identity() {
        let english = &crate::i18n::LANGUAGES[0];
        let tracks = Tracks {
            audio: two_audio(),
            text: vec![text("t1", "eng"), text("t2", "ger")],
            ..Tracks::default()
        };
        let mut open: Open<()> = Open::for_tracks(Track::Text, tracks.clone(), english);
        // On German; a reordered report moves it, the focus with it.
        open.list.move_focus(2);
        let reordered = Tracks {
            text: vec![text("t2", "ger"), text("t0", "fra"), text("t1", "eng")],
            ..tracks.clone()
        };
        open.retrack(reordered, english);
        assert_eq!(open.values[open.list.focus], "t2");
        // On the Audio link; a new subtitle track moves it down a row.
        open.list.move_focus(10);
        assert_eq!(open.track_link(open.list.focus), Some(Track::Audio));
        let more = Tracks {
            text: vec![
                text("t2", "ger"),
                text("t0", "fra"),
                text("t1", "eng"),
                text("t3", "ita"),
            ],
            ..tracks.clone()
        };
        open.retrack(more, english);
        assert_eq!(open.track_link(open.list.focus), Some(Track::Audio));
        // The focused row gone: the focus goes to the choice in effect.
        let gone = Tracks {
            audio: Vec::new(),
            text: vec![text("t3", "ita")],
            selected_text: Some("t3".into()),
            ..Tracks::default()
        };
        open.retrack(gone, english);
        assert_eq!(
            (open.list.len, open.list.focus, open.list.selected),
            (2, 1, 1)
        );
        // Another chooser is left as it was.
        let mut picture: Open<()> = Open {
            kind: Kind::Picture,
            ..open.clone()
        };
        let before = picture.clone();
        picture.retrack(tracks, english);
        assert_eq!(picture, before);
    }

    #[test]
    fn subtitle_tracks_come_before_the_links_and_other_choosers_have_none() {
        let english = &crate::i18n::LANGUAGES[0];
        let tracks = Tracks {
            audio: two_audio(),
            text: vec![TextTrack {
                id: "t1".into(),
                language: "eng".into(),
                ..TextTrack::default()
            }],
            ..Tracks::default()
        };
        let open: Open<()> = Open::for_tracks(Track::Text, tracks.clone(), english);
        assert_eq!(open.labels, ["Off", "English", "Audio"]);
        assert_eq!(open.values, ["off", "t1", ""]);
        assert_eq!(open.track_link(1), None);
        assert_eq!(open.track_link(2), Some(Track::Audio));
        let audio: Open<()> = Open::for_tracks(Track::Audio, tracks, english);
        assert_eq!(audio.labels.len(), 2);
        assert!((0..3).all(|i| audio.track_link(i).is_none()));
    }
}

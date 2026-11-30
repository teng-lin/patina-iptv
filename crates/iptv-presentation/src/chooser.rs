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
        // A link row sets nothing: [`Open::track_link`] says what it opens.
        let values = (0..labels.len())
            .map(|i| tracks.pick(kind, i).unwrap_or_default())
            .collect();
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

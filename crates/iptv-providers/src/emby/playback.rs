//! Emby media negotiation and session reporting.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Client, TOKEN_HEADER, decode, invalid_response};
use crate::{HttpRequest, HttpResponse, ProviderError, Secret};
use iptv_core::playback::PlaySource;

/// Emby expresses playback times in 100-nanosecond ticks.
pub const TICKS_PER_MS: u64 = 10_000;

/// The playback engine's advertised support for containers and codecs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceProfile {
    Mpv,
    Android,
    Browser,
}

impl DeviceProfile {
    fn json(self) -> Value {
        let direct = match self {
            Self::Mpv => json!([{
                "Type": "Video", "Container": "mp4,m4v,mkv,webm,mov,avi,mpegts,ts",
                "VideoCodec": "h264,hevc,av1,vp8,vp9,mpeg2video,mpeg4",
                "AudioCodec": "aac,mp3,ac3,eac3,dts,flac,opus,vorbis,truehd,alac,pcm_s16le"
            }]),
            Self::Android => json!([{
                "Type": "Video", "Container": "mp4,m4v,mkv", "VideoCodec": "h264",
                "AudioCodec": "aac,mp3,opus,vorbis"
            }]),
            Self::Browser => json!([{
                "Type": "Video", "Container": "mp4,m4v", "VideoCodec": "h264", "AudioCodec": "aac"
            }]),
        };
        json!({
            "Name": "Patina IPTV",
            "MaxStreamingBitrate": 40_000_000,
            "MaxStaticBitrate": 200_000_000,
            "DirectPlayProfiles": direct,
            "TranscodingProfiles": [{
                "Type": "Video", "Context": "Streaming", "Protocol": "hls", "Container": "ts",
                "VideoCodec": "h264", "AudioCodec": "aac", "MaxAudioChannels": "2",
                "ManifestSubtitles": "vtt"
            }],
            "SubtitleProfiles": [
                {"Format": "srt", "Method": "Embed"},
                {"Format": "ass", "Method": "Embed"},
                {"Format": "pgs", "Method": "Embed"},
                {"Format": "vtt", "Method": "Hls"}
            ]
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MediaSource {
    id: String,
    container: Option<String>,
    #[serde(default)]
    supports_direct_play: bool,
    transcoding_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlaybackInfo {
    play_session_id: Option<String>,
    #[serde(default)]
    media_sources: Vec<MediaSource>,
}

/// Whether to negotiate a direct stream or recover with a server encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamPreference {
    #[default]
    PreferDirect,
    Transcode,
}

impl StreamPreference {
    /// A decoder refused the file: retry once if this was an Emby direct stream.
    pub fn after_format_error(source: &PlaySource) -> Option<Self> {
        source.header(TOKEN_HEADER)?;
        let url = url::Url::parse(&source.url).ok()?;
        url.query_pairs()
            .any(|(key, value)| key == "Static" && value == "true")
            .then_some(Self::Transcode)
    }
}

/// A playable stream and the session identity required for check-ins.
#[derive(Clone, Debug)]
pub struct Playback {
    pub source: PlaySource,
    pub check_in: CheckIn,
}

/// Identifies the exact stream being reported to Emby.
#[derive(Clone, Debug)]
pub struct CheckIn {
    item_id: String,
    media_source_id: String,
    play_session_id: String,
    method: &'static str,
}

/// Playback transition reported to the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEvent {
    Started,
    Progress,
    Stopped,
}

impl Client {
    /// Ask Emby to choose a stream the current player can open.
    pub fn playback_info(
        &self,
        account: (&str, &Secret),
        id: &str,
        profile: DeviceProfile,
        start_ms: u64,
        preference: StreamPreference,
    ) -> HttpRequest {
        let (user, token) = account;
        self.post(
            self.endpoint(&["Items", id, "PlaybackInfo"], &[("UserId", user)]),
            Some(token),
            json!({
                "UserId": user, "StartTimeTicks": ticks(start_ms), "IsPlayback": true,
                "EnableDirectPlay": preference == StreamPreference::PreferDirect, "EnableDirectStream": false, "EnableTranscoding": true,
                "AutoOpenLiveStream": false, "DeviceProfile": profile.json()
            }),
        )
    }

    /// Resolve a negotiated direct HTTP file or a same-origin HLS transcode.
    pub fn playback(
        &self,
        response: &HttpResponse,
        token: &Secret,
        id: &str,
        start_ms: u64,
        preference: StreamPreference,
    ) -> Result<Playback, ProviderError> {
        let info: PlaybackInfo = decode(response)?;
        let play_session_id = info
            .play_session_id
            .filter(|id| !id.is_empty())
            .ok_or_else(invalid_response)?;
        let direct_url = |media: &MediaSource| {
            let path = media
                .container
                .as_ref()
                .filter(|ext| !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
                .map_or_else(|| "stream".into(), |ext| format!("stream.{ext}"));
            self.endpoint(
                &["Videos", id, &path],
                &[
                    ("Static", "true"),
                    ("MediaSourceId", &media.id),
                    ("PlaySessionId", &play_session_id),
                    ("DeviceId", &self.device_id),
                ],
            )
        };
        let direct = info
            .media_sources
            .iter()
            .filter(|media| !media.id.is_empty())
            .find(|media| {
                preference == StreamPreference::PreferDirect && media.supports_direct_play
            })
            .map(|media| (media, direct_url(media)));
        let (media, mut url, method, start_ms) = if let Some((media, url)) = direct {
            (media, url, "DirectPlay", 0)
        } else {
            let (media, url) = info
                .media_sources
                .iter()
                .filter(|media| !media.id.is_empty())
                .find_map(|media| {
                    let url = self.media_url(media.transcoding_url.as_deref()?)?;
                    url.path()
                        .to_ascii_lowercase()
                        .ends_with(".m3u8")
                        .then_some((media, url))
                })
                .ok_or_else(invalid_response)?;
            (media, url, "Transcode", start_ms)
        };
        if method == "Transcode" {
            let start_ticks = ticks(start_ms).to_string();
            for (name, value) in [
                ("PlaySessionId", play_session_id.as_str()),
                ("DeviceId", self.device_id.as_str()),
                ("MediaSourceId", media.id.as_str()),
                ("StartTimeTicks", start_ticks.as_str()),
            ] {
                if !url
                    .query_pairs()
                    .any(|(key, _)| key.eq_ignore_ascii_case(name))
                {
                    url.query_pairs_mut().append_pair(name, value);
                }
            }
        }
        let mut source = PlaySource::new(url.as_str());
        source.public_only = false;
        source.timeline_offset_ms = start_ms;
        source.set_header(TOKEN_HEADER, token.expose());
        Ok(Playback {
            source,
            check_in: CheckIn {
                item_id: id.into(),
                media_source_id: media.id.clone(),
                play_session_id,
                method,
            },
        })
    }

    fn media_url(&self, path: &str) -> Option<url::Url> {
        let base = self.base.path();
        // Servers commonly return /emby/Videos/... even behind a proxy prefix.
        let relative = if path.starts_with(base) {
            path
        } else {
            path.strip_prefix("/emby/")
                .unwrap_or_else(|| path.trim_start_matches('/'))
        };
        let mut url = self.base.join(relative).ok()?;
        if url.origin() != self.base.origin()
            || !url.path().starts_with(base)
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        // The relay forwards the origin-bound header. Keep credentials out of URLs.
        let query: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| {
                !["api_key", "apikey", "token", "access_token", "X-Emby-Token"]
                    .iter()
                    .any(|name| key.eq_ignore_ascii_case(name))
            })
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.set_query(None);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        url.set_fragment(None);
        Some(url)
    }

    /// Release any server-side encoding after the HLS stream stops.
    pub fn stop_encoding(&self, token: &Secret, session: &CheckIn) -> Option<HttpRequest> {
        if session.method != "Transcode" {
            return None;
        }
        let mut request = self.request(
            self.endpoint(
                &["Videos", "ActiveEncodings"],
                &[
                    ("DeviceId", &self.device_id),
                    ("PlaySessionId", &session.play_session_id),
                ],
            ),
            Some(token),
        );
        request.method = crate::Method::Delete;
        Some(request)
    }

    /// Explicit completion also covers titles shorter than the server's automatic threshold.
    pub fn mark_played(&self, user: &str, token: &Secret, session: &CheckIn) -> HttpRequest {
        self.post(
            self.endpoint(&["Users", user, "PlayedItems", &session.item_id], &[]),
            Some(token),
            json!({}),
        )
    }

    /// Build an ordered start, progress or stop notification for a played item.
    pub fn check_in(
        &self,
        token: &Secret,
        session: &CheckIn,
        event: PlaybackEvent,
        position_ms: u64,
    ) -> HttpRequest {
        let endpoint = match event {
            PlaybackEvent::Started => self.endpoint(&["Sessions", "Playing"], &[]),
            PlaybackEvent::Progress => self.endpoint(&["Sessions", "Playing", "Progress"], &[]),
            PlaybackEvent::Stopped => self.endpoint(&["Sessions", "Playing", "Stopped"], &[]),
        };
        self.post(
            endpoint,
            Some(token),
            json!({
                "ItemId": session.item_id, "MediaSourceId": session.media_source_id,
                "PlaySessionId": session.play_session_id, "PlayMethod": session.method,
                "PositionTicks": ticks(position_ms), "CanSeek": true, "EventName": "timeupdate"
            }),
        )
    }
}

fn ticks(ms: u64) -> u64 {
    ms.saturating_mul(TICKS_PER_MS).min(i64::MAX as u64)
}

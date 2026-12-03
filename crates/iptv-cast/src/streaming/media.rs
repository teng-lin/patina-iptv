use std::time::Duration;

use adts_reader::AdtsHeader;
use h264_reader::nal::{Nal, RefNal, sps::SeqParameterSet};
use symphonia_codec_aac::AacDecoder;
use symphonia_core::{
    codecs::audio::{
        AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_AAC,
    },
    packet::PacketRef,
    units::{Duration as AudioDuration, Timestamp},
};

use super::transport_stream::{Track, TransportStream, Unit};

const TS_CLOCK: u64 = 90_000;
const PTS_MASK: u64 = (1 << 33) - 1;
const MAX_PICTURE_GAP: Duration = Duration::from_secs(4);

pub(super) struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rate: u32,
    pub channels: u8,
}

pub(super) struct Frame {
    pub pts: Duration,
    pub data: FrameData,
}

pub(super) enum FrameData {
    Audio(Vec<i16>),
    Video { data: Vec<u8>, keyframe: bool },
}

pub(super) struct Media {
    input: TransportStream,
    audio: Option<Audio>,
    video: Option<(u32, u32, u32)>,
    parameter_sets: Vec<u8>,
    origin: Option<(u64, Duration)>,
    last_video: Option<Duration>,
    waiting_for_keyframe: bool,
}

impl Media {
    pub fn new() -> Self {
        Self {
            input: TransportStream::new(),
            audio: None,
            video: None,
            parameter_sets: Vec::new(),
            origin: None,
            last_video: None,
            waiting_for_keyframe: false,
        }
    }

    pub fn format(&self) -> Option<Format> {
        let (width, height, fps) = self.video?;
        let audio = self.audio.as_ref()?;
        Some(Format {
            width,
            height,
            fps,
            rate: audio.rate,
            channels: audio.channels,
        })
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>, ()> {
        let mut frames = Vec::new();
        for unit in self.input.push(bytes)? {
            match unit.track {
                Track::Audio => self.audio(unit, &mut frames)?,
                Track::Video => self.video(unit, &mut frames)?,
            }
        }
        Ok(frames)
    }

    fn audio(&mut self, unit: Unit, frames: &mut Vec<Frame>) -> Result<(), ()> {
        let mut remaining = unit.payload.as_slice();
        let start = self
            .time_at(unit.pts)
            .filter(|_| !self.waiting_for_keyframe);
        let mut samples = 0;
        while !remaining.is_empty() {
            let header = AdtsHeader::from_bytes(remaining).map_err(|_| ())?;
            let payload = header.payload().map_err(|_| ())?;
            let length = usize::from(header.frame_length());
            let config = audio_config(remaining[2], remaining[3]);
            if header.number_of_raw_data_blocks_in_frame() != 1 {
                return Err(());
            }
            let audio = match &mut self.audio {
                Some(audio) if audio.config == config => audio,
                Some(_) => return Err(()),
                None => self.audio.insert(Audio::new(config)?),
            };
            if let Some(pts) = start {
                let pts = pts + Duration::from_micros(samples * 1_000_000 / u64::from(audio.rate));
                let packet =
                    PacketRef::new(0, Timestamp::new(0), AudioDuration::new(1024), payload);
                let decoded = audio.decoder.decode_ref(&packet).map_err(|_| ())?;
                let mut pcm = Vec::new();
                decoded.copy_to_vec_interleaved(&mut pcm);
                frames.push(Frame {
                    pts,
                    data: FrameData::Audio(pcm),
                });
            }
            samples += 1024;
            remaining = &remaining[length..];
        }
        Ok(())
    }

    fn video(&mut self, unit: Unit, frames: &mut Vec<Frame>) -> Result<(), ()> {
        self.waiting_for_keyframe |= unit.discontinuity;
        let mut keyframe = false;
        let mut has_pps = false;
        let mut has_picture = false;
        let mut dims = None;
        let mut parameter_sets = Vec::new();
        let mut units = nal_units(&unit.payload).peekable();
        while let Some(start) = units.next() {
            let end = units
                .peek()
                .copied()
                .map_or(unit.payload.len(), |next| next - 3);
            let nal = &unit.payload[start..end];
            match nal.first().map(|byte| byte & 0x1f) {
                Some(1) => has_picture = true,
                Some(5) => {
                    has_picture = true;
                    keyframe = true;
                }
                Some(7) => {
                    let sps = SeqParameterSet::from_bits(RefNal::new(nal, &[], true).rbsp_bits())
                        .map_err(|_| ())?;
                    if sps.pic_height_in_map_units_minus1 >= 256 {
                        return Err(());
                    }
                    let (width, height) = sps.pixel_dimensions().map_err(|_| ())?;
                    if width == 0 || height == 0 || width > 4096 || height > 2160 {
                        return Err(());
                    }
                    let fps = sps.fps().unwrap_or(30.0).round().clamp(1.0, 60.0) as u32;
                    let format = (width, height, fps);
                    if self.video.is_some_and(|previous| previous != format) {
                        return Err(());
                    }
                    dims = Some(format);
                    parameter_sets.extend_from_slice(&[0, 0, 0, 1]);
                    parameter_sets.extend_from_slice(nal);
                }
                Some(8) => {
                    has_pps = true;
                    parameter_sets.extend_from_slice(&[0, 0, 0, 1]);
                    parameter_sets.extend_from_slice(nal);
                }
                _ => {}
            }
        }
        drop(units);
        if !has_picture {
            return Ok(());
        }
        let mut data = unit.payload;
        if keyframe {
            if dims.is_some() || has_pps || self.video.is_none() {
                self.video = Some(dims.filter(|_| has_pps).ok_or(())?);
                self.parameter_sets = parameter_sets;
            } else {
                // The sender can start after the configured IDR if audio
                // announced its format later.
                let mut configured = self.parameter_sets.clone();
                configured.append(&mut data);
                data = configured;
            }
        } else if self.video.is_none() {
            return Ok(());
        }
        let Some(pts) = self.video_time(unit.pts, keyframe) else {
            return Ok(());
        };
        frames.push(Frame {
            pts,
            data: FrameData::Video { data, keyframe },
        });
        Ok(())
    }

    fn time_at(&self, timestamp: u64) -> Option<Duration> {
        let (origin, position) = self.origin?;
        elapsed(origin, timestamp).map(|relative| position + relative)
    }

    fn video_time(&mut self, timestamp: u64, keyframe: bool) -> Option<Duration> {
        let position = self.time_at(timestamp).filter(|&pts| {
            self.last_video
                .is_none_or(|last| pts > last && pts - last <= MAX_PICTURE_GAP)
        });
        if (self.waiting_for_keyframe || position.is_none()) && !keyframe {
            self.waiting_for_keyframe = true;
            return None;
        }
        let pts = position.unwrap_or_else(|| {
            let step = self.video.map_or(1, |(_, _, fps)| u64::from(fps.max(1)));
            let next = self.last_video.map_or(Duration::ZERO, |pts| {
                pts + Duration::from_micros(1_000_000 / step)
            });
            self.origin = Some((timestamp, next));
            next
        });
        self.waiting_for_keyframe = false;
        self.last_video = Some(pts);
        Some(pts)
    }
}

fn audio_config(profile_and_rate: u8, channels: u8) -> [u8; 2] {
    let object_type = (profile_and_rate >> 6) + 1;
    let rate_index = (profile_and_rate >> 2) & 0x0f;
    let channel_config = ((profile_and_rate & 1) << 2) | (channels >> 6);
    [
        (object_type << 3) | (rate_index >> 1),
        ((rate_index & 1) << 7) | (channel_config << 3),
    ]
}

fn nal_units(data: &[u8]) -> impl Iterator<Item = usize> + '_ {
    data.windows(3).enumerate().filter_map(|(index, start)| {
        (start == [0, 0, 1] && index + 3 < data.len()).then_some(index + 3)
    })
}

fn elapsed(origin: u64, pts: u64) -> Option<Duration> {
    let ticks = pts.wrapping_sub(origin) & PTS_MASK;
    (ticks <= PTS_MASK / 2).then(|| Duration::from_micros(ticks * 1_000_000 / TS_CLOCK))
}

struct Audio {
    config: [u8; 2],
    rate: u32,
    channels: u8,
    decoder: AacDecoder,
}

impl Audio {
    fn new(config: [u8; 2]) -> Result<Self, ()> {
        let mut params = AudioCodecParameters::new();
        params
            .for_codec(CODEC_ID_AAC)
            .with_extra_data(config.to_vec().into_boxed_slice());
        let decoder =
            AacDecoder::try_new(&params, &AudioDecoderOptions::default()).map_err(|_| ())?;
        let params = decoder.codec_params();
        let rate = params
            .sample_rate
            .filter(|rate| matches!(rate, 44_100 | 48_000))
            .ok_or(())?;
        let count = params.channels.as_ref().ok_or(())?.count();
        let channels = u8::try_from(count).map_err(|_| ())?;
        Ok(Self {
            config,
            rate,
            channels,
            decoder,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One generated silent AAC-LC frame with a 48 kHz mono ADTS header.
    const SILENT_ADTS: [u8; 11] = [
        0xff, 0xf1, 0x4c, 0x40, 0x01, 0x7f, 0xfc, 0x01, 0x18, 0x20, 0x07,
    ];

    #[test]
    fn audio_config_keeps_all_three_adts_channel_bits() {
        // AAC-LC, 48 kHz, channel configuration 6 (5.1).
        assert_eq!(audio_config(0x4d, 0x80), [0x11, 0xb0]);
    }

    #[test]
    fn aac_frames_in_one_packet_keep_their_sample_spacing() {
        let mut media = Media::new();
        media.origin = Some((0, Duration::ZERO));
        let mut frames = Vec::new();
        media
            .audio(
                Unit {
                    track: Track::Audio,
                    pts: TS_CLOCK,
                    payload: SILENT_ADTS.repeat(2),
                    discontinuity: false,
                },
                &mut frames,
            )
            .unwrap();

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].pts, Duration::from_secs(1));
        assert_eq!(frames[1].pts - frames[0].pts, Duration::from_micros(21_333));
        assert!(frames.iter().all(|frame| {
            matches!(&frame.data, FrameData::Audio(samples) if samples.len() == 1024)
        }));
    }

    #[test]
    fn audio_rejects_truncated_frames_or_format_changes() {
        let mut media = Media::new();
        let mut frames = Vec::new();
        let audio = |payload: &[u8]| Unit {
            track: Track::Audio,
            pts: 0,
            payload: payload.to_vec(),
            discontinuity: false,
        };
        assert!(media.audio(audio(&SILENT_ADTS[..6]), &mut frames).is_err());
        assert!(media.audio(audio(&SILENT_ADTS[..8]), &mut frames).is_err());
        assert!(media.audio(audio(&SILENT_ADTS), &mut frames).is_ok());
        let mut changed = SILENT_ADTS;
        changed[2] = 0x50; // 44.1 kHz.
        assert!(media.audio(audio(&changed), &mut frames).is_err());
        let mut multiple_blocks = SILENT_ADTS;
        multiple_blocks[6] |= 1;
        assert!(media.audio(audio(&multiple_blocks), &mut frames).is_err());
        assert!(frames.is_empty());
    }

    #[test]
    fn video_waits_for_a_keyframe_and_rejects_missing_parameter_sets() {
        let mut media = Media::new();
        let mut frames = Vec::new();
        let video = |payload: &[u8]| Unit {
            track: Track::Video,
            pts: 0,
            payload: payload.to_vec(),
            discontinuity: false,
        };
        assert!(media.video(video(&[0, 0, 1, 9, 0xf0]), &mut frames).is_ok());
        assert!(
            media
                .video(video(&[0, 0, 1, 0x41, 0x80]), &mut frames)
                .is_ok()
        );
        assert!(frames.is_empty());
        assert!(
            media
                .video(video(&[0, 0, 1, 0x65, 0x80]), &mut frames)
                .is_err()
        );
        assert!(media.video(video(&[0, 0, 1, 0x67]), &mut frames).is_err());
    }

    #[test]
    fn video_rejects_out_of_bounds_sizes_and_midstream_size_changes() {
        // SPS NAL units generated from solid-color H.264 test images.
        const SMALL: &[u8] = &[
            103, 66, 192, 10, 218, 16, 155, 1, 16, 0, 0, 3, 0, 16, 0, 0, 3, 3, 32, 241, 34, 106,
        ];
        const TALL: &[u8] = &[
            103, 66, 192, 42, 218, 16, 2, 3, 176, 17, 0, 0, 3, 0, 1, 0, 0, 3, 0, 50, 15, 24, 50,
            160,
        ];
        const WIDE: &[u8] = &[
            103, 66, 192, 42, 218, 0, 64, 123, 1, 16, 0, 0, 3, 0, 16, 0, 0, 3, 3, 32, 241, 131, 42,
        ];
        let video = |sps: &[u8]| Unit {
            track: Track::Video,
            pts: 0,
            payload: [
                &[0, 0, 1],
                sps,
                &[0, 0, 1, 104, 206, 15, 200, 0, 0, 1, 0x65, 0x80],
            ]
            .concat(),
            discontinuity: false,
        };
        let mut media = Media::new();
        let mut frames = Vec::new();
        assert!(media.video(video(TALL), &mut frames).is_err());
        assert!(media.video(video(WIDE), &mut frames).is_err());
        media.video(video(SMALL), &mut frames).unwrap();
        assert_eq!(media.video, Some((64, 64, 25)));
        assert!(media.format().is_none());
        media
            .audio(
                Unit {
                    track: Track::Audio,
                    pts: 0,
                    payload: SILENT_ADTS.to_vec(),
                    discontinuity: false,
                },
                &mut Vec::new(),
            )
            .unwrap();
        assert!(media.format().is_some());
        media
            .video(
                Unit {
                    track: Track::Video,
                    pts: 3600,
                    payload: vec![0, 0, 1, 0x65, 0x80],
                    discontinuity: false,
                },
                &mut frames,
            )
            .unwrap();
        assert_eq!(frames.len(), 2);
        assert!(
            matches!(&frames[1].data, FrameData::Video { data, keyframe: true }
            if data.starts_with(&[0, 0, 0, 1, 103]) && data.ends_with(&[0, 0, 1, 0x65, 0x80]))
        );
        let non_keyframe = Unit {
            track: Track::Video,
            pts: 7200,
            payload: vec![0, 0, 1, 0x41, 0x80],
            discontinuity: true,
        };
        assert!(media.video(non_keyframe, &mut frames).is_ok());
        let mut resized = SMALL.to_vec();
        resized[5] = 24;
        assert!(media.video(video(&resized), &mut frames).is_err());
        assert_eq!(frames.len(), 2);
    }

    #[test]
    fn presentation_clock_distinguishes_rollover_from_older_frames() {
        assert_eq!(elapsed(PTS_MASK - 89, 0), Some(Duration::from_millis(1)));
        assert_eq!(elapsed(5, 4), None);
    }

    #[test]
    fn timestamp_reset_resumes_at_the_next_keyframe_with_monotonic_time() {
        let mut media = Media::new();
        media.video = Some((1280, 720, 25));
        assert_eq!(media.video_time(TS_CLOCK, true), Some(Duration::ZERO));
        assert_eq!(
            media.video_time(TS_CLOCK + 3600, false),
            Some(Duration::from_millis(40))
        );
        assert_eq!(media.video_time(0, false), None);
        assert_eq!(
            media.video_time(3600, true),
            Some(Duration::from_millis(80))
        );
        assert_eq!(
            media.video_time(7200, false),
            Some(Duration::from_millis(120))
        );
    }

    #[test]
    fn a_continuous_timeline_keeps_its_spacing_after_packet_loss() {
        let mut media = Media::new();
        media.video = Some((1280, 720, 25));
        assert_eq!(media.video_time(0, true), Some(Duration::ZERO));
        media.waiting_for_keyframe = true;
        assert_eq!(media.video_time(TS_CLOCK, false), None);
        assert_eq!(
            media.video_time(2 * TS_CLOCK, true),
            Some(Duration::from_secs(2))
        );
    }
}

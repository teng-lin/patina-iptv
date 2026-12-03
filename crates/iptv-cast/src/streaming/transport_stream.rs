use mpeg2ts_reader::{
    StreamType,
    demultiplex::{self, DemuxContext, FilterRequest},
    packet::{Packet, Pid},
    pes::{self, ElementaryStreamConsumer, PesContents, PtsDts},
    psi::pat::PAT_PID,
};

const TS_PACKET_SIZE: usize = 188;
const MAX_PES_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) enum Track {
    Video,
    Audio,
}

pub(super) struct Unit {
    pub track: Track,
    pub pts: u64,
    pub payload: Vec<u8>,
    pub discontinuity: bool,
}

pub(super) struct TransportStream {
    demux: demultiplex::Demultiplex<Context>,
    context: Context,
}

impl TransportStream {
    pub fn new() -> Self {
        let mut context = Context::default();
        let demux = demultiplex::Demultiplex::new(&mut context);
        Self { context, demux }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Unit>, ()> {
        if !bytes.len().is_multiple_of(TS_PACKET_SIZE) {
            return Err(());
        }
        self.demux.push(&mut self.context, bytes);
        if self.context.unsupported {
            return Err(());
        }
        Ok(std::mem::take(&mut self.context.units))
    }
}

#[derive(Default)]
struct Context {
    changes: demultiplex::FilterChangeset<Filter>,
    program: Option<u16>,
    video: Option<Pid>,
    audio: Option<Pid>,
    units: Vec<Unit>,
    unsupported: bool,
}

enum Filter {
    Pat(demultiplex::PatPacketFilter<Context>),
    Pmt(demultiplex::PmtPacketFilter<Context>),
    Pes(pes::PesPacketFilter<Context, Consumer>),
    Ignore,
}

impl demultiplex::PacketFilter for Filter {
    type Ctx = Context;

    fn consume(&mut self, context: &mut Context, packet: &Packet<'_>) {
        match self {
            Self::Pat(filter) => filter.consume(context, packet),
            Self::Pmt(filter) => filter.consume(context, packet),
            Self::Pes(filter) => filter.consume(context, packet),
            Self::Ignore => {}
        }
    }
}

impl DemuxContext for Context {
    type F = Filter;

    fn filter_changeset(&mut self) -> &mut demultiplex::FilterChangeset<Self::F> {
        &mut self.changes
    }

    fn construct(&mut self, request: FilterRequest<'_, '_>) -> Filter {
        match request {
            FilterRequest::ByPid(PAT_PID) => Filter::Pat(demultiplex::PatPacketFilter::default()),
            FilterRequest::Pmt {
                pid,
                program_number,
            } if *self.program.get_or_insert(program_number) == program_number => {
                Filter::Pmt(demultiplex::PmtPacketFilter::new(pid, program_number))
            }
            FilterRequest::ByStream {
                stream_type,
                stream_info,
                pmt,
                ..
            } => {
                let first = |kind| {
                    pmt.streams()
                        .find(|stream| stream.stream_type() == kind)
                        .map(|stream| stream.elementary_pid())
                };
                let (Some(video), Some(audio)) = (first(StreamType::H264), first(StreamType::ADTS))
                else {
                    self.unsupported = true;
                    return Filter::Ignore;
                };
                let elementary_pid = stream_info.elementary_pid();
                let (track, previous) = match stream_type {
                    StreamType::H264 if elementary_pid == video => (Track::Video, &mut self.video),
                    StreamType::ADTS if elementary_pid == audio => (Track::Audio, &mut self.audio),
                    _ => return Filter::Ignore,
                };
                let discontinuity = previous.replace(elementary_pid).is_some();
                Filter::Pes(pes::PesPacketFilter::new(Consumer {
                    track,
                    unit: None,
                    discontinuity,
                }))
            }
            _ => Filter::Ignore,
        }
    }
}

struct Consumer {
    track: Track,
    unit: Option<Unit>,
    discontinuity: bool,
}

impl ElementaryStreamConsumer<Context> for Consumer {
    fn start_stream(&mut self, _context: &mut Context) {}

    fn begin_packet(&mut self, context: &mut Context, header: pes::PesHeader<'_>) {
        let PesContents::Parsed(Some(parsed)) = header.contents() else {
            return;
        };
        let pts = match parsed.pts_dts() {
            Ok(PtsDts::PtsOnly(Ok(pts))) => pts,
            Ok(PtsDts::Both {
                pts: Ok(pts),
                dts: Ok(dts),
            }) if pts.value() == dts.value() => pts,
            // Cast Streaming requires pictures in presentation order.
            Ok(PtsDts::Both { .. }) if matches!(self.track, Track::Video) => {
                context.unsupported = true;
                return;
            }
            _ => return,
        };
        self.unit = Some(Unit {
            track: self.track,
            pts: pts.value(),
            payload: parsed.payload().to_vec(),
            discontinuity: std::mem::take(&mut self.discontinuity),
        });
    }

    fn continue_packet(&mut self, context: &mut Context, payload: &[u8]) {
        if let Some(unit) = &mut self.unit {
            if unit.payload.len() + payload.len() > MAX_PES_BYTES {
                self.unit = None;
                context.unsupported = true;
            } else {
                unit.payload.extend_from_slice(payload);
            }
        }
    }

    fn end_packet(&mut self, context: &mut Context) {
        if let Some(unit) = self.unit.take() {
            context.units.push(unit);
        }
    }

    fn continuity_error(&mut self, _context: &mut Context) {
        self.unit = None;
        self.discontinuity = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsupported_program_is_rejected_from_its_tables() {
        // PAT and PMT packets from a generated H.264 and MP2 stream.
        let tables = include_bytes!("tests/mp2-tables.ts");
        assert!(TransportStream::new().push(tables).is_err());
    }

    #[test]
    fn video_with_reordered_timestamps_is_rejected() {
        let mut context = Context::default();
        let mut video = Consumer {
            track: Track::Video,
            unit: None,
            discontinuity: false,
        };
        // A video PES with PTS 1 and DTS 0.
        let mut bytes = [
            0, 0, 1, 0xe0, 0, 14, 0x80, 0xc0, 10, 0x31, 0, 1, 0, 3, 0x11, 0, 1, 0, 1, 42,
        ];
        video.begin_packet(&mut context, pes::PesHeader::from_bytes(&bytes).unwrap());
        assert!(context.unsupported);
        assert!(video.unit.is_none());

        context.unsupported = false;
        bytes[13] = 1;
        video.begin_packet(&mut context, pes::PesHeader::from_bytes(&bytes).unwrap());
        assert!(!context.unsupported);
        video.end_packet(&mut context);
        assert_eq!(context.units[0].pts, 0);
    }

    #[test]
    fn a_pes_stops_accumulating_after_reaching_the_size_limit() {
        let mut context = Context::default();
        let mut video = Consumer {
            track: Track::Video,
            unit: Some(Unit {
                track: Track::Video,
                pts: 0,
                payload: vec![0; MAX_PES_BYTES - 1],
                discontinuity: false,
            }),
            discontinuity: false,
        };
        video.continue_packet(&mut context, &[1]);
        assert!(!context.unsupported);
        assert_eq!(video.unit.as_ref().unwrap().payload.len(), MAX_PES_BYTES);
        video.continue_packet(&mut context, &[2]);
        assert!(context.unsupported);
        assert!(video.unit.is_none());
    }

    #[test]
    fn a_pes_without_a_presentation_timestamp_never_emits_a_frame() {
        let mut context = Context::default();
        let mut audio = Consumer {
            track: Track::Audio,
            unit: None,
            discontinuity: false,
        };
        let audio_without_timestamp = [0, 0, 1, 0xc0, 0, 4, 0x80, 0, 0, 42];
        let padding = [0, 0, 1, 0xbe, 0, 4, 0xff, 0xff, 0xff, 0xff];
        for bytes in [audio_without_timestamp, padding] {
            audio.begin_packet(&mut context, pes::PesHeader::from_bytes(&bytes).unwrap());
            audio.end_packet(&mut context);
            assert!(context.units.is_empty());
        }
        assert!(!context.unsupported);
    }

    #[test]
    fn continuity_gap_discards_the_partial_pes_and_marks_the_next_unit() {
        let mut context = Context::default();
        let mut video = Consumer {
            track: Track::Video,
            unit: Some(Unit {
                track: Track::Video,
                pts: 0,
                payload: vec![0],
                discontinuity: false,
            }),
            discontinuity: false,
        };
        video.continuity_error(&mut context);
        video.end_packet(&mut context);
        assert!(context.units.is_empty());
        assert!(!context.unsupported);
        let bytes = [0, 0, 1, 0xe0, 0, 9, 0x80, 0x80, 5, 0x21, 0, 1, 0, 1, 42];
        video.begin_packet(&mut context, pes::PesHeader::from_bytes(&bytes).unwrap());
        video.end_packet(&mut context);
        assert!(context.units[0].discontinuity);
    }
}

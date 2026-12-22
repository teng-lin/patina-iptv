//! Non-sensitive AirPlay PIN prompt chrome for the lab.
//!
//! Security-sensitive PIN input, pairing state, receiver identities, and OS
//! firewall/forget dialogs stay native in Rust.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::screens::cast_pairing::{PinChrome, PinChromeModel, PinControl};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct CastPairingFrame {
    pub mount: u32,
    pub revision: u32,
    pub open: bool,
    pub title: String,
    pub body: String,
    pub cancel_label: String,
    pub submit_label: String,
    pub scale: f32,
    pub title_text_size: f32,
    pub body_text_size: f32,
    pub button_text_size: f32,
}

impl Panel for PinChromeModel {
    type Projection = Option<PinChrome>;
    type Frame = CastPairingFrame;

    fn visible(self) -> bool {
        PinChromeModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        PinChromeModel::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        CastPairingFrame {
            mount: stamp.mount,
            revision: stamp.version,
            open: true,
            title: p.title.to_owned(),
            body: p.body.to_owned(),
            cancel_label: p.cancel_label.to_owned(),
            submit_label: p.submit_label.to_owned(),
            scale: p.scale,
            title_text_size: p.title_text_size,
            body_text_size: p.body_text_size,
            button_text_size: p.button_text_size,
        }
    }
}

pub(crate) fn bind(model: PinChromeModel, touch: TouchHook) {
    Sessions::bind(0, model, Some(touch));
}

fn send(mount: u32, revision: u32, control: PinControl) -> bool {
    Sessions::<PinChromeModel>::send(
        Stamp {
            surface: 0,
            mount,
            version: revision,
        },
        |p| {
            let p = p.as_ref()?;
            if p.covered {
                return None;
            }
            let expected_ticket = p.ticket;
            Some(move |model: PinChromeModel| model.dispatch(control, expected_ticket))
        },
    )
}

#[module]
pub struct CastPairingPilot;
#[module]
impl CastPairingPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<CastPairingFrame> {
        Sessions::<PinChromeModel>::frame(0)
    }

    pub fn cancel(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        let _ = send(mount, revision, PinControl::Cancel);
    }

    pub fn submit(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        let _ = send(mount, revision, PinControl::Submit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::scale::Scale;
    use crate::stores::cast::{CastChannelPlan, CastPort, CastStore, FirewallKind, PairingAction};
    use crate::stores::fakes::cast::{FakeCastPort, RecordingUi, hooks, sample_receiver};
    use crate::stores::ports::{BoxFuture, TaskPort};
    use iptv_core::cast::{Command, Controls, Error, NetworkProtocol, Receiver, Target};
    use iptv_core::live::ChannelTarget;
    use iptv_core::playback::PlaySource;
    use iptv_guide::playback::{PlaybackContext, Resolution, ResolutionAuthority};
    use iptv_presentation::cast::Prompt;
    use iptv_runtime::cast::{
        Destination, ExternalPlaybackAuthorization, PairingPrompt, Prepared, Source, SourceFormat,
    };
    use iptv_runtime::model::{ResolveFailure, StreamPurpose};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    #[derive(Clone, Default)]
    struct LocalTasks {
        queue: Rc<RefCell<Vec<BoxFuture<()>>>>,
    }

    impl LocalTasks {
        fn pump(&self) {
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            for _ in 0..16 {
                let mut tasks = std::mem::take(&mut *self.queue.borrow_mut());
                if tasks.is_empty() {
                    break;
                }
                let mut pending = Vec::new();
                for mut task in tasks.drain(..) {
                    if task.as_mut().poll(&mut cx).is_pending() {
                        pending.push(task);
                    }
                }
                self.queue.borrow_mut().extend(pending);
            }
        }
    }

    impl TaskPort for LocalTasks {
        fn spawn(&self, task: BoxFuture<()>) {
            self.queue.borrow_mut().push(task);
        }
    }

    struct PairingTestPort {
        inner: FakeCastPort,
        submitted_pins: Rc<RefCell<Vec<String>>>,
    }

    impl CastPort for PairingTestPort {
        fn cast_available(&self) -> bool {
            self.inner.cast_available()
        }
        fn network_cast_available(&self) -> bool {
            self.inner.network_cast_available()
        }
        fn native_cast_available(&self) -> bool {
            self.inner.native_cast_available()
        }
        fn native_cast_view(&self) -> Option<u64> {
            self.inner.native_cast_view()
        }
        fn cast_target(&self) -> Option<(Target, String)> {
            self.inner.cast_target()
        }
        fn cast_channel_target(&self) -> Option<ChannelTarget> {
            self.inner.cast_channel_target()
        }
        fn cast_controls(&self) -> Option<Controls> {
            self.inner.cast_controls()
        }
        fn active_cast_ticket(&self) -> Option<u64> {
            self.inner.active_cast_ticket()
        }
        fn cast_intent(&self) -> u64 {
            self.inner.cast_intent()
        }
        fn next_cast_intent(&self) -> u64 {
            self.inner.next_cast_intent()
        }
        fn cast_intent_current(&self, ticket: u64) -> bool {
            self.inner.cast_intent_current(ticket)
        }
        fn cancel_stream_resolution(&self, p: StreamPurpose) {
            self.inner.cancel_stream_resolution(p);
        }
        fn cancel_pending_native_cast(&self) {
            self.inner.cancel_pending_native_cast();
        }
        fn cancel_pending_cast(&self) -> u64 {
            self.inner.cancel_pending_cast()
        }
        fn airplay_firewall_notice(&self) -> bool {
            false
        }
        fn airplay_firewall_acknowledged(&self) -> bool {
            true
        }
        fn acknowledge_airplay_firewall(&self) {}
        fn airplay_casting_enabled(&self) -> bool {
            true
        }
        fn is_linux(&self) -> bool {
            true
        }
        fn is_linux_or_windows(&self) -> bool {
            true
        }
        fn is_tv(&self) -> bool {
            false
        }
        fn local_ipv4_subnet(&self) -> Option<String> {
            Some("192.0.2.0/24".into())
        }
        fn detect_linux_firewall(&self) -> FirewallKind {
            FirewallKind::Ufw
        }
        fn airplay_ports(&self) -> (u16, u16) {
            (49152, 49153)
        }
        fn copy_clipboard(&self, text: String) {
            self.inner.copy_clipboard(text);
        }
        fn plan_channel(&self, channel: usize) -> Option<CastChannelPlan> {
            self.inner.plan_channel(channel)
        }
        fn resolve_channel(&self, target: &ChannelTarget) -> Option<usize> {
            self.inner.resolve_channel(target)
        }
        fn cast_receivers_progressively(
            &self,
            p: Box<dyn FnMut(Vec<Receiver>)>,
        ) -> BoxFuture<Result<Vec<Receiver>, Error>> {
            self.inner.cast_receivers_progressively(p)
        }
        fn authorize_cast_playback(
            &self,
            a: ResolutionAuthority,
        ) -> BoxFuture<Option<ExternalPlaybackAuthorization>> {
            self.inner.authorize_cast_playback(a)
        }
        fn resolve_stream(
            &self,
            p: StreamPurpose,
            r: Resolution,
            c: Option<Rc<PlaybackContext>>,
        ) -> BoxFuture<Result<PlaySource, ResolveFailure>> {
            self.inner.resolve_stream(p, r, c)
        }
        fn apply_user_agent(&self, h: &mut Vec<(String, String)>) {
            self.inner.apply_user_agent(h);
        }
        fn viewing_cast_format(
            &self,
            source: &PlaySource,
            authority: &ResolutionAuthority,
        ) -> SourceFormat {
            self.inner.viewing_cast_format(source, authority)
        }
        fn prepare_cast(
            &self,
            _ticket: u64,
            _receiver: Receiver,
            _source: Source,
            _authority: ResolutionAuthority,
            _grant: ExternalPlaybackAuthorization,
            pairing: PairingPrompt,
        ) -> BoxFuture<Result<Box<dyn Prepared>, Error>> {
            let pins = Rc::clone(&self.submitted_pins);
            Box::pin(async move {
                if let Ok(pin) = pairing.request().await {
                    pins.borrow_mut().push(pin.to_string());
                }
                Err(Error::Cancelled)
            })
        }
        fn prepare_native_cast(
            &self,
            s: PlaySource,
        ) -> BoxFuture<Result<Box<dyn Prepared>, Error>> {
            self.inner.prepare_native_cast(s)
        }
        fn replace_native_cast(&self) -> BoxFuture<Result<(), Error>> {
            self.inner.replace_native_cast()
        }
        fn replace_network_cast(&self) -> BoxFuture<iptv_runtime::cast::CastObservation<()>> {
            self.inner.replace_network_cast()
        }
        fn cast_command(&self, c: Command) -> BoxFuture<iptv_runtime::cast::CastObservation<()>> {
            self.inner.cast_command(c)
        }
        fn reserve_cast_viewing(&self, s: iptv_library::SourceId) -> Option<Box<dyn Send>> {
            self.inner.reserve_cast_viewing(s)
        }
        fn load_cast(
            &self,
            t: u64,
            p: Box<dyn Prepared>,
            g: ExternalPlaybackAuthorization,
        ) -> BoxFuture<Result<Box<dyn Prepared>, Error>> {
            self.inner.load_cast(t, p, g)
        }
        fn retire_viewing_inputs(&self, s: usize) -> BoxFuture<()> {
            self.inner.retire_viewing_inputs(s)
        }
        fn admit_cast(
            &self,
            t: u64,
            p: Box<dyn Prepared>,
            d: Destination,
            c: Box<dyn Send>,
            g: ExternalPlaybackAuthorization,
        ) -> BoxFuture<Result<bool, Error>> {
            self.inner.admit_cast(t, p, d, c, g)
        }
        fn flush_native_cast(&self) -> BoxFuture<()> {
            self.inner.flush_native_cast()
        }
        fn poll_cast(&self, t: u64) -> BoxFuture<iptv_runtime::cast::CastObservation> {
            self.inner.poll_cast(t)
        }
        fn forget_cast_pairing(&self, r: Receiver) -> BoxFuture<Result<(), Error>> {
            self.inner.forget_cast_pairing(r)
        }
        fn cast_last_peer_ip(&self) -> Option<String> {
            self.inner.cast_last_peer_ip()
        }
        fn parental_end_transfer(&self, t: &iptv_core::parental::Target) {
            self.inner.parental_end_transfer(t);
        }
    }

    #[test]
    fn cast_pairing_pilot_fences_stale_stamps_and_never_projects_sensitive_input() {
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };

        run_seeded_async(SeedOptions::default(), |env| {
            Box::pin(async move {
                let schedule = env.runtime.schedule();
                let authority = iptv_runtime::Runtime::playback_authority(&*schedule, 0)
                    .expect("seeded authority");
                let grant = env
                    .runtime
                    .authorize_cast_playback(authority.clone())
                    .await
                    .expect("authorization check")
                    .expect("seeded grant");
                let (epg, local) =
                    iptv_guide::combined::epg_channel(&*schedule, 0).expect("seeded epg channel");
                let key = schedule.channel_key(0).expect("channel key");
                let tasks = LocalTasks::default();
                let submitted_pins = Rc::new(RefCell::new(Vec::<String>::new()));
                let make_plan = || CastChannelPlan {
                    key: key.clone(),
                    resolution: epg.resolve(
                        local,
                        None,
                        iptv_runtime::time::playback_clock(1_800_000_000, None),
                    ),
                    context: None,
                    authority: authority.clone(),
                };
                let inner = FakeCastPort::default();
                let inner_state = Rc::clone(&inner.state);
                *inner_state.plan_channel.borrow_mut() = Some(make_plan());
                *inner.state.authorize_grant.borrow_mut() = Some(grant);
                *inner.state.resolve_source.borrow_mut() =
                    Some(PlaySource::new("https://example.test/one.ts"));
                let receiver = Receiver {
                    id: "airplay-192.0.2.55".to_owned(),
                    name: "Living Room AirPlay".to_owned(),
                    protocol: NetworkProtocol::AirPlay,
                };
                inner
                    .state
                    .discovered_receivers
                    .borrow_mut()
                    .push(receiver.clone());
                let ui = RecordingUi::default();
                let port = PairingTestPort {
                    inner,
                    submitted_pins: Rc::clone(&submitted_pins),
                };
                let mut h = hooks();
                h.live_target = Rc::new(|_| Some(iptv_core::parental::Target::live(7, "ch-1")));
                let store = CastStore::new(true, port, tasks.clone(), ui.clone(), ui, h);

                let touches = Rc::new(Cell::new(0usize));
                let touch = {
                    let touches = Rc::clone(&touches);
                    TouchHook::new(move || touches.set(touches.get() + 1))
                };

                // Start AirPlay pairing so the Rust store opens Prompt::Pin.
                store.select(receiver.clone());
                tasks.pump();
                assert_eq!(untracked(|| store.prompt().0), Some(Prompt::Pin));

                // Type sensitive PIN directly into native Rust store.
                store.pairing_action(PairingAction::SetPin("9876".to_owned()));

                let covered = signal(false);
                let (first_owner, ()) = nsh_core::element::create_root(|| {
                    bind(
                        PinChromeModel::new(store, Scale::new(), computed(move || covered.get())),
                        touch,
                    );
                });
                let first = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert!(first.open, "PIN prompt must project open=true");
                assert_ne!(first.mount, 0);
                assert_ne!(first.revision, 0);

                // Sensitive PIN digits, receiver name, and IP must never appear in the JS frame.
                let serialized = format!("{first:?}");
                assert!(
                    !serialized.contains("9876"),
                    "PIN leaked into JS frame: {serialized}"
                );
                assert!(
                    !serialized.contains("192.0.2.55"),
                    "IP leaked into JS frame: {serialized}"
                );
                assert!(
                    !serialized.contains("Living Room"),
                    "receiver leaked into JS frame: {serialized}"
                );

                // Foreground native modal cover rejects commands and retires pre-cover stamp.
                covered.set(true);
                let while_covered = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert_ne!(while_covered.revision, first.revision);
                assert!(!send(first.mount, first.revision, PinControl::Submit));
                assert!(!send(
                    while_covered.mount,
                    while_covered.revision,
                    PinControl::Cancel
                ));
                assert_eq!(touches.get(), 0);
                assert_eq!(untracked(|| store.prompt().0), Some(Prompt::Pin));

                // Clearing cover bumps revision again; pre-cover stamp stays retired.
                covered.set(false);
                let uncovered = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert_ne!(uncovered.revision, first.revision);
                assert_ne!(uncovered.revision, while_covered.revision);
                assert!(!send(first.mount, first.revision, PinControl::Cancel));
                assert_eq!(touches.get(), 0);

                // Stale revision is rejected without notifying touch or closing prompt.
                assert!(!send(
                    uncovered.mount,
                    uncovered.revision + 99,
                    PinControl::Cancel
                ));
                assert_eq!(touches.get(), 0);
                assert_eq!(untracked(|| store.prompt().0), Some(Prompt::Pin));

                // Live cancel closes the prompt and notifies touch.
                assert!(send(
                    uncovered.mount,
                    uncovered.revision,
                    PinControl::Cancel
                ));
                tasks.pump();
                assert_eq!(touches.get(), 1);
                assert_eq!(untracked(|| store.prompt().0), None);
                first_owner.dispose();

                // Reopen a fresh PIN prompt; stale mount from closed prompt cannot cancel or submit it.
                *inner_state.plan_channel.borrow_mut() = Some(make_plan());
                store.select(receiver);
                tasks.pump();
                assert_eq!(untracked(|| store.prompt().0), Some(Prompt::Pin));
                let (second_owner, ()) = nsh_core::element::create_root(|| {
                    bind(
                        PinChromeModel::new(store, Scale::new(), computed(move || covered.get())),
                        touch,
                    );
                });
                let second = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert_ne!(second.mount, first.mount);
                assert!(!send(
                    uncovered.mount,
                    uncovered.revision,
                    PinControl::Cancel
                ));
                assert_eq!(touches.get(), 1);
                assert_eq!(untracked(|| store.prompt().0), Some(Prompt::Pin));

                // Non-primary window fallback must not overwrite primary slot or strand Window A.
                let (peer_owner, ()) = nsh_core::element::create_root(|| {
                    let _ = crate::mixed::cast_pairing_pin(
                        false,
                        PinChromeModel::new(store, Scale::new(), computed(|| false)),
                        touch,
                        || view().into_element(),
                        view,
                    );
                });
                peer_owner.dispose();
                let after_peer = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert_eq!(after_peer.mount, second.mount);
                assert!(
                    after_peer.open,
                    "peer window close must not strand primary slot"
                );

                // Submit via JS dispatches through Rust and delivers the native-entered PIN.
                store.pairing_action(PairingAction::SetPin("0421".to_owned()));
                assert!(send(second.mount, second.revision, PinControl::Submit));
                tasks.pump();
                assert_eq!(touches.get(), 2);
                assert_eq!(*submitted_pins.borrow(), vec!["0421".to_owned()]);
                assert_eq!(untracked(|| store.prompt().0), None);

                // Firewall prompt stays native: PinChromeModel reports open=false.
                store.pairing_action(PairingAction::ShowAirPlaySetup);
                let firewall = untracked(|| Sessions::<PinChromeModel>::frame(0).get());
                assert!(!firewall.open, "Firewall prompt must stay native");
                assert!(!send(second.mount, second.revision, PinControl::Submit));

                let _ = sample_receiver("unused", "unused");
                second_owner.dispose();
            })
        });
    }
}

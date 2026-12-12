//! Games over full-screen video. Every way a game starts over the video
//! (the Sports hub, the strip's live games, Right back to the previous
//! game, the kickoff message, "No, try…") comes through here, and from
//! here through one of the two admissions that ask for the PIN: a
//! verified airing through `sports_tune` (evidence, PIN and capacity), a
//! channel nobody verified through `live_tune`, as any channel.
//!
//! The game stays with its channel's entry in the player's history, so
//! the previous channel returns to it as a game. What the player shows of
//! the game (`GameOnScreen`), the strip's live games (`LiveGames`) and
//! the "Is this…?" card read this window's state; the viewer's answers
//! ("Confirmed on this TV") live in the runtime, for this game only and
//! on this installation ([`confirm`], [`unconfirm`], [`is_confirmed`]).

use iptv_core::live::Identity;
use iptv_core::sports::{Event, EventKey, EventStatus, WatchOption, WatchStatus};
use iptv_runtime::sports::SportsOption;
use nsh_core::prelude::*;

use crate::kit::i18n::{tr, trf};
use crate::playback::player::TuneGroup;
use crate::root::sports_tune::SportsPlaybackAction;
use crate::{Playback, ViewMode};
use iptv_presentation::sports::watching::{GameOnScreen, GameState, LiveGame, LiveGames, Sure};

/// How long an answer outlasts the game's listing: room for overtime.
const OVERTIME_SECONDS: i64 = 3 * 60 * 60;
/// The channels whose game the window remembers, newest last.
const REMEMBERED: usize = 16;

/// Where a game start came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum From {
    /// The Sports hub: Back from full screen returns there.
    Hub,
    /// Over the video (the strip, the previous channel, "No, try…"): it
    /// returns where the game it replaced would have.
    Player,
    /// The kickoff message.
    Kickoff,
    /// A channel row of the game panel: at once, full screen. Back
    /// returns to the hub when the panel was opened there.
    Panel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Game {
    event: EventKey,
    title: String,
    teams: Vec<String>,
    option: WatchOption,
    /// An unverified game's candidate channels, in order ("No, try…").
    candidates: Vec<WatchOption>,
    from_hub: bool,
}

/// The "Is this…?" card's buttons, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Hides the card; the corner tag stays (focused when it opens).
    Later,
    /// Saves "this game is on this channel", on this TV, with undo.
    Yes,
    /// Tries the next candidate channel.
    No,
}

const ANSWERS: [Answer; 3] = [Answer::Later, Answer::Yes, Answer::No];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Asking {
    /// The channel (schedule key) the card asks about.
    channel: String,
    focus: Answer,
}

/// What the "Is this…?" card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Question {
    pub title: String,
    pub channel: String,
    /// The channel's own listing now, when the guide has one.
    pub listing: Option<String>,
    /// The next candidate's channel name, for "No, try…".
    pub next: Option<String>,
    pub focus: Answer,
}

/// A game start not yet playing: its channel takes the game only once it
/// plays through the tune this start made, so a start refused (PIN
/// canceled, no capacity) or overtaken (a newer tune, a cancel) leaves
/// nothing behind.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    key: String,
    game: Game,
    /// Asks "Is this…?" once it plays.
    ask: bool,
    /// Goes full screen once it plays.
    fullscreen: bool,
    /// A replay (from kickoff): it plays from the archive, so it only goes
    /// full screen; the game over video is a live one.
    replay: bool,
    /// The main player's tune ticket this start made (`LiveTuneEpoch`); 0
    /// while the tune is being made.
    ticket: u64,
}

#[derive(Clone, Copy)]
struct Watch {
    /// The game each remembered channel (schedule key) plays, newest last.
    games: Signal<Vec<(String, Game)>>,
    pending: Stored<Option<Pending>>,
    /// The game a start took at once (its channel already playing) that it
    /// did not have before: a refusal takes it back.
    taken: Stored<Option<(String, EventKey)>>,
    /// The channel last seen playing on the main player.
    last: Stored<Option<String>>,
    asking: Signal<Option<Asking>>,
    /// Moves as this window confirms or takes back an answer.
    answers: Signal<u64>,
    /// The game last on screen (channel key and event): a change over full
    /// screen shows the banner and is announced.
    shown: Stored<Option<(String, EventKey)>>,
}

fn state(ui: Owner) -> Option<Watch> {
    ui.run(use_context::<Watch>)
}

/// Installs the window's games over video (with the Sports hub).
pub(crate) fn provide(ui: Owner) {
    let watch = Watch {
        games: signal(Vec::new()),
        pending: stored(None),
        taken: stored(None),
        last: stored(None),
        asking: signal(None),
        answers: signal(0),
        shown: stored(None),
    };
    provide_context(watch);
    // Each new session counts: a second replay on the same channel too.
    let started = computed(move || {
        started_key(ui).map(|start| (start, crate::playback::player::main_session(ui)))
    });
    effect(move || {
        if let Some(((key, live), _)) = started.get() {
            untracked(|| settle(ui, watch, key, live));
        }
    });
    let on_screen = computed(move || {
        on_screen_game(ui).map(|(key, game)| {
            let channel = channel_name(ui, &game.option);
            let unsure = sure(ui, &game) == Sure::Unsure;
            (key, game.event, game.title, (channel, unsure))
        })
    });
    effect(move || {
        let now = on_screen.get();
        untracked(|| {
            let seen = now
                .as_ref()
                .map(|(key, event, _, _)| (key.clone(), event.clone()));
            if watch.shown.with(|shown| *shown == seen) {
                return;
            }
            watch.shown.with(|shown| *shown = seen);
            let Some((key, _, title, (channel, unsure))) = now else {
                return;
            };
            let mode = crate::root::chrome::mode_untracked(ui);
            log::info!("iptv sports: game on screen ({mode:?})");
            if mode != ViewMode::Fullscreen {
                return;
            }
            let game = spoken(&title);
            let asking = watch
                .asking
                .with_untracked(|asking| asking.as_ref().is_some_and(|a| a.channel == key));
            // How sure, and the card's question with its focused answer,
            // in the same announcement as the switch.
            let mut said = trf(
                "Now playing {game} on {channel}",
                &[("game", (&game).into()), ("channel", (&channel).into())],
            );
            if unsure {
                said = format!("{said}, {}", tr("Not verified"));
            }
            if asking {
                said = format!(
                    "{said}. {} {}",
                    trf("Is this {game}?", &[("game", (&game).into())]),
                    answer_label(ui, Answer::Later),
                );
            }
            announce_for_accessibility(said);
            if !asking && crate::wiring::settings::flag(iptv_settings::keys::INFO_ON_SWITCH) {
                crate::root::panels::show_playing(ui);
            }
        });
    });
}

/// A channel started playing on the main player (`live`, or a replay): a
/// start waiting for it, through the tune it made, takes it as a game.
/// Reached another way (the guide, Ch±, a number), it keeps a game it
/// played before only while the guide still verifies that game live on
/// it, and Back from it no longer returns to the hub; an unverified game
/// is forgotten. The same live channel again (a retry, a return from on
/// demand) changes nothing.
fn settle(ui: Owner, watch: Watch, key: String, live: bool) {
    // A start is taken only by its own channel; one overtaken goes. A
    // channel passing on the way (a replay going live before the new
    // channel's key) leaves it waiting.
    let ours = watch.pending.with(|slot| {
        let pending = slot.take()?;
        if !current(ui, &pending) {
            return None;
        }
        if pending.key == key && pending.replay != live {
            Some(pending)
        } else {
            *slot = Some(pending);
            None
        }
    });
    if !live {
        if ours.is_some_and(|pending| pending.fullscreen) {
            enter_fullscreen(ui);
            crate::root::play_bar::hide(ui);
        }
        return;
    }
    let same = watch
        .last
        .with(|last| last.as_deref() == Some(key.as_str()));
    watch.last.with(|last| *last = Some(key.clone()));
    if let Some(pending) = ours {
        commit(ui, watch, pending);
        return;
    }
    if same {
        return;
    }
    let now = now();
    let store = crate::root::sports::store(ui);
    let verified = |game: &Game| {
        store.is_some_and(|store| {
            store.choices(&game.event).iter().any(|choice| {
                choice.in_schedule
                    && choice.option.channel == game.option.channel
                    && choice.option.status == WatchStatus::Confirmed
                    && choice.option.confirms_live(&game.event, now)
            })
        })
    };
    watch.games.update(|games| {
        games.retain(|(channel, game)| *channel != key || verified(game));
        for (channel, game) in games.iter_mut() {
            if *channel == key {
                game.from_hub = false;
            }
        }
    });
}

/// Whether `pending`'s tune is still the main player's newest (or resumed
/// after its PIN or a capacity wait).
fn current(ui: Owner, pending: &Pending) -> bool {
    pending.ticket == 0
        || crate::root::live_tune::LiveTuneEpoch::of(ui)
            .is_none_or(|epoch| epoch.continues(pending.ticket))
}

fn commit(ui: Owner, watch: Watch, pending: Pending) {
    let Pending {
        key,
        game,
        ask,
        fullscreen,
        ..
    } = pending;
    remember(ui, key.clone(), game);
    if ask {
        watch.asking.set(Some(Asking {
            channel: key,
            focus: Answer::Later,
        }));
    } else if watch
        .asking
        .with_untracked(|asking| asking.as_ref().is_some_and(|a| a.channel == key))
    {
        watch.asking.set(None);
    }
    if fullscreen {
        enter_fullscreen(ui);
        crate::root::play_bar::hide(ui);
    }
}

/// Makes `tune`, holding `pending` until its channel plays through that
/// tune. A live channel already playing (the hub's preview) takes the game
/// at once; [`refused`] takes it back.
fn start(ui: Owner, pending: Pending, tune: impl FnOnce()) {
    let Some(watch) = state(ui) else {
        tune();
        return;
    };
    if !pending.replay && untracked(|| playing_key(ui)).as_deref() == Some(pending.key.as_str()) {
        watch.pending.with(|slot| *slot = None);
        let had = watch.games.with_untracked(|games| {
            games
                .iter()
                .any(|(c, g)| *c == pending.key && g.event == pending.game.event)
        });
        let took = (!had).then(|| (pending.key.clone(), pending.game.event.clone()));
        watch.taken.with(|taken| *taken = took);
        commit(ui, watch, pending);
        tune();
        return;
    }
    watch.taken.with(|taken| *taken = None);
    watch.pending.with(|slot| *slot = Some(pending));
    tune();
    let ticket = crate::root::live_tune::LiveTuneEpoch::of(ui).map_or(0, |epoch| epoch.origin());
    watch.pending.with(|slot| {
        if let Some(pending) = slot.as_mut().filter(|pending| pending.ticket == 0) {
            pending.ticket = ticket;
        }
    });
}

/// The start of `event` on `key` was refused: nothing of it stays, the
/// game it took at once included (one already playing before stays).
fn refused(ui: Owner, key: &str, event: &EventKey) {
    let Some(watch) = state(ui) else { return };
    watch.pending.with(|slot| {
        if slot
            .as_ref()
            .is_some_and(|p| p.key == key && &p.game.event == event)
        {
            *slot = None;
        }
    });
    let took = watch.taken.with(|taken| {
        let ours = taken.as_ref().is_some_and(|(c, e)| c == key && e == event);
        if ours {
            *taken = None;
        }
        ours
    });
    if took {
        watch
            .games
            .update(|games| games.retain(|(c, g)| !(c == key && &g.event == event)));
        if watch
            .asking
            .with_untracked(|asking| asking.as_ref().is_some_and(|a| a.channel == key))
        {
            watch.asking.set(None);
        }
    }
}

/// Score-free Sports channel label for playback and notifications.
pub(crate) fn channel_name(ui: Owner, option: &WatchOption) -> String {
    crate::kit::sports_words::score_safe_channel(&option.name, || {
        crate::root::sports::store(ui)?
            .choices(&option.event)
            .into_iter()
            .find(|choice| &choice.option == option)
            .and_then(|choice| choice.number)
    })
}

/// "Northport versus Lake City" for a screen reader, from the matchup.
fn spoken(title: &str) -> String {
    match title.split_once(" – ") {
        Some((home, away)) => trf(
            "{home} versus {away}",
            &[("home", home.into()), ("away", away.into())],
        ),
        None => title.to_owned(),
    }
}

fn now() -> i64 {
    crate::root::sports_tune::now()
}

/// The schedule key of the channel the main player plays (tracked), and
/// whether it is live (or a replay); nothing for on demand.
fn started_key(ui: Owner) -> Option<(String, bool)> {
    if crate::playback::on_demand::active(ui) || crate::root::player::playing(ui).is_none() {
        return None;
    }
    let live = crate::root::player::playback(ui) == Playback::Live;
    let key = crate::root::player::try_player(ui)?.main().key.get()?;
    Some((key, live))
}

/// The schedule key of the live channel on the main player (tracked).
fn playing_key(ui: Owner) -> Option<String> {
    if crate::root::player::playback(ui) != Playback::Live
        || crate::playback::on_demand::active(ui)
        || crate::root::player::playing(ui).is_none()
    {
        return None;
    }
    crate::root::player::try_player(ui)?.main().key.get()
}

fn game_on(ui: Owner, key: &str) -> Option<Game> {
    let watch = state(ui)?;
    // Follows the guide's minute, so a game past its end lets go on time.
    crate::root::guide::focus_now(ui);
    watch.games.with(|games| {
        games
            .iter()
            .rev()
            .find(|(channel, _)| channel == key)
            .filter(|(_, game)| now() < game.option.airing.end().saturating_add(OVERTIME_SECONDS))
            .map(|(_, game)| game.clone())
    })
}

/// The game on the main player's channel (tracked), while Sports is on.
fn on_screen_game(ui: Owner) -> Option<(String, Game)> {
    crate::root::sports::store(ui)?;
    let key = playing_key(ui)?;
    let game = game_on(ui, &key)?;
    Some((key, game))
}

fn sure(ui: Owner, game: &Game) -> Sure {
    if game.option.status == WatchStatus::Confirmed {
        Sure::Verified
    } else if is_confirmed(ui, &game.event, &game.option.channel) {
        Sure::Confirmed
    } else {
        Sure::Unsure
    }
}

fn event(ui: Owner, key: &EventKey) -> Option<Event> {
    crate::root::sports::store(ui).and_then(|store| store.event(key))
}

fn game_state(ui: Owner, game: &Game) -> GameState {
    let now = now();
    match event(ui, &game.event).map(|event| event.status) {
        Some(EventStatus::Final) => GameState::Final,
        Some(EventStatus::Live) => GameState::Live,
        _ if now < game.option.airing.start() => GameState::Upcoming,
        _ => GameState::Live,
    }
}

/// The game on screen over the video, for the card, banner and play bar
/// (tracked): none for an ordinary channel.
pub(crate) fn on_screen(ui: Owner) -> Option<GameOnScreen> {
    let (key, game) = on_screen_game(ui)?;
    let back_to = crate::root::player::try_player(ui)
        .and_then(|player| {
            player
                .history
                .with(|history| history.previous().map(str::to_owned))
        })
        .filter(|previous| *previous != key)
        .and_then(|previous| game_on(ui, &previous))
        .filter(|previous| previous.event != game.event)
        .map(|previous| previous.title);
    Some(GameOnScreen {
        sure: sure(ui, &game),
        state: game_state(ui, &game),
        event: game.event,
        title: game.title,
        teams: game.teams,
        channel: channel_name(ui, &game.option),
        back_to,
    })
}

/// Whether a game plays on the main player: the play bar offers Live
/// games then.
pub(crate) fn playing(ui: Owner) -> bool {
    on_screen_game(ui).is_some()
}

/// The game playing when Back should return to the hub: one started from
/// it, or from over the video after one that was.
pub(crate) fn returns_to_hub(ui: Owner) -> Option<EventKey> {
    untracked(|| on_screen_game(ui))
        .filter(|(_, game)| game.from_hub)
        .map(|(_, game)| game.event)
}

fn remember(ui: Owner, key: String, game: Game) {
    let Some(watch) = state(ui) else { return };
    let playing = untracked(|| playing_key(ui));
    watch.games.update(|games| {
        games.retain(|(channel, _)| *channel != key);
        games.push((key, game));
        while games.len() > REMEMBERED {
            let Some(at) = games
                .iter()
                .position(|(channel, _)| Some(channel) != playing.as_ref())
            else {
                break;
            };
            games.remove(at);
        }
    });
}

fn from_hub(ui: Owner, from: From) -> bool {
    match from {
        From::Hub => true,
        From::Kickoff => false,
        From::Panel if untracked(|| crate::root::chrome::mode(ui)) != ViewMode::Fullscreen => true,
        From::Player | From::Panel => {
            untracked(|| on_screen_game(ui)).is_some_and(|(_, game)| game.from_hub)
        }
    }
}

fn titled(ui: Owner, key: &EventKey, option: &WatchOption) -> (String, Vec<String>) {
    let event = event(ui, key);
    let title = event
        .as_ref()
        .map(iptv_presentation::sports::event_title)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| channel_name(ui, option));
    let teams = event
        .map(|event| {
            event
                .participants
                .into_iter()
                .map(|team| team.name)
                .collect()
        })
        .unwrap_or_default();
    (title, teams)
}

fn row_of(choice: &SportsOption) -> Option<(usize, String)> {
    let runtime = crate::wiring::runtime_owner::runtime();
    let row = runtime.sports_option_current_row(choice)?;
    let key = runtime.schedule().channel_key(row)?;
    Some((row, key))
}

/// The one path a verified game takes to play: its channel keeps the
/// game, then `sports_tune` admits it (evidence, PIN, capacity). From the
/// hub it waits the guide's switch delay, as a choice in the guide does;
/// over the video it starts at once, as a channel picked there does.
pub(crate) fn watch(
    ui: Owner,
    choice: SportsOption,
    action: SportsPlaybackAction,
    from: From,
    rejected: impl FnOnce() + 'static,
) {
    let event = choice.option.event.clone();
    let key = row_of(&choice).map(|(_, key)| key);
    let rejected = {
        let key = key.clone();
        let event = event.clone();
        move || {
            if let Some(key) = key {
                refused(ui, &key, &event);
            }
            rejected();
        }
    };
    let tune = {
        let choice = choice.clone();
        move || {
            if from == From::Hub {
                crate::root::sports_tune::select(ui, choice, action, rejected);
            } else {
                crate::root::sports_tune::select_now(ui, choice, action, rejected);
            }
        }
    };
    let Some(key) = key else {
        tune();
        return;
    };
    let (title, teams) = titled(ui, &event, &choice.option);
    let pending = Pending {
        key,
        game: Game {
            event,
            title,
            teams,
            option: choice.option,
            candidates: Vec::new(),
            from_hub: from_hub(ui, from),
        },
        ask: false,
        fullscreen: from != From::Hub,
        replay: action == SportsPlaybackAction::StartOver,
        ticket: 0,
    };
    start(ui, pending, tune);
}

fn enter_fullscreen(ui: Owner) {
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
}

/// The one path a game on a channel nobody verified takes: the channel
/// plays as any channel does (`live_tune`, with its PIN), full screen, and
/// the "Is this…?" card asks about it unless the viewer already answered
/// Yes. `candidates[at]` plays; the others are what "No, try…" tries.
/// Returns whether it started.
pub(crate) fn watch_unsure(ui: Owner, candidates: Vec<WatchOption>, at: usize, from: From) -> bool {
    let Some(option) = candidates.get(at).cloned() else {
        return false;
    };
    let Some(choice) = crate::root::sports::choice_for(ui, &option) else {
        return false;
    };
    let Some((row, key)) = row_of(&choice) else {
        return false;
    };
    let event = option.event.clone();
    let (title, teams) = titled(ui, &event, &option);
    let answered = untracked(|| is_confirmed(ui, &event, &option.channel));
    let pending = Pending {
        key,
        game: Game {
            event,
            title,
            teams,
            option,
            candidates,
            from_hub: from_hub(ui, from),
        },
        ask: !answered,
        fullscreen: true,
        replay: false,
        ticket: 0,
    };
    start(ui, pending, || {
        crate::root::live_tune::tune(ui, row, Playback::Live, TuneGroup::Current);
    });
    true
}

/// The previous channel (Right): a game it played comes back as a game,
/// through the game's own path; anything else, or a game whose verified
/// airing is gone, plays as a channel. Returns whether it took the key.
pub(crate) fn previous(ui: Owner, key: &str) -> bool {
    let Some(game) = untracked(|| game_on(ui, key)) else {
        return false;
    };
    if game.option.status != WatchStatus::Confirmed {
        // An unverified game plays as its channel and keeps its game; the
        // card does not come back on its own.
        let Some(row) = crate::wiring::runtime_owner::schedule().find_channel(key) else {
            return false;
        };
        let pending = Pending {
            key: key.to_owned(),
            game,
            ask: false,
            fullscreen: false,
            replay: false,
            ticket: 0,
        };
        start(ui, pending, || {
            crate::playback::player::play(ui, row, Playback::Live, TuneGroup::Current);
        });
        return true;
    }
    let Some(choice) = crate::root::sports::choice_for(ui, &game.option)
        .filter(|choice| choice.option.confirms_live(&game.event, now()))
    else {
        return false;
    };
    watch(
        ui,
        choice,
        SportsPlaybackAction::WatchLive,
        From::Player,
        || {},
    );
    true
}

// --- The viewer's answers ---------------------------------------------

/// Whether the viewer confirmed `event` on `channel` on this TV, and the
/// answer still holds (tracked: it follows [`confirm`] and [`unconfirm`]).
/// The game panel's "Confirmed on this TV" reads this.
pub(crate) fn is_confirmed(ui: Owner, event: &EventKey, channel: &Identity) -> bool {
    if let Some(watch) = state(ui) {
        watch.answers.get();
    }
    crate::wiring::runtime_owner::runtime().sports_channel_confirmed(event, channel, now())
}

/// "Yes, keep watching": `event` is on `channel`, for this game only, on
/// this TV, until the game's end (`airing_end`) plus room for overtime.
/// The game panel's "Yes, … is showing this game" calls this too.
pub(crate) fn confirm(ui: Owner, event: &EventKey, channel: &Identity, airing_end: i64) {
    let until = airing_end.saturating_add(OVERTIME_SECONDS);
    if crate::wiring::runtime_owner::runtime().confirm_sports_channel(
        event.clone(),
        channel.clone(),
        until,
    ) && let Some(watch) = state(ui)
    {
        watch.answers.update(|n| *n = n.wrapping_add(1));
    }
}

/// The undo ("Not this game on …"): takes the answer back.
pub(crate) fn unconfirm(ui: Owner, event: &EventKey, channel: &Identity) {
    if crate::wiring::runtime_owner::runtime().unconfirm_sports_channel(event, channel)
        && let Some(watch) = state(ui)
    {
        watch.answers.update(|n| *n = n.wrapping_add(1));
    }
}

// --- The "Is this…?" card ---------------------------------------------

/// The card's question while it shows (tracked): over full-screen video,
/// the channel it asks about playing, not yet answered.
pub(crate) fn question(ui: Owner) -> Option<Question> {
    let watch = state(ui)?;
    let asking = watch.asking.get()?;
    // Anything opened above the video (a PIN, "Keep this picture mode?",
    // a menu) covers the card: it steps aside, keys and screen reader
    // included, and comes back when that closes.
    // The TV's play bar, the strip, the player's panels and a channel
    // number being typed own the keys the same way. On desktop, the card's
    // buttons take priority over the pointer's play bar.
    if crate::root::chrome::mode(ui) != ViewMode::Fullscreen
        || crate::shell::overlays::any_overlay_open(ui)
        || crate::root::play_bar::captures(ui)
        || crate::root::play_bar::strip_open(ui)
        || matches!(
            crate::root::panels::shown(ui),
            iptv_presentation::panels::Shown::Card | iptv_presentation::panels::Shown::Controls
        )
        || crate::root::panels::channel_number_active(ui)
    {
        return None;
    }
    let (key, game) = on_screen_game(ui)?;
    if key != asking.channel || sure(ui, &game) != Sure::Unsure {
        return None;
    }
    let schedule = crate::wiring::runtime_owner::schedule();
    let listing = schedule.find_channel(&key).and_then(|row| {
        let program = schedule.program_at(row, crate::root::guide::focus_now(ui));
        match schedule.listing(row, program) {
            Some(
                iptv_core::guide::Listing::Title(title) | iptv_core::guide::Listing::Live(title),
            ) if !title.trim().is_empty() => Some(title),
            _ => None,
        }
    });
    let listing = listing.filter(|title| !iptv_presentation::sports::looks_scored(title));
    Some(Question {
        next: next_candidate(ui, &game).map(|(_, option)| channel_name(ui, &option)),
        channel: channel_name(ui, &game.option),
        title: game.title,
        listing,
        focus: asking.focus,
    })
}

/// Whether the card shows and takes the arrows, OK and Back.
pub(crate) fn asking(ui: Owner) -> bool {
    question(ui).is_some()
}

/// The small "not verified" tag in the corner: an unverified game plays
/// and the card is hidden.
pub(crate) fn unverified_tag(ui: Owner) -> Option<String> {
    if crate::root::chrome::mode(ui) != ViewMode::Fullscreen || asking(ui) {
        return None;
    }
    let (_, game) = on_screen_game(ui)?;
    (sure(ui, &game) == Sure::Unsure).then(|| channel_name(ui, &game.option))
}

/// The next candidate after the one playing, skipping channels that are
/// gone from the guide or need a PIN the viewer has not entered.
fn next_candidate(ui: Owner, game: &Game) -> Option<(usize, WatchOption)> {
    let runtime = crate::wiring::runtime_owner::runtime();
    let at = game
        .candidates
        .iter()
        .position(|option| option.channel == game.option.channel)?;
    game.candidates
        .iter()
        .enumerate()
        .skip(at + 1)
        .find(|(_, option)| {
            crate::root::sports::choice_for(ui, option)
                .and_then(|choice| row_of(&choice))
                .and_then(|(row, _)| crate::root::live_tune::live_target(ui, row))
                .is_some_and(|target| runtime.parental_allowed(&target))
        })
        .map(|(at, option)| (at, option.clone()))
}

/// A key while the card shows: Left and Right move between its buttons,
/// OK answers, Back hides it (the tag stays). Every other key does
/// nothing while it shows.
pub(crate) fn key(ui: Owner, action: iptv_nav::Action) {
    use iptv_nav::Action;
    let Some(watch) = state(ui) else { return };
    match action {
        Action::MoveLeft | Action::MoveRight => {
            let before = watch.asking.with_untracked(|a| a.as_ref().map(|a| a.focus));
            watch.asking.update(|asking| {
                if let Some(asking) = asking {
                    let at = ANSWERS.iter().position(|a| *a == asking.focus).unwrap_or(0);
                    let to = if action == Action::MoveRight {
                        (at + 1).min(ANSWERS.len() - 1)
                    } else {
                        at.saturating_sub(1)
                    };
                    asking.focus = ANSWERS[to];
                }
            });
            // The card's focus is its own: a screen reader hears each move.
            let after = watch.asking.with_untracked(|a| a.as_ref().map(|a| a.focus));
            if let Some(focus) = after.filter(|after| Some(*after) != before) {
                announce_for_accessibility(answer_label(ui, focus));
            }
        }
        Action::Select | Action::ShowPanels | Action::ShowControls | Action::ShowRecent => {
            if let Some(focus) = watch.asking.with_untracked(|a| a.as_ref().map(|a| a.focus)) {
                answer(ui, focus);
            }
        }
        Action::Back => hide(ui),
        _ => {}
    }
}

/// An answer's button text, as the card shows it.
pub(crate) fn answer_label(ui: Owner, answer: Answer) -> String {
    answer_button(
        answer,
        untracked(|| question(ui)).and_then(|q| q.next).as_deref(),
    )
}

pub(crate) fn answer_button(answer: Answer, next: Option<&str>) -> String {
    match answer {
        Answer::Later => tr("Not sure yet").to_owned(),
        Answer::Yes => tr("Yes, keep watching").to_owned(),
        Answer::No => match next {
            Some(next) => trf("Try {channel}", &[("channel", next.into())]),
            None => tr("No, it isn't").to_owned(),
        },
    }
}

/// Hides the card; the corner tag stays and the card does not come back
/// on its own.
pub(crate) fn hide(ui: Owner) {
    if let Some(watch) = state(ui) {
        watch.asking.set(None);
    }
}

/// A button pressed (pointer, touch, screen reader) or OK on it.
pub(crate) fn answer(ui: Owner, answer: Answer) {
    let Some((_, game)) = untracked(|| on_screen_game(ui)) else {
        hide(ui);
        return;
    };
    match answer {
        Answer::Later => hide(ui),
        Answer::Yes => {
            hide(ui);
            let (event, channel) = (game.event.clone(), game.option.channel.clone());
            confirm(ui, &event, &channel, game.option.airing.end());
            let surface = crate::root::player::surface(ui).unwrap_or(0);
            let channel_name = channel_name(ui, &game.option);
            let fields = &[
                ("game", (&game.title).into()),
                ("channel", (&channel_name).into()),
            ];
            let message = if crate::kit::scale::tv() {
                trf(
                    "Saved on this TV: {game} is on {channel}. Undo it in Program details.",
                    fields,
                )
            } else {
                trf(
                    "Saved on this device: {game} is on {channel}. Undo it in Program details.",
                    fields,
                )
            };
            crate::kit::toast::notify_action_on(surface, &message, tr("Undo"), move || {
                unconfirm(ui, &event, &channel)
            });
        }
        Answer::No => {
            hide(ui);
            if let Some((at, _)) = next_candidate(ui, &game) {
                watch_unsure(ui, game.candidates, at, From::Player);
            } else {
                let surface = crate::root::player::surface(ui).unwrap_or(0);
                crate::kit::toast::notify_action_on(
                    surface,
                    tr(
                        "None of these channels is showing this game. Your provider may not carry it.",
                    ),
                    tr("Live games"),
                    move || crate::root::play_bar::open_live_games(ui),
                );
            }
        }
    }
}

// --- The strip's live games -------------------------------------------

/// The strip's live games section (tracked): none while no game is live.
/// The viewer's teams first, then by kickoff; a game nobody verified shows
/// its first candidate channel. Games no channel of the viewer's lists
/// are only counted.
pub(crate) fn live_games(ui: Owner) -> Option<LiveGames> {
    let store = crate::root::sports::store(ui)?;
    let snapshot = store.snapshot();
    let now = now();
    let playing = on_screen_game(ui).map(|(_, game)| game.event);
    let mut games = Vec::new();
    let mut elsewhere = 0;
    for event in &snapshot.events {
        // Live by its status, or by its scheduled time while the source
        // has not said it finished, moved or was called off.
        let live = event.status == EventStatus::Live
            || (matches!(event.status, EventStatus::Scheduled | EventStatus::Unknown)
                && event
                    .interval
                    .is_some_and(|interval| interval.contains(now)));
        if !live || event.participants.is_empty() {
            continue;
        }
        let options: Vec<_> = snapshot
            .options
            .iter()
            .filter(|choice| {
                choice.in_schedule
                    && choice.option.event == event.key
                    && choice.option.airing.contains(now)
            })
            .collect();
        let verified = options
            .iter()
            .find(|choice| choice.option.confirms_live(&event.key, now));
        let candidate = options.iter().find(|choice| {
            choice.option.status == WatchStatus::Possible
                && is_confirmed(ui, &event.key, &choice.option.channel)
        });
        let unsure = options
            .iter()
            .find(|choice| choice.option.status == WatchStatus::Possible);
        let (option, sure) = match (verified, candidate, unsure) {
            (Some(choice), _, _) => (&choice.option, Sure::Verified),
            (None, Some(choice), _) => (&choice.option, Sure::Confirmed),
            (None, None, Some(choice)) => (&choice.option, Sure::Unsure),
            (None, None, None) => {
                if playing.as_ref() != Some(&event.key) {
                    elsewhere += 1;
                }
                continue;
            }
        };
        let mine = event
            .participants
            .iter()
            .any(|team| snapshot.follows.teams.contains(&team.key));
        games.push((
            event.interval.map_or(i64::MAX, |interval| interval.start()),
            LiveGame {
                event: event.key.clone(),
                title: iptv_presentation::sports::event_title(event),
                teams: event.participants.iter().map(|t| t.name.clone()).collect(),
                codes: event
                    .participants
                    .iter()
                    .map(|team| team.initials.as_str())
                    .collect::<Vec<_>>()
                    .join(" · "),
                channel: channel_name(ui, option),
                sure,
                playing: playing.as_ref() == Some(&event.key),
                mine,
            },
        ));
    }
    if games.is_empty() && playing.is_none() {
        return None;
    }
    games.sort_by(|(a_start, a), (b_start, b)| {
        (!a.mine, *a_start, &a.event).cmp(&(!b.mine, *b_start, &b.event))
    });
    Some(LiveGames {
        games: games.into_iter().map(|(_, game)| game).collect(),
        elsewhere,
    })
}

/// The channels that may be showing `event` now: what "No, try…" tries.
fn possible(store: crate::stores::sports::SportsStore, event: &EventKey) -> Vec<WatchOption> {
    let now = now();
    store
        .choices(event)
        .into_iter()
        .filter(|choice| choice.in_schedule && choice.option.airing.contains(now))
        .map(|choice| choice.option)
        .filter(|option| option.status == WatchStatus::Possible)
        .collect()
}

/// A game panel's "might be showing it" row: that channel plays, and the
/// game's other such channels are what "No, try…" tries. Returns whether
/// it started.
pub(crate) fn watch_possible(ui: Owner, option: WatchOption, from: From) -> bool {
    let mut candidates = crate::root::sports::store(ui)
        .map(|store| possible(store, &option.event))
        .unwrap_or_default();
    let at = candidates
        .iter()
        .position(|candidate| candidate.channel == option.channel)
        .unwrap_or_else(|| {
            candidates.insert(0, option);
            0
        });
    watch_unsure(ui, candidates, at, from)
}

/// A live games tile picked: the game playing shows its banner; another
/// plays through its path, full screen.
pub(crate) fn pick(ui: Owner, event: &EventKey) {
    if untracked(|| on_screen_game(ui)).is_some_and(|(_, game)| &game.event == event) {
        crate::root::panels::show_playing(ui);
        return;
    }
    let Some(store) = crate::root::sports::store(ui) else {
        return;
    };
    let now = now();
    let options: Vec<WatchOption> = store
        .choices(event)
        .into_iter()
        .filter(|choice| choice.in_schedule && choice.option.airing.contains(now))
        .map(|choice| choice.option)
        .collect();
    if let Some(option) = options
        .iter()
        .find(|option| option.confirms_live(event, now))
        && let Some(choice) = crate::root::sports::choice_for(ui, option)
    {
        watch(
            ui,
            choice,
            SportsPlaybackAction::WatchLive,
            From::Player,
            || {},
        );
        return;
    }
    let candidates: Vec<WatchOption> = options
        .into_iter()
        .filter(|option| option.status == WatchStatus::Possible)
        .collect();
    // A channel the viewer confirmed plays first, without the card.
    let at = candidates
        .iter()
        .position(|option| untracked(|| is_confirmed(ui, event, &option.channel)))
        .unwrap_or(0);
    watch_unsure(ui, candidates, at, From::Player);
}

/// The kickoff notice's Watch: the game through its one path, full
/// screen. The admission rechecks its evidence, PIN and capacity.
pub(crate) fn kickoff(ui: Owner, choice: SportsOption, event: Event) {
    let Some((_, key)) = row_of(&choice) else {
        return;
    };
    let title = iptv_presentation::sports::event_title(&event);
    let title = if title.is_empty() {
        channel_name(ui, &choice.option)
    } else {
        title
    };
    let teams = event
        .participants
        .into_iter()
        .map(|team| team.name)
        .collect();
    let pending = Pending {
        key: key.clone(),
        game: Game {
            event: event.key.clone(),
            title,
            teams,
            option: choice.option.clone(),
            candidates: Vec::new(),
            from_hub: from_hub(ui, From::Kickoff),
        },
        ask: false,
        fullscreen: true,
        replay: false,
        ticket: 0,
    };
    start(ui, pending, || {
        crate::root::sports_tune::select_now(
            ui,
            choice,
            SportsPlaybackAction::WatchLive,
            move || {
                refused(ui, &key, &event.key);
            },
        );
    });
}

/// The Sports hub tile: Back to the hub, the video in its preview.
pub(crate) fn open_hub(ui: Owner) {
    if !crate::root::sports::restore_preview(ui) {
        crate::root::sports::open(ui);
        if let Some((_, game)) = untracked(|| on_screen_game(ui))
            && let Some(store) = crate::root::sports::store(ui)
        {
            store.focus_event(None, &game.event);
        }
    }
}

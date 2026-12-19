# Feature availability

A host offers an operation only where it can complete it reliably. What it
cannot offer is left out rather than drawn as a placeholder, and withdrawing an
operation keeps the viewer's recorded media and stored settings reachable.

The portable [capability model](../crates/iptv-core/src/capabilities.rs) separates
host facilities from live player reports. The
[presentation capability rules](../crates/iptv-presentation/src/capabilities.rs)
decide when to offer PiP and multiview. The
[shell adapter](../crates/iptv-app/src/wiring/capabilities.rs) chooses the host profile;
native services report what the operating system actually accepted.

| Host profile | Player surfaces | Recorder can outlive UI |
| --- | --- | --- |
| Android TV/tablet | 2 | Yes |
| Linux | 4 | Yes |
| macOS | 4 | Yes |
| Windows preview | 4 | Yes |
| iPad | 4 | No |
| Unknown | 1 | No |

## Sending video

The main player's **Cast to TV** control offers Chromecast on desktop hosts and
handheld Android (phones and tablets), and AirPlay receivers on handheld
Android (Android TV does not register a cast sender); macOS and iPad send to
AirPlay through a separate **AirPlay** control. On Linux and
Windows, **AirPlay casting** in **Settings → General** (on by default) shows
AirPlay receivers alongside Chromecast; they carry an AirPlay label. On Linux,
the first AirPlay cast shows the firewall commands before connecting: **Continue**
starts the cast and is remembered on that computer (as is **Done** on the same
commands when you turn the setting on), while **Cancel** or Back drops the cast. Windows
asks with its [own firewall prompt](interaction.md#windows-firewall). On macOS and iPad the play bar's
**AirPlay** button opens Apple's native video picker inside Patina. On macOS
**Cast to TV** beside it opens Patina's list of this Mac and the Chromecast
receivers; the iPad has no Chromecast sender, so AirPlay is its only
destination button. Apple offers apps no way to list AirPlay video receivers or
to open its menu from code, so AirPlay receivers cannot be rows in Patina's
list: Patina draws the AirPlay icon and Apple's own button lies invisibly on
top of it to take the click or tap. On macOS the AirPlay button shows while
Apple reports AirPlay destinations nearby, while its menu is open, or while
AirPlay plays; on iPad it always shows. While AirPlay plays its icon takes the
accent color (Apple does not tell Patina the receiver's name) and it stays
beside Play/pause in a narrow bar. A window too narrow for it leaves it out
rather than listing it under **More**, because only a press on Apple's button
opens Apple's menu. Starting either kind of cast ends the other first, so one
stream plays at a time. On Linux, Windows and handheld Android the destination
sheet lists discovered receivers.
The play bar shows the controls available for the current cast, including
channel changes. Direct Chromecast streaming uses the TV's own volume control.
Choose this device in the picker to return playback locally. A channel change retires the previous stream while retaining
the selected native route. Hiding the play bar does not stop playback.

Chromecast first tries to play an eligible provider URL itself. Turn off
**Let Chromecast use provider URLs** in **Settings → General** to keep the
original URL on the sender. Patina can then send compatible audio and video
over UDP or create a session URL that the TV fetches from Patina over HTTP.
Those two methods keep provider URLs and request headers on the sender.
**Chromecast HTTP relay** selects the HTTP method for every cast.
On Android, Linux and Windows, Patina
connects without a code when an AirPlay receiver accepts a temporary session. If the
receiver requires a PIN, approve pairing on the receiver and enter the
four-digit code it shows. Verified pairings are stored in Android Keystore, the
Linux user's Secret Service or Windows Credential Manager. If a paired receiver's identity changes,
Patina asks before forgetting the stored pairing.

An AirPlay receiver may accept the request before it starts playing. Patina
publishes the handoff after it sees owned playback, and controls appear when
the session reports them available. Play and Pause change the receiver's
playback rate on the session's own connection. When a receiver supports only closing the
session's transport, Patina reports that remote stop could not be confirmed and
retires the relay before reopening local playback.

For the HTTP relay on desktop and handheld Android,
`PATINA_CAST_RELAY_PORT` sets the TCP listener (default 49152; see the
[firewall instructions](interaction.md#cast-live-tv)). AirPlay on Linux and
Windows also has a UDP timing listener. It uses port 49153, or another free port
if that one is busy; `PATINA_AIRPLAY_TIMING_PORT` requires a specific port. Use the port in a failure message when checking receiver
reachability.

Casting requires a live HLS channel, a free provider viewing claim, and the main
player outside PiP and outside the multiview grid: Cast is blocked while the
grid shows. Casting a multiview tile watched full screen ends the multiview
session, its other screens stopping with the main player. AirPlay requires a private IPv4 LAN interface
and a receiver that can reach the sender's relay. See
[Casting on the local network](security.md#casting-on-the-local-network)
for the relay's security model.
Physical acceptance results are separate from compile and headless checks.

## Device signals

The operating system alone cannot tell an Android phone from a tablet or a
TV, so gates also take three signals that can change while the app runs
([portable model](../crates/iptv-core/src/capabilities.rs),
[`Device`](../crates/iptv-presentation/src/capabilities.rs),
[shell adapter](../crates/iptv-app/src/wiring/device.rs)):

| Signal | Source | Gates |
| --- | --- | --- |
| Form factor: phone, tablet, TV or desktop | Android: the TV UI mode or the leanback feature, otherwise the physical display's smallest width (under 600 dp is a phone), never the window's, so a tablet in split screen stays a tablet ([`DeviceComponent.kt`](../hosts/android/app/src/main/kotlin/com/hantekllc/iptvrs/host/DeviceComponent.kt)). iPad: the system's idiom. Desktops: the build. Tizen: a TV. | Which capabilities exist |
| Window size class: compact, medium or expanded | The [layout class](../crates/iptv-presentation/src/layout.rs) of the current window at the guide's scale and text size | Layouts |
| Connected input: a hardware keyboard, a D-pad | Android: connected keyboards and D-pads, including game controllers with hat axes. Android configuration supplies the fallback and reports hidden built-in devices. Desktops: a keyboard. Tizen: its remote's D-pad. iPad: the current `GCKeyboard` report, refreshed on attachment, detachment and activation. | Keyboard and remote features |

Android reports the form factor and input when the app starts and when the
configuration, display or connected devices change. Before the first report,
it counts as a tablet with neither input. A tablet keeps its scale in split
screen, even when compact layout rules apply. The settings, control strip,
play bar and its More list, guide menus, rail and multiview read the current
signals. Focus stays with its action as rows change and moves to a nearby
available action when the focused row leaves. An active recording keeps its
Stop action. The Keyboard or Remote
settings, and guide autoplay with its delay, follow the form factor and the
connected input ([remote keys](interaction.md#remote-keys)); a settings page without rows
leaves the list while the screen stays open, and the page shown, or the one in
its place, keeps the focus. Multiview follows the form factor and the window
(below). The host profiles above still follow the platform alone.

Android also reports its video decoder capacity: the instances the hardware
H.264 decoder the player picks supports at once
(`MediaCodecInfo.CodecCapabilities`), or nothing without a hardware H.264
decoder, when Media3 decodes in software. The
report can only lower the platform's surface budget, so a device that cannot
run two hardware decoders at once loses multiview rather than gaining tiles.
iOS has no such query, so the iPad reports a conservative count by its
memory (`host/native/ios_device.rs`): one stream on a 2 GB iPad, which then
has no multiview, two on larger ones.
A lower decoder or form-factor budget collapses an open session to its heard
tile, even when the smaller budget still offers a new multiview session.

Settings the signals decide (#281, `settings::offer`). The rewind and
fast-forward jumps (`catchup.forward_step`, `catchup.rewind_step`) are on the
Advanced page on every device, including phones and tablets whose touch play
bar uses these jumps. The time-bar interval stays with the replay settings:

| Setting | Phone, tablet | Desktop | TV | Compact window |
| --- | --- | --- | --- | --- |
| `general.clock` | Hidden: the system's 24-hour setting decides | Shown | Shown | As the device |
| `appearance.ui_transparency`, `guide.browse_mode`, `guide.list_browse_mode` | Shown | Shown | Shown | Hidden: the guide, the Guide key over full-screen video included, shows its preview; the channel list puts the video beside it wherever it has room |
| `guide.fullscreen_timeout` | Hidden, never | Hidden, never | On the Advanced page | As the device |
| `guide.after_choosing` | Hidden: the guide over the video and the channel list always go full screen | Shown | Shown | As the device |
| `player.info_on_switch` | Hidden unless a keyboard or a D-pad is connected | Shown | Shown | As the device |

Android's activity also reports its accessibility settings: the timeouts
`AccessibilityManager.getRecommendedTimeoutMillis` gives for controls and for
text, and whether Switch Access (or Samsung's Universal Switch) runs. Switch
Access is recognized heuristically, by the class names of the enabled
accessibility services (`SwitchAccessService`, `UniversalSwitchService`),
since no service property marks a switch service. The
player's panels and the play bar never hide sooner than the recommended
timeout, and stay until the viewer hides them while a screen reader (as NSH
reports it, on every host), Switch Access or iPadOS Switch Control runs.
The iPad observer reads GCKeyboard and UIKit Switch Control state on mount,
follows their notifications, refreshes both when the app or scene becomes
active, and removes every observer on unmount.

Every row above stays in the settings catalog, so its stored value loads and
restores on any device. A hidden row's value is kept and applies again on a
device that offers it (a TV's Clock restored on a phone is ignored there, and
kept). The retired `guide.stay_on_guide` and
`guide.stay_on_list` are carried into `guide.after_choosing` when the settings
load, at startup and so after a restore, while that is not stored; the retired
`guide.back_returns_to_now` is ignored (always on). While `guide.now_line`
is unset, a saved `guide.now_line_full_height` of `true` selects Across the
grid and `false` selects In the time bar. Across the grid is the default
when neither preference is saved.

These are configured limits and facilities, not certification of a device's
decoder performance. The profile tests exercise each row without needing that
OS. Android TV and tablet share the same surface budget; the native PiP report
also distinguishes a TV, which never has picture in picture on any build: its
host reports it unsupported and refuses to enter, by request or on Home.

PiP starts unknown until the player reports support; hosts without a native
implementation (browser TVs) acknowledge it as unavailable during setup. The
iPad's player reports it when AVKit says the device supports it
(`AVPictureInPictureController.isPictureInPictureSupported`): the system's
window opens from the play bar's or the control strip's button only, never on
Home, since the window would need the video drawn inline in its own layer
(`mpv/ios_pip.rs`). While it opens and is open, mpv draws with its software
renderer into the window's sample buffers, a background app having no GPU; the
same player and stream play on. Meanwhile the app shows "Picture in picture is
already open" where the video was, so the video plays only in the window; the
window's button brings it back full screen. The window's middle control pauses
and plays: it is told a finite playback range ending just past now, under
linear playback (no seeking), since an unbounded live range draws a stop-like
control there. Where it is unavailable the control strip and the play bar leave the
control out, rather than show it disabled, and the setting
`player.pip_on_leave` is hidden. Its button and action
handler use the same current decision. A denied or changed report takes effect
without restarting the application. Desktop PiP turns the window the viewer is
in into the compact window, on the original player; it never reserves another
provider stream.

Multiview is offered by device and window size
([`multiview_offer`](../crates/iptv-presentation/src/capabilities.rs)), the same
way through the play bar, the control strip and the info card's action card:

| Host | Multiview |
| --- | --- |
| Android phone | Two tiles, in the play bar when it has room (otherwise under More), with the phone on its side (its window wider than tall). Left out upright, at the account's connection limit and on a reported metered network. No "Sound follows the selected tile" setting. |
| Android tablet | Two tiles full screen in either orientation: on its side (an expanded window) side by side, upright (a medium one) one above the other. Left out in split screen: a medium window on its side, a compact one upright. |
| Android TV | Two tiles. At the account's connection limit it is shown disabled, and choosing it says why. |
| iPad | As an Android tablet: two tiles full screen on its side or upright (one above the other); left out in Split View, Slide Over or a compact window. Left out on a 2 GB iPad, by its decoder report (above). Each tile is its own `tv.player` drawing through its own OpenGL ES context on the main thread. Preview: two-tile decoding is still being measured on physical iPads (CPU, dropped frames, heat), so the decoder report's thresholds may change. |
| Desktop | Four tiles. |
| Tizen and other one-decoder hosts | Left out, never drawn disabled. |

The account's connection limit is reached when it allows one stream, the one
already playing full screen; elsewhere a stream past the limit is not added:
a warning says how many streams are allowed and points to **Streams at once**
in Settings. The limit is that setting (**Automatic**: the provider's reported
allowance, else two; or a number from 1 to 20) for a playlist with an account;
an `.m3u` playlist has no limit. It is counted per playlist as playback admits
streams, with that playlist's recordings, player windows and cast included. A phone's network change applies at once, and an unknown network report
leaves the other limits in effect. When the window or the device stops offering multiview during a
session (a tablet's window going to split screen, a phone turned upright), the
session collapses to the tile being heard, which plays on full screen. When that
tile plays on the full-screen player (surface 0) it keeps its stream; a tile heard
on another surface plays on in surface 0, as Exit multiview does, since no player
view moves. "Sound follows the selected tile" is hidden on phones and wherever
multiview never exists; its stored value is kept, unused.

Multiview checks the main player, available decoder surfaces and extra player
windows at both presentation and action time. Parental authorization remains a
separate check at native admission, and a refused stream shows that it is past
**Streams at once** without retrying; a feature being available grants no
permission to play content.

## Record now and the Recordings library

Scheduled and repeating recording is retired on every host: reliability varies
with device and power settings, and a failure is discovered only after the
program has ended. Patina registers no wakes, login items or alarms for it,
removes the registrations earlier versions made, and keeps recorded media.
Scheduling may return only as an explicit recorder mode on a mains-powered
desktop or Android TV box that passes runtime checks (exact alarms, no Low
Power Standby restriction, unrestricted battery use), holds a sleep assertion,
shows that it is running and reports every job's result.

Record now is offered only where the viewer stays with the capture and the
host can keep it running (#275;
[`record_now`, `recordings_library`](../crates/iptv-presentation/src/capabilities.rs),
[shell gates](../crates/iptv-app/src/wiring/capabilities.rs)):

| Host | Record now | Recordings library |
| --- | --- | --- |
| Android TV | Play bar, control strip, program menu and details, Record key | Always |
| Desktop | Same as Android TV; the computer is kept from idle sleep during capture | Always |
| Android phone and tablet | Play bar (the first control it moves under More), control strip, program menu, Record key; not the details' button | Once a read of the library finds recordings (media or carried-over jobs) |
| iPad | Nowhere | Once a read of the library finds recordings |
| Tizen (bridge and NSH host) | Nowhere | Never |

Every entry point reads the same gate: the play bar, the control strip, the
program menu and details, the Record key (its default binding is removed where
Record now is absent, and the remote editor does not offer it), and Recordings
in the rail and the on-demand browser's navigation. A recording already running
or carried over can still be stopped or canceled from the program menu.

Before a capture starts the runtime checks the library's 32 GiB budget and the
free space for the requested length at 8 Mbit/s
([`check_space`](../crates/iptv-core/src/recording.rs)), then a free provider
connection; a refusal says why. As it starts, the viewer is told what will stop
it ([`record_now_notices`](../crates/iptv-presentation/src/capabilities.rs),
[`capture_limits.rs`](../crates/iptv-app/src/screens/capture_limits.rs)):

| Host | Signal | Told at start | When it happens |
| --- | --- | --- | --- |
| Android TV | Low Power Standby on and Patina not exempt (`PowerManager`, API 33 and 34) | Turning the TV off stops the recording | The screen turning off ends the capture as a partial recording with the reason, and a notification says so |
| Android phone and tablet | `ConnectivityManager.isActiveNetworkMetered` | A metered network can use several GB an hour | — |
| Android phone and tablet, Android 15 and later | The data-sync service's six hours a day | Android stops background recording after six hours | `onTimeout` ends the capture as partial, notifies, and stops the service |
| Desktop | The idle-sleep inhibitor (IOKit assertion, logind or portal inhibitor, `SetThreadExecutionState`) could not be taken | Keep the computer awake | — |

The iPad has no metered-network signal here; it does not record, so nothing is
checked. Android TV uses the `mediaPlayback` foreground-service type for
recording. Phones and tablets use `dataSync` to download media into a local
file. Play Console declarations cover each type used by the release.
[Android foreground-service types](https://developer.android.com/develop/background-work/services/fgs/service-types#media)
· [Play Console foreground-service declarations](https://support.google.com/googleplay/android-developer/answer/13392821).

When you start a recording, Android can ask for notification permission.
Recording can continue if the viewer declines. With notifications
enabled, an unexpected background interruption posts a local alert after
the library saves the outcome. Recordings keeps the reason and any playable
partial media.

While a capture runs on Android, its foreground service is sticky: if
Android kills the process, it restarts the service, which resumes the capture
from what was written. A TV already off under Low Power Standby finalizes
retained media and gives the standby reason without reopening the stream.
Before Android 12 a 120-second exact watchdog alarm
also restarts it. Patina does not ask for exact alarms, and from Android 12 an
inexact alarm may neither come on time nor start a foreground service from
the background, so none is armed there. Nothing restarts a capture after a
reboot or a force stop.

The recorder tells the host whether a capture is running or due
(`Ports::recording_schedule`). On macOS a capture continues after the main
window closes while the process and computer stay running; Windows and Linux
ask before closing ([desktop closing](interaction.md#closing)). See
[architecture](architecture.md) and
[platform installation details](../README.md) for the supported distributions.

Validation combines portable profile/decision tests, native startup/restart
tests, headless control scenarios and native host smoke checks. Real-device
and emulator evidence must remain distinguishable.

The panel timeout rows are Advanced settings on TV and hidden elsewhere.
On phones, tablets and desktops their stored values are ignored, both at
startup and after restoring a backup; fixed defaults apply, extended by the
system recommendation and suspended while assistive technology runs. TV
keeps the stored values. No stored values are deleted or migrated.

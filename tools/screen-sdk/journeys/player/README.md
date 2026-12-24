# Decoded player evidence

Use a fresh synthetic workspace per design. Python 3 and local FFmpeg with
lavfi, libx264, AAC and SubRip are required. These scripts never start Patina.
Run them inside the isolated runner with private HOME and XDG directories.
Only the capture owner runs the codec preflight and serves media in the same
loopback-only namespace as the player.

```sh
python3 -B test_player.py -v
python3 -B fixture.py media
python3 -B verify_media.py media
python3 -B serve.py media > requests.jsonl
```

The generator requires a new directory. Preflight seeks in the generated
Matroska file, compares its frame numbers against HLS segments 32 and 62,
measures both tones and checks the numbered captions. It only tests the
fixture. The server writes its base URL, Unix origin and archive flag on
the first line, then one event per successful GET. Wait for that first line.
Start each live run with a fresh server. At startup 65 seconds are available
and another 115 remain before the clock expires. Import `/channels.m3u` and
its XMLTV guide. The live playlist exposes the latest eight seconds. The
archive starts at the requested Unix second and ends at the earlier of the
requested end and the live edge. Use `--no-archive` for the negative control.
For shows, point the synthetic episode catalog at the same base URL. The
server supplies media only. Episodes 101–104 and 201–204 share the generated
file under `/series/generated-user/generated-pass/101.mkv` and sibling paths.

## Capture contract

Run `python3 -B check.py RANK observed.json` for each design and rank.
File names resolve beside the JSON. Save the original screenshots, actions,
request log and output audio alongside the evidence. Crop each PNG to the
video rectangle without letterboxing. The two rows of bars encode source
frame numbers at 10 fps. Use independent UI readings for icon, progress in
seconds, checked menu items, visible cue numbers and live indicator. The
checker trusts those observations. It does not perform OCR or verify which
app produced the files. A passing synthetic unit test or codec preflight
cannot qualify a design. Missing evidence or a failed check exits nonzero.

### 3 · PLAYER02

Open a saved recording from this channel. Show controls and capture playback,
pause, hold for at least one second, resume and capture again after at least
one second of motion. Record monotonic capture times in seconds. The icon is
the displayed action. The checker allows a constant recording start offset
and less than one second of scrubber rounding. Example input shape follows.

```json
{"captures":[
  {"png":"playing.png","at":0,"progress":5,"icon":"pause"},
  {"png":"paused.png","at":1,"progress":6,"icon":"play"},
  {"png":"held.png","at":3,"progress":6,"icon":"play"},
  {"png":"resumed.png","at":3.3,"progress":6,"icon":"pause"},
  {"png":"moving.png","at":5.3,"progress":8,"icon":"pause"}
]}
```

### 12 · PLAYER05

Capture defaults. Select Japanese audio and English subtitles, reopen the
menus to check both, hide controls and capture two advancing English dialogue
numbers. Advance once within the same season and check the reset. Record
0.5–1 s of steady player output per indicated WAV as mono PCM16 at 8 kHz or
higher. The tones represent language tags, not speech. A null sink without
a captured monitor signal leaves audio unproven. Never substitute demuxed
source tracks for captured player output.

```json
{"requests":"requests.jsonl","captures":[
  {"png":"a.png","episode":101,"audio":"English","subtitles":"Off","cue":null,"wav":"a.wav"},
  {"png":"b.png","episode":101,"audio":"Japanese","subtitles":"English","cue":8,"wav":"b.wav"},
  {"png":"c.png","episode":101,"audio":"Japanese","subtitles":"English","cue":9},
  {"png":"d.png","episode":102,"audio":"English","subtitles":"Off","cue":null,"wav":"d.wav"}
]}
```

### 17 · PLAYER03

Capture live, rewind 30 seconds, then use Go Live. Record fractional Unix
seconds at capture and scrubber position relative to the programme start.
The checker requires ordered live, archive and live media requests matching
the decoded seconds, a 30 ± 1 second picture change and a return within the
live window. A DVR seek cannot substitute for the archive request. If the
app cannot import catch-up metadata or exposes no rewind, report the gap.
The HTTP log alone cannot establish the number of player tune actions.

```json
{"requests":"requests.jsonl","captures":[
  {"png":"live.png","utc":1065,"progress":62,"live":true},
  {"png":"back.png","utc":1067,"progress":32,"live":false},
  {"png":"again.png","utc":1072,"progress":69,"live":true}
]}
```

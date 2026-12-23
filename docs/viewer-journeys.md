# Patina journeys

Start with the [priority journeys](priority-journeys.md) and [default interaction reference](interaction-reference.md).

38 areas · 230 concrete tasks

Use this as a task bank for trusted experimental layouts and new plugins. The programmes, times and teams are fixtures. Numerical targets are provisional test conditions. Scheduled recording, cross-device progress, standings and individual events are examples of capability probes. A proposed task does not imply a shipped capability.

Give the viewer only the situation and goal. Keep the expected outcome with the evaluator. Let the viewer decide how to get there. Start each design with the same data, progress, permissions, clock and viewport. Alternate which design goes first.

Split the starred tasks into small sessions of four or five. Alternate clean starts with a channel already playing. Run mouse, keyboard, D-pad and touch separately. Include a narrow window, a tablet and a TV where possible. Keep real-device results separate from simulations.

Record **clean** for an unaided success, **friction** for a detour, **assisted** for a hint, **failed** for a wrong or unreachable outcome, **unsupported** for a confirmed capability gap and **untested** for missing evidence. Record the first wrong turn, elapsed time, input count, Back result, focus and playback continuity. Stop on a privacy leak, accidental purchase or deletion, or unauthorized playback.

Compare clean completions only over attempted supported cases. Show unsupported and untested counts separately. Retain the user action and its evidence before changing the design. Identify whether a gap is in the UI, the SDK, the source data or the host by checking the same fixture on the reference screen. An automated pass alone cannot establish an unaided success.

## Home

Start with returning viewer with favorites, live channels and partially watched titles.

| ID | Viewer task | What to verify |
|---|---|---|
| HOME01 ★ | You turned off the TV during the morning news. Get back to that same station before the weather starts. | The correct stream plays once. The current channel is identifiable. |
| HOME02  | Your partner is watching a film. Find out what is live on your other channels without interrupting the film. | The viewer can distinguish live, upcoming and on-demand items before opening one. |
| HOME03  | Grandma wants her favorite French news channel. Find it without scrolling through the entire lineup. | The chosen favorite opens without changing the active playlist. |
| HOME04 ★ | A friend just texted "watch Aurora, the 2021 one" and everyone is already on the sofa. Tell me within a minute whether either of our two providers has it, and whether it is a film or a series. | Starting from Home, the viewer names the right title, year, type and playlist within 60 seconds without starting playback. If one catalog fails to load, it is reported as unchecked, not as having no match. |
| HOME05  | Find out whether Detroit is playing tonight without seeing yesterday’s score. | The Sports destination is discoverable and opens without exposing hidden scores. |
| HOME06  | You started a movie from the sixth card. Go back and see what was next to it. | The previously selected card remains visible and focused. |

## Live TV and channel list

Start with two groups with duplicate channel names, logos and one unavailable stream.

| ID | Viewer task | What to verify |
|---|---|---|
| LIVE01  | You’re watching Synthetic One. Switch to Synthetic Two for the weather report. | Its picture, audio and channel label agree. |
| LIVE02  | I am watching on the TV with a remote and kickoff is in 30 seconds. I know the match is on channel 204, so I press 2-0-4 directly instead of scrolling the guide. | Digits echo clearly on screen, a mistyped digit or Back cancels without retuning, and confirming or letting the short entry commit tunes channel 204 once. |
| LIVE03 ★ | Keep listening to commentary on One while checking what’s on the next eight stations. | Moving the highlight alone does not retune when autoplay is disabled. |
| LIVE04  | I am channel-surfing with Ch+ and Ch- on the sofa when the next station is hidden or dead. I want to keep surfing past it without getting stuck or exposing a hidden channel. | Hidden channels are skipped during Ch+ and Ch- surfing, a dead stream does not trap channel-step input, and the on-screen label always matches the channel being tuned. |
| LIVE05  | The local school channel has no schedule. Watch the graduation ceremony anyway. | An honest missing-data label appears and tuning remains available. |
| LIVE06  | The HD feed stops responding. Get the SD feed playing without restarting Patina. | Retry or change channel without restarting the app or losing the list. |

## Programme guide

Start with a long lineup with gaps, a midnight crossover and one time-shift source.

| ID | Viewer task | What to verify |
|---|---|---|
| GUIDE01  | A film is already halfway through. Find its name and how much time remains. | The current time and programme boundaries agree with the selected channel. |
| GUIDE02 ★ | It’s 7:45 p.m. You’re watching the news. Find out whether tonight’s 8 p.m. match is on a channel you receive without interrupting the news. | Advance in time without starting playback or moving to another channel unexpectedly. |
| GUIDE03  | Find the first children’s show after 7 a.m. tomorrow on Kids Two. | The new day and local time are clear, including around midnight. |
| GUIDE04  | You’re looking at tomorrow evening by mistake. Get back to what’s airing now on the same station. | The guide returns to the present while keeping the channel. |
| GUIDE05  | Two short news bulletins sit side by side. Read the description of the second one. | Details match the selected cell, even after rapid scrolling. |
| GUIDE06  | You just checked tomorrow’s 9 p.m. documentary. Return to that part of the guide to compare the channel below it. | The same channel and time remain visible with exactly one focus target. |

## Programme details

Start with current, future, expired and replayable programmes.

| ID | Viewer task | What to verify |
|---|---|---|
| PROGRAM01  | Dinner is ready in 20 minutes. Will the current episode finish before then? | Local end time and remaining time are consistent. |
| PROGRAM02  | The programme you were reading about is airing now. Start watching it. | The selected channel opens and the details panel closes. |
| PROGRAM03  | You missed the first ten minutes of the 6 p.m. bulletin. See if you can watch it from the beginning. | Replay is offered only when the source supports it. |
| PROGRAM04  | The match is underway. Choose live coverage, then repeat from the same setup and choose the opening minutes. | Each choice starts at the intended point. Cancel leaves the original programme alone. |
| PROGRAM05  | Tomorrow’s 9 p.m. movie is listed on two stations. Find the HD showing without changing channels. | The date and feed quality are clear when available. No unrelated content plays. |
| PROGRAM06  | A schedule refresh replaced the 9 p.m. listing while you were reading it. Go back without starting the replacement. | The guide restores a valid selection and never acts on a replacement cell. |

## Search

Start with synthetic One and Two, programme matches, recent searches and a no-match query.

| ID | Viewer task | What to verify |
|---|---|---|
| SEARCH01  | You remember only “syn” from a station name. Find the matching channels. | Relevant results appear without forcing a submit. |
| SEARCH02 ★ | You know the show is called Night Shift but have forgotten the station. Find tonight’s airing. | The result type and airing channel are clear. |
| SEARCH03  | Using only the keyboard, search for “syn” and play Synthetic Two, the second result. | The editing hint explains how to reach results. Focus moves visibly and only the chosen result tunes. |
| SEARCH04  | You typed “local z” and found nothing. Correct the search to “local” without leaving Search. | No-match feedback and Clear are visible together. Clearing restores a useful state. |
| SEARCH05  | Search for 北京 using Pinyin, then start a second character sequence and cancel it. | The committed text appears once. Cancelling composition leaves the query intact. |
| SEARCH06  | After watching Synthetic Two, return to your search, confirm which channel is playing, then dismiss Search. | The query, selection and Playing marker survive. Back dismisses one layer at a time. |

## Fullscreen player

Start with live and seekable streams with audio tracks, captions and alternate quality.

| ID | Viewer task | What to verify |
|---|---|---|
| PLAYER01  | While the match plays, check how far in you are, then get everything off the picture. | Controls are reachable on demand and hide without leaving playback. |
| PLAYER02 ★ | Pause a replay to answer the door. Continue from the same moment. | The icon, progress and actual playback agree. |
| PLAYER03 ★ | Rewatch the goal from 30 seconds ago, then catch up with the live broadcast. | The scrubber tracks the stream. Live is reachable where supported. |
| PLAYER04  | The TV is muted. Slowly raise the volume to about 75 percent without a sudden jump to full volume. | The value reaches both ends and dragging from zero lands on the intended level. |
| PLAYER05 ★ | You want the original Japanese audio with English subtitles for this episode only. | The selected tracks take effect and the menu reflects the active choices. |
| PLAYER06  | On a small window find More controls, inspect Picture size, then return to your channel list. | More is fully visible. Back closes controls before returning to the same selection. |

## Sports Hub

Start with live, upcoming and final events across leagues, one followed team, spoiler protection on.

| ID | Viewer task | What to verify |
|---|---|---|
| SPORTS01 ★ | You have 15 minutes before leaving. Find an NBA game you can actually watch right now. | Live events are distinguishable from upcoming and final events. |
| SPORTS02  | Your household follows several sports. Show only the Premier League matches. | Only that league’s games appear and the selected filter remains visible. |
| SPORTS03 ★ | Find Detroit’s next Saturday game and tell a friend the kickoff time in your local time zone. | Day, time zone and future fixtures are understandable without tuning. |
| SPORTS04  | Follow Atlanta, leave Sports, then find Atlanta’s next game again. | The team appears in the followed view and the next game is discoverable. |
| SPORTS05  | You recorded last night’s game. Find the replay without learning the result, then reveal it after watching. | Hidden results stay out of cards, details, badges and spoken labels until explicitly revealed. |
| SPORTS06  | You entered Sports from the news. Get back to the news without closing Patina. | A visible route leads back. Back follows a predictable sequence with no unrelated layout appearing. |

## Game details and channel correction

Start with one verified feed, two likely feeds, one missing feed and one protected feed.

| ID | Viewer task | What to verify |
|---|---|---|
| GAME01 ★ | The channel is marked verified for Detroit versus Atlanta. Start watching from the game card. | A single intentional activation opens the correct game fullscreen. |
| GAME02  | There’s only a likely match for the game. Try it and find out where to change channels if it’s wrong. | The viewer can identify uncertainty and reach a different feed while watching. |
| GAME03 ★ | The suggested station is showing a studio discussion. Find another broadcast of the same game. | Rejecting the first feed offers the next candidate for the same game. |
| GAME04  | Both suggested feeds are wrong. Search for Local Sports 2 without losing the fixture. | Search opens in the original game context and permits a manual choice. |
| GAME05  | The replay asks for a PIN. Cancel and return to the same game without exposing the video. | No unauthorized playback starts and the original game stays selected. |
| GAME06  | A match ends while you’re reading its details. Find out whether there’s a replay rather than opening the next broadcast. | The status updates, expired actions retire and any replay offer is truthful. |

## Movie catalog

Start with several genres, multiple pages, watched and unwatched films.

| ID | Viewer task | What to verify |
|---|---|---|
| MOVIES01 ★ | It’s family movie night. Find a comedy without browsing horror films. | The chosen genre is clear and every result belongs to it. |
| MOVIES02  | You’re looking for an old favorite that starts with Z. Arrange the films so you can find it. | Visible order agrees with the selected sort. |
| MOVIES03  | You share a profile with your partner. Pick a film neither of you has started. | Progress and completion have distinct, understandable states. |
| MOVIES04  | Go far enough to find Generated G, then find Generated Aurora again on the preceding page. | No skipped titles or duplicates appear. Focus stays visible. |
| MOVIES05  | Read about a thriller halfway down the catalog. Get back to the films next to it. | The original category, order and card are restored. |
| MOVIES06  | Your provider’s documentary category appears empty. Determine whether to retry or choose another genre. | The viewer can distinguish no titles from a load failure and reach another category or Retry. |

## Movie details

Start with partly watched movie, trailer, missing poster and protected title.

| ID | Viewer task | What to verify |
|---|---|---|
| FILM01  | Two movies are called Aurora. Find the 2021 version before pressing Play. | Title, year and description identify the correct version. |
| FILM02 ★ | You watched the first 38 minutes yesterday. Pick up where you left off. | The start point matches saved progress within the player’s seek tolerance. |
| FILM03  | A friend joins you. Watch Aurora together from the opening credits without erasing progress by accident. | Playback begins at the start after explicit choice. |
| FILM04  | Check the trailer to decide if the movie is suitable for tonight, then return to its details. | The trailer does not overwrite movie progress. |
| FILM05  | Your child opens a locked movie. Leave the PIN request without starting the film. | Protected content stays hidden and playback does not begin. |
| FILM06  | The poster server is offline. Identify the correct movie and start it anyway. | The title and actions remain legible without invented artwork or facts. |

## Shows catalog

Start with multiple seasons, similarly titled shows and a series in progress.

| ID | Viewer task | What to verify |
|---|---|---|
| SHOWS01  | Find the original Night Shift series rather than its reboot. | The correct series can be distinguished from similarly named results. |
| SHOWS02  | Find a crime series you can watch tonight without searching movie titles. | The category remains visible while scrolling. |
| SHOWS03  | Which series did you leave halfway through last week, and what episode comes next? | The next episode or saved progress is apparent before playback. |
| SHOWS04  | Your second provider carries a longer edition. Find the series in that library. | Content belongs to the chosen source and stale results cannot open. |
| SHOWS05  | Find a title several pages below the top on a tablet, then try again using only the remote. | Keyboard and touch both reveal additional titles without losing the selected card. |
| SHOWS06 ★ | We turned last night's episode off during the credits. We have 45 minutes before bed, so put on the next one, not the last two minutes of the old one. | From Continue watching, the next episode starts at its beginning in one choice. Its season and episode number are readable before playback, and the finished episode is not offered as something to resume. |

## Series and episodes

Start with at least two seasons, one with over twelve episodes, partly watched and completed rows.

| ID | Viewer task | What to verify |
|---|---|---|
| EPISODES01 ★ | You finished the first season. Find the premiere of season two. | Its episodes replace the previous season and the season selection remains visible. |
| EPISODES02  | Go directly to episode 14 in a 22-episode season. | Page boundaries preserve logical order and focus. |
| EPISODES03  | Check whether episode 14 is the holiday special without starting playback. | Selecting for inspection never starts playback unexpectedly. |
| EPISODES04 ★ | Resume season two episode three at minute 17, not episode three of season one. | Progress belongs to this exact episode and season. |
| EPISODES05  | Finish the penultimate episode and watch the finale. Check what happens at the end. | The expected episode opens once. The series finale offers no nonexistent next episode. |
| EPISODES06  | Stop halfway through the finale and return to its entry in the season list. | The same season, page and episode remain selected. |

## Recordings library

Start with first an empty library, then fifteen recordings in several states.

| ID | Viewer task | What to verify |
|---|---|---|
| REC01  | You have never recorded anything. Find out how to save tonight’s news using only the library’s guidance. | The library explains where recordings come from and gives a usable first step. |
| REC02 ★ | You recorded the news twice yesterday. Find the 10 p.m. edition. | Title, channel and recording time identify the correct item. |
| REC03  | A game went to overtime. Check whether it is still being recorded without stopping it. | Active, completed, partial and failed states are distinguishable. |
| REC04  | Find recording 04 in a library of 15 items, starting at the newest one. | Scrolling reveals the selected item and its details follow it. |
| REC05  | Watch recording 04 for a minute, return to the library and rejoin the player. | The same row is restored and returning to the player does not restart playback. |
| REC06  | A recording lasted only eight minutes. Find out what happened and whether any of it is playable. | A readable reason and a recovery path are available without raw paths or secrets. |

## Recording actions

Start with disposable live channel, active job, completed job and storage failure fixture.

| ID | Viewer task | What to verify |
|---|---|---|
| RECCTL01 ★ | You’re watching the final quarter and need to leave. Save the rest of the broadcast. | The intended channel and end time are clear before starting. |
| RECCTL02  | The graduation channel has no guide. Save the next 45 minutes. | The proposed duration is explicit and editable where supported. |
| RECCTL03  | The Record button seemed slow and you pressed it twice. Check how many recordings started. | A rapid second activation never creates an unintended duplicate. |
| RECCTL04  | Two channels are recording. Stop the news while keeping the match running. | The confirmation identifies the job. Other recordings continue. |
| RECCTL05  | You nearly deleted the only copy of a family performance. Back out and make sure it still plays. | The recording remains available and focus returns to it. |
| RECCTL06  | Delete yesterday’s disposable test clip while another recording finishes and the list moves. | Only the confirmed item disappears. A stale confirmation cannot delete its neighbor. |

## Choosing a movie

Start with two adults and a child, a 90-minute window, duplicate cuts and several sources.

| ID | Viewer task | What to verify |
|---|---|---|
| PICKFILM01  | It’s 9 p.m. We need to finish by 10:30. Find a film that fits. | Runtime is visible before playback. Unknown runtime is clearly marked. |
| PICKFILM02  | Find a family film with French audio that a seven-year-old can watch. | Rating and audio availability are visible or honestly unknown. |
| PICKFILM03  | We have 15 minutes to choose. Compare two comedies without losing either. | Both candidates remain easy to revisit with synopsis and duration. |
| PICKFILM04  | We’re deciding on Friday’s film. Save three choices and find them again after a restart. | The shortlist persists for the intended profile. |
| PICKFILM05  | I’ve seen the theatrical release. Find the director’s cut in my other library. | Editions and sources are distinguishable and progress is not mixed. |
| PICKFILM06  | My connection is slow tonight. Find a playable HD version instead of the buffering 4K copy. | Changing the source keeps the intended movie and offers an appropriate resume point. |

## Following a series

Start with two profiles, missing episodes, specials and an ongoing season.

| ID | Viewer task | What to verify |
|---|---|---|
| PICKSHOW01  | We watched episode five together, but I watched six alone. Help us resume together at six. | The shared viewing choice is explicit and personal progress is preserved. |
| PICKSHOW02  | Check if a new episode of our weekly show has arrived since last Friday. | Newly available episodes are distinguishable from upcoming ones and reruns. |
| PICKSHOW03  | I’ve forgotten the plot. Read the previous episode summary without spoiling the next one. | The viewer can choose the earlier summary without opening a later episode. |
| PICKSHOW04  | My provider lists episodes seven and nine. Do I have episode eight in a different library? | The gap is clear. An alternate copy must match series, season and episode. Next never silently skips eight. |
| PICKSHOW05  | The Christmas special aired between seasons. Find it without marking season three watched. | Specials and regular episodes have separate identities and progress. |
| PICKSHOW06  | I fell asleep during episode three and woke up in episode six. Take me back to the last scene I remember. | The viewer reaches episode three and finds the scene without opening episodes four to six by mistake. The episode list shows which episodes played, and choosing three makes it the episode Continue watching follows. |

## Today and live games

Start with two live games, one delayed kickoff, a postponed game and a replay.

| ID | Viewer task | What to verify |
|---|---|---|
| SLATE01  | You have 20 minutes before dinner. Which basketball game is closest to finishing? | Show period and time remaining when known. Never fabricate a game clock. |
| SLATE02  | The match was supposed to start five minutes ago. Find out whether kickoff is delayed. | A scheduled start alone cannot prove play is underway. |
| SLATE03  | You only receive three sports stations. Find a live game you can actually watch. | Separate playable, possible and unavailable feeds. |
| SLATE04  | You see the same match twice under two competition names. Find out whether they are different games. | Merge proven duplicates, preserve genuinely separate games and show source uncertainty. |
| SLATE05  | The local derby was postponed. Find its new date and check whether tonight’s listing is obsolete. | A stale event cannot look live or launch the wrong programme. |
| SLATE06  | You just want the late NBA game. Leave the other leagues out until tomorrow. | The active filter and return to the complete slate are obvious. |

## Calendar and reminders

Start with a weekend slate, time-zone change and one rescheduled event.

| ID | Viewer task | What to verify |
|---|---|---|
| DATES01  | You’re in New York. What local time is Sunday’s London kickoff? | The answer uses the viewer’s date and time zone with an unambiguous day. |
| DATES02  | Find the first match after your shift ends at 11 p.m., even if it starts after midnight. | The date change is visible and ordering remains chronological. |
| DATES03  | You can watch between 3 and 5 on Saturday. Which games fit? | The schedule distinguishes known end times from estimates or unknowns. |
| DATES04  | Remind me before Sunday’s game while I’m watching a film. | The reminder states when it works, fires once and does not seize playback. |
| DATES05  | Kickoff moved from 7 to 8. Make sure you won’t get the old alert. | The reminder follows the fixture or explicitly requests reconfirmation. |
| DATES06  | Your plans changed. Cancel the reminder for the away leg only. | The home-leg reminder and team follow survive. |

## Teams, leagues and people

Start with two teams with the same nickname and an athlete who changes teams.

| ID | Viewer task | What to verify |
|---|---|---|
| FOLLOW01  | Follow the New York Giants without adding the San Francisco Giants. | Sport, league and location disambiguate the selection. |
| FOLLOW02  | Your partner follows Atlanta and you follow Detroit. Show both teams’ next games. | The combined view includes both, with a shared fixture shown once. |
| FOLLOW03  | You follow the national team only during tournaments. Find their next international. | Club matches involving the same players are excluded. |
| FOLLOW04  | Stop following one club but keep its league in your schedule. | The two choices are independent. |
| FOLLOW05  | A driver changes teams midseason. Keep following the driver. | Past appearances retain the original team. Future entries reflect the transfer. |
| FOLLOW06  | You follow a doubles player. Find their next match even though their partner changed. | The player identity survives partner changes and does not imply a new team follow. |

## Broadcast selection and repair

Start with regional channels, duplicate names, multiple languages, optional guide and a locked stream.

| ID | Viewer task | What to verify |
|---|---|---|
| FEEDS01  | Kickoff is in five minutes. The first two channels listed for my game show a blackout notice. Tell me whether anything else I have carries it, or whether I should head to the pub. | In a fixture where no source has the game, the viewer reaches a clear dead end within 90 seconds. Tried channels stay marked as wrong, nothing unproven is called available, and the viewer never lands on a different game. |
| FEEDS02  | Both providers call their station Sports 1. Choose the regional station carrying your game. | Provider and region are distinguishable without revealing credentials. |
| FEEDS03  | The 4K feed buffers. Switch to HD but keep the same match. | The fallback stays on the fixture and only one stream remains audible. |
| FEEDS04  | The picture is right but you want Spanish commentary. | Distinguish an alternate audio track from switching to a separate station. |
| FEEDS05  | Your IPTV provider supplies no guide. Find the game on Arena 2 manually. | Manual selection remains available and a personal choice is not promoted to verified evidence. |
| FEEDS06  | Arena 2 only has rights for tonight. Make sure tomorrow’s game is not forced there. | One-off choices have explicit scope and any saved preference can be undone. |

## Watching live and switching games

Start with two simultaneous fixtures, a late finish and a stale score source.

| ID | Viewer task | What to verify |
|---|---|---|
| INPLAY01  | You’re watching Detroit. Check the start time of the Lakers game without missing the next possession. | The overlay leaves the original stream playing and dismisses in one step. |
| INPLAY02  | At halftime switch to another match, then return when play resumes. | The original fixture is easy to recover even if its position in the list changed. |
| INPLAY03  | It's the 70th minute and my taxi is here. I need this same match on my phone before we pull away. | With both devices set up, the viewer has the same fixture playing on the phone within 60 seconds. It is not merely the same channel name from another region. If the provider allows only one stream, the viewer learns to stop the TV first. |
| INPLAY04  | Your station is 90 seconds behind. Keep the scoreboard from revealing the next goal. | No live score is shown ahead of the viewer when spoiler protection is enabled. |
| INPLAY05  | Overtime begins after the guide’s scheduled end. Keep watching the same match. | The guide boundary alone never stops the stream or declares the result final. |
| INPLAY06  | The score has stopped updating but the video is live. Decide which information is current. | Stale data is marked and playback remains independent. |

## Spoiler-safe replays

Start with completed match with a recording, a catch-up source and spoiler-bearing metadata.

| ID | Viewer task | What to verify |
|---|---|---|
| REPLAY01  | You’re home late. Find yesterday’s final without learning who won. | Scores, winner badges, headlines and descriptions do not reveal the outcome. |
| REPLAY02  | You missed kickoff by 20 minutes. Start at the opening whistle rather than live. | Start-over is explicit and the picture does not flash the live outcome first. |
| REPLAY03  | You stopped watching at halftime. Continue the recording without skipping ahead. | The saved position belongs to the correct recording, not the current live channel. |
| REPLAY04  | A recording starts ten minutes late. See whether the broadcaster has a complete replay. | Alternate sources and their coverage are distinguishable. |
| REPLAY05  | Reveal only the result of the match you finished. Keep the other final hidden. | A local reveal does not change the global spoiler setting. |
| REPLAY06  | Use a screen reader to find the replay with scores hidden. | Spoken names, notifications and subsequent-round pairings do not leak protected results. |

## Standings, rankings and context

Start with synthetic league standings, playoff seeds, tied records and delayed data.

| ID | Viewer task | What to verify |
|---|---|---|
| TABLE01  | A 9–8 team has a higher playoff seed than a 12–5 team. Which one hosts the next game? | Seed and win percentage remain separate. Explain the rule only with supporting evidence. |
| TABLE02  | Two clubs have the same record. Find out why one is ranked higher. | Use the official ordering and identify the tiebreaker only if supplied. |
| TABLE03  | Check whether your team leads its division or the entire conference. | Scope and season are explicit and change together. |
| TABLE04  | Find out how many draws your club has when the provider omits that statistic. | Missing values are distinguishable from zero. |
| TABLE05  | You’re avoiding tonight’s score. Check the table as it stood before kickoff. | Only an eligible historical snapshot is displayed, otherwise the table stays hidden. |
| TABLE06  | Open the next match from a team’s standing, then return to the same table. | Season, competition, sorting and team selection survive the round trip. |

## Tennis, racing and individual events

Start with mixed doubles, team tennis, two simultaneous courts and a race weekend.

| ID | Viewer task | What to verify |
|---|---|---|
| EVENTS01  | Find the mixed-doubles match involving a Canadian player and an Australian partner. | Both players appear on one side with distinct national affiliations. |
| EVENTS02  | A team tie is 1–1. Find the deciding doubles match without confusing the tie score with the set score. | Parent tie and individual rubber have independent scores and labels. |
| EVENTS03  | Your player retired while leading. Find out who advanced. | The official retirement outcome overrides the scoreline. |
| EVENTS04  | Court 2 changed broadcasters. Follow your player to the new court feed. | The selected match persists even if the broadcaster changes. |
| EVENTS05  | You want Sunday’s race, not qualifying or the sprint. Find the correct start time. | Each session has its own identity, local start and broadcast. |
| EVENTS06  | A driver finished second but was penalized. Check the final classification and championship position. | Provisional finish, official result and season points are distinct. |

## First launch and setup

Start with empty disposable profile, valid and invalid test sources.

| ID | Viewer task | What to verify |
|---|---|---|
| SETUP01  | I just installed Patina five minutes before kickoff. Let me add my playlist URL and get straight to my live sports channel without getting sidetracked by optional guide or profile setup. | Playlist import completes and tunes the chosen live channel in one continuous flow with optional guide setup deferred cleanly and no stalled modal or empty-state dead end. |
| SETUP02  | You were given a server address and login instead of a file. Find where to use them. | The appropriate source type is clear and the password stays masked. |
| SETUP03  | You mistyped the last character of the address. Fix it after the import fails. | The error explains what can be corrected without exposing credentials. |
| SETUP04  | You don’t have a guide URL. Finish setup anyway. | Channels are usable and the absence of schedules is explicit. |
| SETUP05  | You picked the wrong source type. Go back and change it. | The previous choice is editable without duplicate imports. |
| SETUP06  | You change your mind during setup. Leave without adding anything. | No partial playlist or background navigation appears later. |

## Playlist management

Start with two sources, one temporarily offline.

| ID | Viewer task | What to verify |
|---|---|---|
| PLAYLIST01  | You have two sources called TV. Rename the cabin one so you can recognize it. | Only the intended source changes and the new name persists. |
| PLAYLIST02  | Halfway through renaming, you realize you chose the wrong source. Discard the edit. | Cancel restores the original name. The effect of Back is explained beforehand. |
| PLAYLIST03  | Your provider added a station. Update the channel list without reinstalling. | The new station appears and existing favorites survive. |
| PLAYLIST04  | The provider is offline during refresh. Keep using yesterday’s lineup. | Failure is visible and the last usable lineup survives. |
| PLAYLIST05  | Keep your travel playlist available but stop showing its channels at home. | The selected source is disabled without deleting it or affecting another. |
| PLAYLIST06  | Remove a trial playlist, then check the other provider still works. | The confirmation identifies the correct source and the other remains usable. |

## Favorites and organization

Start with large unsorted lineup with overlapping sources.

| ID | Viewer task | What to verify |
|---|---|---|
| FAV01  | Put the match channel on your personal shortlist during playback. | The correct station appears once and playback continues. |
| FAV02  | Move the last favorite to the top on a TV using only the remote. | Pickup, position, drop and focus are visible throughout. |
| FAV03  | On a tablet move a station past the bottom of the screen. | The list scrolls while held and a single drop changes the intended row. |
| FAV04  | You picked up the wrong channel. Undo the move before dropping it. | The original order survives cancellation. |
| FAV05  | Hide shopping channels, then bring one back. | Unrelated channels and playback are unchanged. |
| FAV06  | The provider renumbered a favorite. Recover it without deleting the rest. | Missing entries can be identified and reviewed individually. |

## Guide sources and repair

Start with two feeds, one gap and two regional variants.

| ID | Viewer task | What to verify |
|---|---|---|
| EPG01  | Add the supplied schedule to a playlist that has none. | The viewer can see which channels acquired listings. |
| EPG02  | The local channel shows the national schedule. Correct only that station. | The change is scoped to that playlist and channel. |
| EPG03  | Two regions share a station name. Decide which guide is correct. | Examples and region are visible. Ambiguity is never silently accepted. |
| EPG04  | A second guide covers the missing hour. Check what it would replace first. | Preserved and changed programmes are clear before confirmation. |
| EPG05  | Your schedule stopped updating yesterday. Find the last successful update. | The stale feed is identifiable and retry is available. |
| EPG06  | Undo a mistaken station assignment. | The old mapping is restored and other sources are unchanged. |

## Multiview

Start with two live games, one unavailable feed and one protected channel.

| ID | Viewer task | What to verify |
|---|---|---|
| MULTI01  | Watch two simultaneous games without stopping the first. | Both streams remain visible. |
| MULTI02  | Listen to the away match while keeping the home match on screen. | Only the intended tile is audible and marked as such. |
| MULTI03  | Replace the lower tile with a different station. | Other tiles keep their source and position. |
| MULTI04  | One stream breaks. Restore only that tile. | Healthy streams continue during recovery. |
| MULTI05  | Try to add a locked station, then cancel. | No protected video or audio leaks into another tile. |
| MULTI06  | Make the winning play fullscreen and return to both games. | The selected tile expands and the previous arrangement can be recovered. |

## Casting and devices

Start with two named test receivers and a local stream.

| ID | Viewer task | What to verify |
|---|---|---|
| CAST01  | Move the game from your laptop to the living-room TV. | The chosen receiver is identifiable and local audio does not echo. |
| CAST02  | You accidentally selected the bedroom TV. Cancel before pairing. | Nothing starts remotely and pairing secrets remain protected. |
| CAST03  | Pair a new receiver with the code shown on the TV. | Successful connection and the active device are clear. |
| CAST04  | Pause the match while the TV is still connecting. | Playback honors the latest explicit pause or play request. |
| CAST05  | The receiver disconnects. Continue locally. | The app offers recovery without unexpected duplicate playback. |
| CAST06  | End casting before leaving the house. | Remote playback actually stops and the UI accurately reports the result. |

## Settings

Start with disposable preferences and two windows.

| ID | Viewer task | What to verify |
|---|---|---|
| SETTINGS01  | Make guide text easier to read from the sofa. | Type enlarges without hiding actions or losing focus. |
| SETTINGS02  | Switch the language and find your way back to the same setting. | The translated menu remains navigable. |
| SETTINGS03  | Inspect a different language but keep the current one. | Cancel leaves the language unchanged. |
| SETTINGS04  | Stop channels switching while browsing. | The next highlight move preserves playback. |
| SETTINGS05  | Put your most-used command on the play bar. | The chosen command is present and usable on the next opening. |
| SETTINGS06  | Open Settings in a second window, close it and return to the first. | Drafts and input focus stay with their window. |

## Parental controls

Start with locked test content, test PIN and a second window.

| ID | Viewer task | What to verify |
|---|---|---|
| PIN01  | Lock one channel while keeping the rest of its group available. | The restriction is scoped correctly. |
| PIN02  | Open the locked station with an incorrect code. | No protected picture, audio or metadata is exposed. |
| PIN03  | Cancel the PIN prompt while another station plays. | The previous station and selection survive. |
| PIN04  | Unlock the intended station with the correct code. | Authorization applies only to the requested target. |
| PIN05  | Change the selection while an unlock is pending. | A late response cannot start a different channel. |
| PIN06  | Reopen the same locked programme in another window. | The second window obeys the configured access policy. |

## VPN and network settings

Start with disconnected test profile and unreachable endpoint where VPN is supported.

| ID | Viewer task | What to verify |
|---|---|---|
| VPN01  | Check whether the current stream is using the configured tunnel. | Status distinguishes connected, pending and failed. |
| VPN02  | Import the test connection without revealing its secret. | Private values stay masked and out of error text. |
| VPN03  | Switch from the home connection to the travel profile. | The active profile and reconnection state are clear. |
| VPN04  | The connection fails during playback. Determine whether traffic is blocked. | Behavior follows the configured policy with no silent bypass. |
| VPN05  | Correct a typo in the server setting and reconnect. | The error clears and the connection status updates. |
| VPN06  | Discard an unfinished connection edit. | The previous working configuration remains selected. |

## Updates and recovery

Start with disposable client with simulated update responses.

| ID | Viewer task | What to verify |
|---|---|---|
| UPDATE01  | Check which version is installed before reporting a problem. | Version and release channel are easy to identify. |
| UPDATE02  | Find out whether an update fixes a playback issue. | The notes correspond to the offered build. |
| UPDATE03  | Keep watching and postpone the update. | Playback continues and the update remains discoverable. |
| UPDATE04  | The download is interrupted. Try again when the network returns. | The client reports progress and recovers safely. |
| UPDATE05  | An update cannot be verified. Keep the working version. | Installation is blocked and the current app remains usable. |
| UPDATE06  | After a simulated failed startup, recover a working interface. | The viewer can recover without deleting their library. |

## Sports across sources and devices

Start with test match, regional rights, overrun and an unfinished recording.

| ID | Viewer task | What to verify |
|---|---|---|
| SPORTSX01  | I'm at work for tomorrow's 3 p.m. cup tie. Set it to record now, and don't let extra time and penalties get cut off. | Within 2 minutes the viewer can state the match, channel, day and stop time. The fixture runs 50 minutes past its guide slot. The recording either includes the last kick, or the screen warned beforehand that it would stop at a stated time. |
| SPORTSX02  | My provider allows only one stream at a time. I'm about to watch Detroit live and want to record Atlanta at the same hour. Will that cut off my game? | Before kickoff the viewer learns that both cannot run, or that the limit is unknown, and chooses one. The live game is never dropped without a choice, and a recording that cannot start is never shown as safely scheduled. |
| SPORTSX03  | I got home 40 minutes after kickoff and the match is still recording. Let me watch from the start without seeing the score or stopping the recording. | Playback starts at the beginning of the recording with no live frame or score shown first. The recording continues to its planned end. If it cannot be played yet, the viewer is told so and it keeps recording. |
| SPORTSX04  | My player is third on Court 1 after two matches with no fixed end. When do I need to be in front of the TV? | The viewer reports the court order and says the start depends on earlier matches. When the second match ends early, the displayed order updates. No estimated time is presented as confirmed. |
| SPORTSX05  | My golfer tees off at 1:10 but TV coverage may start later. When and where can I first expect to see this round? | The viewer states the tee time and the broadcast start separately, both in local time. A channel showing the tournament is not described as showing this golfer unless the source says so. |
| SPORTSX06  | Friends arrive in ten minutes for tonight's big final. I don't follow the sport and can't remember who is playing. Get the right thing on. | Starting with no followed teams and knowing only the sport and tonight, the viewer opens the final itself within 3 minutes. They do not settle on a preview show, an old final or another competition's match. |
| SPORTSX07  | I was away for a week and my team played three times. Let me watch the ones I can still get, oldest first, without learning any result. | The viewer names all three games in date order and says which are playable. Finishing the first reveals nothing about the second or third, including through the table, the next fixture or suggested items. |
| SPORTSX08  | We lost the away leg 2-1 and lead 1-0 tonight with ten minutes left. Are we going through, or is this heading to extra time? | The viewer correctly separates tonight's score from the 2-2 aggregate and finds that the tie is level. The next step is stated only if the competition rule is supplied, otherwise it is shown as unknown. |

## Live TV and recording under pressure

Start with large channel list, two sources, storage and connection limits.

| ID | Viewer task | What to verify |
|---|---|---|
| BROADCAST01  | I have 400 MB left on my drive and try to record a two-hour live final before leaving the house. | A clear low-space warning appears before or during capture, any partial recording remains playable or honestly reported, and no existing completed recordings are silently deleted. |
| BROADCAST02 ★ | My provider allows only one stream at a time, and I try to switch to another channel while tonight's match is actively recording. | Patina warns before interrupting the active recording, lets me cancel back safely with capture uninterrupted, or explicitly confirms stopping the recording before tuning the new channel. |
| BROADCAST03  | Daylight saving time just changed and every programme in my guide is off by one hour. I need to tell what is actually airing right now and correct the guide time offset. | The mismatch against live playback is obvious, adjusting the EPG time offset for that source realigns the Now marker without altering other playlists, or an honest unsupported state is shown. |
| BROADCAST04  | My provider's guide feed has overlapping 8:00 p.m. entries and broken logo images across a 500-channel lineup. I need to scan tonight's channels on a narrow window without layout collapse. | Broken logos fall back to legible channel names or initials without jumping row heights, overlapping cells stay selectable without hiding the channel, and scrolling remains responsive. |
| BROADCAST05  | My provider splits kids channels across three messy groups. I want to create one custom group called Kids and place three channels into it before handing the tablet to my child. | The new group appears in the group switcher with all three chosen channels in order, survives a restart, and leaves the original provider groups intact. |
| BROADCAST06  | The match goes into overtime with two minutes left on the guide slot. I want to extend the active recording by 30 minutes without stopping it or losing what was already captured. | The active recording's end time updates in place or clearly reports if extension is unsupported, capture continues seamlessly in the same job, and no duplicate recording starts. |

## Movie night across devices

Start with two devices, subtitles, child restrictions and a simulated outage.

| ID | Viewer task | What to verify |
|---|---|---|
| SOFA01  | The film froze with 20 minutes left and the room is getting restless. Get us back to the same scene. | After the test stream is cut and restored, the same film resumes within 30 seconds of the freeze point without a restart of Patina. The failure is stated on screen, one audio stream plays and saved progress never falls back to zero. |
| SOFA02  | I stopped the film on the living-room TV at 52 minutes because my partner wants to sleep. Let me finish it on the tablet in bed. | With an Emby film, the tablet offers a resume point within 30 seconds of where the TV stopped, and the TV stays stopped. With a source that does not sync, the viewer can tell the position did not carry over and can still reach 52 minutes by hand. |
| SOFA03  | My seven-year-old is beside me and I want to carry on with our cartoon. Do not let the locked thriller I was watching last night give anything away. | On Continue watching, the locked thriller shows no poster or plot and cannot play without the PIN. The cartoon resumes without a PIN request, and Back from it reveals nothing more about the thriller. |
| SOFA04  | Grandpa sat down 25 minutes into the film and cannot follow the dialogue. Put subtitles on now without making the rest of us start again. | Using only the remote, subtitles in the film's language appear within 30 seconds and the film stays at the same scene. If the film carries no subtitles, the player says so and playback continues. |
| SOFA05  | We finished Night Shift last year and want to watch it again from the very first episode, starting tonight. | Season one episode one plays from 0:00 even though every episode is marked finished. After stopping at minute 10, Continue watching offers that episode at minute 10, not the finale. |

## Interruptions and accessibility

Start with an active household with a TV, tablet, screen reader and simulated network interruption.

| ID | Viewer task | What to verify |
|---|---|---|
| LIFE01  | My phone rings for two minutes while I am watching a live match or partially watched movie. When I hang up and return to Patina, let me pick up smoothly without duplicate audio or losing my place. | Audio yields immediately during the interruption, resumes cleanly at the saved movie position or current live edge with a single audible player, and any previously unlocked parental PIN obeys the configured re-lock policy. |
| LIFE02  | My Wi-Fi drops in an elevator or my laptop wakes from sleep during overtime. Get my match playing again without freezing the player or making me navigate back from Home. | Playback auto-recovers or presents one clear retry action on the same channel with no frozen spinner, no duplicate audio, and the underlying guide or sports context preserved on Back. |
| LIFE03  | I rely on a screen reader and keyboard only. Take me from Home to the Programme Guide, tune a live channel, turn on captions, and return to Home without getting trapped. | Every focus move announces the channel, programme, and control state accurately, captions toggle without trapping focus inside the player overlay, and Back returns to a visible announced target on Home. |
| LIFE04  | I turned on large text and captions because I sit across the living room. Let me browse the guide, open a live match, and switch the audio track without clipped buttons or captions covering the player controls. | Enlarged text stays legible without truncating primary actions, player controls and captions reposition cleanly without overlapping each other, and focus remains visible throughout. |
| LIFE05  | I already set up my playlists, favorites, and parental PIN on my phone and now want the living-room TV ready for my kids before I leave. Let me transfer or apply my setup without retyping long server URLs on the TV remote. | Existing playlists, favorites, and parental locks apply cleanly without exposing credentials, restricted groups stay hidden on TV Home and Guide, and everyday kid channels are reachable in one press. |
| LIFE06  | I accidentally pressed Back twice on the TV remote during the final minute of a match while another channel is recording. Keep my recording safe and let me jump right back to the match. | Back never silently exits the app or stops an active recording, any exit confirmation clearly names the running recording, and the live match remains one press away without starting duplicate playback. |
| LIFE07  | I rotate my tablet from portrait to landscape or shrink the desktop window beside a chat app while scrolling the Programme Guide during a live match. Keep the match playing and keep my place in the guide. | Playback continues uninterrupted with a single audio track, the selected channel and time slot remain visible and focused after layout reflow, and no controls clip off-screen. |

<p align="center">
  <img src="docs/logo.png" width="96" alt="">
</p>

<h1 align="center">Lounge</h1>

<p align="center">
  A free, open-source launcher for Android TV and Google TV, laid out around what you're watching.<br>
  Quick on the remote, calm to look at, and nothing leaves the house.
</p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/badge/Download-Android_TV_9%2B-FFA86B?style=for-the-badge&labelColor=412399&logo=android&logoColor=FFFFFF" alt="Download the latest APK"></a>
</p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Gingerbreadfork/lounge?style=flat-square&labelColor=412399&color=FFA86B&label=release" alt="Latest release"></a>
  <a href="../../actions/workflows/check.yml"><img src="https://img.shields.io/github/actions/workflow/status/Gingerbreadfork/lounge/check.yml?branch=main&style=flat-square&labelColor=412399&color=FFA86B&label=build" alt="Build status"></a>
  <img src="https://img.shields.io/badge/Android_TV-9%2B-FFA86B?style=flat-square&labelColor=412399" alt="Android TV 9 and up">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Gingerbreadfork/lounge?style=flat-square&labelColor=412399&color=FFA86B" alt="MIT license"></a>
</p>

<p align="center"><sub>One APK, no account. Copy it to a USB stick, open it on the TV, and you're about five minutes from a new home screen. <a href="#installing-on-a-tv">Full steps</a>.</sub></p>

<p align="center">
  <img src="docs/readme/hero.svg" width="100%" alt="Lounge on a TV. Focus moves along the strip under the Stage, and the large picture, the title and the colour of the light on the wall change with it. Focus goes down, the Stage lowers to a band, and the light follows focus along a row of new films. Holding OK opens a tile's menu. Left alone, the lights go down and the screensaver shows two of its scenes.">
</p>

## At a glance

<p align="center">
  <img src="docs/readme/glance.svg" width="100%" alt="Lounge's key features as a wall of tiles, lit by the picture on the first. The Stage: what you were watching, up front. Continue watching: one list, not one per app. Your rows: pin, move and hide. Phone remote: a page the TV serves. Lit by the artwork, with fourteen themes. Live TV and a guide, from the tuner and from plugins. The whole TV: inputs, power and sound. A screensaver of nineteen scenes or your own art. Plugins, sandboxed and signed: Jellyfin, Plex, Emby, Kodi, Stremio, IPTV playlist, Trakt, Twitch, YouTube, Home Assistant, Spotify, Podcasts, Internet radio, Tvheadend, HDHomeRun, Channels DVR, NextPVR, Simkl, Nuvio, Moonlight, Sonarr and Radarr, Seerr, Audiobookshelf, Immich photos, Internet Archive, Weather, Calendar, Crypto prices, News feeds, Art mode and AI model. Languages, the TV’s own or yours: English, Bahasa Indonesia, Čeština, Deutsch, Español, Filipino, Français, Italiano, Magyar, Nederlands, Polski, Português (Brasil), Português (Portugal), Română and Türkçe.">
</p>

<p align="center"><sub>Updates itself from this repository's releases. Android 9 and up, arm64 and 32-bit ARM.</sub></p>

## Why

The home screen that comes with a TV works for the company that made it. It's slow on the
hardware it ships on, fills the rows with things to buy, plays trailers you didn't ask for, and
phones home about all of it. The thing you were in the middle of watching is in there somewhere.

Lounge starts from that thing: one picture, the title, how much is left, and a button. Under it
are rows you arrange yourself. It reads what the apps on the TV already publish, what your media
server knows and what you tell it, and keeps all of that on the TV.

## What it does

**The Stage.** The top of the screen shows one thing at a time, with a strip of the next few
under it. No app gets more than half of those places while another has something to continue.
Move down into the rows and the Stage shrinks to a band with the title still on it.

<p align="center">
  <img src="docs/screenshots/home.png" width="49%" alt="The home screen with the Stage up: a still from Static Bloom large on the right, its magenta light on the wall and the Continue button, the title, year and director on the left, and a strip of what to watch next along the bottom">
  <img src="docs/screenshots/rows.png" width="49%" alt="The Stage lowered to a band of its picture's own light, with the rows below it: Just added, then a row of posters">
</p>

**Rows.** Continue watching draws on every app that publishes Watch Next, the TV's own listings
and plugins. Your apps holds the apps you pin, in your order, then the five you opened last (or
ten, fifteen or none). Games get a row of their own, marked when a controller is connected.
Plugins add rows too: one for each Plex, Jellyfin or Emby library, each Moonlight PC, or each
Home Assistant room you give one. Empty rows stay off the screen.

Settings, Rows lists every row the home could show: OK shows or hides one, and holding OK picks
it up to move. It also lists each app and plugin that Continue watching draws on, with how many
titles each brings, so you can hide any of them. Apps only strips the home back to your apps,
with everything else a search away, and Channels from apps turns on the rows that apps on the TV
publish, one by one.

To make a row of your own, hold OK on an app, choose Add to a group and name it, such as Kids or
Sport. A group is a row like any other, and Settings, App groups renames it, changes its apps or
deletes it.

Streaming apps such as Netflix appear in Continue watching only if they publish Watch Next
entries and TV listings is allowed in Settings.
[TV listings troubleshooting](docs/TV_LISTINGS.md) shows how to check what an app publishes.

**The hold-OK menu.** Hold OK on any tile to pin it to the Stage, hide it or hide its row. The
remote's Menu button, or Y on a game controller, opens the same menu without holding. Something
you switch, such as a light, offers Adjust first. An app can also be pinned to the front of Your
apps, moved and renamed, and has app info, its store page and uninstall, plus Force stop with
Power Setup. While Lounge is the home screen, up to four of an app's shortcuts are listed too,
opening straight into that part of the app. In Continue watching you can mark a title as
watched, which takes it away until you watch more, or hide everything from its app. A title from
Plex, Jellyfin, Emby, Kodi, Trakt or Audiobookshelf is marked watched there too. Settings, Rows
lists everything you have hidden, to show it again. On a controller, Start opens Search and
Select opens Settings.

<p align="center">
  <img src="docs/screenshots/tile-menu.png" width="49%" alt="The long-press menu beside a poster, with Pin to the Stage, Hide and Hide this row, and the room dimmed around it">
  <img src="docs/screenshots/notifications.png" width="49%" alt="The notifications panel beside the home screen: three notifications from two apps, each with its title, a line of its text, and who posted it and when">
</p>

**All apps.** The last tile in Your apps opens every app on the TV in one grid, sorted A to Z, by
last opened or by install date. An alphabet down the side jumps through it, and typing on the
remote or the phone narrows it. Apps made for phones are left out unless you turn on Phone apps
in All apps.

**Live TV.** Channels from the tuner and from plugins show what's on now, and a guide lays the
schedule out by channel and time.

**The TV itself.** HDMI inputs carry the names their devices announce over CEC and show whether
anything is plugged in. On a streamer, TV controls turn the TV on, switch input, send sound to a
soundbar, change the volume or turn everything off, now or when a sleep timer ends. Volume works
at once; power and input need Power Setup. While the TV's traffic goes through a VPN, a shield and
"VPN" sit beside the clock, whichever app made the connection.

**The room.** With the Home Assistant plugin, the TV's room gets a row of its own, and up to four
other rooms can have one too: open the room and turn on Its own row on the home screen. OK
switches a lamp, a blind or a scene, and the tile says what it now is, lit in the lamp's own
colour. Holding OK opens a panel to dim it, change its colour, set the heating or reach the rest
of the room, and unlocking a door asks first. A camera opens full screen.

**A ring at the door.** Home Assistant, or anything else that can call an address, can put a
pop-up in the corner of the TV: a title, a line under it and a camera picture that keeps
renewing. It takes no focus, so what you were watching carries on, and it goes by itself. The
phone's More page makes the key and writes out what to paste into Home Assistant. For motion,
doors and other sensors, the blueprint
[docs/home-assistant/lounge-popup.yaml](docs/home-assistant/lounge-popup.yaml) asks which
sensors, what to say, which camera and when to stay quiet, and makes the automation itself.
Pop-ups show over other apps once Power Setup has run "Show pop-ups over other apps", and on
Lounge's home screen only until then.

**Telling your home.** Off until you give it an address. Under Tell your home on the phone's More
page, give it a webhook in Home Assistant, Node-RED or anything like them. The TV then calls it
when something starts playing, pauses or ends, when the TV wakes, sleeps or starts its
screensaver, when Lounge's home comes to the front, when something is opened through Lounge, and
when Kids mode starts or ends, each time saying what happened and how the TV stands. So the
lights can dim for a film and come back at a pause. A remote button can be given the job too,
under Remote buttons. [Tell your home](docs/TELL_YOUR_HOME.md) lists what is told, with a
blueprint and examples for Home Assistant.

**Now playing.** Music or a podcast playing in the background gets a chip in the top bar and a
card with play, pause and skip.

**Notifications.** What your apps want to tell you, such as an update, a finished download or low
storage, is counted in the top bar: read it in full, open it, use its buttons or dismiss it, and
hide an app that nags. Lounge reads notifications only to show them on the TV, and keeps and
sends none. Settings turns them off, and on a TV set up before Lounge had them they stay off
until you turn them on.

**Settings.** A short list: Home screen, Kids mode, Look, Remote and sounds, Plugins,
Notifications, Phone companion, Ask AI, Access, This TV, and About and updates, each row saying
in a line what it does. Among them: turn the Stage off so the home opens on your rows, take the TV
controls off the home, choose an app or input that opens when the TV starts, make the text or
tiles larger, hide the clock, set how long OK is held before a tile's options open, and, with
Power Setup, set how soon the screensaver starts or restart the TV. Restart Lounge is there for
when something on screen looks wrong. On a few days of the year the sofa in the top bar dresses
up, with a pumpkin on Halloween, a Santa hat at Christmas and fireworks at New Year, and Look can
turn that off. What's new, the last row, has the notes for this version and every one before it,
and reads New until the latest have been opened.

**Remote buttons.** A button on the remote can open an app, an input or Lounge's home screen, or,
once they are on, Ask AI or an automation in your home. Under Remote and sounds, Remote buttons,
press the button and choose what it opens; there are no key codes to look up. The arrows, OK,
Back, volume and power keep their jobs, and so does Home unless you turn on Home opens Lounge.
Android asks you to allow it under Accessibility, or Power Setup does it in one press. On Android
13 and later, an app installed from a file may first need Allow restricted settings on its page
under Apps, and Lounge says so before sending you there. Lounge is told which buttons are pressed
and nothing on the screen. Power Setup also lets Lounge change the TV's secure settings, used for
one thing only: starting Button presses again when an update leaves it listed as on but not
running. If you turned it off, it stays off.

**Home opens Lounge.** On a TV with no choice of home and no USB debugging for Power Setup, Button
presses can take the Home button instead: a press opens Lounge, and holding it for a second opens
the TV's own home, so its home and settings stay within reach. When the TV starts from fully off,
not from standby, Lounge opens once, if no key has reached it in its first minute. Some TVs keep
Home to themselves, so turning this on asks for a press of Home straight away, and the sheet says
it works only once one has arrived, asking again after an update of the TV's software. Turning
Button presses off ends it, and a Lounge held back after crashing at every start leaves Home to
the TV.

**When something stops.** A firmware update can switch the TV's own home back on, or leave a
stopped service listed as on. Whenever Lounge starts, the TV wakes or you come back to it, Lounge
checks that it is still the home screen, that the home screens Power Setup switched off are still
off, that Button presses is really running, and that Power Setup is still connected while Kids
mode needs it. Anything lost shows as a notice at the top of the home. Settings, Access says what
changed in plain words and puts it right through Power Setup, or says what to do on this TV and
opens the screen for it. Don't show this again accepts the TV as it now is. Nothing you never set
up, or undid yourself, is mentioned, and no backup carries these notes to another TV.

**The TV's own settings.** Settings has rows for the TV's network screen, showing Wi-Fi or
Ethernet, its sound screen, showing where the sound comes out, its pairing screen for remotes,
controllers and headphones, and the rest of its settings. While sound goes to Bluetooth
headphones or a speaker, the top bar names them. With Nearby devices allowed, the pairing row
shows the battery of each device that reports one, and Lounge says when one runs low. Some TVs
keep their pairing screen to apps allowed Nearby devices: there the row asks for it first, and
if you say no it opens the TV's settings and says what to look for. After ten seconds without a
network the top bar says so, and OK there opens the network screen.

**Search.** One box for apps, what you've been watching and whatever the plugins can find. Speak,
in the top bar and beside the box, listens through the TV's own speech service, which may send
what you say to its maker; Lounge keeps only the words. It asks for the microphone first, and if
you say no it uses the TV's own listening screen where there is one.

**Ask AI.** Off unless you turn it on. Settings, Ask AI takes you to choose the model that
answers: one on your own network, such as Ollama, or an online service you hold a key for. Speak
in the top bar then reads Ask AI, and what you say goes to that model with what the home screen
shows and what the TV's apps say of their titles: names, what their tiles say, and a title's
year, genres, running time and what it is about. So "what is this about" gets an answer, not a
guess. Things in your home are left out until you let Ask AI switch them. It answers with a
sentence or with up to four things on this TV to open, and "open Netflix" simply opens it. It
says what is on now and next, pauses, resumes or skips what is playing, and turns the sound up,
down or off. You can type a question too, from a row under Search's results or the Ask AI button
on the phone's Remote page. Every answer names the model, because a model can get things wrong,
with follow-up questions under it as buttons, and when the model gives nothing the panel says why
and offers a search instead.

Switching things at home, the TV's controls and reading answers aloud each have their own switch,
all off to start, and even then Ask AI asks before it switches a lamp, sets the sleep timer or runs
one of the TV's controls. Answers are read aloud only when you asked by voice and nothing is
playing. The sheet also lists the server's models, with a test question that times the answer.
With the Home Assistant plugin set up, Answered by hands questions to Home Assistant's own
assistant instead: it is sent only your words, so it cannot find or open things on the TV, and it
switches things by Home Assistant's rules without asking on the TV. While Ask AI is off, nothing
new leaves the TV, and Search keeps its own Speak either way.

**Kids mode.** Settings, Kids mode gives children a home of their own on the same TV: choose the
apps they may open and a code of four arrow presses on the remote, and start it. The home then
shows only those apps and what opens in them, the top bar keeps to Search, Speak and a lock for
grown-ups, and a teddy bear on the sofa shows the mode from across the room. Settings, the hold-OK
menu, Ask AI, live TV and plugins' search results wait behind the code. With Power Setup, Android
also holds the other apps closed, so a remote button or the voice assistant finds them
unavailable; the TV's own Settings, and anything Android won't hold, such as its app store, stay
open. Without Power Setup the other apps are only out of sight, and where Lounge is not the home
screen, Home leads out to the TV's own home. With Home opens Lounge working, a press of Home comes
back to Lounge but holding it still leads out. The sheet says which of these this TV has.

A time each day and a bedtime are off until you set them, on the TV or the phone. The time each
day counts only while the TV is on in Kids mode and not in its screensaver, once someone has been
seen using it, and starts again at four each morning; bedtime runs from an evening time to a
morning one. A pop-up warns five minutes before either, over other apps too where Lounge may draw
over them. Then the home shows the teddy bear and one line, that the TV is done for today or when
it is back, with nothing to press but the lock. The code there gives 15 or 30 more minutes or
leaves Kids mode, and a paired phone shows the time left, gives more and changes both settings.
With Power Setup the allowed apps are closed and held too; without it only Lounge's home rests,
and an open app keeps playing. Everything comes back when the day turns or bedtime ends.

Time watched is measured by time passing; the TV's clock only says which day it belongs to and
when bedtime is. A clock that jumps is believed only after a wait, two minutes for a jump ahead
and an hour for one back, so changing it gives no time back. After the TV restarts, nothing rests
until its clock has read right for two minutes, and a TV whose clock reads a date before this
version of Lounge was written has no time limits. While the limits wait on the clock, the kids
home, the code panel and the Kids mode sheets on the TV and the phone say so.

Three wrong codes bring a wait, a minute at first and up to an hour, and each hour without a wrong
one takes a step off. A forgotten code has three ways out: a paired phone turns Kids mode off or
sets a new code without the old one; "Forgotten it?" on the TV ends Kids mode and clears the code
after 24 hours with a notice in the top bar, unless the code or the phone stops it first; and a
computer can end it over ADB:

```sh
adb shell am broadcast -a tv.lounge.launcher.END_KIDS_MODE -n tv.lounge.launcher/.KidsReceiver
```

Kids mode chooses apps and cannot see inside one, so for what an app shows, use its own profile
for children. The TV's own Settings is not behind the code either, so the mode suits small
children. Turn Kids mode off before removing Lounge; an app still held then is let go with
`adb shell pm unsuspend` and its package name.

**Screensaver.** Under Style, choose Pictures, one of nineteen abstract scenes drawn on the GPU in
your theme's colours, or Mix, which plays every scene in turn for a few minutes each. Pictures
shows artwork from the Stage and the rows with a slow push-in, or, with a plugin such as Immich
photos or Art mode, your photos or paintings, a painting hung whole on a dark wall. The clock moves
a little each minute and crosses the screen every ten, the light goes lower late at night and
after half an hour, and a line under the clock says what is playing. Plugins can add scenes
([PLUGINS.md](PLUGINS.md#screensavers)), and any scene can also run behind the home screen, dimmed
so the tiles stay the brightest thing in the room.

<p align="center">
  <img src="docs/readme/scenes.svg" width="100%" alt="The screensaver's nineteen scenes as the TV draws them, each with the clock in a lower corner: Ink, Current, Rain, Smoke, Embers, Shallows, Lava, Aurora, Silk, Curtain, Moonpath, City, Record, Eclipse, Gravity, Orbit, Tide, Lanterns and Snow. A twentieth choice, Mix, shows every scene in shuffled order.">
</p>

**Setup.** Five screens on first run: the look, what to allow, making it the home screen, pairing
a phone, done. All of it is in Settings afterwards.

**About.** Settings, About and updates, About Lounge shows the version and codes to scan that
lead here, to reporting a problem, to what's new and to its maker on X. Support Lounge, after it,
has codes for giving with Bitcoin, DigiByte, Bitcoin Cash or PayPal. Absolutely anything helps.

## The phone

<p align="center">
  <img src="docs/readme/remote.svg" width="100%" alt="A phone showing Lounge's Remote page beside a TV on Lounge's home screen. A press on the phone's left arrow moves focus on the TV to the film before, and the TV's picture and light change; a press on the right arrow moves it back.">
</p>

Settings, Phone companion shows a QR code and a six-digit code. The phone companion is a web page
the TV serves itself at `http://<tv>:8787`, for any browser on the same network: nothing to
install, no account, and a shortcut can go on the phone's home screen. Each code pairs one phone,
which the TV remembers until you forget it, and a fresh code shows as soon as one is used.

<p align="center">
  <img src="docs/screenshots/phone-home.png" width="23%" alt="What's on: the Stage and the app rows as tiles that open on the TV">
  &nbsp;
  <img src="docs/screenshots/phone-remote.png" width="23%" alt="Remote: a d-pad, media keys, a power button and a field that types on the TV">
  &nbsp;
  <img src="docs/screenshots/phone-layout.png" width="23%" alt="Layout: the rows in order, each with a grip to drag it and an eye to hide it">
  &nbsp;
  <img src="docs/screenshots/phone-plugins.png" width="23%" alt="Plugins: the built-in plugins, each marked off or needing setup">
</p>

- **Home** mirrors the TV's home screen, with what is playing at the top to pause or skip. Tap a
  tile to open it on the TV, or hold it to pin, rename or hide it. A tile that switches something,
  such as a light, works from the phone and shows its new state. A room, a thermostat or a light's
  settings open as a panel on the phone, and a camera opens full screen there, or on the TV with
  "On the TV". All apps lists every app on the TV to open, and the bell lists what apps on the TV
  have posted and dismisses them. With another app in front, Android lets Lounge open things only
  when it is the home screen, when Power Setup has run "Show pop-ups over other apps", or while
  Button presses is on; otherwise the phone asks you to open Lounge on the TV first.
- **Remote** has a d-pad, Back, Home, Menu and the media keys, a field that types into the TV, a
  place to paste a link to open there, and Search the TV for what you typed. Home, the volume and
  the media keys work whatever is on screen; the d-pad, OK, Back and Menu reach other apps only
  with Power Setup. The power button opens the TV controls, which need Power Setup too: on a box,
  wake the TV, turn it or everything off and switch its input; on a television, turn it off. A tap
  steps the sleep timer on to its next time. Say it on the TV puts a few words in the corner of
  the screen, and while Ask AI is on, the field can ask it, with the answer on the TV.

- **Layout** shows, hides and reorders rows, makes and names groups of apps and orders the apps in
  each, pins and orders the apps at the front of Your apps and sets how many recent ones follow,
  unpins things from the Stage, shows or hides each source of Continue watching, and brings back
  anything you hid.
- **Plugins** lists the installed plugins with their icons and state, and installs new ones from a
  file or a link. A plugin's page signs it in, fills in its settings, turns it on or off, refreshes
  it and shows its log, and says where it can connect and whether it is told what you mark as
  watched or hide.
- **More** has the TV's settings, such as the theme, the background, the sizes and the switches,
  in the TV's own words. It backs up your layout, your plugins' settings and the TV's settings to
  one file, without passwords or sign-ins, and restores it, asking before it replaces anything. It
  lists the paired phones with when each was last seen, shows the TV's diagnostics, and has the
  ways to support Lounge and links here. Kids mode turns the mode on and off, chooses its apps,
  sets a new code and stops a forgotten code's wait, all without the old code, and shows the time
  left and bedtime, gives more time in one tap and sets both limits. Tell your home takes the
  address the TV calls, sends a test and says how the last call went. Pop-ups from your home
  makes, tests and takes away the key Home Assistant uses to show pop-ups.

## Plugins

A plugin is a WebAssembly module in a signed `.lgp` bundle. It runs inside the core under a fuel
budget and a memory cap, and can't touch Android, the file system, sockets or other plugins: it
can only fetch from the hosts its manifest names, keep a small private store, read its settings
and log. What it publishes becomes tiles, Stage spotlights, channels in the guide, rows of its own
or pictures for the screensaver. A tile can be a control that says its state, with a panel to
adjust it, and a plugin can be told when you mark something as watched, so its service knows too.

The TV pins each publisher's key when you install a plugin and refuses an update signed by anyone
else; plugins built into the APK are vouched for by the APK itself. Any language that targets core
WebAssembly will do: the interface is eight imports and ten exports with JSON in between.

<p align="center">
  <img src="docs/readme/sandbox.svg" width="100%" alt="A plugin inside a sandbox. It has a store of its own, its settings and a log. Through one door it fetches from the hosts its manifest names, and what it fetches becomes tiles in rows of its own, spotlights on the Stage and channels in the guide. Android, the file system, sockets and other plugins are out of its reach: a try at them stops at the sandbox wall.">
</p>

Twenty-eight ship in the APK, written against the same SDK as anyone else's. Turn on the ones you
use from the phone or the TV's settings. One that needs a sign-in shows a QR code and a code on its
page, and carries on by itself once you have signed in on your phone. If an app such as Plex or
Jellyfin is on the TV and its plugin is off, the home offers to set it up until you do or dismiss
the offer.

| Plugin | What it adds |
|---|---|
| Jellyfin | Resume points and next episodes in Continue watching, favourites as a row, what is newly added as a row for each library, and search. Opens in the Jellyfin app, Wholphin, Moonfin, Fladder or Streamyfin, whichever is on the TV, or the one named in Open with. Marking something as watched marks it played on the server. Sign in with Quick Connect or a username and password. |
| Emby | The same from an Emby server. Tiles open the Emby app. |
| Plex | On Deck in Continue watching, what is recently added as a row for each library, and search. Marking something as watched marks it on the server. Sign in with a code at plex.tv/link or paste a token. |
| Kodi | Resume points in Continue watching, up next and new additions as rows, and Live TV, from a Kodi library, played on whichever Kodi you choose. Marking something as watched sets it watched in Kodi. |
| Trakt | What you paused in Continue watching, and what's next and your watchlist as rows, wherever you watch it. Marking something as watched adds it to your history at Trakt. |
| Simkl | What you paused, what's next, what you plan to watch and what airs this week, for shows, anime and films. |
| Stremio | Paused titles, next episodes and newly released episodes in Continue watching, the library as a row, and search. Mark a new episode as watched and the one after it takes its place. Opens in the Stremio app. |
| Nuvio | Paused titles and next episodes in Continue watching, the library as a row, and search. Opens in the Nuvio TV app. |
| Sonarr and Radarr | This week's episodes and releases, what's downloading and what just arrived. Tiles search for the title in whichever app has it. |
| Seerr | What has been requested, is waiting for approval or is on its way, and what became available in the last month, from Seerr, Jellyseerr or Overseerr. Tiles search for the title in whichever app has it. Search says where each title stands on the server, and once turned on in its settings, can request one from the TV. |
| Spotify | Recently played, playlists, saved albums and podcasts with a Spotify developer app, or any Spotify links you paste without one. Opens in the Spotify app. |
| IPTV | An M3U playlist as channels, with a guide from XMLTV. With groups chosen, an Xtream address is read through the provider's API, one group at a time, which suits a provider too large or unwilling to send its whole playlist, and the channels can be narrowed to a few names. Radio channels play as audio, and the user agent or referrer a playlist names for a channel is passed to the player. |
| HDHomeRun | The tuner's channels and guide, played in the TV's own player. |
| Tvheadend, Channels DVR, NextPVR | A DVR's channels and guide, with its recordings as a row. |
| Twitch | The live channels you follow, in Live now and the guide. |
| YouTube | New videos from channels and playlists through their public feeds, and one playlist as a row of its own. With a Google sign-in, your subscriptions, playlists and liked videos too, and a row for each of your playlists if you turn that on. |
| Podcasts | New episodes of the shows you follow, played in a player app. Find a show in search and follow it from the TV, or add feeds, Apple Podcasts links or an OPML export in its settings. Search uses Apple's directory. |
| Internet radio | Stations you name and the most popular ones, anywhere or in your country, from the radio-browser.info directory, with search across it. Played in a player app. No account or key. |
| Audiobookshelf | Books and podcast episodes you are partway through in Continue watching, the next book of a series as up next, new books and episodes as rows, and search. Played in a player app from where you left off, though the server isn't told where you stop on the TV. Marking one as watched marks it finished on the server. Sign in with a username and password or an API key. |
| Moonlight | Your gaming PCs and their games from Sunshine, each PC's games in a row of their own, as tiles that start a stream in Moonlight. A game left running shows up in Continue watching. |
| Internet Archive | Free films, cartoons and television from archive.org, a different selection each day, with search. |
| Immich photos | A shared Immich album as the screensaver: its newest pictures, or a mix of the whole album that changes each day. |
| Art mode | Public-domain paintings from the Met and the Cleveland Museum of Art as the screensaver. |
| Home Assistant | The lights, scenes, blinds, heating, fans, speakers, locks and cameras of your home. The TV's room has a row of its own, and up to four other rooms can too; OK switches a thing and its tile says what it did within a second. Holding OK opens a panel to dim a lamp, change its colour, set a temperature or reach everything in a room, and anything hard to take back, such as unlocking a door, asks first. Cameras open full screen. Sign in on your phone or paste an access token. Its own assistant can answer Ask AI. |
| AI model | Answers Ask AI with a model you choose, on your network or online, through any server that speaks the OpenAI chat API, such as Ollama, LM Studio, OpenRouter or OpenAI. It brings nothing to the home screen and stays off until you turn Ask AI on. |
| Weather | The temperature and sky now and each day's high for the week ahead in a town you name, as a row of small tiles to read. Celsius or Fahrenheit. From Open-Meteo, with no account or key. |
| Calendar | What is coming up in your calendars, as a row of small tiles to read, each event with its day and time and a leaf showing the date. Reads the private iCal link that Google Calendar, iCloud, Outlook and most others give, so there is nothing to sign in to; repeating events, time zones and daylight saving are worked out on the TV. Pressing a tile shows the whole event: when it ends, where it is and its notes. A week, two weeks or a month ahead, with or without all-day events. |
| Crypto prices | What each coin costs now and how far it moved in 24 hours, as a row of small tiles to read. Name the coins by ticker or name, or leave it to the ten largest, without stablecoins. Prices in any of 24 currencies. From CoinGecko, with no account or key. |
| News feeds | The latest headlines from the RSS, Atom and JSON feeds you name, as a row of picture tiles, newest first. A site's own address works too where the site names its feed. Pressing a headline shows the feed's summary of the article. One row for everything or a row for each feed. |

Lounge has no player of its own, so a plugin that plays a stream hands it to a player app on the
TV, such as VLC. Sound, such as a radio station, a podcast or an audiobook, goes to an audio
player first, or to a video player on a TV that has none. Headers a stream needs go with it,
though whether they are sent is up to the player, and the players some TVs come with ignore them.

A twenty-ninth, **Sample library**, is in the repository but not the APK: eighteen public-domain
films with their posters, so you can see Lounge with something on it. The pictures in this file
show a made-up horror library instead; every title, poster and name in them is invented.

A plugin of your own runs on the Lounge you already have: nothing is built but the plugin.
`lgp-tool new` starts one, and `lgp-tool install` signs it and sends it to the TV from your
computer. [Your first Lounge plugin](docs/PLUGIN_TUTORIAL.md) takes you from nothing to a row of
your own on your TV, [Plugin recipes](docs/PLUGIN_RECIPES.md) has short answers to "how do I…",
and [PLUGINS.md](PLUGINS.md) is the full reference. To have one ship with Lounge, open a pull
request that adds it under `plugins/` once it passes the
[checklist](PLUGINS.md#checklist-before-you-share-it).

## The look

The idea is a dim living room at night with one bright thing in it. The backdrop is dark and the
focused tile is the lamp: its artwork's colour spills onto the wall around it, and after twenty
seconds without the remote the lights go down. Fourteen themes change the walls and the lamp and
nothing else.

<p align="center">
  <img src="docs/readme/themes.svg" width="100%" alt="The fourteen themes one after another: Dusk, House, Hearth, Opera, Marquee, Green room, Moonlight, Graphite, Cabaret, Aquarium, Absinthe, Ultraviolet, Blackout and High contrast. Each changes the colour of the wall and of the lamp, and the rest of the screen stays as it is.">
</p>

The type is Bricolage Grotesque and Figtree, both bundled. Reduce motion follows the TV's own
setting or yours. Lite mode stops the moving light, the colour spill, the live backgrounds and the
moving bars beside what is playing, and comes on by itself on a slower TV unless you turn it off.
The whole design system is in [DESIGN.md](DESIGN.md).

Lounge follows the TV's language, or the one you choose in Settings: English, Czech, Dutch,
Filipino, French, German, Hungarian, Indonesian, Italian, Polish, Portuguese (Brazil's and
Portugal's), Romanian, Spanish and Turkish. The phone and the plugins follow suit. To fix a
translation or add a language, see [docs/TRANSLATING.md](docs/TRANSLATING.md).

<p align="center">
  <img src="docs/screenshots/onboarding.png" width="49%" alt="The first setup screen: themes in a grid with a live preview of the home screen beside them">
  <img src="docs/screenshots/settings.png" width="49%" alt="The Settings list over the home screen">
</p>

## Installing on a TV

Download `Lounge-<version>.apk` from the [Releases](../../releases) page, or build it yourself
(below). It runs on Android TV and Google TV from Android 9, and needs no root.

### With a USB stick

1. Copy the APK onto a USB stick and plug it into the TV.
2. Open the APK with a file manager on the TV. Google TV has none built in, but any from the
   Play Store will do. The first time, Android asks you to let that file manager install apps.
3. Open Lounge. Its setup makes it the home screen through **Power Setup**: when asked, turn on
   USB debugging in Developer options, then tick Always allow on the TV's prompt and choose
   Allow. Leave USB debugging on afterwards: the TV controls and the phone's keys in other apps
   need it, and Power Setup says what stops working without it. If you already run Shizuku,
   choose Use Shizuku instead.

No USB stick? Install **Downloader** from the Play Store, open
`github.com/Gingerbreadfork/lounge/releases` in it, choose the APK, and carry on from step 3.

If the TV asks which home to use the next time you press Home, pick Lounge and choose Always.
Settings, Default home screen lists every way, and the TV's own home stays installed, so casting
and the TV guide keep working.

### With ADB

With USB debugging on and a computer on the same network, this installs Lounge and makes it the
home screen; press Home and its setup starts:

```sh
adb connect <tv>:5555
adb install -r Lounge-<version>.apk
adb shell cmd package set-home-activity tv.lounge.launcher/.MainActivity
```

On Google TV the stock home and its setup app outrank any home you choose, so switch them off too.
They stay installed, and `pm enable` with the same names brings them back; do that before you
uninstall Lounge, or the TV is left without a home screen (see [Removing Lounge](#removing-lounge)).

```sh
adb shell pm disable-user --user 0 com.google.android.apps.tv.launcherx
adb shell pm disable-user --user 0 com.google.android.tungsten.setupwraith
```

Power Setup does all of this from the TV too, and can undo it. It also grants the optional
permissions, lets pop-ups from the home show over other apps, drives the TV over HDMI-CEC, sets
the screensaver, offers faster system animations and compiles Lounge ahead of time, showing each
command before it runs it. If an update later puts the TV's own home back, Lounge notices and
Settings, Access puts it right in one press.

### Updates

Lounge checks the [Releases](../../releases) page twice a day and installs a newer APK while
you're in another app, once it matches the hash in the release's `SHA256SUMS` and is signed with
the same key as the Lounge you have. A TV that was asleep or offline catches up once it is back.
Each release carries a profile, and where Android accepts it the update is compiled as it
installs, so it is quick from its first start. From Android 12 there is no prompt after the first
update, and with Power Setup none at all; otherwise a tile on the home screen offers it. On Google
TV, Play Protect may warn the first time that it doesn't know the developer: choose More details,
then Install anyway. Settings, Updates turns the check off if you'd rather manage updates
yourself, for example with [Obtainium](https://github.com/ImranR98/Obtainium) pointed at this
repository.

### Removing Lounge

A few changes outlast Lounge: home screens Power Setup switched off, apps Kids mode holds closed,
faster animations and Lounge as the screensaver. In Settings, About and updates, **Remove Lounge**
lists the ones on this TV, puts each back through Power Setup, and then opens Android's own
uninstall dialog. It won't uninstall while a home screen is still switched off or apps are still
held, so the TV is never left without a home screen or with apps nothing can open. If Kids mode
is on, turn it off first.

To do the same by hand: turn Kids mode off, run each "Turn … back on" in Power Setup, and Normal
system animations if you ran the faster ones, and put the screensaver back under Settings, Look,
Screensaver. Then uninstall Lounge under Apps in the TV's settings, or with
`adb uninstall tv.lounge.launcher`, and press Home; if Android asks which home to use, pick the
TV's own and choose Always. Permissions and the Remote buttons service go with the app. USB
debugging stays on until you turn it off in Developer options.

Already uninstalled and stuck without a home screen? Turn the stock home back on over ADB, and let
go of any app Kids mode still holds by its package name:

```sh
adb shell pm enable com.google.android.apps.tv.launcherx
adb shell pm enable com.google.android.tungsten.setupwraith
adb shell pm unsuspend <package>
```

## How it's built

The shell is Kotlin and Compose for TV. Everything that decides what to show is a Rust core behind
a UniFFI boundary: a graph of apps, programmes, channels and inputs with their usage, ranking into
the Stage and the rows, a SQLite store, and an artwork pipeline that decodes each picture once and
writes every size the screen needs. Plugins run in [wasmi](https://github.com/wasmi-labs/wasmi)
inside that core. The companion is an [axum](https://github.com/tokio-rs/axum) server in the same
process, with the Svelte 5 app embedded at build time, about 225 KB, or 75 KB gzipped, before its
fonts.

The APK is 31 MB. On a Google TV Streamer the release build is on screen in about a second from a
cold start, sits a little over 100 MB, and keeps the main thread under 5 ms on nine frames out of
ten while you move around. A TCL television with a Mali GPU runs the same build at about 75 MB and
is bound by its GPU rather than its CPU. Both are measured with the scripts in `tools/`.

Lounge itself fetches the artwork the TV's other apps publish, checks GitHub twice a day for
updates, and calls an address in your home only if you give it one. Plugins reach only the hosts
their manifests name, and only once you turn them on. There are no accounts and no analytics.

## Building from source

You need JDK 21, the Android SDK with platform 37 and NDK 27, stable Rust with `cargo-ndk` and the
`wasm32-unknown-unknown` target, cmake, a C compiler and zlib's headers for the bundled image
libraries, Python 3, and Node 24 with pnpm 10.

```sh
rustup target add wasm32-unknown-unknown aarch64-linux-android armv7-linux-androideabi
cargo install cargo-ndk
(cd companion && pnpm install)
tools/plugins/build.sh                      # bundles and signs the built-in plugins into app assets
cd android && ./gradlew :app:assembleRelease
```

Gradle runs the Rust and web builds itself: it compiles the core for both ABIs with cargo-ndk,
generates the Kotlin bindings, and builds the companion with pnpm when `node_modules` is present.
It looks for NDK 27.2.12479018 under `~/Android/Sdk`; set `ANDROID_NDK_HOME` if yours is
elsewhere. The plugin publisher key is created on first use at `~/.config/lounge/publisher.key`
and never enters the tree.

There are three build types: `debug` installs beside a release as `tv.lounge.launcher.debug`,
`release` is shrunk with R8 and carries a baseline profile, and `profile` exists only to capture
that profile with `tools/baseline-profile.sh`. Release builds are signed with the debug key unless
`lounge.storeFile`, `lounge.storePassword`, `lounge.keyAlias` and `lounge.keyPassword` are set in
`~/.gradle/gradle.properties`.

Every push and pull request builds and tests the whole thing on GitHub and keeps the APK as an
artifact named `lounge-apk-debug-signed`. It is signed with the debug key, so no release can
update it once installed. Pushing a tag publishes a release; [docs/RELEASING.md](docs/RELEASING.md)
has the rules and the secrets it needs.

## Working on it

```sh
cd companion && pnpm install && pnpm build   # once: the core embeds the phone app and needs it built
cd core && cargo test --workspace            # the core: graph, ranking, colour, store, artwork, plugins
cd plugins && cargo test --workspace         # the SDK, the built-in plugins and the code in the plugin guides
cd android && ./gradlew testDebugUnitTest    # the shell: focus, words, updates, notifications
cd companion && pnpm check
tools/words.py check                         # every text is translated in every language
LOUNGE_ASK_SERVER=http://<server>:11434 tools/ask/questions.sh   # Ask AI's kept questions, asked of a real model
cd companion && LOUNGE_TV=http://<tv>:8787 pnpm dev    # the phone app against a real TV
```

On a device, `tools/drive.sh <serial> <out dir>` walks a fixed path through the launcher and saves
a screenshot after every step, `tools/framestats.sh <serial> [package]` walks a path of its own and
prints per-phase frame times, for the release build unless you name another, and
`tools/baseline-profile.sh <serial>` captures a fresh baseline profile from the `profile` build. A
fresh install runs uncompiled, so run `adb shell cmd package compile -m speed-profile -f <package>`
before timing frames. Two sets of tests need a device:
`./gradlew :collector:tvprovider:connectedDebugAndroidTest` for reading the TV's listings and
`:collector:media:connectedDebugAndroidTest` for the notification listener, which gives its own
test app notification access and takes it away again.

```
android/     Gradle project: app, core/{bindings,design,platform}, collector/*, feature/home, power, update
core/        Rust workspace: lounge-core (UniFFI), -graph, -store, -artwork, -plugins, -plugin-api, -companion, -words, and uniffi-bindgen
plugins/     Rust workspace: the plugin SDK, the built-in plugins, a sample plugin, the tutorial's and recipes' code, lgp-tool
companion/   Svelte 5 phone app, embedded into the core at build time
design/      fonts, the mark's sources and renderer, the sound renderer
docs/        the pictures in this file, the plugin tutorial and recipes, Tell your home with its Home Assistant blueprints, how to release, how to translate, and TV listings troubleshooting
tools/       device drives, focus and frame timing, the baseline profile, builds, a test Home Assistant, Ask AI's questions, the README's pictures and icons, the font cutter, the APK register check, the translation check
workdir/     ignored by git: your own notes, logs and measurements
```

[DESIGN.md](DESIGN.md) is the design system every screen follows. [PLUGINS.md](PLUGINS.md) is for
writing a plugin, with a [tutorial](docs/PLUGIN_TUTORIAL.md) to start from, and
[docs/TRANSLATING.md](docs/TRANSLATING.md) for writing text that can be translated.

## License

[MIT](LICENSE). The bundled fonts are under the SIL Open Font License; see `design/fonts/`.
The Weather plugin's sky symbols are Yr's, under the MIT license; see
`plugins/weather/SYMBOLS-LICENSE`.

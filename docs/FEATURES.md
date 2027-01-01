# Lounge in detail

Everything Lounge does, one thing at a time. The [README](../README.md#what-it-does) has the short
version, and [installing it](../README.md#installing-on-a-tv) explains Power Setup, which some of
what follows needs.

## The Stage

The top of the screen shows one thing at a time, with a strip of the next few
under it. No app gets more than half of those places while another has something to continue.
Move down into the rows and the Stage shrinks to a band with the title still on it.

<p align="center">
  <img src="screenshots/home.png" width="49%" alt="The home screen with the Stage up: a still from Static Bloom large on the right, its magenta light on the wall and the Continue button, the title, year and director on the left, and a strip of what to watch next along the bottom">
  <img src="screenshots/rows.png" width="49%" alt="The Stage lowered to a band of its picture's own light, with the rows below it: Just added, then a row of posters">
</p>

## Rows

Continue watching draws on every app that publishes Watch Next, the TV's own listings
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
entries and TV listings is allowed in Settings. Songs stay out of it and off the Stage; the top
bar shows what is playing.
[TV listings troubleshooting](TV_LISTINGS.md) shows how to check what an app publishes.

## The hold-OK menu

Hold OK on any tile to pin it to the Stage, hide it or hide its row. Hid the wrong one? Press Back
while the message about it shows, and it returns to its place. The remote's Menu button, or Y on a
game controller, opens the same menu without holding. Something you switch, such as a light, offers
Adjust first. An app can also be pinned to the front of Your apps, moved and renamed, and has app
info, its store page and uninstall, plus Force stop with Power Setup. While Lounge is the home
screen, up to four of an app's shortcuts are listed too, opening straight into that part of the app.
In Continue watching you can mark a title as watched, which takes it away until you watch more, or
hide everything from its app. A title from Plex, Jellyfin, Emby, Kodi, Trakt or Audiobookshelf is
marked watched there too. Settings, Rows lists everything you have hidden, to show it again. On a
controller, Start opens Search and Select opens Settings.

<p align="center">
  <img src="screenshots/tile-menu.png" width="49%" alt="The long-press menu beside a poster, with Pin to the Stage, Hide and Hide this row, and the room dimmed around it">
  <img src="screenshots/notifications.png" width="49%" alt="The notifications panel beside the home screen: three notifications from two apps, each with its title, a line of its text, and who posted it and when">
</p>

## All apps

The last tile in Your apps opens every app on the TV in one grid, sorted A to Z, by
last opened or by install date. An alphabet down the side jumps through it, and typing on the
remote or the phone narrows it. Apps made for phones are left out unless you turn on Phone apps
in All apps.

## Live TV

Channels from the tuner and from plugins show what's on now, with the ones you opened last in
front, and a guide lays the schedule out by channel and time. The guide opens on the channel you
opened last, and the remote's channel keys page through it.

## The TV itself

HDMI inputs carry the names their devices announce over CEC and show whether
anything is plugged in. On a streamer, TV controls turn the TV on, switch input, send sound to a
soundbar, change the volume or turn everything off, now or when a sleep timer ends. Volume works
at once; power and input need Power Setup. In the timer's last minute a small card says the TV is
about to turn off, and any button on the remote gives it 15 more minutes. If the TV stayed on after
all, the timer's row says so and what to check. While the TV's traffic goes through a VPN, a shield and
"VPN" sit beside the clock, whichever app made the connection.

## The room

With the Home Assistant plugin, the TV's room gets a row of its own, and up to four
other rooms can have one too: open the room and turn on Its own row on the home screen. OK
switches a lamp, a blind or a scene, and the tile says what it now is, lit in the lamp's own
colour. Holding OK opens a panel to dim it, change its colour, set the heating or reach the rest
of the room, and unlocking a door asks first. A camera opens full screen.

Favourites is a row of what you choose from anywhere in the home, up to thirty things. Hold OK on
a lamp, a switch or a scene, choose Adjust and turn on In Favourites. For a reading, such as
solar power, a battery's charge or the temperature outside, search for the sensor by its name in
Home Assistant, press OK on it and turn on In Favourites: its tile then shows the reading, kept
up to date. A sensor that gives a time shows it by the TV's clock, such as "Tomorrow, 07:30". For
something in a room that has no row on the home, open the room and choose Favourites, which lists
what the room has. Place in the row, in a thing's own panel, moves its tile left or right.

To sort favourites into rows of your own, such as Energy and Heating, write up to six names in
the plugin's settings under Rows of favourites, with a comma between them. Each favourite's panel
then has Row, to choose where it goes. A row shows once it holds something, and can be moved or
hidden under Settings, Rows like any other. Take a name away, or change more than its capitals,
and its favourites go back to the first row. A sensor or a switch given an icon in Home Assistant
wears the nearest of Lounge's own.

## A ring at the door

Home Assistant, or anything else that can call an address, can put a
pop-up in the corner of the TV: a title, a line under it and a camera picture that keeps
renewing. It takes no focus, so what you were watching carries on, and it goes by itself. The
phone's More page makes the key and writes out what to paste into Home Assistant. For motion,
doors and other sensors, the blueprint
[docs/home-assistant/lounge-popup.yaml](home-assistant/lounge-popup.yaml) asks which
sensors, what to say, which camera, whether to chime and when to stay quiet, and makes the
automation itself.
Pop-ups show over other apps once Power Setup has run "Show pop-ups over other apps", and on
Lounge's home screen only until then.

A pop-up can ask for a short chime, heard even over a film, with `"sound": true`; left out, it
comes quietly. The TV can still turn chimes off under Settings, Remote and sounds, Sounds, Chime.
A `rest_command` pasted before chimes came takes one more field at the end of its payload,
inside the closing brace:

```
, "sound": {{ sound | default(false) | bool(false) | tojson }}
```

Anything else that can call an address sends the same request as Home Assistant, to the
address the phone companion opens at and with the key made on its More page:

```sh
curl -X POST "http://192.168.1.20:8787/api/alert" \
  -H "Authorization: Bearer YOUR-KEY" -H "Content-Type: application/json" \
  -d '{"title": "Someone is at the door", "message": "Front door", "seconds": 30, "sound": true}'
```

`title` is needed; `message`, `image` (a web address), `seconds` (5 to 120, 20 when left out)
and `sound` (a chime only for `true`) are not.

## Telling your home

Off until you give it an address. Under Tell your home on the phone's More
page, give it a webhook in Home Assistant, Node-RED or anything like them. The TV then calls it
when something starts playing, pauses or ends, when the TV wakes, sleeps or starts its
screensaver, when Lounge's home comes to the front, when something is opened through Lounge, and
when Kids mode starts or ends, each time saying what happened and how the TV stands. So the
lights can dim for a film and come back at a pause. A remote button can be given the job too,
under Remote buttons. [Tell your home](TELL_YOUR_HOME.md) lists what is told, with a
blueprint and examples for Home Assistant.

## Now playing

Music or a podcast playing in the background gets a chip in the top bar and a
card with play, pause and skip.

- **Move along it.** The card shows how far along it is and how long it runs. Go down to the
  bar and press Left or Right to move ten seconds at a time, or hold the key to run along it.
  Apps that do not allow this show the bar without letting it be moved.
- **Up next.** Where the app has a queue and plays it in order, the card lists up to three
  titles that come next.
- **Where the sound comes out.** A button names the output in use, such as TV speakers or a
  pair of headphones, and opens the TV's own sound settings, or its list of paired devices
  when the sound goes to one.

## Notifications

What your apps want to tell you, such as an update, a finished download or low
storage, is counted in the top bar: read it in full, open it, use its buttons or dismiss it, and
hide an app that nags. Lounge reads notifications only to show them on the TV, and keeps and
sends none. Settings turns them off, and on a TV set up before Lounge had them they stay off
until you turn them on.

## Settings

A short list: Home screen, Kids mode, Look, Remote and sounds, Plugins,
Notifications, Phone companion, Ask AI, Access, This TV, and About and updates, each row saying in
a line what it does. Among them: turn the Stage off so the home opens on your rows, take the TV
controls off the home, choose an app or input that opens when the TV starts, make the text or tiles
larger, hide the clock, set how long OK is held before a tile's options open, turn Lounge's own
sounds down, switch any of them off or have them follow the TV's system sounds, and, with Power
Setup, set how soon the screensaver starts or restart the TV. Restart Lounge is there for when
something on screen looks wrong. On a few days of the year the sofa in the top bar dresses up, with
a pumpkin on Halloween, a Santa hat at Christmas and fireworks at New Year, and Look can turn that
off. What's new, the last row, has the notes for this version and every one before it, and reads
New until the latest have been opened.

Your themes, in Look, makes a theme of your own. You choose the colour of the walls, how much
colour they have and how dark the room is, then the colour of the lamp and how strong it is, with
Left and Right, and the home behind the sheet changes as you go. The walls and the lamp each have
a list of named colours, and Any colour at its end, which brings a rainbow strip to move along and
a second strip for how much colour there is. Lounge works out every other colour from those, and
how light or dark each is, so text, buttons and warnings stay as easy to read as in the built-in
themes.
Up to eight are kept, each under a name you give it. They follow the built-in themes in the Theme
row, the screensaver and pop-ups wear them too, the phone's More page can choose one and change
its colours, with a colour picker where Any colour is chosen, and a backup carries them.

## Remote buttons

A button on the remote can open an app, an input, Lounge's home screen, All apps or the TV controls,
start the screensaver, or, once they are on, reach Ask AI or an automation in your home. The TV
controls open beside whatever is playing, without pausing it: the volume, the sleep timer, lights
and switches at home, the inputs and Everything off. The same button closes them. The screensaver
comes up over whatever is on, and any button ends it: with Power Setup it is the one your TV uses,
and without it Lounge's own. Under Remote and sounds, Remote buttons, press the button and choose
what it opens; there are no key codes to look up. The arrows, OK, Back, volume and power keep their
jobs, and so does Home unless you turn on Home opens Lounge. Android asks you to allow it under
Accessibility, or Power Setup does it in one press. On Android 13 and later, an app installed from a
file may first need Allow restricted settings on its page under Apps, and Lounge says so before
sending you there. Lounge is told which buttons are pressed and nothing on the screen. Power Setup
also lets Lounge change the TV's secure settings, used for one thing only: starting Button presses
again when an update leaves it listed as on but not running. If you turned it off, it stays off.

## Home opens Lounge

On a TV with no choice of home and no USB debugging for Power Setup, Button
presses can take the Home button instead: a press opens Lounge, and holding it for a second opens
the TV's own home, so its home and settings stay within reach. When the TV starts from fully off,
not from standby, Lounge opens once, if no key has reached it in its first minute. Some TVs keep
Home to themselves, so turning this on asks for a press of Home straight away, and the sheet says
it works only once one has arrived, asking again after an update of the TV's software. Turning
Button presses off ends it, and a Lounge held back after crashing at every start leaves Home to
the TV. Setup offers it too, under Other ways.

## When something stops

A firmware update can switch the TV's own home back on, or leave a
stopped service listed as on. Whenever Lounge starts, the TV wakes or you come back to it, Lounge
checks that it is still the home screen, that the home screens Power Setup switched off are still
off, that Button presses is really running, and that Power Setup is still connected while Kids
mode needs it. Anything lost shows as a notice at the top of the home. Settings, Access says what
changed in plain words and puts it right through Power Setup, or says what to do on this TV and
opens the screen for it. Don't show this again accepts the TV as it now is. Nothing you never set
up, or undid yourself, is mentioned, and no backup carries these notes to another TV.

If the TV's storage is damaged, Lounge carries over everything it can still read. Where some of
your settings could not be saved, a notice at the top of the home restores the last backup in one
press. Lounge keeps one by itself before each update, the newest three, and the phone companion's
More page can restore any of them. They hold no passwords or sign-ins.

Where Android backs the TV's apps up to a Google account, Lounge's look goes with them and nothing
about the TV itself: a new TV begins with setup and has the phone page off.

If Lounge itself cannot start, it says so on a plain screen with ways on: try again, look for an
update, open the TV's settings, or go to another home screen. Unless the TV is simply full, a code
to scan with a phone is beside them. It opens a report on GitHub, already filled in with Lounge's
version, the TV's model and Android version, how Lounge closed and its own last lines about
starting. Addresses, keys and anything in quotation marks are left out of it, the phone shows the
whole report before anything is posted, and nothing is sent from the TV.

## The TV's own settings

Settings has rows for the TV's network screen, showing Wi-Fi or
Ethernet, its sound screen, showing where the sound comes out, its pairing screen for remotes,
controllers and headphones, and the rest of its settings. While sound goes to Bluetooth
headphones or a speaker, the top bar names them. With Nearby devices allowed, the pairing row
shows the battery of each device that reports one, and Lounge says when one runs low. Some TVs
keep their pairing screen to apps allowed Nearby devices: there the row asks for it first, and
if you say no it opens the TV's settings and says what to look for. After ten seconds without a
network the top bar says so, and OK there opens the network screen.

## Search

One box for apps, what you've been watching and whatever the plugins can find, each
plugin's results showing as they arrive. Speak,
in the top bar and beside the box, listens through the TV's own speech service, which may send
what you say to its maker; Lounge keeps only the words. It asks for the microphone first, and if
you say no it uses the TV's own listening screen where there is one.

## Ask AI

Off unless you turn it on. Settings, Ask AI takes you to choose the model that
answers: one on your own network, such as Ollama, or an online service you hold a key for. Speak
in the top bar then reads Ask AI, and what you say goes to that model with what the home screen
shows and what the TV's apps say of their titles: names, what their tiles say, and a title's
year, genres, running time and what it is about. So "what is this about" gets an answer, not a
guess. Things in your home are left out until you let Ask AI switch them. It answers with a
sentence or with up to four things on this TV to open, and "open Netflix" simply opens it. Asked for a kind
of thing, such as horror films or films from 2020, it looks through what the TV has by genre and
by year as well as by name. It
says what is on now and next, pauses, resumes or skips what is playing, and turns the sound up,
down or off. It also does what a tile's own menu does when you ask: pins something to the Stage,
keeps an app at the front of Your apps, marks something as watched, or hides it, which Back takes
back while the corner says so. "Use the Opera theme" changes the theme, and "make the room look
like a forest at night" makes one of your own from walls and a lamp it chooses, which a next wish
such as "a bit darker" then changes while it is the theme in use. A theme you made yourself, or
have changed since, is never altered: Ask AI makes a new one beside it. You can type a question too, from a row under Search's
results or the Ask AI button on the phone's Remote page, where the answer then shows on the phone
as well as on the TV. While the model works the panel says what it is looking for, and its answer
appears as it is written where the model's server sends it that way. Every answer names the model,
because a model can get things wrong, with follow-up questions under it as buttons, and when the
model gives nothing the panel says why and offers a search instead.

Switching things at home, the TV's controls and reading answers aloud each have their own switch,
all off to start, and even then Ask AI asks before it switches a lamp, sets the sleep timer or runs
one of the TV's controls. It asks before it starts Kids mode too. Answers are read aloud only when you asked by voice and nothing is
playing. The sheet also lists the server's models, with a test question that times the answer.
With the Home Assistant plugin set up, Answered by hands questions to Home Assistant's own
assistant instead: it is sent only your words, so it cannot find or open things on the TV, and it
switches things by Home Assistant's rules without asking on the TV. While Ask AI is off, nothing
new leaves the TV, and Search keeps its own Speak either way.

## Kids mode

Settings, Kids mode gives children a home of their own on the same TV: choose the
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

## Screensaver

Under Style, choose Pictures, one of twenty-four abstract scenes drawn on the GPU in
your theme's colours, one of five 2D scenes, or Mix, which plays every scene in turn for a few
minutes each. The 2D scenes are flat and light on the TV, so they suit slower TVs, and they work on
every Android version Lounge does; the abstract ones need Android 13. Pictures
shows artwork from the Stage and the rows with a slow push-in, or, with a plugin such as Immich
photos or Art mode, your photos or paintings, a painting hung whole on a dark wall. The clock moves
a little each minute and crosses the screen every ten, the light goes lower late at night and
after half an hour, and a line under the clock says what is playing. Plugins can add scenes
([PLUGINS.md](../PLUGINS.md#screensavers)), and any scene can also run behind the home screen, dimmed
so the tiles stay the brightest thing in the room.

<p align="center">
  <img src="readme/scenes.svg" width="100%" alt="The screensaver's twenty-nine scenes as the TV draws them, each with the clock in a lower corner: Ink, Current, Rain, Smoke, Embers, Shallows, Lava, Aurora, Silk, Curtain, Moonpath, City, Record, Eclipse, Gravity, Orbit, Tide, Lanterns, Snow, Palace, Matinee, Noir, Jellyfish, Dunes, Toy Theatre, Koi, Deco, Night Train and Bounce. A thirtieth choice, Mix, shows every scene in shuffled order.">
</p>

## Setup

Five screens on first run: the look, what to allow, making it the home screen, pairing
a phone, done. All of it is in Settings afterwards.

## About

Settings, About and updates, About Lounge shows the version and codes to scan that
lead here, to reporting a problem, to what's new and to its maker on X. Support Lounge, after it,
has codes for giving with Bitcoin, DigiByte, Bitcoin Cash or PayPal. Absolutely anything helps.

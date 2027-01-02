# Writing a Lounge plugin

A plugin adds things to the home screen: episodes to continue, rows of its own, channels in
Live now and the guide, or a wallpaper. It is a WebAssembly module in a signed `.lgp` bundle that
runs inside the launcher's Rust core. It cannot touch Android, the file system, sockets or other
plugins. It can fetch from the hosts it names, keep a small private store, read its own
settings, and log. Everything it publishes is plain data; the launcher fetches the artwork,
draws the tiles and lights the room.

There are three ways into this:

| You want to | Read |
|---|---|
| Make your first plugin, step by step, with something on your TV at the end | [Your first Lounge plugin](docs/PLUGIN_TUTORIAL.md), about half an hour |
| Do one particular thing: open an app, ask for a password, answer search | [Plugin recipes](docs/PLUGIN_RECIPES.md), each a short piece of code to copy |
| Look up a field, a rule or a limit | This page |

The code in the tutorial and the recipes is in `plugins/examples`, where it is built and tested
with Lounge itself. The plugins that come with Lounge are in `plugins/` too, each a complete
plugin for a real service; [Which plugin to read](#which-plugin-to-read) says what each one
shows.

## On this page

- [The idea in a minute](#the-idea-in-a-minute): what Lounge asks a plugin, and the words this
  page uses.
- [Quick start](#quick-start): the commands, for when you have done this before.
- [How a plugin is run](#how-a-plugin-is-run): when each call happens, errors, signing in,
  search, artwork.
- [The manifest](#the-manifest): every field, with
  [which hosts a plugin may reach](#which-hosts-a-plugin-may-reach), [settings](#settings), and
  what [older and newer Lounges](#older-and-newer-lounges) do with a field they do not know.
- [Items](#items): where an item goes, what a tile shows, rows made at a refresh, artwork,
  channels.
- [Actions](#actions): what a press does.
- [Sheets](#sheets): a panel at the side for things to switch and set.
- [What the person did](#what-the-person-did): being told of a mark as watched or a hide.
- [Answering Ask AI](#answering-ask-ai), [Screensavers](#screensavers) and
  [Translations](#translations).
- [The host](#the-host): everything a plugin can ask of the TV.
- [Testing without a TV](#testing-without-a-tv): `lgp-tool run` and `cargo test`.
- [Bundling, signing and updates](#bundling-signing-and-updates) and [Limits](#limits).
- [The wire interface, for other languages](#the-wire-interface-for-other-languages).
- [Checklist before you share it](#checklist-before-you-share-it).
- [Which plugin to read](#which-plugin-to-read) and
  [the built-in plugins, one by one](#the-built-in-plugins-one-by-one).

## The idea in a minute

Lounge calls a plugin; a plugin never runs by itself. Each call is a function you write, and
only the first is needed:

| Function | Lounge calls it | It returns | Time it has |
|---|---|---|---|
| `refresh` | When the plugin is turned on, every `refresh_minutes` while the screen is on, when a setting changes, and when someone asks on the phone | The items to show, an error as a sentence, or a step for the person to take, such as signing in | 3 minutes |
| `search` | As the person types on the search screen, for a plugin of the `search` kind | Items that match | 12 seconds |
| `resolve` | When the person presses an item or a sheet row whose action says `resolve` | What to open, or nothing when the plugin did the work itself | 12 seconds |
| `sheet` | When one of its sheets opens, and every few seconds while it is open | The rows of the sheet | 12 seconds |
| `told` | After the person marks one of its items as watched or hides it, for a plugin whose manifest sets `told` | Nothing | 12 seconds |
| `chat` | When the person asks Ask AI something, for a plugin of the `assistant` kind | A reply | 75 seconds |

The module is loaded fresh for every call. Nothing lasts from one call to the next except what
the plugin puts in its store.

The words this page uses:

| Word | Meaning |
|---|---|
| Manifest | What the plugin says of itself once: its name, its rows, its settings, the hosts it may reach. |
| Item | One thing a refresh or a search returns. Most are tiles; a channel, a wallpaper and a row made at a refresh are items too. |
| Row | A strip of tiles on the home with a title. The manifest declares rows, and a refresh can make more. |
| Action | What pressing an item does: open an app, play a stream, open a sheet, or ask the plugin at that moment. |
| Sheet | A panel at the side of the screen that the plugin describes and the TV draws. |
| Host | The TV as the plugin sees it: the functions under `host` in the SDK. |
| Store | The plugin's private key-value store on the TV, which outlasts restarts and updates. |
| Setting | A field the person fills in on the plugin's page, on the TV or the phone. |
| Bundle | The signed `.lgp` file that is the plugin. |
| `lgp-tool` | The command that starts a plugin, runs it on a computer, signs it and sends it to a TV. |

## Quick start

This is the short version. [Your first Lounge plugin](docs/PLUGIN_TUTORIAL.md) goes through the
same steps one at a time and explains each.

You need stable Rust with the wasm target, and `lgp-tool`, which starts a plugin, runs it on
your computer, signs it and sends it to the TV. Nothing else from this repository has to be on
your computer, and the TV keeps the Lounge it already has.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --git https://github.com/Gingerbreadfork/lounge lgp-tool
```

Start a plugin, see what it would show, and put it on the TV:

```sh
lgp-tool new my-plugin      # a crate that builds as it is: a manifest, a row and two tiles to read
cd my-plugin
lgp-tool run                # builds it, then prints its log and every item the TV would show
lgp-tool install --on       # builds it, signs it, sends it to the TV and turns it on
```

The first `install` asks for the TV's address and for the six digits, both shown on the TV
under Settings, Phone companion, and pairs your computer with the TV as a phone is paired.
After that it asks nothing: change the code, run `lgp-tool install`, and it waits for the
plugin's refresh on the TV and prints how that went, with the lines the plugin logged there.
`--tv` names another TV, and each one is paired once. Forgetting the paired phones on the TV
forgets the computer too, and the next `install` asks for the digits again.

The plugin's settings can be filled in from the same place, and its log read:

```sh
lgp-tool set server=http://nas:8096       # saves the setting, then waits for the refresh as install does
lgp-tool set --ask password               # asks for the value, hidden as it is typed
lgp-tool set server=                      # clears it
lgp-tool log                              # what the plugin has logged on the TV
lgp-tool remove                           # takes it off the TV, with its settings and what it kept
```

Each is about the plugin whose bundle is in the folder. Name another by its folder, its `.lgp`
file or its id, as in `lgp-tool log com.you.thing`. `--ask` says so first on a terminal that
cannot hide typing. `remove` asks before it removes, and `--yes` answers for a script.

`new` gives the plugin the id `local.` and the folder's name, or the one `--id` names, and
`--name` is the name the TV shows. Its `Cargo.toml` takes the SDK from this repository at the
release the tool belongs to, named by its `tag`; change the tag to a later release for what
that release added. `src/lib.rs` is the whole plugin. One that reads a service looks like this:

```rust
// src/lib.rs
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext};

pub struct Mine;

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "com.example.mine".into(),
            name: "My plugin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "What it puts on the screen, in one sentence.".into(),
            publisher_name: "Your name".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["api.example.com".into()],
            refresh_minutes: 30,
            rows: vec![],
            settings: vec![],
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let body = host::get_text("https://api.example.com/continue")?;
        sdk::info!("fetched {} bytes", body.len());
        Ok(vec![Item {
            id: "ep:42".into(),
            kind: ItemKind::Resume,
            title: "The Bear".into(),
            subtitle: Some("Honeydew".into()),
            season: Some("2".into()),
            episode: Some("4".into()),
            duration_ms: Some(30 * 60_000),
            position_ms: Some(12 * 60_000),
            last_used_ms: Some(ctx.now_ms - 3_600_000),
            thumbnail: Some("https://api.example.com/art/42.jpg".into()),
            action: Action::view("myapp://episode/42"),
            ..Default::default()
        }])
    }
}

sdk::export_plugin!(Mine);
```

`run` fetches live by default; [Testing without a TV](#testing-without-a-tv) has its flags. A
crate made by `new` from a release after 0.9.8 starts with one test, which `cargo test` runs on
this computer.

`lgp-tool build` writes the signed bundle, `my_plugin.lgp`, beside `Cargo.toml` and sends it
nowhere. That file is the plugin: give it to anyone, and they install it from the phone. With
Phone companion on in the TV's Settings, open the Plugins page on the phone and choose the file,
or paste a link to it. A plugin that arrives this way starts off; fill in any settings, turn it
on, and the first refresh runs. The TV's Plugins settings show the same things, including the
plugin's recent log lines, which is where your `sdk::info!` lines end up.

## How a plugin is run

The core loads your module fresh for every call, with a fuel budget, a memory cap and a time
limit, so a runaway loop or a leak ends that call and nothing else. Host functions cost fuel
too, so a loop of `kv_set` runs out like a loop of arithmetic. There is no state between calls
apart from the key-value store. `refresh` runs when the plugin is turned on, every
`refresh_minutes` while the screen is on, when a setting changes, and when someone asks for it
on the phone. A refresh that fails is tried again after 5 minutes when `refresh_minutes` is
longer, and each time it fails again the wait doubles, up to `refresh_minutes`. When the last
answer your plugin got was a 401 or a 403 the wait goes on growing to 6 hours, so a changed
password does not get the account locked. Refresh now, a changed setting or a restart of Lounge
tries at once and starts the count over. What the last good refresh brought stays on the home
meanwhile, except when a `required` setting with no `default` is empty: then a refresh that
fails or asks takes the plugin's items and rows away, since they were read with a setting that
is gone. A plugin with no single setting it needs says the same itself: with nothing set up to
read, return `sdk::nothing_yet("Nothing to show yet. Add ...")`, which shows the sentence on the
plugin's page and brings no items, where an error would leave the old ones standing.

An error the plugin returns is shown on the TV and the phone exactly as the plugin wrote it: on
the plugin's page for a refresh, and as a message on the TV when a `resolve` fails. Write it as a
sentence with the cause and the fix ("Jellyfin didn't answer at 192.168.0.20:8096. Check the
server, then try again."), and put the raw cause in the log. A failed `resolve` shows as written
only when it reads as a sentence: it starts with a capital letter, ends with a full stop or a
question mark and is at most 400 characters. So lead with a word and put an address after it
("The server at nas:8096 didn't answer like a Jellyfin server."). When the module itself stops, out of
fuel or time or on a trap, the TV says the plugin stopped partway through and the log says why.

A refresh that cannot go on until the person does something says so instead of failing:
`return Err(sdk::sign_in("https://example.com/activate", &code))` for a sign-in with a code, or
`Err(sdk::ask(Ask { .. }))` for anything else, such as a link with no code or a setting still to
fill in. The plugin's page then shows a step to take rather than a problem: a QR code of the
link on the TV, a button on the phone, and the code in large type. With `watch` set, as
`sign_in` sets it, the TV refreshes the plugin every 5 seconds for 5 minutes, and after that
while the plugin's page is open on the TV or the phone, for up to half an hour at a time, so it
carries on by itself once the code is entered. `say` is the whole instruction as a sentence, for
the log and for anything that shows only text. Write an `Ask` with `..Default::default()` after
the fields you set, so a field Lounge adds later does not stop your plugin building.

A plugin that keeps its code between refreshes says under which key of its store, with
`sdk::sign_in_kept(link, &code, "device")` or the ask's `code_key`. Its page then offers
"Get a new code", for a code the service no longer takes or one entered on the wrong account:
the TV deletes that key and refreshes, and the plugin, finding no code, asks its service for
another. Keep under that key only what should go when the person starts again.

A plugin that keeps a sign-in in its store names the keys that hold it in the manifest's
`sign_in_keys`: the token, and whatever was read with it that would be wrong for someone else,
such as the account's id or its list of servers. While one of them holds a value and no sign-in
step is showing, the plugin's page on the TV and on the phone offers "Sign out", which asks once
more first. The TV then deletes those keys and a `callback` not yet read, takes the plugin's tiles
off the home and refreshes it, and the plugin, finding no token, asks for the sign-in again. A
plugin that is off is signed out the same way and not refreshed. A call that was running when the
person signed out can neither write those keys nor delete them, and what a refresh brings is
dropped; a search, a press or a sheet that was running still answers. Settings stay as they are,
so a plugin that signs in with a password from its settings signs in again at that refresh.
Leave out of the list this TV's own device id, a code that is still waiting, a wait the service
asked for and anything kept of public things. Write a listed key only once someone is signed
in: an empty list or `{}` saved before that is a value, and makes the page offer Sign out with
no one to sign out. An empty value is the same as none. Lounge 1.1.1 and older offer no Sign out.

Two plugins refresh at a time, and a plugin never has two refreshes running: one asked for while
it refreshes follows it. `search` and `resolve` each run on a thread of their own for
each plugin, so pressing a tile never waits for a refresh, a search or another plugin. A press is
given up on after fifteen seconds.

When `resolve` does the work itself and returns nothing to open, the TV refreshes the plugin a
quarter of a second later and once more two seconds after that, for a device that reports late.
Presses in quick succession bring one refresh. So a tile that says "Off" says "On" about a
second after it is pressed, with no code for it in the plugin: let `refresh` read the state and
`resolve` change it.

When a press opens another app, the TV refreshes the plugin once the person is back on the home,
since what the plugin shows may have changed there. A tile's press and a sheet row's both count;
Lounge 0.9.9 and older do this for a tile's press alone.

A refresh that worked can still leave the person something to know, such as a playlist so long that
its guide does not fit. `sdk::note(Some("So many channels leave no room for the guide. Choose a
group."))` shows the sentence on the plugin's page beside what the refresh brought, and
`sdk::note(None)` takes it away. It stays until the plugin says otherwise, so say one or the other in
every refresh that works. An error or an ask is shown in its place while there is one. Lounge 1.0.6
and older show nothing of it.

A plugin that reads several feeds, channels or servers does well to show what came when one of them
fails, and to say which did not. `sdk::note_failures(failures)` shows the sentences the refresh
would fail with, the first three of them, and none when there are none. They stand under what
`sdk::note` says and are kept apart from it, so each is changed and taken away by its own call.

A sign-in that ends in a browser needs no code. `host::callback()` gives the address of a page
on the TV, such as `http://192.168.0.20:8787/signin/tv.example.mine/Hq3…`, for the service to
send the person's phone back to; it is there while the phone companion is on, so say so when it
is not. The address ends in a key only your plugin is told, and it changes after each sign-in
that lands, so use it as given and do not keep it. Ask with a link and `watch`, and when the phone lands on the page the TV keeps the query it
arrived with, shows "Signed in. Look at the TV." and refreshes the plugin, which reads the query
once with `host::take_callback()`. Only a plugin that is asking is handed one, only at the address it was given,
and the query is cut at 2 KB. Put a value of your own in the link all the same and check that it
comes back, as the service's own rules for such a sign-in ask.

`search` runs as the user types on the TV's search screen, for plugins whose manifest lists the
`search` kind and whose required settings are filled in. Each plugin that finds something gets a
row under its own name as soon as it answers, with one picture for each result: its poster, else its thumbnail, else
its logo, which makes the row compact tiles. The results' actions work exactly as they do in a
refresh. A search that a newer one has replaced is not run at all, and one already running is
stopped at its next host call.
`resolve` runs when the user selects an item whose action says `resolve`.

The host fetches artwork for you, four pictures at a time, caps each at 4 MB (12 MB for a
wallpaper), scales it to every size the screen needs and takes the palette that lights the
focused tile. Give it a direct image URL under one of your `fetch_hosts`; a picture that fails
to download is simply a tile without one, so prefer modestly sized files. Each URL is downloaded
once however many items name it, earliest items first. One refresh may download up to 600 new
pictures, 192 MB, in two minutes; what does not fit comes with later refreshes, since pictures
already downloaded cost nothing. Downloads a refresh no longer names are deleted.

## The manifest

```json
{
  "id": "tv.lounge.iptv",
  "name": "IPTV playlist",
  "version": "0.1.0",
  "description": "Channels from an M3U playlist, with programme information from an XMLTV guide.",
  "publisher_name": "Lounge",
  "kinds": ["content", "epg"],
  "fetch_hosts": ["$playlist_url", "*"],
  "refresh_minutes": 60,
  "rows": [{ "id": "recent", "title": "Recently added", "style": "poster" }],
  "settings": [
    { "key": "playlist_url", "label": "Playlist address (M3U)", "kind": "url", "required": true, "help": "…" },
    { "key": "password", "label": "Password", "kind": "password" }
  ],
  "homepage": "https://example.com"
}
```

| Field | Meaning |
|---|---|
| `id` | A reverse-domain name: lowercase labels of letters, digits and dashes joined by dots, at least two labels. It names the plugin's directory on the TV, so it never changes. |
| `name`, `description`, `publisher_name` | What the TV and the phone show. The description is one sentence. |
| `version` | Shown to the user; updates may carry any version, the signature is what matters. |
| `kinds` | What the plugin does: `content` (items and rows), `epg` (channels and schedule), `wallpaper`, `screensaver`, `search`, `assistant` (answers Ask AI; see [Answering Ask AI](#answering-ask-ai)). |
| `fetch_hosts` | The hosts `fetch` may reach and pictures may come from, each shown to the user in words: a host's name, `*.example.com`, `*`, `$key` for a host the user names in a setting, or `local-network`. See [Which hosts a plugin may reach](#which-hosts-a-plugin-may-reach). |
| `refresh_minutes` | How often `refresh` runs while the screen is on; at least 5, 0 means the host's default. |
| `refresh_seconds` | For a plugin that shows the state of things at home, such as lights: how often `refresh` runs instead, at least 15. It counts only while every host in `fetch_hosts` is on the home network with the settings as they stand, so a `$key` that names a public server falls back to `refresh_minutes`, and so does any `*`. A refresh that fails waits at least a minute before the next. Leave it out, or 0, for anything else. |
| `rows` | Rows of your own, in order. `style` is `landscape` (16:9 tiles), `poster` (portrait) or `compact` (a small tile of two lines beside the item's `logo`). Items name a row by its `id`, which never changes. A row's `title` says what it holds and where from, such as "Recordings on Tvheadend", so two plugins never show the same header. A refresh can make more rows and give these other titles; see [Items](#items). |
| `settings` | Fields the user fills in on the TV or the phone: text, a list, an address, a number, a toggle, a choice, or a password. See [Settings](#settings). |
| `homepage` | A link shown on the plugin's page. |
| `self_signed_servers` | `true` when the servers the plugin reaches present a certificate of their own rather than one a public authority signed, as Sunshine's web interface and many home servers do. The TV then skips the certificate check for a server named through `$key`, an IP address or local name in `fetch_hosts`, or a `local-network` name, and only while the connection lands on a home-network address: a public name, and any name that resolves to the public internet, is always verified. The plugin's page tells the user. Set it only when the plugin needs it. |
| `for_apps` | Packages of the apps whose watching the plugin brings to the home, such as `com.plexapp.android`. While one is installed and the plugin is off, the home shows a tile that opens the plugin's page, until the plugin is turned on or the tile dismissed. Leave it empty for a plugin that goes with no app. |
| `locales` | The manifest's own text in other languages: `{"de": {"Weather": "Wetter", "Town or city": "Ort"}}` gives, for each language tag, the English of a name, description, row title, label or help and how that language says it. The SDK fills it from the plugin's catalogs. A text it does not list is shown in English, and the installer refuses a manifest that translates text it does not contain. |
| `answers_alone` | For an `assistant` that is a whole service of its own, such as a home's voice assistant: `true` has the TV give `chat` only what the person and the assistant said. See [Answering Ask AI](#answering-ask-ai). |
| `told` | `true` for a plugin that passes on to its service, or notes for itself, what the person marks as watched or hides among its items. Without it the plugin is told nothing. Its page says so to the person. See [What the person did](#what-the-person-did). |
| `sign_in_keys` | The keys of the store that hold the plugin's sign-in and what was read with it, such as `["token", "servers"]`: at most 32, each of up to 256 bytes. While one of them holds a value the plugin's page offers Sign out, which deletes them all and refreshes the plugin. Leave it out for a plugin that keeps no sign-in. Lounge 1.1.1 and older read past it. See [How a plugin is run](#how-a-plugin-is-run). |
| `min_lounge` | The oldest Lounge the plugin runs on, such as `"1.2"`. A TV with an older one refuses the install and says which version is needed. Leave it out for a plugin that runs on any. See [Older and newer Lounges](#older-and-newer-lounges). |
| `assets` | The pictures the bundle carries, each file's name with the SHA-256 of its bytes. `lgp-tool` fills it in from the `assets` folder, so leave it out of `Plugin::manifest()`. See [Items](#items). |
| `icon` | The plugin's own icon, shown beside its name in the TV's list of plugins, in the phone's, and where the plugin is named as a source of Continue watching: a square PNG from 64 to 512 pixels a side and at most 64 KB, as base64. `icon: sdk::icon!("icon.png")` reads the file beside `Cargo.toml`. Without one it is shown with the icon of an app in `for_apps` that is on the TV, or a glyph. |
| `sent_to` | For a plugin with more than one server: which address setting each `password` is sent to, as `{"sonarr_key": "sonarr"}`. A password named here is forgotten only when that address moves to another host; one not named is forgotten when any address does. |

The manifest ships as `manifest.json` in the bundle and is also returned by `lg_manifest`;
the installer refuses a bundle where the two disagree on `id` or `version`. The SDK writes both
from `Plugin::manifest()`, and `lgp-tool` adds `assets` to the one in the bundle. Write it with `..Default::default()` after the fields you set, so a field
a later SDK adds does not stop your plugin building.

### Which hosts a plugin may reach

`fetch_hosts` lists every host `fetch` may reach, redirects included, and every host the TV
may fetch a picture from. The plugin's page shows the list to the person in words. An entry is
one of these:

| Entry | What it allows |
|---|---|
| `api.example.com`, `192.168.0.20` | That host: a name or an IP address, with no scheme, port or path. |
| `*.example.com` | The subdomains of that name. A wildcard needs at least two labels under it. |
| `*` | Any host on the public internet. |
| `$key` | Whatever host the person enters in the setting `key`, or every host when they enter several separated by spaces, commas or semicolons, the Chinese ， 、 and ； among them. A space or a new line is the sure separator: what follows a comma in a link with a path, a query or a sign-in is read as part of that link. This is how a plugin reaches the servers a person names, at home or not. |
| `local-network` | Any home-network IP address or local name, for a plugin that finds devices itself, such as a tuner. A local name is one label, or one under `.local`, `.lan`, `.home.arpa` or `.internal`. |

The TV checks the address every name resolves to, and two rules follow from that:

- The home network is reachable only through `$key`, `local-network`, or an entry that is itself
  an IP address or a local name. A wildcard or a public name never reaches it.
- Loopback and the TV's own addresses are reachable only through an entry that is literally
  `localhost` or an IP address, or through a `$key` setting into which the person typed one of
  those, as for a server that runs on the TV itself. Every port at that address is then open to
  the plugin. A name that is looked up never leads there, and neither does a `choice`, a
  `toggle` or a `number`, whose values are not the person's own words.

### Settings

A setting is a field the person fills in on the plugin's page, on the TV or the phone. Each one
in the manifest's `settings` has:

| Field | Meaning |
|---|---|
| `key` | The name the plugin reads it by. It never opens with `$`, which Lounge keeps for keys of its own. |
| `label` | The field's name on screen, calling a web address an address ("Server address"). The TV and the phone add "(optional)" to a field that is not `required`, except a toggle or a choice, which always have a value. |
| `kind` | What the field holds; see the next table. Text when left out. |
| `required` | `true` for a field the plugin cannot work without. `search` is not called until every required field is filled in. A `default` does not fill one in: the plugin can be turned on only once a value is saved, so give a required field no `default`. |
| `default` | What `setting` returns while nothing is set. The TV and the phone show it in the field. |
| `help` | A line under the field, a toggle's included. The TV shows a help of up to 160 characters whole, and of a longer one only its first sentence, up to the first full stop and space. So a longer help opens with one sentence that stands alone, and the phone shows the rest. |
| `options` | For a `choice`: what can be chosen. |
| `min`, `max` | For a `number`: its bounds, either or both. |

| `kind` | What it holds | How the plugin reads it |
|---|---|---|
| `text` | One line of text. | `host::setting(key)` |
| `list` | Text with several entries. The phone shows a box of many lines and stores the line breaks; the TV's field has one line. | `host::setting(key)`, split on spaces and commas as well as lines. `sdk::words::is_comma` and `is_semicolon` know the marks a Chinese keyboard types, ， 、 and ；. |
| `url` | An address, such as a server's. | `host::setting(key)`, or `host::server_setting(key, label)` |
| `number` | A number. With a `min` or a `max` it is kept as a plain number, so `7.0` is read as `7`, one typed past a bound is kept as that bound, and words that are no number are not kept. With neither, whatever is typed is kept. | `host::setting(key)`, then parse it |
| `toggle` | A switch, stored as `true` or `false`. | `host::setting(key)`, compared with `"true"` |
| `choice` | One of its `options`, from 2 to 24 of them, each a `value` the plugin reads and a `label` people see, both one line of up to 32 characters. Its `default` is one of those values, so it always has one and is never `required`. The TV steps through the labels with OK, Left and Right, and the phone lists them. | `host::setting(key)` gives the `value` |
| `password` | A secret. It is never shown back, and it stays out of backups. | Only `host::secret(key)`; `setting` returns nothing for it |
| `secret_url` | An address that carries credentials, such as a provider's playlist link. A secret in the same way, but shown while it is typed. | Only `host::secret(key)` |

After an update that changes a choice's options or a number's bounds, a value kept before is
read as it would be kept now, or as the default. A Lounge that does not know `min` and `max`
ignores them, so a plugin that cannot do without them still checks the number itself.

### Older and newer Lounges

A plugin outlives the Lounge it was built for, and may be installed on an older one. What a
Lounge does not know it passes over where it can: a manifest field or an item field is ignored,
a kind in `kinds` brings nothing, a row `style` is drawn as `landscape`, a sheet row reads as
text, a glyph falls back to the `logo`, and an item of a kind it does not know is left out with
a line in the plugin's log. A setting of a kind it does not know is one the person could not
fill in, so that plugin is refused with a sentence that asks for a newer Lounge.

When the plugin cannot do its job on less, say so with `min_lounge`. When it can, and only does
more where there is more, ask at run time: `host::lounge_at_least("1.2")` is true on that
Lounge and every later one, and `host::lounge_version()` is the version itself. Lounge 0.9.8
and older do not say which they are and do not read `min_lounge`: there `lounge_version` is
nothing and `lounge_at_least` is false, so a plugin that must not run there returns an error
from `refresh` that says to update Lounge. There `host::hidden_rows()` is empty, as if every
row were shown. They are also stricter: a kind, a row style or a
setting kind they do not know stops the install, and an item of a kind they do not know fails
the refresh.

## Items

```json
{
  "id": "resume:e1",
  "kind": "resume",
  "title": "The Bear",
  "subtitle": "Honeydew",
  "season": "2", "episode": "4",
  "duration_ms": 1800000, "position_ms": 900000,
  "last_used_ms": 1760800000000,
  "poster": "https://…/primary.jpg",
  "thumbnail": "https://…/thumb.jpg",
  "logo": "https://…/logo.png",
  "row": "recent",
  "action": { "view": "jellyfin://…", "fallback_launch": "org.jellyfin.androidtv" },
  "channel_id": "abc.au", "channel_name": "ABC TV", "channel_number": "2",
  "start_ms": 1760800000000, "end_ms": 1760803600000,
  "is_new": false, "weight": 0
}
```

**Where an item goes.** A `resume` item joins Continue watching and is a candidate for the
Stage; one with no position or progress, such as a show's next episode, is shown as up next. A `channel` joins Live now and the guide, and `schedule` items fill in what is on it. A
`program` goes into the row its `row` names; without one it goes nowhere. One in a row with no
`action` is a tile to read, such as a day's weather: selecting it opens nothing and makes no
sound, it cannot be pinned to the Stage, and search leaves it out. A `wallpaper` is a
picture for the screensaver: give it the picture as `thumbnail`, a `title` and, if you like, a
`subtitle`, which goes under the title on the screen; it needs no `action`. The picture is
prepared for the panel, at 1920×1080 or 3840×2160, and never made larger than it came, so send
the largest picture you have up to 12 MB and 13 million pixels. A wallpaper with `framed: true` is kept whole in its own shape and hung on the dark
wall with a shadow, as a painting; the rest fill the screen. A `screensaver` is an abstract
screensaver the TV draws itself; see [Screensavers](#screensavers).

**Rows made at a refresh.** A list only a refresh knows of, such as each of a person's
playlists, gets a row by an item of the `row` kind: its `id` is the row's, its `title` the
heading and its `row_style` how the tiles are drawn, as `style` is in the manifest. Other items
name it in `row` exactly as they name a manifest row. In Rust, `Item::new_row("list:42",
"Watchlist on Trakt").styled(RowStyle::Poster)`. Such a row is like any other: Settings, Rows
lists it, the person can hide or move it, and it is drawn while it holds something. The
manifest's rows come first on a home nobody has arranged, then these in the order they were
published. Published with the `id` of a manifest row, it gives that row its title, and its
style when it names one, which is how a row is named after the room the TV is in. Every refresh
replaces the rows the one before published, and a refresh that fails leaves them as they were,
but for the one case under "How a plugin is run".
Keep a row's `id` the same from one refresh to the next, since the person's place for it and
their choice to hide it go by that id. `host::hidden_rows()` is for putting back elsewhere what
a hidden row took: a plugin that moves items out of one row into a row of their own leaves them
where they were while that row is hidden. A hidden row still feeds search and Ask AI, so keep
filling it. A plugin that has read `hidden_rows` is refreshed a moment after one of its rows is
hidden or shown. A row and an item may share an id. A title is shown on
one line, so a line break in it becomes a space. The SDK sends a refresh's rows ahead of its
items; a module written without it does the same, since the TV reads only the first 4,000
entries of a refresh. An item that names a row neither the manifest nor the refresh has is
shown nowhere, and the plugin's log says so.
Lounge 0.9.8 and older do not know the `row` kind.

**Ids.** An item's `id` must be unique within one refresh and stay the same from one refresh to
the next. When two items share an id, the first is kept and the plugin's log says how many were
left out. The first 2,000 items of a refresh are kept, so put what matters first.

**What a tile shows.** `title` is the first line; `subtitle` the second, in the launcher's own
voice: sentence case, commas between facts, never dots, and lengths and times in words ("S2 E4,
Netflix", "Radiolab, 2 hours 25 minutes", "Starts in 3 hours"). `season` and `episode` are shown
as "S2 E4" when both are given. `duration_ms` with `position_ms`, or `progress` from 0 to 1,
draws the progress bar and "19 minutes left". `last_used_ms` orders Continue watching, newest
first; a resume item without one keeps the time Lounge first saw it. `added_ms` and `is_new` mark
new arrivals; `sdk::new_this_week` keeps the New badge to the past week. `weight` orders a row when recency does not. A row on the home shows its first 60
items in that order; search and the guide still reach the rest. A tile's title keeps to one
line, and one too long for it runs across while the tile is focused. `wrap_title: true` marks a
title to be read whole, such as a headline: in a `landscape` row it takes a second line, and is
cut at a word if it needs a third. Lounge 1.0.1 and older show it on one line.

**Beside the clock.** `beside_clock` is a reading of at most 12 characters, such as `"18°C"`,
that the TV keeps before the clock in the top bar, after the item's `glyph` or, with none the TV
knows, its `logo`. Put it on an item the home shows as a tile: it is there whether or not that
tile or its row is shown, so let a setting turn it on. It says how things are now, so leave it
off an item once that is out of date. The TV takes it down itself while the plugin's last
refresh has failed, and once no refresh has worked for twice `refresh_minutes`. The item's
`title` and `subtitle` are what a screen reader says of it. One reading is shown at a time, and
which one, when several items or plugins have one, is not promised. A reading that is longer or
has a line break is not shown, and the plugin's log says so. Lounge 1.2.8 and older ignore it.

**Controls.** A tile can be something to switch or set instead of something to watch. In a
`compact` row, give it a `glyph` from Lounge's own set and the TV draws that where the `logo`
would go: `battery`, `blind`, `bolt`, `camera`, `clock`, `door`, `drop`, `fan`, `garage`, `gauge`,
`home`, `humidity`, `light`, `lock`, `motion`, `person`, `plug`, `scene`, `script`, `shield`,
`smoke`, `speaker`, `sun`, `thermostat`, `toggle`, `tv`, `vacuum` or `window`. A name the TV does
not know falls back to the `logo`, then to a plain ring, so an older Lounge still shows the tile:
`bolt`, `clock` and `gauge` are a ring on Lounge 1.2.3 and older. `on` says
whether the thing is on: the glyph is lit for `true`, rests for `false`, and with no `on` at
all the tile has no state to show, as a scene has none. `tint` is the thing's own colour as
`"#RRGGBB"`, a lamp's for one; the TV makes it readable and uses it for the glyph and the glow
while the tile is on. Put the state in words in `subtitle` ("On, 60%", "Locked"), since the
glyph alone says only on or off. `more` names a sheet (see [Sheets](#sheets)) that holding OK
offers as "Adjust". A control is never put on the Stage. The TV controls that a remote button opens
over another app list up to eight controls that one press switches: a `light`, `plug`, `toggle`,
`fan`, `humidity` or `blind` with an `on`, and a `scene` or `script`. Two tiles that name the same
`more` sheet count as one thing there and the first is listed, so give each thing a sheet of its
own. Keep each tile's `weight` the
same from one refresh to the next, so tiles do not change places as their state does.

**What is never drawn.** `year`, `genres` and `summary` say of something to watch what no tile
has room for: when it came out, up to four genres with the main one first, and what it is about
in a sentence or two, of which the TV keeps the first 320 characters. With `duration_ms` they
are what Ask AI answers from when someone asks for a comedy under two hours or what a film is
about, on the home and in search results alike. They cost nothing to leave out, and nothing
else reads them. `plugins/jellyfin`, `plugins/emby`, `plugins/plex`, `plugins/kodi`,
`plugins/channels` and `plugins/archive` fill them from what their servers already send.

**Artwork.** `thumbnail` is 16:9 and feeds landscape tiles and the Stage's full-bleed picture.
`poster` is portrait and feeds poster rows; on its own it is also cropped for landscape tiles and
framed on the Stage over a soft backdrop. `logo` is a channel or publisher mark, fitted and never
cropped. Give both `thumbnail` and `poster` when you have them.

A server that gives its pictures only to a request that carries a key is told it in
`picture_headers`: names and values the TV sends when it fetches that item's `poster`,
`thumbnail` and `logo`, such as `{"X-Api-Key": "…"}` or an `Authorization`. They go only to the
server the picture's address names: once a redirect leads to another host, port or scheme, the
rest of the way is followed without them. A header is left out, with a line in the plugin's log
at a refresh, when its name is not a plain token, when its value is not one line of printable
ASCII, or when it is one of those that frame the request, such as `Host`, `Range` or
`Content-Length`, which are the TV's own to send. Where two items name one picture, the first
item's headers are the ones sent. A picture already downloaded is not asked for again whatever
its headers are now, so an address that means another picture for another account, such as
one ending in `/me/avatar`, wants something in it that tells the accounts apart. The same holds
for a picture that changes on the server: the TV knows a picture by its address, so give a new
picture a new address, such as a version or a date in its query. A Lounge that
does not know `picture_headers` fetches without them.

A picture that is the plugin's own, such as a symbol for each kind of weather, comes in the
bundle. Put the file in an `assets` folder beside `Cargo.toml` and `lgp-tool build` carries it.
An item shows it by naming it where an address goes:

```rust
logo: Some(sdk::asset("sun.png")),
```

That is `asset:sun.png` on the wire, and it works for `poster`, `thumbnail` and `logo`, in a
refresh and in a search. The TV draws it from the installed plugin, with no host to list and
nothing to fetch. A bundle carries up to 64 pictures, each of at most 512 KB and 4 MB together,
and `lgp-tool` packs PNG, JPEG, WebP and SVG files. An SVG serves as a `logo` only and is drawn
as it is at whatever size the TV needs, so a symbol stays sharp small and large. It is at most
64 KB, opens with its `<svg` tag or an XML line before it, and has no document type. A tile
whose only picture is an SVG takes no colour from it, so give it a `tint` if it should have one.
Lounge 1.2.8 and older show no picture for an SVG. A name is up to 64 lowercase letters, digits,
dots, dashes and underscores, opens with a letter or a digit and has no two dots together.
`lgp-tool run` says when an item names one the bundle does not carry, which the TV shows as a
tile without a picture and notes in the plugin's log. Lounge 0.9.8 and older show no carried
picture, and 0.9.8 refuses a bundle that carries more than twelve. A plugin installed there
has its pictures once it is installed again on a newer Lounge.

**Channels.** A `channel` item carries `channel_id`, `channel_name` and `channel_number`;
`schedule` items name the same `channel_id` with `start_ms` and `end_ms`. A `schedule` item needs
no `action`: selecting it plays its channel. One with a `start_ms` and no `end_ms` is on from its
start until something else is known, which is what a live stream is; its `subtitle` joins the
Stage's lines while it is on. The guide window the host wants is in `RefreshContext.window_hours`.
A refresh replaces everything the plugin published before, so note each guide you publish with
`sdk::guide_shown_from(ctx, from)`, and when only the guide fails, return `sdk::GUIDE_KEPT` as the
error while `sdk::last_guide_still_showing_from(ctx, from)` holds: the TV keeps the last guide and
tries again in 5 minutes. `from` is every setting the refresh uses, written as one string, so that
a refresh after one of them has changed is not held back by a guide made before it. Only a sum of
it is kept. Where the check does not hold, publish without the guide and call
`sdk::no_guide_shown()`.

## Actions

What happens when the user selects an item. The first field that is set wins, in this order:

| Field | What it does |
|---|---|
| `play` | A stream URL, opened in whatever player the TV has. `title` is handed to the player, and `start_ms` starts it part-way, for a resume point. `media` says what the stream is: `video`, the default, or `audio` for sound alone, which is offered to audio players first and to a video player on a TV that has none. Any other value plays as video. `headers` are names and values for the player to send when it asks for the stream, such as a user agent or a referrer. Whether they are sent is up to the player, and a header whose name is not a plain token or whose value is not one line of printable ASCII is left out, with a line in the plugin's log. A name counts once however its letters are cased. |
| `view` | An Android URI: a deep link such as `jellyfin://…`, a web address, or an `intent:` string. `fallback_launch` runs if nothing on the TV handles it. |
| `launch` | A package name to open. |
| `resolve` | A string handed back to your `resolve` at selection time, which returns one of the actions here. Use it when the stream URL is only known at the moment of playing, or when the plugin does the work itself, such as telling a player on the network to start: then return an empty action, and nothing more is opened. |
| `search` | A query for Lounge's own search: for a title that lives in some app the plugin cannot name. A search result never carries one. |
| `sheet` | The id of a sheet of yours to open at the side of the screen; see [Sheets](#sheets). |
| `live` | The address of a still picture, such as a camera's snapshot, shown full screen and fetched again about once a second through your `fetch_hosts`. `title` names it. Its `headers` go with each fetch, by the rules of an item's `picture_headers`, and are not given to the phone; Lounge 0.9.8 and older fetch without them. It rests after five minutes without a key. When it came from a `resolve` and the address stops answering, the same action is resolved again for a new one, so an address that carries a short-lived token is fine. |

`say` goes beside any of these, or alone: a sentence the TV and the phone show once the press
has worked, for a press with nothing else to show for it ("Movie time set"). Leave it out where
the tile itself will show the change. It is cut at 200 characters and an address in it loses
its query.

In Rust, `Action::play(url, title)` takes `.header(name, value)`, `.audio()` and
`.starting_at(ms)`, `Action::view(uri)` takes `.or_launch(package)`,
`Action::live(url, title)` takes `.header(name, value)`, and `Action::resolve(what)`,
`Action::sheet(id)` and `.said(words)` build the rest.

## Sheets

A sheet is a panel at the side of the screen for what one press on a tile cannot reach: every
light in a room, a thermostat's target, a list to choose from. The plugin describes it and the
TV draws it, so it looks and moves like every other sheet. Implement `sheet(id)`:

```rust
fn sheet(id: &str) -> Result<Sheet, String> {
    Ok(Sheet {
        title: "Living room".into(),
        subtitle: Some("2 lights on, 21°".into()),
        footnote: None,
        rows: vec![
            SheetRow::group("lights", "Lights"),
            SheetRow::press("light.sofa", "Sofa lamp", "toggle:light.sofa").glyph("light").value("On, 60%").on(true),
            SheetRow::step("light.sofa:level", "Brightness", "dim:light.sofa", "brighten:light.sofa").value("60%"),
            SheetRow::open("more", "More", "room:living_room:more"),
            SheetRow::confirm("lock.front", "Front door", "Yes, unlock the front door", "unlock:lock.front").glyph("lock").value("Locked"),
            SheetRow::text("sensor.window", "Window").value("Closed"),
        ],
    })
}
```

| Row | What it does |
|---|---|
| `press` | OK hands its `resolve` string to your `resolve`, exactly as a tile's would be. |
| `step` | Left and Right hand `down` and `up` to `resolve`; leave one empty at the end of the range. With a `resolve` of its own, which `.pressing(action)` sets, OK presses that. A held key steps as fast as you answer, one press at a time. |
| `open` | OK opens the sheet its `sheet` names; Back returns. |
| `confirm` | The first OK shows `ask` in place of the title and the second hands `resolve` over. Use it for anything hard to take back, such as unlocking a door, and word `ask` as Lounge words its own, "Yes, unlock the front door". |
| `group` | A label over the rows that follow. |
| `text` | A row to read. A kind the TV does not know is shown as one, so a newer plugin still reads on an older Lounge. |

Every row has an `id` that stays the same while the sheet is open: the TV reads the sheet again
every few seconds, and after each press, and keeps focus on the row by its id. `value` is the
state in a few words, shown at the row's end, and `on` lights it. `resolve` answers as it does
for a tile: nothing to open when it did the work, `say` for words, a `sheet` to open another, or
an error as a sentence, which the row shows until it is pressed again. Answer `sheet` quickly
and from what the last refresh kept in the key-value store where you can, since it is read
often; when a press changes something, update what you kept so the next read shows it at once.
A sheet opens from a tile whose action is `sheet`, from `more`, from a search result, or from
another sheet.

The phone shows the same sheet on its own screen when a tile is tapped there, and the TV carries
on with what it was showing. A step row has a minus and a plus button for `down` and `up`, and a
`live` picture opens full screen on the phone. Nothing in the plugin changes for this: the rows,
the actions and the answers are the ones the TV uses.

## What the person did

When someone marks one of your items as watched, or hides it, Lounge has already taken the tile
away. A plugin whose manifest sets `told` is then told, so the service the item came from can
know too and the next refresh does not bring it back. Implement `told`:

```rust
fn told(told: &[Told]) -> Result<(), String> {
    let mut failed = Vec::new();
    for done in told {
        let passed_on = match done.what {
            Deed::Watched => mark_watched(&done.item),
            Deed::Hidden => hide(&done.item),
            Deed::Shown => show(&done.item),
            _ => Ok(()),
        };
        if let Err(why) = passed_on {
            failed.push(format!("{}: {why}", done.item));
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
}
```

Each entry's `item` is the item's `id` exactly as you published it, so give items ids the
service knows, such as its own id for an episode. Its `what` is `Deed::Watched` for Mark as
watched, `Deed::Hidden` for Hide and `Deed::Shown` for an item shown again. `Deed::Unwatched`
is for a mark taken off, which no screen of Lounge offers at present, and one a later Lounge
adds reads as `Deed::Unknown`, so end the match with a case that does nothing. A showing again
may name an item you no longer publish, or one that was hidden while the plugin was off and so
was never told of.

A plugin is told of its own items and no other, only while it is on, whether the press was on
the TV or the phone. A mark takes a title out of Continue watching wherever it comes from, but
word of it goes to the plugin whose tile was marked, and to another plugin only for the same
episode: the same title, season and episode, each of them given, and not two years that
differ. A film is only itself. Two shows of one name are told apart by their year alone, so
give an episode its show's `year`: a mark on an episode with no year, where the others of its
name carry two different years, goes to its own plugin alone. Resetting the layout or
restoring a backup tells nobody, and neither does a mark that lapses because the title was
watched some more.

What was done since the plugin was last told arrives in one call, oldest first, with one entry
for an item's mark and one for its hiding at most. A thing done and taken back while its word
waited is not told at all. At most 100 wait at a time, and the plugin's log says when more were
left out; the taking back of a thing that was left out is left out too. `told` has the time and the fetches of a `resolve`, and runs apart from presses and
from every other plugin, so nothing waits for your service. An error it returns goes to the
plugin's log and is shown nowhere, and the word is not sent again, so try each entry before
giving up on the call. A refresh may run at the same time: do not have the two rewrite one key
of the store. The plugin's page tells the person that the plugin is told what they mark as
watched or hide. Lounge 0.9.8 and older tell a plugin nothing.

`plugins/trakt` is one to read: it adds the mark to the history at once, with the sign-in a
refresh left and without renewing it, and leaves clearing the pause to the refreshes after,
one pause at each, since the service takes one change a second. `plugins/plex`, `plugins/jellyfin`, `plugins/emby` and
`plugins/audiobookshelf` pass a mark on at once in the same way. `plugins/kodi` only notes the
mark in a key of its own and has the next refresh set it, since Kodi answers only while it
runs.

## Answering Ask AI

Ask AI is the part of Lounge that takes a question in the person's own words and answers it
with an AI model. It is off until they turn it on, and the model is reached through a plugin of
the `assistant` kind. Lounge writes the instructions, lists what is on the TV, offers the model
a few tools and runs them itself; the plugin only carries one turn of the conversation to the
model and brings the reply back. Implement `chat`:

```rust
fn chat(request: &ChatRequest) -> Result<ChatReply, String> {
    let body = to_my_service(request);                    // messages and tools, as your service reads them
    let mut post = HttpRequest { method: "POST".into(), body: Some(body), timeout_ms: 60_000, ..HttpRequest::get(url) };
    post.headers.insert("Content-Type".into(), "application/json".into());
    let answer = host::fetch(&post).map_err(|_| t!("The service didn't answer. Try again in a moment."))?;
    Ok(ChatReply { text: words_of(&answer), calls: calls_of(&answer), model: Some("small-1".into()) })
}
```

A `ChatRequest` holds `messages`, oldest first, `tools`, and the `language` on screen as a tag
such as `de` or `pt-BR`, for a service that asks for one. A message has a `role` (`system`
for Lounge's instructions, `user`, `assistant`, `tool` for the answer to a call, or `other` for
one a later Lounge adds, best sent on as the user's), its `text`,
the `calls` an assistant message made and, on a `tool` message, the `call_id` it answers. A
tool has a `name`, a `description` and `parameters`, a JSON Schema object. A `ChatReply` is the
model's `text`, the `calls` it wants run, each with an `id`, a `name` and its `arguments` as
the text of a JSON object, and the `model` that answered as its service names it, which the TV
shows under the answer. Send the whole conversation each time: nothing is kept between calls.

A model takes a while, and the wait feels shorter when the words show as they are written.
Where the service can send its answer as the model writes it, read it with
`host::fetch_as_it_comes` and call `host::say(words)` as it grows, with all the words so far
each time. The TV shows them until `chat` returns, and the reply it returns is still the whole
answer. `host::say("")` takes the words back, for a model that began with words and then
called a tool. `plugins/ai` does this, and tells the sentence of a call to `show` the same way.

An error is shown on the TV as the plugin wrote it, under "No answer from the AI", so word it
as a sentence with the cause and the fix. `refresh` is still required. An assistant with
nothing for the home returns no items from it and uses it to check its settings, so a wrong
address shows on the plugin's page before the first question is asked. One assistant answers:
the one the person chose in Ask AI's settings, and none until they choose. A plugin with other
kinds besides `assistant` is offered there once it is on and set up, and a plugin that only
answers is turned on and off with Ask AI itself. Two turns may run at once, since a question
the person gave up on still waits out its model.

Some services are a whole assistant already: they keep their own instructions, know their own
world and act in it themselves. Such a plugin sets `answers_alone` in its manifest. The TV then
hands `chat` only the `user` and `assistant` messages and the `language`, with no instructions,
nothing of what is on the TV and no tools, and shows the reply as words. Ask AI's settings say
so, and that this assistant acts by its own rules without asking on the TV first. Return what
the service could not do as an error, so the TV offers to search for the words instead.
`plugins/homeassistant` does this with Home Assistant's conversation agents, and carries a
conversation on by keeping the service's own id for it in the key-value store.

An assistant whose service has more than one model can describe a [sheet](#sheets) with the id
`model`. Ask AI's settings then show a row with the sheet's title, and its second line under
it, and open the sheet from it: a `press` row for each model, the one in use marked with `on`, and
whatever else helps, such as a row that asks a test question and answers with `say`.
`plugins/ai` keeps the choice in its key-value store and lets a model named in its settings
overrule it.

## Screensavers

A plugin can add abstract screensavers that the TV draws on its own GPU. The plugin never draws:
it publishes a program and values for the program's uniforms, and Lounge runs it behind the clock
thirty times a second. The same scene can be chosen as the home's live background, dimmed, with
the room's light over it. Settings, Screensaver, Style lists them next to Lounge's own, and Preview it
now shows one straight away.

```rust
Item {
    id: "projector".into(),
    kind: ItemKind::Screensaver,
    title: "Projector".into(),
    subtitle: Some("Smoke in the beam, from the back row".into()),
    shader: Some(Shader::new(include_str!("projector.agsl")).float("drift", 0.08).color("beam", "#FFE2B8")),
    ..Default::default()
}
```

Declare `screensaver` in the manifest's `kinds`. The `title` is the style's name and the
`subtitle` its one-line description. Every refresh replaces the plugin's screensavers, so values
can change over time, a palette that follows the weather for instance. The TV keeps the last set,
so the screensaver has them after a restart before the plugin has refreshed.

**The program** is [AGSL](https://developer.android.com/develop/ui/views/graphics/agsl), Android's
shading language. Its entry point is `half4 main(float2 coord)`, called for every pixel with
`coord` in pixels from the top left. Lounge sets these uniforms when the program declares them:

| Uniform | Value |
|---|---|
| `uniform float2 resolution` | The size being drawn, in pixels. It changes when Lounge lowers the resolution, so work in `coord / resolution.y` and the scene keeps its shape. |
| `uniform float time` | Seconds since the screensaver started. |
| `uniform float hour` | The local time of day, from 0 to 24. |
| `layout(color) uniform half4 velvet` | The theme's background. `horizon`, `curtain`, `houselight`, `ember`, `signal` and `dust` are the theme's other colours (DESIGN.md §3), so a scene follows whichever theme the person picked. |
| `uniform shader noise` | Three smooth noises that tile, in the red, green and blue of one 256-pixel square: `noise.eval(p * 16.0).r` reads one noise cell per unit of `p`. Sample it for noise and fbm instead of computing them; a TV's GPU fetches a texture far faster than it does the arithmetic. The only `shader` input a program may declare. |

Every other uniform takes its value from `shader.uniforms`: a number for a `float` or `int`, a
list of numbers for vectors, matrices and arrays, as many as the uniform holds, and a colour such
as `"#FFE2B8"` for a `layout(color) uniform half4`. A uniform left unset is zero. A program cannot
take other shaders, colour filters or blenders as input.

**What Lounge adds.** Every scene goes through the same finishing pass: the room's vignette, the
house lights, which go down a step after half an hour, a ceiling on highlights so nothing glares
in a dark room, and dither so dark gradients do not band. The clock and the style's name sit
bottom left. Design for that: keep scenes dark, slow and calm, because they run for hours.

**Cost.** Lounge draws the program at half the screen's resolution and upscales it, which suits
soft, flowing scenes. It times each frame, and when frames take more than about 24 ms it slows to
twenty frames a second, then drops to a third of the resolution, and so on down to a sixth, and
remembers where the program settled on that TV. Later starts try the step above again, less
often each time it fails. A program too heavy even at a sixth gives way to pictures, and
Settings says so. A few octaves of value noise, warped two or three times, sits
comfortably on a Google TV Streamer; Lounge's Ink is about as heavy as a scene should get.

**Trying one out.** A `.agsl` file in the TV's `screensavers` folder appears under Style as
"This TV", with no plugin and no build:

```sh
adb push smoke.agsl /sdcard/Android/data/tv.lounge.launcher/files/screensavers/
adb logcat -s Lounge | grep -E "scene|screensaver"
```

Choose it and it runs behind the Screensaver sheet; push again after each change and choose it
again. The log says what the program costs (`scene: saver local:smoke.agsl at 960x540, 30 fps,
14.2 ms a frame`), and when it does not compile it gives way to pictures with the compiler's
reason.
Lounge's own scenes are in `android/feature/home/src/main/assets/screensavers` to read and
borrow from.

## Translations

Lounge is shown in the TV's language, or the one chosen in its settings, and a plugin can be
too. A plugin with no translations works as before and reads in English.

Write text in English where it is used, inside `t!`, and it is looked up in the catalog of the
language Lounge is in:

```rust
use lounge_plugin_sdk::{self as sdk, t, tc, tn};

impl sdk::Plugin for Mine {
    sdk::locales!("de", "fr");          // locales/de.po and locales/fr.po, beside Cargo.toml

    fn manifest() -> Manifest {
        Manifest { name: t!("Weather"), description: t!("Now and the week ahead."), ..Default::default() }
    }
    ...
}

t!("Recently added")                                    // a String
t!("{service} couldn't find \"{asked}\".", service = SERVICE, asked = asked)
tn!(left, "{n} episode left", "{n} episodes left")      // {n} is the count
tc!("cover", "Open")                                    // a context, when a word means two things
```

- `sdk::locales!` with no tags ships the languages Lounge itself does: `cs`, `de`, `es`, `fil`,
  `fr`, `hu`, `id`, `it`, `nl`, `pl`, `pt-BR`, `pt-PT`, `ro`, `ru`, `tr`, `zh-CN` and `zh-TW`. That
  list grows with Lounge, so after taking a newer SDK run `lgp-tool words sync` to start the
  catalogs it now asks for. Name tags to ship others; any language tag works, and one that
  Lounge has no translation of its own for is used when the TV is set to it only once Lounge
  offers that language.
- The catalogs are gettext `.po` files. `lgp-tool words sync` writes one for each language
  `sdk::locales!` names from the `t!` calls in `src/`, keeping what is already translated, and
  `--add sv` starts one for another language. Text whose English was edited a little keeps its
  old translation, marked `fuzzy` until someone has looked at it; text edited beyond that
  starts empty. A translation whose text has left the source is kept at the end of its
  catalog as an obsolete entry, behind `#~`, and comes back if the text does; delete the
  entry when it is not wanted. `lgp-tool words check` says what
  is missing, left over, or fills different places than its English, and `lgp-tool build` says
  when there is something for it to list. Text with no translation is shown in English.
- The manifest is written with `t!` like everything else. The SDK returns it in English from
  `lg_manifest` together with what each language says for the name, description, row titles,
  labels and help, so the plugin's page is translated before the plugin has ever run.
- A sentence held in a constant or a table is named with `mark!("Sunny")` and said with
  `sdk::tr(text)`. `sdk::words::list(&names)` writes "A, B and C" as the language does and
  `sdk::words::decimal(7.5, 1)` uses its decimal mark. Text a plugin joins itself takes its
  marks from the language too: `sdk::words::comma()` between the parts of a line, as in
  "2008, Drama", `name_comma()` between names, and `sentences(&[a, b])` for one sentence after
  another. `first_sentence(text)` ends at a full stop in any script.
- `sdk::words::language()` is the tag of the language in use, such as `de` or `pt-BR`, for a
  service that can answer in it: ask for titles and place names in that language rather than
  translating them yourself. Keep anything cached that depends on it apart per language.
- The SDK's own sentences (`didnt_answer`, `offline`, `not_set`, `sign_in` and the rest) are
  already translated. The `label` given to `required_setting`, `server_setting` and `not_set`
  is a phrase of yours, so pass it translated: `&t!("server address")`.
- Log lines stay in English. They are for finding a fault, often by someone other than the
  person who saw it.
- When the language changes, the TV refreshes every plugin, so what a refresh wrote in the old
  language is replaced.

docs/TRANSLATING.md has the rules for writing text that translates well: whole sentences with
named places, no sentences glued from parts, counts through `tn!`.

## The host

Everything a plugin can do, as the SDK exposes it under `host`:

| Function | What it does |
|---|---|
| `fetch(request)` | An HTTP request to a host in `fetch_hosts`. Its errors are sentences that name the address. `host::is_untrusted` tells whether one says that Lounge does not trust the server's certificate, on any version of Lounge, and `sdk::untrusted` tells the person what to do about it; `host::is_slow` tells whether the server took too long, and `host::is_off_the_list` whether the host is not one the manifest lets the plugin reach. Use these and not the sentences' own words, which may change. A response's header names come in lower case, and a header sent more than once comes as one with its values joined by a comma and a space, except `set-cookie`, of which the last is kept; Lounge 1.1.1 and older hand over only the last value of any repeated header. `response.header("ETag")` finds one whatever its case. A request's body is text in `body`, or bytes as base64 in `body_base64`, which `HttpRequest::with_bytes` fills in and which is sent when both are given. The whole request is at most 1 MB as the plugin hands it over, where bytes count a third more as base64, and a larger one fails with `host::REQUEST_TOO_LARGE`. Lounge 0.9.8 and older cannot send bytes, and there `fetch` fails with `host::BYTES_NEED_NEWER` and sends nothing. Bodies that come back are capped at 8 MB once unpacked, and a larger one fails with `host::TOO_LARGE`; a response body is text when it is valid UTF-8, otherwise base64 in `body_base64`, which `sdk::body_bytes` turns into bytes. Redirects are followed only to allowed hosts, and your headers and body go only to the origin you addressed: a redirect to another host, port or scheme drops them. `timeout_ms` sets how long one request may take, up to 60 s for a server that is slow by nature; without it a request has 20 s. Either way redirects are included, and a server has 8 s to take the connection. At most 64 calls per invocation, sharing a 60 s budget; past that, a fetch fails with `host::BUDGET_SPENT`. |
| `get_text(url)` | `fetch` for a GET that must return text, failing on anything but 2xx. Its errors name the address without its query string or password, so they are safe to log; `sdk::redact` does the same for your own messages. |
| `fetch_in_pieces(request)` | `fetch` for an answer too large to hold whole, such as a programme guide. It returns the status and headers with the body still to read: the answer is a `std::io::Read`, and the TV hands it the body up to 64 KB at a time, a gzip file unpacked, so a plugin holds one piece and what it keeps of it. A piece may end anywhere, even inside a character. One call reads one answer at a time and up to 128 MB so; past that reading fails with `host::PIECES_TOO_LARGE`, and with `host::BUDGET_SPENT` once the call has waited on its fetches all it may. Asking for another answer in pieces, even one that fails, ends the reading of the one before, which then fails with `host::PIECES_LET_GO`: read an answer to where you need it before asking for the next. While four answers a call let go of are still arriving, the next it asks for in pieces is refused with `host::BUDGET_SPENT` too. `stopped()` says which, `bytes_read()` how far it got. A gzip file that is damaged hands over what unpacked of it and then fails with an error that `host::is_not_unpacked` knows, and what follows a gzip file and is not one is passed over. The request goes the way any `fetch` does and counts as one. Lounge 1.1.1 and older return the whole body from the same call, a gzip file still packed, and fail with `host::TOO_LARGE` over 8 MB; `in_pieces()` tells which it was. See [Read an answer too large for one fetch](docs/PLUGIN_RECIPES.md#read-an-answer-too-large-for-one-fetch). |
| `fetch_as_it_comes(request)` | `fetch_in_pieces` for an answer that is read while it is written, such as a model's words sent as events. The TV hands each piece over as soon as the server has sent some of it, so a read returns what has come so far and waits only when nothing has. Everything else is as for `fetch_in_pieces`, limits included. Lounge 1.2.5 and older fill each piece first, so a short answer comes there in one piece once the server has ended it: read it the same way. |
| `say(words)` | In `chat`, tells the TV the words of the answer so far, for it to show while the model is still writing: all of them each time, and an empty string to take them back. Only the first 250 bytes are sent (`sdk::SAID_BYTES`), cut where a character ends. It returns nothing, and Lounge 1.2.5 and older take no notice. See [Answering Ask AI](#answering-ask-ai). |
| `kv_get`, `kv_get_string`, `kv_set`, `kv_delete` | A private store: 256 keys of up to 256 bytes, each with a value of up to 256 KB (`host::KV_KEYS`, `host::KV_KEY_BYTES`, `host::KV_VALUE_BYTES`). Any call that names a longer key, and a `kv_set` of a larger value, stops the whole call, so where a value may grow use `kv_try_set`, which stores nothing and says `false` instead; its `true` says only that the sizes fit. Once all 256 keys are in use, a `kv_set` of a new key stores nothing and says so in the plugin's log. An empty value is the same as none: `kv_get` reads nothing back. Survives restarts and updates; cleared when the plugin is removed. Cache tokens and the last refresh's result here. Some keys are the TV's own: `$note` is what `sdk::note` keeps for the plugin's page, `callback` is where a sign-in page's answer waits for `host::take_callback`, and keys that begin `sdk:` are the SDK's. |
| `setting(key)` | A setting's value, or its manifest default. Nothing for a `password`. |
| `required_setting(key, label)` | The same, or the error "Add the {label} in the plugin's settings.", so `label` is the field's name as it reads inside a sentence, such as "server address". `required_secret` does the same for a secret. |
| `required_secret(key, label)` | `secret(key)`, or the same error when it is missing or only spaces. |
| `secret(key)` | A `password` or `secret_url` setting's value. Only keys the manifest declares as one of those. |
| `callback()` | The address of this plugin's sign-in page on the TV, or nothing while the phone companion is off. |
| `take_callback()` | The query that page was last opened with, read once and then forgotten. |
| `now_ms()` | Milliseconds since the epoch. |
| `utc_offset_minutes()`, `tier()` | How far the TV's clock is from UTC, in minutes, and the device's tier, in any call: `search`, `resolve`, `sheet` and `chat` are handed no context as `refresh` is. Nothing on Lounge 0.9.8 and older. |
| `clock_24h()` | Whether the TV shows a 24-hour clock, for writing a time of day as the TV does: "21:42", or "9:42 pm" on a 12-hour clock. Nothing on Lounge 1.0.1 and older, so decide what the plugin writes without. |
| `next_utc_offset()`, `utc_offset_at(ms, now)` | When the TV's clock next changes for daylight saving with its minutes from UTC from then on, and the offset at a moment to come, worked out from that and the offset now. For a time of day some days ahead, which the offset now gets wrong across a change. Nothing where the clock never changes, and on Lounge 1.0.1 and older, where `utc_offset_at` answers the offset now. |
| `zone(name)` | How the clock of a time zone runs, by the zone's name in the time zone database, such as `Europe/Paris`: a `ZoneClock` with every change from 1970 to ten years on. Its `offset_at(ms)` is the minutes from UTC at a moment, and `moment(wall_ms)` the moment the clock shows a reading, which is counted in milliseconds as if it were on UTC. A time the clock skips as it goes forward is read on the clock from before the change, and one it shows twice is the first of the two. Offsets are whole minutes. Past the last change the clock stays as that change left it, so a time more than ten years ahead can be an hour off. For a time written on another place's clock, such as a meeting at 09:00 in New York. A name is at most 64 bytes: letters, digits, `_`, `-` and `+` in parts with `/` between. The TV answers from its own time zone data, for the names the time zone database has or once had for a zone, such as `Europe/Paris`, `Asia/Calcutta`, `Japan`, `EST5EDT` and `EST`. It does not answer for Android's own three-letter names such as `BST` and `PST`, which the database does not have and which can stand for another place than the letters suggest, for names that open with `SystemV/`, for an offset written as a zone such as `UTC+5`, or for a display name such as `(UTC-05:00) Eastern Time (US & Canada)`. Nothing for a name it does not have, past the 64 zones one call may ask after, and on Lounge 1.1.1 and older, so decide what the plugin shows without. |
| `hidden_rows()` | The ids of the plugin's own rows the person keeps off the home, in any call: each one hidden in Settings, Rows or from the row's menu, declared in the manifest or made at a refresh, and every one while the home keeps to apps. Kids mode hides nothing here. A plugin that has read it is refreshed when one of its rows is hidden or shown. Empty on Lounge 0.9.8 and older. |
| `installed_apps()` | Which of the manifest's first sixteen `for_apps` are on the TV, in the manifest's order, in any call: for a plugin whose items can open in more than one app, to pick the one that is there. Nothing is said of any other app. A plugin that has read it is refreshed when one of those apps is installed or removed. Nothing on Lounge 1.0.3 and older. |
| `random()` | 32 bytes of chance from the TV, new at every call, for a sign-in's verifier, its state or a nonce. Nothing on Lounge 0.9.8 and older, so decide what the plugin does without. |
| `lounge_version()`, `lounge_at_least(version)` | The version of the Lounge the plugin runs on, and whether it is that version or a later one. See [Older and newer Lounges](#older-and-newer-lounges). |
| `words::language()` | Not under `host`: the tag of the language Lounge is shown in, such as `de` or `pt-BR`, and `en` on a TV whose Lounge has no translations yet. |
| `log(level, message)` | 0 debug, 1 info, 2 warn, 3 error. `sdk::info!`, `warn!` and `error!` format for you. Shown on the plugin's page on the TV and by `lgp-tool run`. |

`RefreshContext` tells `refresh` the time, the UTC offset in minutes, the device tier (`a`, `b`
or `c`, so a plugin can fetch less on a small TV), when the last successful refresh finished,
and how many hours of schedule are wanted. `epoch_ms(...)` in the SDK turns a civil date into
milliseconds without a calendar crate, and `parse_iso8601` reads a timestamp, returning nothing
for anything malformed.

A refresh keeps at most `sdk::MAX_ITEMS`. `sdk::dedup_ids` drops repeated ids, and
`fit_schedule` or, for a long guide read as it arrives, `ScheduleBudget` share the places left
after the channels evenly between them, earliest programmes first. `for_each_in_array` reads a
large JSON array one entry at a time, and `find_first_of` looks through a large body for the
next of a few bytes, eight bytes at a time.

## Testing without a TV

```sh
lgp-tool run mine.wasm --secret playlist_url=https://example.com/list.m3u --secret password=hunter2
lgp-tool run mine.lgp --search "bear"
lgp-tool run mine.lgp --resolve "play:his_girl_friday"
lgp-tool run mine.lgp --told watched=ep:42
lgp-tool run mine.lgp --chat "What is on tonight?"
lgp-tool run mine.wasm --fixtures ./fixtures --now 1767225600000
lgp-tool run mine.wasm --lang de
```

In a plugin's folder `run` needs no file: it builds the crate first. Given a `.wasm` or a `.lgp`
it runs that. With no other flag it runs a refresh, fetching live. Live fetches follow the TV's
rules, the allow list on every redirect and loopback and the home network only where the TV
would allow them, so a host refused here is refused on the TV too.

| Flag | What it does |
|---|---|
| `--set key=value` | Fills in a setting, as the person would. A value the setting cannot take stops the run as the TV would refuse it, and no key may open with `$`. |
| `--secret key=value` | Fills in a `password` or `secret_url` setting. |
| `--state file` | Keeps the key-value store in a JSON file between runs, as the TV keeps it between refreshes, so a sign-in that takes a refresh or two can be walked through. Without it each run starts with an empty store. |
| `--sign-out` | With `--state`, first deletes from the kept store what the manifest's `sign_in_keys` name, as Sign out on the plugin's page does, and then runs as usual, so the sign-in can be seen to start again. |
| `--search words` | Runs `search` instead of `refresh`. |
| `--resolve action` | Runs `resolve` for one action and prints what came back. |
| `--sheet id` | Prints a sheet as the TV would keep it, row by row. |
| `--told watched=ep:42` | Tells the plugin what the person did to an item: `watched`, `unwatched`, `hidden` or `shown`. |
| `--chat words` | Sends an assistant one message and prints its reply as JSON. Give it a file's name instead to send a whole `ChatRequest`, tools and all, and `--language de` to say which language is on screen. What the plugin tells the TV with `host::say` meanwhile is printed as it comes, each as a line `said: …` apart from the reply. |
| `--fixtures dir` | Answers every `fetch` from a file in that directory instead of the network; see below. |
| `--now ms` | Gives the refresh a fixed time in milliseconds. With fixtures, a run is then the same every time, and offline. |
| `--utc-offset minutes`, `--clock 24`, `--tier a` | Say where the TV's clock stands, whether it shows 12 hours or 24, and which tier it is. UTC, `12` and `a` otherwise. |
| `--next-utc-offset ms,minutes` | Says when the TV's clock next changes for daylight saving and its minutes from UTC from then on. It never changes otherwise. |
| `--no-zones` | Answers nothing when the plugin asks how a time zone's clock runs, as Lounge 1.1.1 and older do. Without it `host::zone` is answered from the time zone database built into lgp-tool, for the span a TV asked at `--now` would cover. A TV answers from its own data, which may be older. |
| `--hidden-row id` | Names a row of the plugin's that the person hid. Give it once for each row. |
| `--app package` | Names one of the manifest's `for_apps` that is on the TV. Give it once for each app; without it none is. |
| `--lang tag` | Runs the plugin in a language, as a TV set to it would. |
| `--artwork` | Downloads every picture the way the TV does, with its item's `picture_headers`, to find the ones that fail. |
| `--json` | Prints the rows the refresh published and then the items as JSON. |

**What a run prints.** The plugin's log, the fuel it used, the note for its page, each row with how
many items it holds, and the items. A control's glyph, state and tint are printed beside its item,
with a note for a glyph the TV does not draw. Each run keeps what the TV would keep, the first item
with each id and at most 2000 of them, or 12 search results, and prints the TV's notes about the
rest. After the items come any pictures the TV would not show: one from a host outside
`fetch_hosts`, or a tile's picture over 4 MB among the fixtures. With `--fixtures`, `host::random` gives the same bytes on each run; without, real chance.

**Fixtures.** `--fixtures dir` answers a `fetch` from the file named `<sha256 of the URL>.body`
in that directory. A request that is not a GET, or has a body, first looks for
`<sha256 of "METHOD url\nbody">.body`, with a body of bytes hashed as those bytes, so each step
of a sign-in or each JSON-RPC call can have its own answer. When a fixture is missing, the error
names both files. A binary body reaches the plugin as `body_base64`, as on the TV, and one over
8 MB fails the same way, unless the plugin reads it with `fetch_in_pieces`, which takes a
fixture of any size. An optional `<sha256>.head` beside it gives the status on its first
line and headers on the lines after; without one the answer is 200 with no headers.

For `cargo test`, `sdk::testing::Host` stands in for the TV. While one is alive on the test's
thread, everything under `host` reads and writes it:

```rust
#[test]
fn a_shelf_becomes_tiles() {
    let tv = sdk::testing::Host::of::<Mine>();
    tv.set("server", "http://nas:8096").at(1_767_225_600_000).answer("http://nas:8096/titles", "Alien\nBrazil");
    let items = Mine::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(tv.requests()[0].url, "http://nas:8096/titles");
    assert_eq!(tv.logs(), ["info: read 2 titles"]);
}
```

`set` fills in a setting or a password, `at` sets the clock, `keep` puts a value in the store
and `kept` reads one back. `sign_out` deletes what the manifest's `sign_in_keys` name, as Sign
out on the plugin's page does, and says whether anything was kept under them. `context()` is the `RefreshContext` the TV would hand `refresh` at
that clock, offset and tier, so `refresh(&tv.context())` and `host::now_ms()` tell one time. `answer` answers a GET with a body, `answer_with` any request with a
whole response and `fail` with an error; several answers for one address are given in turn. It
keeps the TV's rules that catch the usual mistakes: a host outside `fetch_hosts` is refused, a
password comes only through `secret`, an unset setting reads as its default, a setting is kept
as the TV keeps it (trimmed, a number within its bounds, and a value that is not one of a
choice's options fails the test), header names come in lower case, an empty value in the store
reads as none, a 257th key is not kept, a key or a value too big for the store fails the test,
and a manifest a TV would refuse fails it too. `set_as_typed` sets a value just as given, as
a Lounge from before settings had bounds kept it. It does not count a call's 64 fetches. For `fetch_in_pieces`, `pieces_of` sets how many bytes a piece holds, to cut a body wherever a test likes, `stop_pieces_after` stops the next body short with the TV's words for it (`testing::SPENT`, `testing::TOO_MUCH`, or a server's failure), and `whole_answers` makes it a Lounge that sends no pieces, as `lounge(None)` does too. `fetch_as_it_comes` is cut the same way, and `said()` lists what the plugin told the TV with `host::say`, first to last, so a test can cut a body small and see the words grow piece by piece. `utc_offset` and `tier` say where its clock stands and which
tier it is, `clock_24h` and `next_utc_offset` which clock it shows and when it next changes, `zone` gives it a time zone it knows, of which it knows none until then, `hide_row` and `show_row` hide one of the plugin's rows and show it again, and `apps` says which apps are on the TV, of which the plugin is told those its manifest is for. `lounge(None)` makes it a Lounge too old to say its version, its clock, its tier, the hidden rows or its apps, or to
give chance, and chance is otherwise the same bytes on every run. A thread has one `Host` at a
time. It does not count fuel,
memory or time; `lgp-tool run` does. With no `Host` alive the host functions find nothing and
every fetch fails, so parsing is still best kept in functions that take strings or readers, as
`plugins/iptv` does with `parse_m3u` and `parse_xmltv`.

## Bundling, signing and updates

A `.lgp` is a zip with `manifest.json`, `plugin.wasm`, `publisher.pub` (an Ed25519 public key,
32 bytes or 64 hex characters) and `signature.sig` (64 bytes or 128 hex characters) over
`"lounge-plugin-v1\0"`, the length-prefixed manifest, then the length-prefixed module. A
picture the bundle carries is a file under `assets/`, and the manifest's `assets` lists it by
name with the SHA-256 of its bytes as hex, which is how the signature covers it. One that does
not hash as listed stops the install, and a file the manifest does not list is passed over.

`lgp-tool build` and `install` sign with the key at `~/.config/lounge/publisher.key`, which they
make the first time, readable only by you; `--key` or `LOUNGE_PUBLISHER_KEY` names another file.
`lgp-tool keygen` writes a key wherever you say and refuses to overwrite one that exists. Keep
the key private and back it up. The TV pins your
public key the first time it installs your plugin and refuses a later bundle signed by any other
key, so a new key means your users have to remove and reinstall. `lgp-tool bundle` signs a
module built some other way, such as one in another language, with `--assets folder` for its
pictures, and `lgp-tool inspect` verifies a
bundle and prints its manifest. Installing a bundle with the same `id`
again is an update: the module and manifest are replaced, settings and the key-value store are
kept, and the plugin refreshes. An update must not carry an older `version`, which is compared
number by number, and one whose `fetch_hosts` asks for more than before, or that newly sets
`self_signed_servers`, is turned off until the person turns it on again, or until a later update
no longer asks for it.

## Limits

| | |
|---|---|
| Memory | 32 MB of linear memory per call, one memory, tables of up to 100,000 entries, set when the module loads; `table.grow` answers -1 once a call runs |
| Fuel | 20 billion instructions per call, handed out in slices; a runaway loop ends at its time limit or with "out of fuel". A start function gets the first 10 million |
| Host calls | 10,000 fuel each, plus one per byte they move |
| Time | 3 minutes for a refresh, 75 s for `chat`, 12 s for `search`, `resolve`, `sheet`, `told` and the manifest |
| Fetches | 64 per call, 60 s of waiting in total, a request of 1 MB with its body as the plugin encodes it, an answer of 8 MB and 16 MB once encoded for the plugin; 20 s each, or up to 60 s where the request asks, with 8 s to connect |
| Pieces | one answer at a time, in pieces of up to 64 KB, 128 MB per call once unpacked, four answers still arriving at once; the time a request asks for covers the answer's head, and waiting for a piece counts against the 60 s |
| Result | 8 MB of JSON from a refresh, 256 KB from `search`, `resolve`, `sheet`, `chat`, `told` and the manifest |
| Told | 100 things done waiting for one plugin, one for an item's mark and one for its hiding |
| Sheets | 60 rows, each id once; a title of 80 characters, a second line of 200, a value of 24, a question of 80 and a footnote of 300; an action of up to 1 KB |
| Refresh | every 5 minutes at the soonest, or every 15 seconds with `refresh_seconds` on the home network |
| Rows | 16 published per refresh, each id once; a title of 60 characters and an id of 64 bytes |
| Items | 2,000 per refresh, each id once; past the first 4,000 sent, items are only counted |
| Artwork | 4 MB per picture, 12 MB for a wallpaper; 600 new pictures, 192 MB and two minutes per refresh |
| Key-value | 256 keys of up to 256 bytes, values of 256 KB, 1,000 writes per call |
| Log | 500 lines per call of up to 4 KB each, the last 200 kept |
| Play and live headers | 16 per action, a name and its value up to 4 KB together |
| Picture headers | 16 per item, a name and its value up to 4 KB together |
| Icon | a square PNG, 64 to 512 pixels a side, 64 KB |
| Carried pictures | 64 per bundle, each of 512 KB, 4 MB together |
| Settings | 24 options to a choice, each a value and a label of up to 32 characters |
| Screensavers | 8 per plugin, each a program of up to 32 KB with up to 24 uniforms of up to 16 numbers |

## The wire interface, for other languages

Any language that targets core WebAssembly works; the SDK is a convenience. A module exports
`memory`, `lg_alloc`, `lg_free`, `lg_manifest`, `lg_refresh`, and optionally `lg_search`,
`lg_resolve`, `lg_sheet`, `lg_chat` and `lg_told`, and imports the host functions from a module named `lounge`. Strings cross the
boundary as UTF-8 JSON in linear memory, and a `(ptr, len)` pair is packed into one `i64` as
`ptr << 32 | len`; `0` means nothing.

| Export | Signature | Meaning |
|---|---|---|
| `memory` | | linear memory |
| `lg_alloc(len) -> ptr` | `i32 -> i32` | allocate `len` bytes the host may write into |
| `lg_free(ptr, len)` | `i32, i32` | free memory the plugin returned |
| `lg_manifest() -> packed` | `-> i64` | `{"ok": Manifest}` |
| `lg_refresh(ptr, len) -> packed` | `i32, i32 -> i64` | `RefreshContext` in; `{"ok": [Item]}`, `{"err": "…"}` or `{"ask": {"say": "…", "link": "…", "code": "…", "after": "…", "watch": true, "code_key": "…"}}` out, where only `say` is required |
| `lg_search(ptr, len) -> packed` | optional | `SearchQuery` (`query`, `limit`) in; items out |
| `lg_resolve(ptr, len) -> packed` | optional | action string in; `Action` out |
| `lg_sheet(ptr, len) -> packed` | optional | sheet id in; `Sheet` out |
| `lg_chat(ptr, len) -> packed` | optional | `ChatRequest` in; `ChatReply` out |
| `lg_told(ptr, len) -> packed` | optional | a list of `{"what": "watched", "item": "…"}` in, where `what` is `watched`, `unwatched`, `hidden` or `shown`; `{"ok": null}` out, and anything under `ok` is taken as done |

| Import (module `lounge`) | Signature | Meaning |
|---|---|---|
| `fetch(req_ptr, req_len) -> packed` | | `HttpRequest` in; `{"ok": HttpResponse}` or `{"err": …}` out |
| `kv_get(k, kl) -> packed`, `kv_set(k, kl, v, vl)`, `kv_delete(k, kl)` | | the private store |
| `now() -> i64` | | milliseconds since the epoch |
| `log(level, ptr, len)` | | 0 debug, 1 info, 2 warn, 3 error |
| `secret(k, kl) -> packed` | | a `password` setting's value |
| `setting(k, kl) -> packed` | | any other setting's value, or its default; the key `$callback` is the address of the plugin's sign-in page on the TV, with its key, the key `$locale` is the tag of the language Lounge is shown in, such as `de` or `pt-BR`, or nothing on a TV whose Lounge has no translations, the key `$lounge` is the version of Lounge, the key `$utc_offset` is how far the TV's clock is from UTC in minutes, the key `$tier` is the device's tier, the key `$hidden_rows` is a JSON array of the ids of the plugin's rows the person keeps off the home, the key `$random` is 32 bytes of chance as 64 hex characters, new at every read, the key `$clock` is `24` or `12` as the TV's clock shows, the key `$utc_offset_next` is when the clock next changes for daylight saving and its minutes from UTC from then on, as epoch milliseconds and minutes with a space between, and the key `$apps` is a JSON array of the manifest's first sixteen `for_apps` that are on the TV; Lounge 0.9.8 and older answer nothing for the last eight, Lounge 1.0.1 and older nothing for the last three, and Lounge 1.0.3 and older nothing for the last. A key that opens with `$zone:` and goes on with the name of a time zone, as in `$zone:Europe/Paris`, is how that zone's clock runs from 1970 to ten years on: numbers with spaces between, first the minutes from UTC before the first change, then for each change its moment in epoch milliseconds and the minutes from UTC from then on, as in `60 1806195600000 120`; nothing for a name the TV does not know, after 64 such keys in one call, and on Lounge 1.1.1 and older. A key that opens with `$said:` tells the TV something instead of asking: what follows it is the words so far of the answer `lg_chat` is writing, all of them each time and none to take them back, within the 256 bytes a key may have; it returns nothing, and Lounge 1.2.5 and older take no notice |

Memory the host hands to the plugin (fetch responses, settings) is allocated with the plugin's
`lg_alloc` and belongs to the plugin; memory the plugin returns is freed by the host with
`lg_free`. `lg_alloc` must not call host functions: the call fails if it does. Keys longer
than 256 bytes are an error, not cut short. The JSON shapes are the structs in `core/lounge-plugin-api/src/lib.rs`, which is the
one definition the host and the SDK share.

A request's JSON may carry two more fields, `"in_pieces": true` and `"unpacked": true`. The
answer then comes as `{"ok": {"status": 200, "headers": {…}, "in_pieces": true}}` with no body, and
each call of `setting` with the key `$piece` returns the next part of the body as raw bytes: a
first byte `+` and up to 64 KB of the body, `.` alone at its end, or `!` and why it stopped, in
English. With `unpacked`, a body that begins as a gzip file is unpacked first. A new request in
pieces lets go of the answer before it, whether or not it gets an answer of its own, so `$piece`
always belongs to the request made last, and the end of the call lets go of the last. A call may
have four answers still arriving from their servers at once. Lounge 1.1.1 and older read past
both fields and answer with the whole body, so a module asks for `$piece` only after an answer
that says `in_pieces`.

A third field, `"as_it_comes": true`, is for a body that is read while the server is still
writing it. A piece then holds whatever one read of the body gave, from one byte to 64 KB, in
place of waiting until it is full. Lounge 1.2.5 and older read past it and fill every piece.

## Checklist before you share it

- The `id` is yours and will never change.
- `fetch_hosts` lists only what the plugin needs: `$key` for a server the user names, `*` only for
  pictures and pages that may come from anywhere.
- Passwords are `password` settings read through `secret`, never logged.
- A plugin that keeps a sign-in names its keys in `sign_in_keys`, and a test signs it out with
  `sdk::testing::Host::sign_out` and sees the next refresh ask again.
- `lgp-tool run --artwork` shows the items you expect and no pictures the TV would not show,
  and the log says what happened in a sentence a user could read on the TV.
- An error shows on the TV and the phone exactly as the plugin writes it, so a refresh or
  `resolve` that fails returns one sentence naming the cause and the fix ("Jellyfin didn't
  answer at 192.168.0.20. Check the server, then try again."), never a stack trace, a status
  code on its own or a parser's message. `sdk::fetch_from`, `fetch_online`, `didnt_answer`,
  `untrusted`, `answered_error`, `wrong_server`, `unreadable`, `offline`, `online_error` and
  `not_set` word the usual failures, and the two that carry a status put it inside the sentence
  ("Jellyfin at nas:8096 answered with error 503. Check the server, then try again."); log the raw
  cause with `sdk::warn!`.
- A `help` may have several lines. The phone keeps the line breaks, shows lines numbered "1.",
  "2." and so on at its end as a list of steps, and makes an address with a path, such as
  example.com/account/keys, a link to tap.
- A `help` longer than 160 characters opens with a sentence that stands alone, because the TV
  shows only that one and leaves the rest to the phone.
- Row titles say where they come from ("Watchlist on Trakt"), tile lines are in sentence case
  with commas between facts, and lengths and times are in words.
- Items keep stable `id`s between refreshes, so pins and hidden tiles survive. An id never
  holds translated text.
- Text is inside `t!`, as whole sentences with named places, and `lgp-tool words check` on the
  plugin's directory is quiet for every language it ships.
- A control says its state in words as well as with `on`, keeps its place in the row whatever
  its state, does one safe thing on a press, and asks first, in a sheet, before anything that
  is hard to take back.
- A screensaver looks right in every theme, Blackout included, and its log line shows it holding
  half or a third of the resolution on the slowest TV you have.
- The bundle is signed with a key you have backed up.

## Which plugin to read

The plugins that come with Lounge are complete examples. Start with `plugins/sample`, which has
no settings and no network beyond its pictures, and `plugins/examples`, which holds the tutorial's
and the recipes' code.

| To see how to | Read |
|---|---|
| Read a public API that asks for no key | `plugins/weather`, `plugins/crypto`, `plugins/radio`, `plugins/archive`, `plugins/art` |
| Reach a server the person names, with a password | `plugins/jellyfin`, `plugins/emby`, `plugins/kodi` |
| Reach one with a token or an API key | `plugins/plex`, `plugins/seerr`, `plugins/arr`, `plugins/audiobookshelf` |
| Sign in with a code shown on the TV | `plugins/trakt`, `plugins/simkl`, `plugins/stremio`, `plugins/youtube`, `plugins/twitch` |
| Sign in through the phone's browser | `plugins/homeassistant`, `plugins/spotify` |
| Keep a token and renew it | `plugins/audiobookshelf`, `plugins/simkl`, `plugins/nuvio` |
| Say what Sign out forgets | `plugins/plex`, `plugins/stremio`, `plugins/simkl` |
| Put things in Continue watching | `plugins/jellyfin`, `plugins/plex`, `plugins/trakt`, `plugins/channels` |
| Pass a mark as watched on to the service | `plugins/trakt`, `plugins/jellyfin`, `plugins/plex`, `plugins/kodi` |
| Show channels and a guide | `plugins/iptv`, `plugins/hdhomerun`, `plugins/tvheadend`, `plugins/nextpvr` |
| Play a stream in the TV's player | `plugins/podcasts`, `plugins/radio`, `plugins/archive`, `plugins/iptv` |
| Find the address to play only at the press | `plugins/archive`, `plugins/radio`, `plugins/nextpvr`, `plugins/audiobookshelf` |
| Open another app at the right place | `plugins/jellyfin`, `plugins/stremio`, `plugins/moonlight` |
| Answer search | `plugins/jellyfin`, `plugins/podcasts`, `plugins/seerr`, `plugins/archive` |
| Make a row for each thing in a list | `plugins/plex`, `plugins/youtube`, `plugins/moonlight`, `plugins/homeassistant` |
| Show tiles to read, with a picture carried in the plugin | `plugins/weather`, `plugins/calendar` |
| Keep a reading beside the clock | `plugins/weather` |
| Show tiles that switch things, and sheets to adjust them | `plugins/homeassistant` |
| Open a sheet from a search result | `plugins/seerr`, `plugins/podcasts` |
| Open a sheet with a row that opens a web page | `plugins/feeds` |
| Ask before doing something that is hard to take back | `plugins/seerr`, `plugins/homeassistant` |
| Give pictures to the screensaver | `plugins/immich`, `plugins/art` |
| Draw a screensaver on the TV | `plugins/sample` |
| Answer Ask AI | `plugins/ai`, `plugins/homeassistant` |
| Read a very large feed within the limits | `plugins/iptv`, `plugins/podcasts`, `plugins/simkl` |
| Read an answer larger than 8 MB | `plugins/iptv` |
| Spread work over several refreshes | `plugins/nextpvr`, `plugins/youtube`, `plugins/art` |
| Translate a plugin | `plugins/weather`, or any other with a `locales` folder |

## The built-in plugins, one by one

- `plugins/sample`: eighteen public-domain films with posters and stills, some part-watched, and
  a screensaver drawn on the TV's GPU. No settings, no network beyond the pictures. The best one
  to copy from.
- `plugins/iptv`: an M3U playlist becomes channels, an XMLTV feed fills the guide. Settings,
  a guide of tens of megabytes read in pieces as it arrives with `fetch_in_pieces`, on an older
  Lounge a gzipped one unpacked within a memory and time budget, the 2,000 places shared
  fairly between channels, a playlist and a guide kept in the key-value store and asked for
  again only once their server says they have changed, and the headers a playlist names for
  a stream handed on to the player.
- `plugins/jellyfin` and `plugins/emby`: sign in to a server with a password, publish resume
  points and new arrivals, answer search. Secrets, a cached token in the key-value store, and
  in Jellyfin's case deep links into another app and a sign-in by a code approved where the
  person is already signed in; Emby's app has no deep links, so its tiles launch it. A row for
  each library made at the refresh, and a mark as watched passed on to the server with `told`.
- `plugins/plex`: the same with a token instead of a password, pictures through the
  server's resizer with the token in `picture_headers` once the server has given one picture
  that way, and a sign-in by a code entered at the service's site, which also says
  where the person's servers are so they know which address to enter.
- `plugins/youtube`: a list setting parsed into sources, an Atom feed read with `quick-xml`,
  partial failure reported without giving up, and an optional Google sign-in by a code on the
  phone, after which the subscriptions' feeds are read a few per refresh within the fetch budget
  and kept between refreshes, a row the refresh gives its title, and tiles whose second line
  says how long each video runs.
- `plugins/archive`: rows from a search API, each a draw made once a day with `host::random`
  and kept in the key-value store, a row titled at the refresh after the collection it shows,
  and `resolve`, which looks up the file to play only when something is selected.
- `plugins/immich`: `Kind::Wallpaper` items that feed the screensaver instead of a row, read
  from a shared album's timeline a month at a time, and a `choice` setting between the newest
  pictures and a mix of the whole album drawn once a day.
- `plugins/hdhomerun`: `Kind::Epg`, channels that play in the TV's player, a guide window from
  `RefreshContext`, and finding a device through a discovery service.
- `plugins/tvheadend`: answering the server's Digest or Basic challenge, a token on the
  addresses the TV fetches itself, paging through a large guide, recordings as a row.
- `plugins/channels`: a DVR's recordings split between Continue watching and a row by their
  playback position.
- `plugins/nextpvr`: a session signed in with a digest, a guide gathered across refreshes in a
  fixed set of key-value keys so one refresh never exceeds the fetch budget, and `resolve` so
  play addresses always carry a live session.
- `plugins/stremio` and `plugins/nuvio`: an online account read through its own API, the items
  it keeps as bare ids filled in from Cinemeta a few at a time and remembered in the key-value
  store, next episodes worked out from what was finished, and an `intent:` link that names the
  app, for a scheme two apps on the TV may answer. Stremio signs in with a code shown on the
  plugin's page; Nuvio renews its sign-in with a refresh token and finds a self-hosted server
  through its discovery document.
- `plugins/arr`: two servers behind one manifest, either optional, a calendar window of whole
  days in the TV's own time, dates that are days told apart from moments, a download queue and
  an import history folded to one tile per download or show, and tiles that open through
  Lounge's search because the servers know titles but not players.
- `plugins/spotify`: a sign-in with no code flow, done with PKCE as a link opened on the phone
  and the address it lands on pasted into a setting, a refresh token kept until the service
  ends it, lists that may hold `null` entries, plays folded into the playlists, albums and
  artists they came from, named through a cache of lookups with a public card as the fallback,
  and a tier that needs no account at all.
- `plugins/podcasts`: RSS with CDATA and namespaced tags read with `quick-xml`, RFC 2822 dates
  without a calendar crate, episodes handed to the TV's player with `play`, feeds asked only
  for what changed with `If-None-Match`, a feed too big for the 8 MB cap read from its start
  with a `Range` header, a byte count kept inside the fuel budget, and a sheet for a show found
  through search, with its latest episodes and a row to follow it that a press keeps in the
  key-value store, reached again from the show's tile through `more`.
- `plugins/moonlight`: several home servers from one setting through `local-network`, a status
  read over plain HTTP and an app list over the server's own certificate with
  `self_signed_servers`, pictures fetched with the sign-in in `picture_headers`, a row for each
  PC made at the refresh, an `intent:` that names an exported activity and its extras, a Resume
  item for what is running, ids worked out the way the server derives them, and search answered
  from the last refresh without a request.
- `plugins/simkl`: a sign-in by device code with a token renewed weekly from a refresh token,
  lists read only when the service's activity timestamps say they changed and kept in the
  key-value store between refreshes, two public calendar files of up to 2.6 MB read with
  `If-None-Match` and filtered to the coming week of what the person follows, with their
  metadata parsed lazily through `RawValue`, a store trimmed to fit a key-value entry, a
  search answered from the stored lists, and artwork looked up from a cached catalogue a few
  titles per refresh.
- `plugins/weather`: a public API that asks for no key, a town looked up once and kept in the
  key-value store, asked for in other languages when English finds nothing much, a `compact`
  row of tiles to read with a `logo` as their symbol, each symbol carried in the bundle as an SVG, the
  last forecast kept so its days still show, named against the clock, while the network is
  away, and how it is now kept beside the clock with `beside_clock` when a setting asks.
- `plugins/calendar`: addresses the person pastes into one `secret_url` setting and reaches
  through `$key`, with only their hosts ever written down, a file format read by hand with its
  repeating events and time zones, times written as the TV's clock shows them and kept right
  across a change of daylight saving, a picture for each day of the month carried in the
  bundle, one tile that says so when there is nothing to show, a sheet of text rows that a
  tile opens, answered from what the refresh kept, and a file asked for again only when its
  server says it has changed. A time zone the file names without describing is asked of the TV
  with `host::zone`, by its name in the time zone database or the zone its Windows name stands
  for, and what was worked out is worked out again when the TV's answer changes.
  A display name such as `(UTC-05:00) Eastern Time (US & Canada)` and a bare abbreviation such
  as `EST` are not looked up: those times stay on the TV's own clock, as the plugin's page says.
- `plugins/crypto`: one request to a public API each refresh, names typed as tickers or as
  names looked up once and kept by id, a second list asked for once a day to leave some
  entries out, pictures the service hosts as each tile's `logo`, a `choice` setting of
  currencies, and numbers written as each language writes them through the catalogs.
- `plugins/feeds`: a `list` setting of addresses reached through `$key` beside `*` for the
  pictures, three feed formats read into one shape, a site's page read for the feed it names,
  each feed kept on its own so an unchanged one is not read again and one out of reach still
  shows, `landscape` tiles with the article's picture or the feed's own mark and a headline
  wrapped onto two lines with `wrap_title`, rows made for each feed when asked, and a sheet
  whose last row is resolved to a web address at the press.
- `plugins/audiobookshelf`: a username and password whose one-hour access token is renewed
  from a refresh token, or an API key instead, a request sent again once after a renewal,
  shelves read from one call per library with each entry parsed on its own so shelves of
  other things pass, a square cover sent as `poster` so the Stage frames it whole, and
  `resolve` starting a stream on the server at the press, whose address carries no secret,
  after closing the one the last press started.
- `plugins/radio`: a public directory that asks for no key, reached at a round-robin address with
  one server by name to fall back on, entries of a `list` setting that may be names, links or
  stream addresses, each looked up once and kept, the stations then read by id in batches, a
  country as people type it matched to the directory's code, `compact` rows with each
  station's own picture as its `logo`, and `resolve` asking the directory for the address at
  the press, which counts the listen as it asks players to.
- `plugins/seerr`: an API key in a header, titles and artwork looked up once per film or show
  and kept in the key-value store, a few looked up again each refresh once they are a week old,
  posters from TMDB through a second host in `fetch_hosts`, `search` actions that find the
  title in whichever app or plugin has it, a search answered by the server, and a sheet whose
  confirm row sends a request once a setting allows it.
- `plugins/homeassistant`: tiles that switch things instead of opening them, with a glyph, a
  state and the lamp's own colour, refreshed every 30 seconds on the home network and again
  right after a press, sheets for a room, a thermostat, a lock that asks first and a list to
  choose the TV's room from, a camera's snapshot shown live through an address that is asked
  for again when its token runs out, a sign-in finished in the phone's browser and landed on
  the TV, with a pasted token as the other way in, a refused sign-in remembered so it is never
  sent twice, rooms read with one template and kept, a row made at the refresh for each room a
  press in its sheet chose, a large list of states read one
  entry at a time and trimmed to fit the key-value store, and `chat` for an assistant that
  answers alone: Home Assistant's own conversation agents, with a sheet to choose between them.
- `plugins/ai`: no tiles at all. It answers Ask AI through `chat`, one turn with a language
  model on a server the person names. The `assistant` kind, a key that goes to that server and
  nowhere else, a refresh that only checks the server, a request that asks to wait longer
  than the usual 20 s, an answer read as the model writes it and told to the TV as it grows,
  and a sheet that lists the server's models to choose from.

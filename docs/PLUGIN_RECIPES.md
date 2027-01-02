# Plugin recipes

Each recipe here answers one question with a short piece of code you can copy. They assume you
have done [Your first Lounge plugin](PLUGIN_TUTORIAL.md): you have a plugin, you can try it with
`lgp-tool run`, and you know `refresh`, items and the manifest. Each piece of code comes from a
small plugin in [`plugins/examples/src/recipes`](../plugins/examples/src/recipes), whose tests
check that it does what the recipe says, so open that file when you want to see the whole plugin.

When a recipe uses a name such as `Action` or `SettingKind`, add it to the list on the first line
of your `src/lib.rs`, the one that starts `use lounge_plugin_sdk::{self as sdk, …}`. Some recipes
need more than that list, such as `json` beside `Value` on a second line,
`use sdk::serde_json::{self, json, Value};`, and each of those shows or names what it needs. The
first lines of the recipe's file in `plugins/examples/src/recipes` show the whole list.

1. [Open an app, a web page or a place in an app](#open-an-app-a-web-page-or-a-place-in-an-app)
2. [Play a film or a radio station](#play-a-film-or-a-radio-station)
3. [Put something in Continue watching](#put-something-in-continue-watching)
4. [Choose how a row looks, and make rows as you go](#choose-how-a-row-looks-and-make-rows-as-you-go)
5. [Ask the person for a setting](#ask-the-person-for-a-setting)
6. [Reach a server the person names, with a key](#reach-a-server-the-person-names-with-a-key)
7. [Read JSON into your own types](#read-json-into-your-own-types)
8. [Find out what to play only when a tile is pressed](#find-out-what-to-play-only-when-a-tile-is-pressed)
9. [Answer Lounge's search](#answer-lounges-search)
10. [Show a side panel of controls](#show-a-side-panel-of-controls)
11. [Sign in with a code on the phone](#sign-in-with-a-code-on-the-phone)
12. [Give pictures to the screensaver](#give-pictures-to-the-screensaver)
13. [Carry your own pictures, and give the plugin an icon](#carry-your-own-pictures-and-give-the-plugin-an-icon)
14. [Hear when something is marked as watched or hidden](#hear-when-something-is-marked-as-watched-or-hidden)
15. [Test what is hard to arrange for real](#test-what-is-hard-to-arrange-for-real)
16. [Show channels and what is on them](#show-channels-and-what-is-on-them)
17. [Read an answer too large for one fetch](#read-an-answer-too-large-for-one-fetch)

## Open an app, a web page or a place in an app

What a tile does when it is pressed is its `action`. `Action::launch` opens an app by its package
name, and `Action::view` opens a link: a web page, or a link into an app. When a link into an
app finds nothing on the TV that knows it, `.or_launch` names the app to open instead.

<!-- from: recipes/open_app.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![
            // An app, by its package name.
            tile("vlc", "VLC", Action::launch("org.videolan.vlc")),
            // A web page, opened in the TV's browser.
            tile("news", "Today's news", Action::view("https://example.com/news")),
            // A place inside an app, and the app itself when nothing on the TV knows the link.
            tile("film:42", "Sintel", Action::view("exampleplayer://film/42").or_launch("com.example.player")),
        ])
    }
}

/// A tile in the row that does `action` when it is pressed.
fn tile(id: &str, title: &str, action: Action) -> Item {
    Item { id: id.into(), kind: ItemKind::Program, title: title.into(), row: Some(ROW.into()), action, ..Default::default() }
}
```

`tile` replaces the tutorial's helper of that name, with an `action` in place of the second
line. `lgp-tool run` ends each tile's line with what pressing it does:

```
  [Program] VLC -> launch org.videolan.vlc
  [Program] Today's news -> view https://example.com/news
  [Program] Sintel -> view exampleplayer://film/42
```

Good to know:

- `view` also takes an `intent:` string, for a link that must name the app that opens it.
- `Action::search("Sintel")` opens Lounge's own search for a title, for something that lives in
  an app the plugin cannot name.
- A tile with no action is a tile to read: pressing it does nothing, and search leaves it out.

The rest, and the order in which an action's fields count, is in [Actions](../PLUGINS.md#actions).

## Play a film or a radio station

`Action::play` hands a stream's address to the TV's player, with a title for the player to show.
Add `.audio()` for sound alone, such as a radio station, so it is offered to audio players
first. To start part-way through, add `.starting_at`, in milliseconds from the start.

<!-- from: recipes/play_stream.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![
            tile("film", "Sintel", Action::play("https://media.example.com/sintel.mp4", "Sintel")),
            tile("radio", "Jazz all night", Action::play("https://radio.example.com/jazz.mp3", "Jazz all night").audio()),
            tile("film:dragon", "Sintel, from the dragon", Action::play("https://media.example.com/sintel.mp4", "Sintel").starting_at(9 * 60_000)),
            tile("guarded", "Members' film", Action::play("https://media.example.com/members.mp4", "Members' film").header("Referer", "https://example.com/")),
        ])
    }
```

`tile` is the helper from the recipe before.

Good to know:

- `.header(name, value)` asks the player to send a header with its request for the stream, such
  as a referrer. Whether it does is up to the player, and an action carries at most 16.
- A sound stream on a TV with no audio player goes to the video player.

More in [Actions](../PLUGINS.md#actions).

## Put something in Continue watching

An item of the `Resume` kind goes into Continue watching, and needs no row. Give it how far in
the person is, `position_ms`, and how long it is, `duration_ms`: the TV draws the progress bar
and says how many minutes are left. `last_used_ms` is when they last watched it, and Continue
watching puts the newest first.

<!-- from: recipes/continue_watching.rs -->
```rust
    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let hour_ago = ctx.now_ms - 3_600_000;
        let yesterday = ctx.now_ms - 86_400_000;
        Ok(vec![
            stopped_at("s2e4", "The long night", (2, 4), 12 * 60_000, 30 * 60_000, hour_ago),
            up_next("s1e6", "Fog", (1, 6), yesterday),
        ])
    }
}

/// An episode stopped `position_ms` into its `duration_ms`, last watched at `watched_ms`.
fn stopped_at(id: &str, title: &str, (season, episode): (u32, u32), position_ms: i64, duration_ms: i64, watched_ms: i64) -> Item {
    Item {
        id: id.into(),
        kind: ItemKind::Resume,
        title: SHOW.into(),
        subtitle: Some(title.into()),
        season: Some(season.to_string()),
        episode: Some(episode.to_string()),
        position_ms: Some(position_ms),
        duration_ms: Some(duration_ms),
        last_used_ms: Some(watched_ms),
        thumbnail: Some(format!("https://media.example.com/{id}.jpg")),
        // Play from where they stopped.
        action: Action::play(format!("https://media.example.com/{id}.mp4"), SHOW).starting_at(position_ms),
        ..Default::default()
    }
}
```

`SHOW` is a constant holding the show's name, and `up_next` makes the same item without
`position_ms`, `duration_ms` or `.starting_at`. A resume item with no position is shown as up
next, which suits the episode after one they finished. The TV fetches the pictures, so their host
goes in the manifest:

<!-- from: recipes/continue_watching.rs -->
```rust
            // The TV fetches the pictures, so their host is listed too.
            fetch_hosts: vec!["media.example.com".into()],
```

Good to know:

- `season` and `episode` are text, and the tile shows them as "S2 E4" when both are given.
- `progress`, from 0 to 1, draws the bar in place of a position and a length.
- A resume item without `last_used_ms` keeps the time Lounge first saw it.
- In a real plugin, give each item the id the service uses for it. The recipe on
  [hearing what was watched](#hear-when-something-is-marked-as-watched-or-hidden) shows why.

More in [Items](../PLUGINS.md#items).

## Choose how a row looks, and make rows as you go

A row's `style` is `Landscape` for wide tiles, `Poster` for tall ones, or `Compact` for a small
tile of two lines beside the item's `logo`. Rows you know of when you write the plugin go in the
manifest:

<!-- from: recipes/rows.rs -->
```rust
            rows: vec![
                RowSpec { id: FILMS.into(), title: "New films on Example".into(), style: RowStyle::Poster },
                RowSpec { id: NOTES.into(), title: "Notes from Example".into(), style: RowStyle::Compact },
            ],
```

A list that only the refresh knows, such as the person's playlists, gets a row for each entry.
`Item::new_row` makes one: its first argument is the row's id, which items name in `row`, and the
second its title.

<!-- from: recipes/rows.rs -->
```rust
/// A row for each of the person's playlists, with its films in it.
fn playlists() -> Result<Vec<Item>, String> {
    let url = format!("{SERVICE}/playlists");
    let answer: Value = serde_json::from_str(&host::get_text(&url)?).map_err(|_| sdk::unreadable("Example", &url))?;
    let mut items = Vec::new();
    // The TV takes 16 rows from one refresh.
    for list in answer["playlists"].as_array().into_iter().flatten().take(16) {
        let Some(id) = list["id"].as_u64() else { continue };
        let row = format!("list:{id}");
        let name = list["name"].as_str().unwrap_or("Playlist");
        items.push(Item::new_row(&row, format!("{name} on Example")).styled(RowStyle::Poster));
        items.extend(list["films"].as_array().into_iter().flatten().map(|f| film(&row, f)));
    }
    Ok(items)
}
```

It needs `host` on the first line and `use sdk::serde_json::{self, Value};` on a second, as in
the tutorial's step 5. `SERVICE` is the service's address, `https://example.com/api`, and the
refresh adds what `playlists()?` returns to its other items. `film` makes a poster tile with
`row: Some(row.into())`, and gives each one the id
`list:7/film:1`, since one film may be in two playlists and two items in one refresh never share
an id.

Good to know:

- Keep a row's id the same from one refresh to the next. The person's choice to hide or move a
  row is kept by its id.
- A row with nothing in it is not drawn. An item that names a row neither the manifest nor the
  refresh has is shown nowhere, and the plugin's log says so.
- A row's title is at most 60 characters and its id 64 bytes. Say where the row comes from, as
  "Sunday films on Example" does.
- Lounge 0.9.8 and older do not know rows made at a refresh.

More in [Items](../PLUGINS.md#items) and [Limits](../PLUGINS.md#limits).

## Ask the person for a setting

A setting is a field on the plugin's page, on the TV and on the phone. Its `kind` says what the
field holds. Here are the four you will use most: a text, a number between limits, a switch and
a choice from a list.

<!-- from: recipes/settings.rs -->
```rust
            settings: vec![
                SettingSpec { key: "town".into(), label: "Town".into(), required: true, ..Default::default() },
                SettingSpec {
                    key: "days".into(),
                    label: "Days to show".into(),
                    kind: SettingKind::Number,
                    default: Some("5".into()),
                    min: Some(1.0),
                    max: Some(10.0),
                    ..Default::default()
                },
                SettingSpec { key: "feels_like".into(), label: "Say how warm it feels".into(), kind: SettingKind::Toggle, ..Default::default() },
                SettingSpec {
                    key: "units".into(),
                    label: "Temperatures in".into(),
                    kind: SettingKind::Choice,
                    default: Some("celsius".into()),
                    options: vec![SettingOption::new("celsius", "Celsius"), SettingOption::new("fahrenheit", "Fahrenheit")],
                    ..Default::default()
                },
            ],
```

Every setting reads back as text. A number is its digits, a switch is `true` or `false`, and a
choice is the `value` of the option picked, never its label. A switch with no `default` reads
as nothing until it is first set, so compare it with `"true"`. `host::required_setting` reads a
setting that must be filled in, and when it is not, returns the sentence that asks for it.

<!-- from: recipes/settings.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let town = host::required_setting("town", "town")?;
        let days = host::setting("days").and_then(|d| d.parse::<f64>().ok()).map_or(5, |d| d.clamp(1.0, 10.0) as u32);
        let feels_like = host::setting("feels_like").as_deref() == Some("true");
        let fahrenheit = host::setting("units").as_deref() == Some("fahrenheit");
```

The rest of `refresh` makes its tiles from these four values. With no town, the refresh fails
with "Add the town in the plugin's settings.", so the second argument of `required_setting` is
the field's name as it reads inside that sentence.

Good to know:

- An unset setting reads as its `default`. A setting of only spaces reads as unset.
- The TV keeps a number typed past `min` or `max` as that bound. An older Lounge ignores the
  bounds, so clamp the number yourself as well, as `days` is here.
- A choice offers from 2 to 24 options, each a value and a label of up to 32 characters. It must
  have a `default`, and it is never `required`.
- For a password or a key, use the `Password` kind. The next recipe shows how to read it.
- A `help` of up to 160 characters is shown whole on the TV. Of a longer one the TV shows only
  the first sentence, and the phone the rest.

Every kind, and what each does, is in [The manifest](../PLUGINS.md#the-manifest).

## Reach a server the person names, with a key

A plugin may only reach the hosts in `fetch_hosts`. For a server at home, whose address only the
person knows, list `$server`: it stands for whatever host they type in the setting `server`. A
key or password goes in a setting of the `Password` kind.

<!-- from: recipes/server.rs -->
```rust
            // Whatever host the person types in the "server" setting.
            fetch_hosts: vec!["$server".into()],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: "New on Filmshelf".into(), style: RowStyle::Poster }],
            settings: vec![
                SettingSpec { key: "server".into(), label: "Server address".into(), kind: SettingKind::Url, required: true, help: Some("Such as nas.local:8096".into()), ..Default::default() },
                SettingSpec { key: "api_key".into(), label: "API key".into(), kind: SettingKind::Password, required: true, ..Default::default() },
            ],
```

The file starts with these lines. `SERVICE` is the name the error sentences use:

<!-- from: recipes/server.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ROW: &str = "films";
const SERVICE: &str = "Filmshelf";
```

The refresh reads the address with `host::server_setting`, which adds `http://` when the person
left it out, and the key with `host::required_secret`, since a password is read only as a secret.
Each of the two returns the sentence that asks for its field when it is empty. The key goes on
the request as a header. Each way the server can fail has a sentence ready in the SDK:

<!-- from: recipes/server.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let server = host::server_setting("server", "server address")?;
        let key = host::required_secret("api_key", "API key")?;
        let request = HttpRequest::get(format!("{server}/api/films?sort=newest")).header("X-Api-Key", &key);
        let answer = sdk::fetch_from(SERVICE, &server, &request)?;
        if answer.status == 401 {
            return Err(format!("{SERVICE} at {} turned down the API key. Check it in the plugin's settings.", sdk::address(&server)));
        }
        if !answer.ok() {
            sdk::warn!("HTTP {} for {}", answer.status, sdk::redact_url(&request.url));
            return Err(sdk::answered_error(SERVICE, &server, answer.status));
        }
        // Something else that answers on that address will not send this.
        let films: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::wrong_server(SERVICE, &server))?;
        let Some(films) = films["films"].as_array() else {
            return Err(sdk::wrong_server(SERVICE, &server));
        };
        Ok(films.iter().filter_map(|film| film_tile(&server, film)).collect())
    }
}

/// A film as a poster tile, or nothing when the server sent no id for it.
fn film_tile(server: &str, film: &Value) -> Option<Item> {
    let id = film["id"].as_str()?;
    Some(Item {
        id: format!("film:{id}"),
        kind: ItemKind::Program,
        title: film["title"].as_str().unwrap_or("Untitled").into(),
        poster: Some(format!("{server}/api/films/{id}/poster")),
        row: Some(ROW.into()),
        ..Default::default()
    })
}
```

What the person reads on the TV, with the server set to `nas.local:8096`:

| When | The error |
|---|---|
| Nothing answers | Filmshelf didn't answer at nas.local:8096. Check the server, then try again. |
| It answers with an error | Filmshelf at nas.local:8096 answered with error 503. Check the server, then try again. |
| Something else answers there | The server at nas.local:8096 didn't answer like a Filmshelf server. Check the server address in the plugin's settings. |

`sdk::fetch_from` gives the first of these and puts the cause in the plugin's log.
`sdk::answered_error` and `sdk::wrong_server` give the other two. A key the server turns down
has a sentence of the plugin's own, since the SDK has none for it. `sdk::address` names the server
the way they do: without `http://` or a password, and with any query cut off.

Good to know:

- Never log a password, and never put one in an error.
- `$server` reaches a server at home or on the internet, whichever the person names. A name in
  `fetch_hosts` such as `api.example.com` never reaches the home network.
- When the person moves the address to another host, the TV forgets the password, so it is never
  sent to a server it was not meant for.
- For a service on the internet rather than at home, `sdk::fetch_online`, `sdk::offline` and
  `sdk::online_error` say the same things without an address.

More in [The host](../PLUGINS.md#the-host) and in `fetch_hosts` under
[The manifest](../PLUGINS.md#the-manifest).

## Read JSON into your own types

The recipes here read answers as `Value` and pick them apart with `answer["films"]`. For an answer
with many fields, it is shorter and safer to say what you expect as a struct, and let serde fill
it in. Add serde to `Cargo.toml`, under `[dependencies]`:

```toml
serde = { version = "1", features = ["derive"] }
```

You need not add `serde_json`. The SDK's `sdk::serde_json` is the ordinary `serde_json` crate,
so it works with the `serde` you add here. The file's first lines bring in both:

<!-- from: recipes/own_types.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json;
use serde::Deserialize;
```

Describe the part of the answer you need. Fields you leave out of the struct are passed over.

<!-- from: recipes/own_types.rs -->
```rust
/// The answer, as far as the plugin needs it. Fields it does not name are passed over.
#[derive(Deserialize)]
struct Answer {
    films: Vec<Film>,
}

#[derive(Deserialize)]
struct Film {
    id: u64,
    title: String,
    // Missing from the answer reads as None.
    year: Option<i32>,
    // Missing reads as an empty list.
    #[serde(default)]
    genres: Vec<String>,
    // The answer calls it "posterUrl".
    #[serde(rename = "posterUrl")]
    poster: Option<String>,
}
```

<!-- from: recipes/own_types.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let body = host::get_text(LIST)?;
        let answer: Answer = serde_json::from_str(&body).map_err(|e| {
            sdk::warn!("unexpected answer: {e}");
            sdk::unreadable("Example", LIST)
        })?;
        Ok(answer.films.into_iter().map(tile).collect())
    }
}

fn tile(film: Film) -> Item {
    Item {
        id: format!("film:{}", film.id),
        kind: ItemKind::Program,
        title: film.title,
        year: film.year,
        genres: film.genres,
        poster: film.poster,
        row: Some(ROW.into()),
        ..Default::default()
    }
}
```

`LIST` is the address of the list, `https://example.com/api/films`.

Good to know:

- A field that is not an `Option` and has no `#[serde(default)]` must be there. One film without
  a `title` fails the whole answer, so make anything the service may leave out an `Option`.
- serde's own message, such as "missing field `title`", goes to the log with `sdk::warn!`, and
  the person reads the plain sentence from `sdk::unreadable`.
- An answer may be up to 8 MB. For a long list, `sdk::for_each_in_array` reads one entry at a time,
  and [Read an answer too large for one fetch](#read-an-answer-too-large-for-one-fetch) reads a
  larger one.

More in [The host](../PLUGINS.md#the-host).

## Find out what to play only when a tile is pressed

Some addresses cannot be known at the refresh: they run out after a while, or the service wants
to be asked at the moment of playing. Give the tile `Action::resolve` instead. It holds a note to
yourself of what was pressed, and Lounge hands it back to your `resolve` function when the tile
is pressed. `resolve` returns the action to do, here a stream to play. The refresh returns a
tile from `station` for each station:

<!-- from: recipes/resolve.rs -->
```rust
/// A station's tile. Its action is a note to `resolve` of which station was pressed.
fn station(id: &str, name: &str) -> Item {
    Item {
        id: format!("station:{id}"),
        kind: ItemKind::Program,
        title: name.into(),
        row: Some(ROW.into()),
        action: Action::resolve(format!("station:{id}")),
        ..Default::default()
    }
}
```

`resolve` goes inside `impl sdk::Plugin for Mine`, beside `refresh`. It needs `HttpRequest` on
the first line and `use sdk::serde_json::{self, Value};` on a second, and the file names the
service in `SERVICE`, `"Example Radio"`, and its address in `API`,
`"https://radio.example.com/api"`.

<!-- from: recipes/resolve.rs -->
```rust
    fn resolve(action: &str) -> Result<Action, String> {
        let Some(id) = action.strip_prefix("station:") else {
            return Err("This plugin can't open that.".into());
        };
        let url = format!("{API}/stations/{id}/stream");
        let answer = sdk::fetch_online(SERVICE, &HttpRequest::get(&url))?;
        if answer.status == 404 {
            return Err(format!("{SERVICE} no longer has this station. Press Refresh now on the plugin's page."));
        }
        if !answer.ok() {
            return Err(sdk::online_error(SERVICE, answer.status));
        }
        let stream: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, &url))?;
        let address = stream["url"].as_str().ok_or_else(|| sdk::unreadable(SERVICE, &url))?;
        Ok(Action::play(address, stream["name"].as_str().unwrap_or("Radio")).audio())
    }
```

`lgp-tool run` shows each tile's note, as in
`[Program] Jazz all night -> resolve station:42`. Try a press without the TV:

```sh
lgp-tool run --resolve station:42
```

```
resolved in 2 ms:
  play: https://cdn.example.net/jazz.mp3
  title: Jazz all night
  media: audio
```

Each field of the action that came back is on a line of its own. With `--json` it prints the
whole action as JSON instead.

That output came from a made-up directory, answered with `--fixtures` (see
[Testing without a TV](../PLUGINS.md#testing-without-a-tv)). Against a real service, leave the
flag off.

Good to know:

- An error from `resolve` is shown on the TV as written only when it reads as a sentence: it
  starts with a capital letter, ends with a full stop or a question mark, and is at most 400
  characters. Start with a word, and put any address after it.
- `resolve` has 12 seconds, and a refresh three minutes, so do slow work in the refresh.
- When `resolve` does the work itself, such as telling a speaker to play, it returns an empty
  action, `Action::default()`, and nothing is opened. The next recipe but one does that.

More in [How a plugin is run](../PLUGINS.md#how-a-plugin-is-run).

## Answer Lounge's search

When the person types on Lounge's search screen, Lounge asks each plugin that lists the `Search`
kind. Add it to `kinds`:

<!-- from: recipes/search.rs -->
```rust
            // Search is a kind of its own; without it `search` is never called.
            kinds: vec![Kind::Content, Kind::Search],
```

Then write `search`, inside `impl sdk::Plugin for Mine` beside `refresh`. It gets what was typed
and how many results to return at most, and returns items as a refresh does. Their actions work
the same way too. It needs `host` and `Action` on the first line and
`use sdk::serde_json::{self, Value};` on a second, and `API` is `"https://example.com/api"`.

<!-- from: recipes/search.rs -->
```rust
    fn search(query: &str, limit: u32) -> Result<Vec<Item>, String> {
        let url = format!("{API}/search?q={}&limit={limit}", encode(query.trim()));
        let answer: Value = serde_json::from_str(&host::get_text(&url)?).map_err(|_| sdk::unreadable("Example", &url))?;
        Ok(answer["results"].as_array().into_iter().flatten().filter_map(found).take(limit as usize).collect())
    }
```

`encode` is the helper from step 6 of the tutorial, and `found` turns one result into a tile:

<!-- from: recipes/search.rs -->
```rust
/// One result as a tile that opens the film on the service's site.
fn found(film: &Value) -> Option<Item> {
    let id = film["id"].as_u64()?;
    Some(Item {
        id: format!("film:{id}"),
        kind: ItemKind::Program,
        title: film["title"].as_str()?.into(),
        subtitle: film["year"].as_u64().map(|year| year.to_string()),
        poster: Some(format!("https://example.com/posters/{id}.jpg")),
        action: Action::view(format!("https://example.com/films/{id}")),
        ..Default::default()
    })
}
```

`lgp-tool run --search` asks for 12 results, as the TV does:

```sh
lgp-tool run --search "big buck"
```

```
2 items in 2 ms, 0.3 million of 20.00 billion fuel
  [Program] Big Buck Bunny — 2008 -> view https://example.com/films/3
  [Program] Big Buck Bunny 2 -> view https://example.com/films/4
```

Good to know:

- Each plugin that finds something gets a row under its own name.
- The search runs as the person types, so it must be quick: it has 12 seconds, and one that a
  newer search has replaced is stopped at its next call to the host.
- A plugin is only asked once its required settings are filled in.
- Each result shows its `poster`, else its `thumbnail`, else its `logo`. Results need no `row`.

More in [How a plugin is run](../PLUGINS.md#how-a-plugin-is-run).

## Show a side panel of controls

A sheet is a panel at the side of the screen, for things one press on a tile cannot do: switch
a lamp, step its brightness, ask before a reset. This one keeps the lamp's state in the plugin's
store. A real plugin would tell the lamp instead, and keep what it last heard from it. The file
starts with these lines; `LAMP` is the sheet's id:

<!-- from: recipes/sheet.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, Action, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, Sheet, SheetRow};
use sdk::serde_json::{self, json, Value};

pub struct Mine;

const ROW: &str = "lamp";
// The sheet's id, which the tile names and `sheet` answers to.
const LAMP: &str = "lamp";
```

The manifest has a `Compact` row with the id `ROW`, and `refresh` returns `Ok(vec![lamp_tile()])`.
The tile opens the sheet with `Action::sheet`. Under it, `lamp` and `keep_lamp` read and write
the store, and `state` puts the state in words:

<!-- from: recipes/sheet.rs -->
```rust
/// The lamp as a small tile that shows its state and opens its sheet.
fn lamp_tile() -> Item {
    let (on, level) = lamp();
    Item {
        id: "lamp".into(),
        kind: ItemKind::Program,
        title: "Sofa lamp".into(),
        subtitle: Some(state(on, level)),
        glyph: Some("light".into()),
        on: Some(on),
        row: Some(ROW.into()),
        action: Action::sheet(LAMP),
        ..Default::default()
    }
}

/// Whether the lamp is on and how bright it is, as the store keeps them.
fn lamp() -> (bool, u32) {
    let kept: Value = host::kv_get_string("lamp").and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    (kept["on"].as_bool().unwrap_or(false), kept["level"].as_u64().map_or(100, |level| level as u32))
}

/// Keeps the lamp's state, where a real plugin would tell the lamp.
fn keep_lamp(on: bool, level: u32) {
    host::kv_set("lamp", json!({ "on": on, "level": level }).to_string().as_bytes());
}

/// The state in words, as the tile's second line and the sheet's.
fn state(on: bool, level: u32) -> String {
    if on { format!("On, {level}%") } else { "Off".into() }
}
```

`glyph` draws one of Lounge's own symbols on a small tile, and `on` lights it. The symbols are
`battery`, `blind`, `camera`, `door`, `drop`, `fan`, `garage`, `home`, `humidity`, `light`,
`lock`, `motion`, `person`, `plug`, `scene`, `script`, `shield`, `smoke`, `speaker`, `sun`,
`thermostat`, `toggle`, `tv`, `vacuum` and `window`. For any other name, `lgp-tool run` says so
on the tile's line and lists these:

```
  [Program] Sofa lamp — Off [lamp, a glyph Lounge does not draw, off, row lamp, opens lamp]
glyphs Lounge draws: battery, blind, camera, door, drop, fan, garage, home, humidity, light, lock, motion, person, plug, scene, script, shield, smoke, speaker, sun, thermostat, toggle, tv, vacuum, window
```

When the tile is pressed, Lounge asks your `sheet` function for the panel and hands each press in
it to `resolve`. Both go inside `impl sdk::Plugin for Mine`, beside `refresh`:

<!-- from: recipes/sheet.rs -->
```rust
    fn sheet(id: &str) -> Result<Sheet, String> {
        if id != LAMP {
            return Err("This plugin has nothing more to show here.".into());
        }
        let (on, level) = lamp();
        // A step with nothing to hand over at one end does nothing there.
        let down = if level > 10 { "dim" } else { "" };
        let up = if level < 100 { "brighten" } else { "" };
        Ok(Sheet {
            title: "Sofa lamp".into(),
            subtitle: Some(state(on, level)),
            footnote: None,
            rows: vec![
                SheetRow::press("power", "Light", "toggle").glyph("light").value(if on { "On" } else { "Off" }).on(on),
                SheetRow::step("level", "Brightness", down, up).value(format!("{level}%")),
                SheetRow::confirm("reset", "Reset the lamp", "Yes, reset the lamp", "reset"),
            ],
        })
    }

    fn resolve(action: &str) -> Result<Action, String> {
        let (on, level) = lamp();
        match action {
            "toggle" => keep_lamp(!on, level),
            "dim" => keep_lamp(on, level.saturating_sub(10).max(10)),
            "brighten" => keep_lamp(on, (level + 10).min(100)),
            "reset" => {
                keep_lamp(false, 100);
                return Ok(Action::default().said("The lamp is back as it came"));
            }
            _ => return Err("This plugin can't open that.".into()),
        }
        // An empty action: the work is done and there is nothing to open.
        Ok(Action::default())
    }
```

Each row has an id, a title and what a press hands to `resolve`:

- `press` hands over its one string on OK.
- `step` hands over the first on Left and the second on Right. An empty string at the end of the
  range means that key does nothing.
- `confirm` shows its question in place of the title on the first OK, and hands over its string
  on the second.

Look at the tile and the sheet as the TV would draw them, then press a row:

```sh
lgp-tool run --state lamp.state.json
lgp-tool run --state lamp.state.json --sheet lamp
```

```
1 items in 1 ms, 0.1 million of 20.00 billion fuel
  row "Lamp" (lamp, compact): 1 items
  [Program] Sofa lamp — Off [light, off, row lamp, opens lamp]
sheet in 1 ms: Sofa lamp — Off
  [Press] Light: Off (off) -> ok toggle
  [Step] Brightness: 100% -> left dim
  [Confirm] Reset the lamp asks "Yes, reset the lamp" -> ok reset
```

```sh
lgp-tool run --state lamp.state.json --resolve toggle
lgp-tool run --state lamp.state.json --resolve reset
```

```
resolved in 1 ms: nothing to open, since the plugin did the work
resolved in 1 ms: nothing to open, since the plugin did the work
  say: The lamp is back as it came
```

Good to know:

- The TV reads the sheet again every few seconds and after each press, and keeps the focus on a
  row by its id. Keep ids the same, and answer from the store, quickly.
- After a press that returns an empty action, the TV refreshes the plugin, so the tile shows the
  change too.
- `said` puts a short sentence on the screen after the press, for a change with nothing to see.
- Use `confirm` for anything hard to take back, and word the question as Lounge does: "Yes,
  unlock the front door".
- A sheet holds up to 60 rows. A row's value is at most 24 characters.
- The phone shows the same sheet when the tile is tapped there.

The other kinds of row, `open`, `group` and `text`, are in [Sheets](../PLUGINS.md#sheets).
`plugins/homeassistant` has sheets for a whole house.

## Sign in with a code on the phone

Many services sign in a TV this way: the TV shows a short code and a web address, the person
opens the address on their phone and types the code, and the TV is let in. In a plugin that
takes two refreshes or more. The first asks the service for a code and shows it. A later one asks
whether the code was entered, and once it was, keeps the token and goes on.

The file starts with these lines:

<!-- from: recipes/sign_in.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, HttpResponse, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, json, Value};

pub struct Mine;

const ROW: &str = "watchlist";
const SERVICE: &str = "Example";
const API: &str = "https://example.com/api";
```

The refresh gets the token from `signed_in` first, or returns what it says. The rest is below
it, after the end of `impl sdk::Plugin for Mine`:

<!-- from: recipes/sign_in.rs -->
```rust
    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let token = signed_in(ctx.now_ms)?;
        let answer = sdk::fetch_online(SERVICE, &HttpRequest::get(format!("{API}/watchlist")).header("Authorization", &format!("Bearer {token}")))?;
        if answer.status == 401 {
            // The service ended the sign-in, so the next refresh asks for a new code.
            host::kv_delete("token");
            return Err(format!("{SERVICE} signed this TV out. Press Refresh now to sign in again."));
        }
        if !answer.ok() {
            return Err(sdk::online_error(SERVICE, answer.status));
        }
        let list: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
        Ok(list["titles"].as_array().into_iter().flatten().filter_map(title).collect())
    }
}

/// The token of a sign-in that is done, or the error that shows the person a code to enter.
fn signed_in(now_ms: i64) -> Result<String, String> {
    if let Some(token) = host::kv_get_string("token") {
        return Ok(token);
    }
    // A code from an earlier refresh that has not run out: ask whether it has been entered yet.
    let kept = host::kv_get_string("device").and_then(|text| serde_json::from_str::<Value>(&text).ok());
    if let Some(code) = kept.filter(|code| code["expires_ms"].as_i64().is_some_and(|ends| ends > now_ms)) {
        // A poll that fails may pass, and the person may be typing the code in: the same code again.
        let Ok(answer) = post("/device/token", json!({ "device_code": code["device_code"] })) else { return Err(show(&code)) };
        if answer.status == 200 {
            let reply: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
            let token = reply["access_token"].as_str().ok_or_else(|| sdk::unreadable(SERVICE, API))?;
            host::kv_set("token", token.as_bytes());
            host::kv_delete("device");
            return Ok(token.to_string());
        }
        // Only an answer that says the code was used, has run out or was turned down ends it.
        // Anything else means not entered yet, or a fault at the service that may pass.
        let ended = matches!(answer.status, 404 | 409 | 410 | 418) || error_in(&answer.body).is_some_and(|error| ["expired_token", "access_denied", "invalid_grant"].contains(&error.as_str()));
        if !ended {
            return Err(show(&code));
        }
        // Forget it and ask for another below.
        host::kv_delete("device");
    }
    let answer = post("/device/code", json!({}))?;
    if !answer.ok() {
        return Err(sdk::online_error(SERVICE, answer.status));
    }
    let mut code: Value = serde_json::from_str(&answer.body).map_err(|_| sdk::unreadable(SERVICE, API))?;
    if !code["device_code"].is_string() || !code["user_code"].is_string() {
        return Err(sdk::unreadable(SERVICE, API));
    }
    // The service says how long the code lasts. After that nothing more is asked about it.
    code["expires_ms"] = json!(now_ms + code["expires_in"].as_i64().filter(|seconds| *seconds > 0).unwrap_or(600) * 1000);
    host::kv_set("device", code.to_string().as_bytes());
    Err(show(&code))
}

/// The error a failed answer names, as most services send it.
fn error_in(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body).ok()?["error"].as_str().map(str::to_string)
}

/// The sentence that puts the link and the code on the plugin's page, with a QR code.
fn show(code: &Value) -> String {
    sdk::sign_in_kept(code["verification_uri"].as_str().unwrap_or_default(), code["user_code"].as_str().unwrap_or_default(), "device")
}

/// Sends `body` as JSON to `path` on the service, and returns its answer whatever the status.
fn post(path: &str, body: Value) -> Result<HttpResponse, String> {
    let request = HttpRequest { method: "POST".into(), body: Some(body.to_string()), ..HttpRequest::get(format!("{API}{path}")) };
    sdk::fetch_online(SERVICE, &request.header("Content-Type", "application/json"))
}
```

`title` makes a poster tile from one entry of the list. `post` is where a sign-in most often goes
wrong: the method must be `POST`, the body is the JSON text, and the `Content-Type` header says
it is JSON.

`sdk::sign_in_kept` returns a sentence, and returning it as the refresh's error makes the
plugin's page show a step to take instead of a problem: the link as a QR code, the code in large
type and a button on the phone. The TV then refreshes the plugin every few seconds by itself, so
the sign-in goes through soon after the code is typed. Here is the first refresh:

```
plugin asks: Sign in: on your phone open example.com/activate and enter WXYZ-1234, then press Refresh now here.
  link: https://example.com/activate
  code: WXYZ-1234
  a new code deletes: device
```

The last line is why the code is kept under a key named in `sign_in_kept`. The plugin's page
offers a new code, which deletes that key and refreshes, and the plugin, finding no code, asks
for another.

A code that has run out, or that the service says was used, refused or expired, is dropped and
a new one asked for. Anything else shows the same code again, a poll that got no answer too,
since the person may be typing the code in at that moment.

What depends on the service, so check its own documentation: the two addresses, the names of
the fields (`device_code`, `user_code`, `verification_uri`, `expires_in`, `access_token`), how
it says that a code has ended, and whether it also wants an id for your app. Some services say
"not entered yet" in an answer with status 200, which this recipe would take for a token it
cannot read. Many services also give a
second token that renews the first after a while; `plugins/trakt` shows that.

Good to know:

- Keep under the code's key only what should go when the person starts again.
- When the service turns the token down later, delete it, so the next refresh asks for a new code.
- The manifest names the token's key, `sign_in_keys: vec!["token".into()]`, so the plugin's page
  offers Sign out: the TV deletes the key and refreshes, and the plugin asks for a code again.
  `sdk::testing::Host::sign_out` does the same in a test.
- A sign-in that ends in the phone's browser, with no code to type, uses `host::callback()`.

More in [How a plugin is run](../PLUGINS.md#how-a-plugin-is-run).

## Give pictures to the screensaver

A plugin of the `Wallpaper` kind gives the screensaver pictures. Its items are of the `Wallpaper`
kind too: the picture as `thumbnail`, a `title` and, if you like, a `subtitle` that goes under
it on the screen. They need no row and no action.

<!-- from: recipes/wallpaper.rs -->
```rust
            // Wallpaper items go to the screensaver, not to a row.
            kinds: vec![Kind::Wallpaper],
            fetch_hosts: vec!["example.com".into(), "photos.example.com".into()],
```

The refresh reads the album at `ALBUM`, `"https://example.com/api/album"`, with `Value` from
`use sdk::serde_json::{self, Value};`, and makes each picture a wallpaper:

<!-- from: recipes/wallpaper.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let answer: Value = serde_json::from_str(&host::get_text(ALBUM)?).map_err(|_| sdk::unreadable("Example", ALBUM))?;
        Ok(answer["pictures"].as_array().into_iter().flatten().filter_map(wallpaper).collect())
    }
}

/// One picture for the screensaver: its largest size, a title and a line under it.
fn wallpaper(picture: &Value) -> Option<Item> {
    let id = picture["id"].as_str()?;
    Some(Item {
        id: format!("picture:{id}"),
        kind: ItemKind::Wallpaper,
        title: picture["title"].as_str().unwrap_or("Untitled").into(),
        subtitle: picture["place"].as_str().map(Into::into),
        thumbnail: Some(format!("https://photos.example.com/{id}/original.jpg")),
        // A painting is hung whole on a dark wall; a photo fills the screen.
        framed: picture["painting"].as_bool().unwrap_or(false),
        ..Default::default()
    })
}
```

Good to know:

- Send the largest picture you have, up to 12 MB and 13 million pixels. The TV makes it fit the
  screen and never makes it larger than it came.
- The host of the pictures goes in `fetch_hosts`, as for any picture.

More in [Items](../PLUGINS.md#items). `plugins/immich` reads a whole photo album this way.

## Carry your own pictures, and give the plugin an icon

A picture that belongs to the plugin, such as a symbol for each kind of weather, can travel inside
it. Make a folder named `assets` beside `Cargo.toml` and put the file there, as `assets/sun.png`.
An item shows it with `sdk::asset` where an address would go:

<!-- from: recipes/assets.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        Ok(vec![sky("today", "Today", "Sunny", "sun.png"), sky("tomorrow", "Tomorrow", "Rain", "rain.png")])
    }
}

/// A small tile with a carried picture beside its two lines.
fn sky(id: &str, title: &str, words: &str, picture: &str) -> Item {
    Item {
        id: id.into(),
        kind: ItemKind::Program,
        title: title.into(),
        subtitle: Some(words.into()),
        // `assets/sun.png` beside Cargo.toml, named where an address would go.
        logo: Some(sdk::asset(picture)),
        row: Some(ROW.into()),
        ..Default::default()
    }
}
```

`lgp-tool build` and `install` pack the folder into the plugin. The TV draws the picture from
the plugin itself, so there is nothing to fetch and no host to list. It works for `poster`,
`thumbnail` and `logo`.

The plugin's own icon, shown beside its name in the TV's and the phone's lists of plugins, is a
square PNG file beside `Cargo.toml`. Name it in the manifest with this line:
`icon: sdk::icon!("icon.png"),`. It is from 64 to 512 pixels a side and at most 64 KB.

Good to know:

- A plugin carries up to 64 pictures of PNG, JPEG, WebP or SVG, each up to 512 KB and 4 MB together. An SVG is a `logo` only, at most 64 KB.
- A file's name is lowercase letters, digits, dots, dashes and underscores, and starts with a
  letter or a digit.
- `lgp-tool run` says when an item names a picture the plugin does not carry.
- Lounge 0.9.8 and older show no carried pictures.

More in [Items](../PLUGINS.md#items) and [The manifest](../PLUGINS.md#the-manifest).
`plugins/weather` carries a symbol for each kind of weather.

## Hear when something is marked as watched or hidden

When the person marks one of your items as watched, or hides it, Lounge takes the tile away. To
pass that on to the service, so the next refresh does not bring the item back, set `told` in
the manifest:

<!-- from: recipes/told.rs -->
```rust
            // Without this the plugin is told nothing.
            told: true,
```

and write `told`, inside `impl sdk::Plugin for Mine` beside `refresh`. It gets what was done since
the last time, oldest first. Each entry's `item` is the item's id exactly as you published it,
so give items ids the service knows. It needs `Deed`, `Told` and `HttpRequest` on the first line,
and `API` is `"https://example.com/api"`. `send` goes after the end of the `impl`:

<!-- from: recipes/told.rs -->
```rust
    fn told(told: &[Told]) -> Result<(), String> {
        let mut failed = Vec::new();
        for done in told {
            let Some(id) = done.item.strip_prefix("ep:") else { continue };
            let passed_on = match done.what {
                Deed::Watched => send("POST", &format!("{API}/watched/{id}")),
                Deed::Hidden => send("DELETE", &format!("{API}/continue/{id}")),
                // Anything else, including what a later Lounge may add, needs nothing here.
                _ => Ok(()),
            };
            if let Err(why) = passed_on {
                failed.push(format!("{}: {why}", done.item));
            }
        }
        // The error goes to the plugin's log, and only there.
        if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
    }
}

fn send(method: &str, url: &str) -> Result<(), String> {
    let answer = host::fetch(&HttpRequest { method: method.into(), ..HttpRequest::get(url) })?;
    if answer.ok() { Ok(()) } else { Err(format!("{SERVICE} answered HTTP {}", answer.status)) }
}
```

```sh
lgp-tool run --told watched=ep:42
```

```
told in 2 ms
```

Good to know:

- The same word is not sent twice, even after an error, so try every entry before giving up, as
  this loop does.
- `Deed::Shown` comes when a hidden item is shown again. End the `match` with `_`, since a later
  Lounge may add more.
- `told` has 12 seconds, and may run while a refresh does. Do not have the two write the same key
  of the store.
- The plugin's page tells the person that the plugin is told these things.
- Lounge 0.9.8 and older tell a plugin nothing.

More in [What the person did](../PLUGINS.md#what-the-person-did). `plugins/trakt` passes a mark
on to its service.

## Test what is hard to arrange for real

The tutorial's step 8 showed `sdk::testing::Host`, which stands in for the TV. It can also
arrange what is hard to arrange for real. The plugin in this recipe keeps its last good answer,
and shows it for a day while the server is away. These are its tests.

The plugin fetches `NEWS`, and keeps the titles under `headlines` and the time under
`headlines_at`:

<!-- from: recipes/testing.rs -->
```rust
const NEWS: &str = "https://example.com/api/headlines";
const DAY_MS: i64 = 86_400_000;
```

Its tests sit in `mod tests` at the end of the file, as the tutorial's do. They start with a
time to use and a helper that lists the tiles' titles:

<!-- from: recipes/testing.rs -->
```rust
    use super::*;
    use sdk::{HttpResponse, Plugin};

    // Noon on 1 January 2026 in UTC, in milliseconds since 1970.
    const NOON: i64 = 1_767_268_800_000;

    /// The titles of the tiles, to compare in one line.
    fn titles(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }
```

`at` sets the stand-in's clock, and `tv.context()` is what the TV would hand `refresh` at that
time, so the refresh and `host::now_ms()` tell the same time. `fail` makes a request fail as if
the server did not answer, and `keep` fills the store as an earlier refresh would have:

<!-- from: recipes/testing.rs -->
```rust
    #[test]
    fn a_server_that_is_away_shows_the_last_answer_for_a_day() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("headlines", r#"["Ferry back on time"]"#).keep("headlines_at", NOON.to_string());
        tv.fail("GET", NEWS, "connection reset");
        tv.at(NOON + DAY_MS - 1);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Ferry back on time"]);
        assert_eq!(tv.logs(), ["warn: connection reset", "warn: showing the last headlines: Example didn't answer. Check the TV's internet connection, then try again."]);
        tv.at(NOON + DAY_MS);
        assert_eq!(Mine::refresh(&tv.context()).unwrap_err(), "Example didn't answer. Check the TV's internet connection, then try again.");
    }
```

`kept` reads back what the plugin stored, as bytes: an `Option<Vec<u8>>`, which is `None` when
nothing is there. Compare it with `.as_deref()` and a byte string, `b"…"`, or with the bytes of
a `String`:

<!-- from: recipes/testing.rs -->
```rust
    #[test]
    fn a_good_answer_is_kept_with_its_time() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.at(NOON).answer(NEWS, r#"{"headlines": ["Ferry back on time"]}"#);
        Mine::refresh(&tv.context()).unwrap();
        // `kept` gives the bytes stored, or None.
        assert_eq!(tv.kept("headlines").as_deref(), Some(br#"["Ferry back on time"]"#.as_slice()));
        assert_eq!(tv.kept("headlines_at"), Some(NOON.to_string().into_bytes()));
    }
```

`answer_with` answers with a whole response, so a test can give a status. It needs
`HttpResponse`, which the tests bring in:

<!-- from: recipes/testing.rs -->
```rust
    #[test]
    fn a_server_error_with_nothing_kept_is_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer_with("GET", NEWS, HttpResponse { status: 502, ..Default::default() });
        assert_eq!(Mine::refresh(&tv.context()).unwrap_err(), "Example answered with error 502. Try again later.");
        assert_eq!(tv.kept("headlines"), None);
    }
```

Two answers for one address are given in turn, and the last from then on:

<!-- from: recipes/testing.rs -->
```rust
    #[test]
    fn answers_to_one_address_come_in_turn() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(NEWS, r#"{"headlines": ["First"]}"#).answer(NEWS, r#"{"headlines": ["Second"]}"#);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["First"]);
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Second"]);
        // The last answer is given from then on.
        assert_eq!(titles(&Mine::refresh(&tv.context()).unwrap()), ["Second"]);
    }
```

Good to know:

- A thread has one `Host` at a time. Each test makes its own.
- `search`, `resolve`, `sheet` and `told` are handed no context. They read the time with
  `host::now_ms()`, which `at` sets too.
- `tv.context()` also carries the stand-in's `utc_offset` and `tier`, and asks for 12 hours of
  guide, as the TV does.
- The stand-in keeps the TV's rules that catch common mistakes: a host not in `fetch_hosts` is
  refused, a password is read only through `secret`, a value too big for the store fails the
  test, and so does a manifest the TV would refuse.
- It does not count time, memory or fuel. `lgp-tool run` does.
- For a sign-in that takes several refreshes, `lgp-tool run --state file` keeps the store between
  runs, and `--fixtures` answers each request from a file.

More in [Testing without a TV](../PLUGINS.md#testing-without-a-tv).

## Show channels and what is on them

A plugin of the `Epg` kind puts channels in Live now and the guide. A channel is an item of the
`Channel` kind with an id, a name and a number, and an action that plays it. What is on it is
items of the `Schedule` kind, which name the channel's `channel_id` and say when they start and
end.

In the manifest:

<!-- from: recipes/channels.rs -->
```rust
            kinds: vec![Kind::Epg],
            fetch_hosts: vec!["tv.example.com".into()],
```

The refresh reads a made-up lineup at `LINEUP`, `"https://tv.example.com/api/lineup"`, with
`Value` from `use sdk::serde_json::{self, Value};`. Each channel comes with its guide, which is
kept to the hours the TV asks for in `ctx.window_hours`:

<!-- from: recipes/channels.rs -->
```rust
    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let lineup: Value = serde_json::from_str(&host::get_text(LINEUP)?).map_err(|_| sdk::unreadable("Example TV", LINEUP))?;
        // Only as far ahead as the TV asks for.
        let until = ctx.now_ms + i64::from(ctx.window_hours) * 3_600_000;
        let mut items = Vec::new();
        for c in lineup["channels"].as_array().into_iter().flatten() {
            let Some(channel) = channel(c) else { continue };
            let number = channel.channel_id.clone().unwrap_or_default();
            let guide = c["guide"].as_array().into_iter().flatten().filter_map(|show| programme(&number, show));
            let shown: Vec<Item> = guide.filter(|p| p.end_ms > Some(ctx.now_ms) && p.start_ms < Some(until)).collect();
            items.push(channel);
            items.extend(shown);
        }
        Ok(items)
    }
}

/// A channel for Live now and the guide, which plays its stream when pressed.
fn channel(c: &Value) -> Option<Item> {
    let (number, name, stream) = (c["number"].as_str()?, c["name"].as_str()?, c["stream"].as_str()?);
    Some(Item {
        id: format!("channel:{number}"),
        kind: ItemKind::Channel,
        title: name.into(),
        channel_id: Some(number.into()),
        channel_name: Some(name.into()),
        channel_number: Some(number.into()),
        action: Action::play(stream, name),
        ..Default::default()
    })
}

/// One programme on the channel `number`. This guide's times are in seconds.
fn programme(number: &str, show: &Value) -> Option<Item> {
    let start = show["start"].as_i64()?;
    Some(Item {
        id: format!("show:{number}:{start}"),
        kind: ItemKind::Schedule,
        title: show["title"].as_str()?.into(),
        // The channel it is on, by the channel's `channel_id`.
        channel_id: Some(number.into()),
        start_ms: Some(start * 1000),
        end_ms: Some(show["end"].as_i64()? * 1000),
        ..Default::default()
    })
}
```

Good to know:

- A schedule item needs no action: pressing it plays its channel.
- A refresh keeps at most 2,000 items, channels and programmes together. `sdk::fit_schedule`
  shares the room fairly between channels.
- When only the guide fails, `sdk::GUIDE_KEPT` keeps the last one on the TV.
  [Items](../PLUGINS.md#items) says how.

More in [Items](../PLUGINS.md#items). `plugins/hdhomerun` is a whole plugin for a tuner at home.

## Read an answer too large for one fetch

`host::fetch` returns an answer of up to 8 MB, held whole in the plugin's memory. A guide, a
catalogue or a long list can be larger than that. `host::fetch_in_pieces` makes the same request
and hands back the status and the headers at once, with the body still to read. The answer is a
`std::io::Read`, and the TV gives it the body up to 64 KB at a time, so the plugin never holds
more than the piece it is reading and whatever it chooses to keep.

The first lines of the file bring in the reader:

<!-- from: recipes/pieces.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use std::io::{BufRead, BufReader};
```

This list has a film on each line, tens of megabytes of them, and the row wants this year's:

<!-- from: recipes/pieces.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let answer = host::fetch_in_pieces(&HttpRequest::get(LIST))?;
        if !answer.ok() {
            return Err(format!("Example answered with error {}. Try again later.", answer.status));
        }
        let mut items = Vec::new();
        // Each line is a film: its year, a tab and its title.
        for line in BufReader::new(answer).lines() {
            // A list that stops short says why in a sentence.
            let line = line.map_err(|e| e.to_string())?;
            let Some((year, title)) = line.split_once('\t') else { continue };
            if year == YEAR {
                items.push(tile(items.len(), title));
            }
            // The rest of the list is never asked for.
            if items.len() == MOST {
                break;
            }
        }
        Ok(items)
    }
```

Good to know:

- A reader such as `BufReader`, or `serde_json::Deserializer::from_reader`, puts lines or values
  back together when a piece ends in the middle of one. Reading bytes yourself, expect a piece to
  end anywhere, even inside a character.
- One call may read up to 128 MB in pieces and one answer at a time. Past that, reading fails
  with `host::PIECES_TOO_LARGE`. Asking for a second answer ends the reading of the first, which
  then fails with `host::PIECES_LET_GO`, so read each to where you need it before the next. Time
  spent waiting for a piece counts against the 60 s a call may wait on its fetches, and reading
  fails with `host::BUDGET_SPENT` when that runs out. A refresh still has its 3 minutes and its
  fuel, and each byte read costs a little of the fuel.
- A body that is a gzip file arrives unpacked.
- Lounge 1.1.1 and older know nothing of pieces. There the same call returns the whole body,
  a gzip file still packed, and fails with `host::TOO_LARGE` over 8 MB. `answer.in_pieces()`
  tells which it was.
- In a test, `tv.pieces_of(7)` cuts the body into pieces of seven bytes, `tv.whole_answers()`
  makes the stand-in an older Lounge, and `tv.stop_pieces_after(500, sdk::testing::SPENT)` stops
  the body short.

More in [The host](../PLUGINS.md#the-host). `plugins/iptv` reads a programme guide this way.

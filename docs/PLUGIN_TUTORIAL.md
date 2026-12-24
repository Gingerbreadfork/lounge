# Your first Lounge plugin

This walks you from nothing to a plugin of your own on your TV: a row of paintings from a
museum, found by a word you choose. It takes about half an hour, and each step ends with
something you can see.

You do not need to know how Lounge works inside, and you do not need Android Studio or the
Lounge source. You need:

- a computer with [Rust](https://rustup.rs) on it,
- a TV with Lounge, on the same home network,
- a little Rust. If you can read a `struct` and a `match`, you can follow this.

When you are done, [Plugin recipes](PLUGIN_RECIPES.md) has short answers to "how do I…", and
[the plugin guide](../PLUGINS.md) is the full reference.

## What a plugin is

A plugin is a small program that Lounge runs for you. Every so often Lounge asks it one
question, "what should be on the home screen?", and the plugin answers with a list of **items**:
tiles with a title, a picture and something to open. Lounge does the rest. It draws the tiles,
fetches the pictures and remembers what the person hid or pinned.

```
            every so often                     a list of items
  Lounge  ────────────────►  your refresh()  ────────────────►  Lounge draws the row
                                   │
                                   └── may fetch from the internet, read its settings,
                                       and keep a few things between one time and the next
```

That question is a function called `refresh`. Writing a plugin is mostly writing `refresh`.

A plugin cannot do anything else. It cannot read files, see other apps or reach a server you did
not list, so a plugin someone gives you can be tried without worry.

## 1. Get the tools

Two things, once:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --git https://github.com/Gingerbreadfork/lounge lgp-tool
```

The first lets Rust build the kind of program a plugin is. The second installs `lgp-tool`,
which starts a plugin, runs it on your computer and sends it to the TV.

## 2. Start a plugin

```sh
lgp-tool new gallery
cd gallery
```

```
Made Gallery in gallery, with the id local.gallery. The id names the plugin on a TV for good, so choose your own in src/lib.rs before you share it.

  cd gallery
  lgp-tool run        build it and print what it would put on the TV
  lgp-tool install    build it, sign it and send it to your TV
  cargo test          run the test it starts with on this computer

A tutorial goes on from here: https://github.com/Gingerbreadfork/lounge/blob/main/docs/PLUGIN_TUTORIAL.md
```

You now have a folder with two files that matter:

| File | What it is |
|---|---|
| `Cargo.toml` | The usual Rust project file. It names one dependency, Lounge's plugin SDK. |
| `src/lib.rs` | The whole plugin. |

## 3. Run it on your computer

```sh
lgp-tool run
```

The first run downloads and builds what the plugin needs, which can take a minute or two. Then
it does what the TV would do, asks the plugin to refresh, and prints the answer. After a few
lines from cargo, which every run starts with, you see:

```
  log: info: refreshed at 1796469284668
2 items in 1 ms, 0.2 million of 20.00 billion fuel
  row "From Gallery" (notes, compact): 2 items
  [Program] It works — This tile comes from src/lib.rs
  [Program] Make it yours — Change refresh, then run lgp-tool install
```

That is one row, "From Gallery", holding two tiles. Reading from the top:

- `log:` is a line the plugin wrote to its log. The TV keeps the last of these for each plugin,
  so they are how you find out what a plugin did.
- `2 items` is what the refresh returned. Fuel is how much work it took. A plugin that runs
  away is stopped when its fuel runs out, and you will not come near that here.
- `[Program]` is the kind of each item. A `Program` is a plain tile in a row, and it is the
  kind you will use most.

Nothing has touched your TV yet. `run` is the quickest way to see what a change does, so you
will use it a lot.

Now open `src/lib.rs`. It has three parts:

<!-- from: lgp-tool new -->
```rust
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "notes";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.gallery".into(),
            name: "Gallery".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Two tiles to read, as a place to start.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Every host refresh fetches from goes here, such as "api.example.com".
            fetch_hosts: vec![],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: "From Gallery".into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        sdk::info!("refreshed at {}", host::now_ms());
        Ok(vec![
            tile("works", "It works", "This tile comes from src/lib.rs"),
            tile("next", "Make it yours", "Change refresh, then run lgp-tool install"),
        ])
    }
}

/// A tile to read: it carries no action, so pressing it opens nothing.
fn tile(id: &str, title: &str, subtitle: &str) -> Item {
    Item { id: id.into(), kind: ItemKind::Program, title: title.into(), subtitle: Some(subtitle.into()), row: Some(ROW.into()), ..Default::default() }
}

sdk::export_plugin!(Mine);
```

1. **`manifest`** says what the plugin is: its name, how often to refresh it, which rows it
   has and which servers it may reach. Lounge reads it once, when the plugin is installed.
   `Kind::Content` means it puts tiles in rows. `RowStyle::Compact` makes a row of small tiles
   to read; you will change it to a row of pictures later.
2. **`refresh`** answers the question. It returns the items, or an error as a sentence for the
   person to read. `sdk::info!` writes a line to the log, and `host` is the TV as the plugin
   sees it: `host::now_ms()` asks it the time.
3. **`export_plugin!`** on the last line hands your plugin to Lounge. Leave it as it is.

An item says which row it belongs in with `row`, and a row has an `id` that the manifest
declares. That is why both use the same `ROW`. Under `export_plugin!` your file also has one
test, which step 8 comes back to.

## 4. Put it on your TV

On the TV, open Lounge's Settings, then **Phone companion**, and turn it on if it is off. That
screen shows an address and six digits. Then, on your computer:

```sh
lgp-tool install --on
```

The first time, it makes you a signing key, builds the plugin, and asks for those two things:

```
Made your signing key at /home/you/.config/lounge/publisher.key. Back it up: a TV takes updates of your plugins only from this key.
    Finished `release` profile [optimized] target(s) in 0.01s
gallery.lgp: local.gallery v0.1.0 (240350 bytes of wasm), publisher 649af31e…
The TV's address, shown in Lounge's Settings under Phone companion: 192.168.0.20:8787
The six digits under Phone companion in Lounge's Settings on the TV: 123 456
Paired with Living room TV.
Gallery 0.1.0 is on Living room TV.
It is on and refreshed, with 2 items.
  info: refreshed at 1796469065811
  info: refreshed: 2 items in 52 ms
```

`gallery.lgp` is the plugin as one signed file, which `install` writes each time and then sends.
That line gives its size and, after `publisher`, the public half of your key, a long number cut
short here.
`--on` turns the plugin on once it is there. In a script, the address and the digits can be
given as `--tv` and `--code`.

Look at the TV. Scroll down the home screen: a row called "From Gallery" is at the bottom, with
your two tiles in it. From now on `lgp-tool install` asks nothing. It builds, sends, waits for
the plugin's refresh on the TV and prints the lines the plugin logged there. Step 9 explains
what the signing key is for.

### Change something and see it

In `refresh`, give the tiles your own words, and let the second one say something it works out:

<!-- from: tutorial/tiles.rs -->
```rust
    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        sdk::info!("refreshed at {}", host::now_ms());
        let minutes = ctx.now_ms / 60_000 % 60;
        Ok(vec![
            tile("hello", "Hello from the sofa", "My first plugin"),
            tile("clock", "Last refreshed", &format!("{minutes} minutes past the hour")),
        ])
    }
```

`ctx` is what Lounge tells the plugin at each refresh, the time among other things. It is the
same time `host::now_ms()` gives, so inside `refresh` use whichever is to hand. Send it:

```sh
lgp-tool install
```

The row on the TV changes within a second or two. That is the whole loop of writing a plugin:
edit, `lgp-tool run` to look, `lgp-tool install` to see it on the TV.

> Each tile has an `id`, here `"hello"` and `"clock"`. Keep an item's id the same from one
> refresh to the next. Lounge uses it to remember that someone hid or pinned that tile.

## 5. Fetch something real

Two tiles of text are a start. Now the plugin will ask a museum for paintings. The Cleveland
Museum of Art has an open collection that answers without a key or an account, so it suits a
first try.

Three changes. First, the top of the file. Add a second `use` line under the first, change
`ROW`, and add `MUSEUM` under it, so that the top reads:

<!-- from: tutorial/fetch.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use sdk::serde_json::{self, Value};

pub struct Mine;

const ROW: &str = "paintings";
const MUSEUM: &str = "https://openaccess-api.clevelandart.org/api/artworks/";
```

The new line brings in a JSON reader. It comes with the SDK, so `Cargo.toml` stays as it is.

Second, in the manifest, say which servers the plugin may reach, and make the row one of
pictures. Replace the comment above `fetch_hosts` and the three lines from `fetch_hosts` to
`rows` with these:

<!-- from: tutorial/fetch.rs -->
```rust
            // Every host refresh fetches from goes here: the museum's API, and where its pictures are.
            fetch_hosts: vec!["openaccess-api.clevelandart.org".into(), "openaccess-cdn.clevelandart.org".into()],
            refresh_minutes: 360,
            rows: vec![RowSpec { id: ROW.into(), title: "Paintings from the Cleveland Museum of Art".into(), style: RowStyle::Landscape }],
```

A plugin can only reach the hosts it lists, and Lounge shows that list to whoever installs it.
The pictures come from a second server, so that one is listed too. A museum's collection changes
slowly, so every six hours is often enough.

Third, the rest of the file down to `export_plugin!`. Replace `refresh`, the `}` under it that
closes the `impl` block, and the `tile` function, with this:

<!-- from: tutorial/fetch.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        paintings("boats")
    }
}

/// Up to eight paintings of `subject`, each a tile with its picture.
fn paintings(subject: &str) -> Result<Vec<Item>, String> {
    let url = format!("{MUSEUM}?q={subject}&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images");
    let body = host::get_text(&url)?;
    let answer: Value = serde_json::from_str(&body).map_err(|_| sdk::unreadable("The museum", &url))?;
    let Some(works) = answer["data"].as_array() else {
        return Err(sdk::unreadable("The museum", &url));
    };
    Ok(works.iter().filter_map(painting).collect())
}

/// One work as a tile, or nothing when the museum sent no id or picture for it.
fn painting(work: &Value) -> Option<Item> {
    Some(Item {
        id: format!("work:{}", work["id"].as_u64()?),
        kind: ItemKind::Program,
        title: work["title"].as_str().unwrap_or("Untitled").into(),
        subtitle: work["creators"][0]["description"].as_str().map(Into::into),
        thumbnail: Some(work["images"]["web"]["url"].as_str()?.into()),
        row: Some(ROW.into()),
        ..Default::default()
    })
}
```

The address asks the museum for paintings (`type=Painting`) that have a picture
(`has_image=1`) and are free for anyone to use (`cc0=1`), eight at most, and only the fields
the plugin reads. What is new here:

- **`host::get_text(&url)`** fetches a page and gives back its text. Everything a plugin can ask
  of the TV is under `host`.
- **The `?`** after it passes a failure straight back to Lounge, already worded as a sentence
  the person can read on the TV. In `painting` the `?` means something else: a work with no id
  or no picture is left out, and the rest go on.
- **`thumbnail`** is only an address. Lounge downloads the picture, sizes it for the screen and
  takes its colours for the glow around the tile.
- **`sdk::unreadable`** words an error for an answer the plugin could not make sense of. The SDK
  has a handful of these, so plugins fail in the same plain words.

Run it:

```sh
lgp-tool run
```

```
8 items in 569 ms, 4.1 million of 20.00 billion fuel
  row "Paintings from the Cleveland Museum of Art" (paintings, landscape): 8 items
  [Program] A Builder of Boats — John George Brown (American, born England, 1831–1913)
  [Program] Boats at Anchor on West Lake at the City Gate
  [Program] Boats at Berck-sur-Mer — Édouard Manet (French, 1832–1883)
  [Program] Boating in Moonlight
  ...
artwork: 8 pictures not downloaded; --artwork fetches them as the TV would
```

The test your plugin started with still expects the two tiles, so `cargo test` fails from here
until step 8 replaces it.

Now send it. This time the plugin asks to reach two servers it did not reach before, and a TV
turns such an update off until someone agrees to the new list. `--on` is you agreeing:

```sh
lgp-tool install --on
```

```
Gallery 0.1.0 is on Living room TV.
This version also asks to reach openaccess-api.clevelandart.org, openaccess-cdn.clevelandart.org, so the TV turned it off.
Turned on, which allows that.
It is on and refreshed, with 8 items.
  warn: turned off by the update, which also asks to reach openaccess-api.clevelandart.org, openaccess-cdn.clevelandart.org; turn it on to allow that
  info: refreshed: 8 items in 637 ms
```

The TV turned it off and the tool turned it on again, which is what should happen. The
paintings are on your TV. You need `--on` again only when `fetch_hosts` grows; a plain
`lgp-tool install` would have said so and told you what to run.

## 6. Add a setting

Boats are fine, but the person on the sofa should choose. A **setting** is a field Lounge shows
on the plugin's page, on the TV and on the phone. Declare it in the manifest and read it in
`refresh`.

Add `SettingSpec` to the list of names on the first line:

<!-- from: tutorial/setting.rs -->
```rust
use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingSpec};
```

In the manifest, between the `rows` line and `..Default::default()`:

<!-- from: tutorial/setting.rs -->
```rust
            settings: vec![SettingSpec {
                key: "subject".into(),
                label: "What to look for".into(),
                help: Some("A word or two, such as boats, flowers or winter.".into()),
                default: Some("boats".into()),
                ..Default::default()
            }],
```

Then replace `refresh` with one that reads the setting, and says so in a sentence when the
museum has nothing:

<!-- from: tutorial/setting.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let subject = host::setting("subject").unwrap_or_default();
        let items = paintings(&subject)?;
        if items.is_empty() {
            return Err(format!("The museum has no paintings to show for \"{subject}\". Try another word in the plugin's settings."));
        }
        Ok(items)
    }
```

People type spaces and accents, which cannot go into an address as they are. Give the address a
function of its own that passes the word through a small helper. Change the first line of
`paintings` to this:

<!-- from: tutorial/setting.rs -->
```rust
    let url = address(subject);
```

And add the two functions anywhere outside the `impl` block, for instance under `paintings`:

<!-- from: tutorial/setting.rs -->
```rust
/// The address that asks the museum for up to eight paintings of `subject`.
fn address(subject: &str) -> String {
    format!("{MUSEUM}?q={}&type=Painting&has_image=1&cc0=1&limit=8&fields=id,title,creators,images", encode(subject))
}

/// `text` as it may stand in an address: everything but letters and digits becomes %XX.
fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
```

Try a setting without touching the TV:

```sh
lgp-tool run --set subject=river
```

```
8 items in 519 ms, 6.1 million of 20.00 billion fuel
  row "Paintings from the Cleveland Museum of Art" (paintings, landscape): 8 items
  [Program] Blessing of a Yacht on the Belon River — Maurice Denis (French, 1870–1943)
  [Program] Reminiscences of Qinhuai River — Shitao (Chinese, 1642–1707)
  ...
```

Send the plugin, then change the setting on the TV from your computer:

```sh
lgp-tool install
lgp-tool set subject=river
```

```
Saved subject for Gallery on Living room TV.
It is on and refreshed, with 8 items.
  info: refreshed: 8 items in 3370 ms
```

The same field is on the TV, under Settings, Plugins, Gallery, and on the phone's Plugins page.
Changing a setting refreshes the plugin straight away, wherever it is changed.

> **An error is a sentence.** Whatever `refresh` returns as an error is shown on the TV exactly
> as written. Say what went wrong and what to do about it, as the line above does. Try it with
> `lgp-tool run --set subject=qqqzzz`.

## 7. Remember things between refreshes

Lounge starts your plugin afresh for every refresh, so a variable does not last from one to the
next. What should last goes in the plugin's own small **store**: `host::kv_set` puts a value
under a name and `host::kv_get_string` reads it back, a minute or a month later.

The museum's answer for "boats" will be the same in six hours. So keep what was found, beside
the address that was asked, and only ask again when that address changes. Replace `refresh` and the `}` under it with this, which
also adds two functions below the plugin:

<!-- from: tutorial/gallery.rs -->
```rust
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let subject = host::setting("subject").unwrap_or_default();
        let asked = address(&subject);
        if let Some(items) = kept(&asked) {
            sdk::info!("{} paintings kept from the last time", items.len());
            return Ok(items);
        }
        let items = paintings(&subject)?;
        if items.is_empty() {
            return Err(format!("The museum has no paintings to show for \"{subject}\". Try another word in the plugin's settings."));
        }
        keep(&asked, &items);
        Ok(items)
    }
}

/// What the last refresh found, if it asked the museum the same thing.
fn kept(asked: &str) -> Option<Vec<Item>> {
    let found: Value = serde_json::from_str(&host::kv_get_string("found")?).ok()?;
    if found["asked"] != asked {
        return None;
    }
    serde_json::from_value(found["items"].clone()).ok()
}

/// Remembers what the museum answered to `asked`, for the refreshes that follow.
fn keep(asked: &str, items: &[Item]) {
    let found = serde_json::json!({ "asked": asked, "items": items });
    host::kv_set("found", found.to_string().as_bytes());
}
```

`lgp-tool run` forgets the store when it ends, as if the plugin were newly installed each time.
Give it a file to keep the store in and run it twice:

```sh
lgp-tool run --state state.json
lgp-tool run --state state.json
```

After a sign-in the file holds its tokens. It is written so that only you can read it, and a
plugin made with `lgp-tool new` keeps any file ending in `state.json` out of git.

The second run prints `log: info: 8 paintings kept from the last time` and finishes in a few
milliseconds, because it asked the museum nothing.

Keeping the address, and not only the word, matters later. Anything you add that changes what
is asked, a new setting or one more field, changes the address, so the plugin asks afresh by
itself. The TV keeps the store when you install again, so one case is left: change only how
`painting` builds a tile, and the tiles you see are still the kept ones. Change the word, or
run `lgp-tool remove` and install again, to start afresh.

A real plugin would also ask again after a day or a week, by keeping the time beside the
subject. The store is the place for anything like that: a sign-in token, the last good answer
to show while a server is away, what the person chose in a sheet.

## 8. Test it

`lgp-tool run` shows you what happens today. A test makes sure it still happens after your next
change, and it can try things that are hard to arrange for real, such as a server that sends
nothing.

Your plugin started with one test at the bottom of `src/lib.rs`, in a block that opens with
`#[cfg(test)]`. Replace that whole block with this:

<!-- from: tutorial/gallery.rs -->
```rust
#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    const FOUND: &str = r#"{"data": [{"id": 7, "title": "Boats at Berck-sur-Mer", "creators": [{"description": "Édouard Manet (French, 1832–1883)"}], "images": {"web": {"url": "https://openaccess-cdn.clevelandart.org/7_web.jpg"}}}]}"#;

    #[test]
    fn a_subject_becomes_a_row_of_paintings_and_is_asked_for_once() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.set("subject", "boats").answer(&address("boats"), FOUND);

        let items = Mine::refresh(&tv.context()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Boats at Berck-sur-Mer");

        // The second refresh finds what the first kept and asks the museum nothing.
        let again = Mine::refresh(&tv.context()).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(tv.requests().len(), 1);
        assert_eq!(tv.logs(), ["info: 1 paintings kept from the last time"]);
    }

    #[test]
    fn another_subject_is_looked_up_afresh() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.keep("found", serde_json::json!({ "asked": address("boats"), "items": [] }).to_string());
        tv.set("subject", "winter").answer(&address("winter"), r#"{"data": []}"#);
        assert!(Mine::refresh(&tv.context()).unwrap_err().contains("winter"));
        assert_eq!(tv.requests().len(), 1);
    }
}
```

`sdk::testing::Host` stands in for the TV. You tell it what the settings are and what each
address answers, call `refresh` as Lounge would, and then ask it what the plugin did: which
requests it made, what it logged, what it kept. Nothing leaves your computer. `tv.context()` is
what Lounge would hand `refresh`. The second test starts with a store that already holds
something, as a TV that has run the plugin before would.

```sh
cargo test
```

```
running 2 tests
test tests::another_subject_is_looked_up_afresh ... ok
test tests::a_subject_becomes_a_row_of_paintings_and_is_asked_for_once ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

## 9. Share it

Before anyone else gets your plugin, make it yours. `local.gallery` was fine for trying things,
but the `id` names a plugin on a TV for good, so two plugins must never share one. First take
the trial copy off your TV, while the tool still knows it by its old id:

```sh
lgp-tool remove
```

It asks first, and takes the plugin's settings and its store with it, so the word goes back to
"boats". Then, in the manifest, change `id` to one that is yours, such as `com.yourname.gallery`, put
your name in `publisher_name`, and check that `description` says in one sentence what the plugin
shows. People see all three when they install it. Send it to your own TV once more to see that
it still works:

```sh
lgp-tool install --on
```

`gallery.lgp`, beside `Cargo.toml`, is your plugin. `lgp-tool build` writes that file without
sending it anywhere:

```sh
lgp-tool build
```

```
gallery.lgp: com.yourname.gallery v0.1.0 (352608 bytes of wasm), publisher 649af31e…
```

Give the file to anyone with Lounge. On their TV they open Lounge's Settings, then Phone
companion, and scan the code it shows with their phone. That opens Lounge's page in the phone's
browser, and its Plugins page takes the file, or a link to it. A plugin that arrives this way
starts off, so they see what it may reach before they turn it on.

Two more things to know:

- **Keep your key.** Your first install made a signing key at `~/.config/lounge/publisher.key`.
  A TV remembers the key a plugin first came with and takes updates only from the same one.
  Back it up, and never share it.
- **An update is the same file again.** Raise `version` in `Cargo.toml`, build, and send the new
  `.lgp`. Installing it over the old one keeps the person's settings and what the plugin kept.

## When something goes wrong

| You see | What it means |
|---|---|
| `The plugin didn't build. If cargo says the wasm32-unknown-unknown target is missing, run: rustup target add wasm32-unknown-unknown` | Read cargo's own error just above it. If it names the target, run the command it gives. |
| `This plugin may not reach …, which isn't on its allow list.` | The plugin fetched from a host that is not in `fetch_hosts`. Add the host's name there, without `https://` or a path. Pictures count too. |
| `This version also asks to reach …, so the TV turned it off.` | You added a host to `fetch_hosts`. Run `lgp-tool install --on` to agree to the new list. |
| `This copy of … is signed by a different publisher than the installed one` | The TV has a plugin of the same id that came from another signing key, perhaps from another computer of yours. `lgp-tool remove` takes it off, with its settings, and then `lgp-tool install --on` puts yours there. |
| `The TV at … didn't answer` | The TV is asleep or off, Phone companion is off, or the address is wrong. The address is on the TV under Settings, Phone companion. |
| `That code has been used or has expired. Choose New code on the TV and try again.` | The six digits change after they are used and after a while. Read them again from the TV. |
| The row is not on the TV | Run `lgp-tool log`. A row with no items in it is not drawn, and the log says what the last refresh did. |
| A tile has no picture | `lgp-tool run` ends with a line for each picture the TV would not show, such as one from a host that is not in `fetch_hosts`. `lgp-tool run --artwork` also downloads every picture as the TV would, to find the rest. |

`lgp-tool log` prints what your plugin logged on the TV, and `lgp-tool remove` takes it off
again, with its settings and its store.

## Where next

- **[Plugin recipes](PLUGIN_RECIPES.md)**: tiles that open an app or play a stream, Continue
  watching, passwords, signing in, search, a side panel of controls, wallpapers for the
  screensaver, and more, each as a short piece of code you can copy.
- **[The plugin guide](../PLUGINS.md)**: every field, every limit and every rule, when you need
  to look something up.
- **The plugins that come with Lounge**, in [`plugins/`](../plugins): each is a complete plugin
  for a real service. The guide has a list of which one shows what.
- **This tutorial's code**, step by step, is in
  [`plugins/examples/src/tutorial`](../plugins/examples/src/tutorial), built and tested with
  Lounge itself. If your file and the tutorial disagree, compare with those.

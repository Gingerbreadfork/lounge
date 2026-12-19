//! Immich photos: the pictures in an album shared from Immich become the screensaver. A shared
//! link needs no account on the TV, which fetches each picture with the link's key in its
//! address. Immich asks for a link's password only when the link itself is read, so the
//! password is in no picture's address.
use lounge_plugin_sdk::{self as sdk, host, mark, t, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, SettingKind, SettingOption, SettingSpec};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Most months the newest pictures are read from in one refresh, which with the link and the
/// list of months stays inside its 64 fetches.
const MAX_MONTHS: usize = 60;
/// Most months a mix reads in one refresh when that is enough to give each picture its chance;
/// a draw reads up to `MAX_MONTHS` only when it is not.
const MIX_MONTHS: usize = 30;
/// No month is started once this much of a call's 60 s of fetching has gone, so the one
/// running can still have its 20 s.
const SPEND_MS: i64 = 40_000;
/// The store key of today's mix, written only by the refresh.
const MIX_KEY: &str = "mix";
/// A photo narrower than this, width over height, would lose too much filling the screen, so it
/// is hung whole instead.
const FRAME_BELOW: f64 = 1.25;

pub struct Immich;

impl sdk::Plugin for Immich {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.immich".into(),
            name: t!("Immich photos"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("An album shared from Immich becomes the screensaver."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Wallpaper],
            fetch_hosts: vec!["$link".into()],
            refresh_minutes: 6 * 60,
            refresh_seconds: 0,
            rows: vec![],
            settings: vec![
                SettingSpec {
                    key: "link".into(),
                    label: t!("Shared album link"),
                    kind: SettingKind::Url,
                    required: true,
                    // Translators: Share and Create link are names in Immich's own menus.
                    help: Some(t!("In Immich open the album, Share, Create link, and paste the whole address, like https://photos.example.com/share/AbC123… or its custom /s/ address.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "password".into(), label: t!("Link password"), kind: SettingKind::Password, required: false, help: Some(t!("Only if the shared link has one.")), default: None, ..Default::default() },
                SettingSpec {
                    key: "pick".into(),
                    label: t!("Which pictures"),
                    kind: SettingKind::Choice,
                    help: Some(t!("A new mix is drawn from the album each day.")),
                    // Translators: each option is at most 32 characters.
                    options: vec![SettingOption::new("newest", t!("The newest")), SettingOption::new("mix", t!("A mix from the whole album"))],
                    default: Some("newest".into()),
                    ..Default::default()
                },
                SettingSpec {
                    key: "max".into(),
                    label: t!("Pictures to show"),
                    kind: SettingKind::Number,
                    required: false,
                    help: Some(t!("Pictures come at Immich's preview size; for a 4K panel set that to 2160 in Immich's image settings.")),
                    default: Some("60".into()),
                    min: Some(1.0),
                    max: Some(300.0),
                    ..Default::default()
                },
            ],
            homepage: Some("https://immich.app".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let link = host::required_setting("link", &t!("shared album link"))?;
        let (base, name) = parse_link(&link)?;
        let started = host::now_ms();
        let password = host::secret("password").filter(|p| !p.is_empty());
        // A Lounge that does not know the bounds hands over whatever was typed.
        let max = host::setting("max").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(60).clamp(1, 300);
        let mix = host::setting("pick").as_deref() == Some("mix");
        let shared = shared_link(&base, &name, password.as_deref())?;
        let album = shared.album.as_ref().and_then(|a| a.album_name.clone()).unwrap_or_else(|| t!("Photos"));
        // Older servers list an album's pictures with the link; newer ones serve them a month at a time.
        let (pictures, album_id) = match shared.album {
            Some(a) => ([shared.assets.0, a.assets.0].concat(), Some(a.id).filter(|id| !id.is_empty())),
            None => (shared.assets.0, None),
        };
        let by_month = album_id.filter(|_| pictures.is_empty());
        let pictures = match (by_month, mix) {
            (Some(id), false) => newest(timeline(&mut Months::new(&base, &id, &name, started), max)?, max),
            (None, false) => newest(pictures, max),
            (Some(id), true) => mix_by_month(&mut Months::new(&base, &id, &name, started), &Today::of(ctx, &base, &name, max))?,
            (None, true) => mix_whole(pictures, &Today::of(ctx, &base, &name, max)),
        };
        let count = pictures.len();
        sdk::info!("{count} pictures from \"{album}\"");
        Ok(pictures
            .into_iter()
            .enumerate()
            .map(|(i, p)| Item {
                id: format!("asset:{}", p.id),
                kind: ItemKind::Wallpaper,
                title: album.clone(),
                subtitle: p.taken_ms.map(|t| month_year(t + p.local_offset_ms)),
                added_ms: p.taken_ms,
                thumbnail: Some(format!("{base}/api/assets/{}/thumbnail?size=preview&{name}", p.id)),
                framed: p.framed,
                weight: (count - i) as i32,
                ..Default::default()
            })
            .collect())
    }
}

fn too_big() -> String {
    // Translators: Show metadata is the name of a switch on a shared link in Immich.
    t!("The album is too big to read: Immich answered with more than the 8 MB a plugin may read at once. Turn off Show metadata on the shared link, or share a smaller album.")
}

/// GET from Immich, turning its refusals into advice.
fn get(base: &str, url: &str) -> Result<String, String> {
    let (status, body) = send(base, &HttpRequest::get(url).header("Accept", "application/json"))?;
    answer(base, status, body)
}

/// The shared link and its album. From 2.6 a link with a password is signed in to first; older
/// servers have no sign-in and take the password with the request instead.
fn shared_link(base: &str, name: &str, password: Option<&str>) -> Result<SharedLink, String> {
    let body = match password {
        Some(p) => {
            let mut login = HttpRequest::get(format!("{base}/api/shared-links/login?{}", query(name, None)))
                .header("Content-Type", "application/json")
                .header("Accept", "application/json");
            login.method = "POST".into();
            login.body = Some(serde_json::json!({ "password": p }).to_string());
            match send(base, &login)? {
                (404, _) => get(base, &format!("{base}/api/shared-links/me?{}", query(name, Some(p))))?,
                (status, body) => answer(base, status, body)?,
            }
        }
        None => get(base, &format!("{base}/api/shared-links/me?{}", query(name, None)))?,
    };
    serde_json::from_str(&body).map_err(|e| unreadable(base, "shared link", e))
}

/// Sends `req` to the Immich at `base` and reads the whole answer, whatever its status.
fn send(base: &str, req: &HttpRequest) -> Result<(u16, String), String> {
    match sdk::fetch_from("Immich", base, req) {
        Err(e) if e == host::TOO_LARGE => Err(too_big()),
        Err(e) => Err(e),
        Ok(r) => Ok((r.status, r.body)),
    }
}

fn answer(base: &str, status: u16, body: String) -> Result<String, String> {
    match status {
        401 => Err(refusal(&body)),
        404 => Err(t!("Immich does not know this link any more. Create a new shared link for the album.")),
        s if !(200..300).contains(&s) => Err(sdk::answered_error("Immich", base, s)),
        _ => Ok(body),
    }
}

/// The error for an answer about `what` that cannot be read; the cause goes to the log.
fn unreadable(base: &str, what: &str, e: impl std::fmt::Display) -> String {
    sdk::warn!("unexpected {what} from Immich: {e}");
    sdk::unreadable("Immich", base)
}

/// Advice for a 401, whose message says whether the key or the password was wrong.
fn refusal(body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| v["message"].as_str().map(str::to_lowercase)).unwrap_or_default();
    if message.contains("invalid password") {
        t!("Immich turned down the link's password. Check it in the plugin's settings.")
    } else if message.contains("password") {
        t!("This link has a password. Enter it in the plugin's settings.")
    } else if message.contains("share key") {
        t!("Immich does not know this link any more. Create a new shared link for the album.")
    } else {
        t!("Immich refused the link. If it has a password, enter it in the plugin's settings.")
    }
}

/// The newest `max` pictures of an album, read a month at a time from Immich's timeline,
/// newest month first, until the refresh may fetch no more.
fn timeline(months: &mut Months, max: usize) -> Result<Vec<Picture>, String> {
    let mut list = months.list()?;
    list.sort_by(|a, b| b.time_bucket.cmp(&a.time_bucket));
    let mut out = Vec::new();
    for month in list.iter().take(MAX_MONTHS) {
        if out.len() >= max {
            break;
        }
        match months.read(&month.time_bucket)? {
            Some(pictures) => out.extend(pictures),
            None => break,
        }
    }
    months.not_empty(out)
}

/// An album's months in Immich's timeline, each read at most once a refresh. The link's key or
/// slug is enough here, as Immich asks for a password only when the link itself is read.
struct Months<'a> {
    base: &'a str,
    album_id: &'a str,
    name: &'a str,
    read: HashMap<String, Vec<Picture>>,
    /// Whether reading stopped early, for want of time or fetches or on a failure.
    spent: bool,
    /// When the call began, by `clock`.
    started: i64,
    clock: fn() -> i64,
}

impl<'a> Months<'a> {
    fn new(base: &'a str, album_id: &'a str, name: &'a str, started: i64) -> Months<'a> {
        Months { base, album_id, name, read: HashMap::new(), spent: false, started, clock: host::now_ms }
    }

    /// Every month of the album with how many assets it holds.
    fn list(&self) -> Result<Vec<Month>, String> {
        let (base, album_id, name) = (self.base, self.album_id, self.name);
        serde_json::from_str(&get(base, &format!("{base}/api/timeline/buckets?albumId={album_id}&order=desc&size=MONTH&{name}"))?).map_err(|e| unreadable(base, "album timeline", e))
    }

    /// The pictures of the month the list names `bucket`, or nothing once reading has stopped.
    /// Once a month has been read, reading stops when most of the call's time is gone or a month
    /// cannot be fetched in time; any other failure, and any before that, is the refresh's.
    fn read(&mut self, bucket: &str) -> Result<Option<Vec<Picture>>, String> {
        if let Some(pictures) = self.read.get(bucket) {
            return Ok(Some(pictures.clone()));
        }
        if !self.spent && !self.read.is_empty() && (self.clock)() - self.started > SPEND_MS {
            sdk::warn!("stopped after {} months, as most of the time for fetching is gone", self.read.len());
            self.spent = true;
        }
        if self.spent {
            return Ok(None);
        }
        let (base, album_id, name) = (self.base, self.album_id, self.name);
        let at = if bucket.contains('T') { bucket.to_string() } else { format!("{bucket}T00:00:00.000Z") };
        let request = HttpRequest::get(format!("{base}/api/timeline/bucket?albumId={album_id}&timeBucket={}&order=desc&size=MONTH&{name}", url_encode(&at))).header("Accept", "application/json");
        let (status, body) = match send(base, &request) {
            // Out of fetches, out of time or no answer: the next refresh may well do better.
            Err(e) if !self.read.is_empty() && e != too_big() => {
                sdk::warn!("stopped after {} months, keeping what was read: {e}", self.read.len());
                self.spent = true;
                return Ok(None);
            }
            answered => answered?,
        };
        let pictures = month_pictures(&answer(base, status, body)?).map_err(|e| unreadable(base, "album month", e))?;
        self.read.insert(bucket.to_string(), pictures.clone());
        Ok(Some(pictures))
    }

    /// `pictures`, or when reading stopped before it found any, a failure, so the TV keeps the
    /// wall it has.
    fn not_empty<T>(&self, pictures: Vec<T>) -> Result<Vec<T>, String> {
        if pictures.is_empty() && self.spent {
            return Err(host::BUDGET_SPENT.to_string());
        }
        Ok(pictures)
    }
}

/// What a mix is drawn for: the day, the link and the number. A mix kept for all three is
/// shown again; any other is drawn anew.
struct Today {
    day: i64,
    link: String,
    max: usize,
}

impl Today {
    fn of(ctx: &RefreshContext, base: &str, name: &str, max: usize) -> Today {
        Today { day: (ctx.now_ms + i64::from(ctx.utc_offset_minutes) * 60_000).div_euclid(86_400_000), link: format!("{base}?{name}"), max }
    }

    /// Today's mix as an earlier refresh kept it, when it was drawn the same way.
    fn kept(&self, by_month: bool) -> Option<Mix> {
        let mix: Mix = serde_json::from_str(&host::kv_get_string(MIX_KEY)?).ok()?;
        (mix.day == self.day && mix.link == self.link && mix.max == self.max && mix.months.is_some() == by_month).then_some(mix)
    }

    /// Chance from the TV, or on a Lounge with none to give, chance that is the same all day.
    fn chance(&self) -> Chance {
        let seed = match host::random() {
            Some(bytes) => u64::from_le_bytes(bytes[..8].try_into().unwrap_or_default()),
            None => self.link.bytes().fold(0xcbf2_9ce4_8422_2325 ^ self.day as u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)),
        };
        Chance(seed)
    }

    fn keep(&self, months: Option<Vec<(String, u64)>>, short: bool, used: Vec<String>, pictures: &[Drawn]) {
        let mix = Mix { day: self.day, link: self.link.clone(), max: self.max, months, short, used, pictures: pictures.to_vec() };
        let json = serde_json::to_vec(&mix).unwrap_or_default();
        if json.len() > 256 * 1024 {
            sdk::warn!("today's mix is too large to keep, so the next refresh draws another");
            host::kv_delete(MIX_KEY);
        } else {
            host::kv_set(MIX_KEY, &json);
        }
    }
}

/// A mix as the store keeps it, in the order it was drawn.
#[derive(Serialize, Deserialize)]
struct Mix {
    day: i64,
    link: String,
    max: usize,
    /// Each month of the album with its count when last read, or nothing for an album read whole.
    months: Option<Vec<(String, u64)>>,
    /// Whether the mix has places that months not yet read may fill.
    #[serde(default)]
    short: bool,
    /// Months a draw that fell short read today, which have nothing more to give while their
    /// count stays the same.
    #[serde(default)]
    used: Vec<String>,
    pictures: Vec<Drawn>,
}

/// A picture of a mix and the month of the timeline it came from.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Drawn {
    #[serde(rename = "m", default, skip_serializing_if = "String::is_empty")]
    month: String,
    #[serde(flatten)]
    picture: Picture,
}

/// Small random numbers from one seed.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A whole number from 0 up to but not including `n`.
    fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }

    /// A number from 0 up to but not including 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }

    /// `n` of `items` at random, in a random order; `items` keeps the rest.
    fn take<T>(&mut self, items: &mut Vec<T>, n: usize) -> Vec<T> {
        let n = n.min(items.len());
        for i in 0..n {
            let j = i + self.below(items.len() - i);
            items.swap(i, j);
        }
        items.drain(..n).collect()
    }
}

/// A mix from an album whose pictures all came with the link: today's kept mix with pictures
/// that left the album replaced in their places, or a new draw.
fn mix_whole(mut pictures: Vec<Picture>, today: &Today) -> Vec<Picture> {
    let mut seen = HashSet::new();
    pictures.retain(|p| seen.insert(p.id.clone()));
    let kept = today.kept(false).map(|m| m.pictures).unwrap_or_default();
    let now: HashMap<&str, &Picture> = pictures.iter().map(|p| (p.id.as_str(), p)).collect();
    let places: Vec<Option<Drawn>> = kept.iter().map(|d| now.get(d.picture.id.as_str()).map(|&p| Drawn { month: String::new(), picture: p.clone() })).collect();
    let taken: HashSet<String> = places.iter().flatten().map(|d| d.picture.id.clone()).collect();
    let mut rest: Vec<Picture> = pictures.into_iter().filter(|p| !taken.contains(&p.id)).collect();
    let need = today.max.saturating_sub(taken.len());
    let drawn = today.chance().take(&mut rest, need).into_iter().map(|picture| Drawn { month: String::new(), picture }).collect();
    let mix = fill(places, drawn, today.max);
    today.keep(None, false, Vec::new(), &mix);
    mix.into_iter().map(|d| d.picture).collect()
}

/// A mix from an album read through the timeline. Today's kept mix is checked against the
/// counts of its months, and only a month whose count changed is read again; pictures that left
/// are replaced in their places. Otherwise a new mix is drawn.
fn mix_by_month(months: &mut Months, today: &Today) -> Result<Vec<Picture>, String> {
    let list: Vec<(String, u64)> = months.list()?.into_iter().map(|m| (m.time_bucket, m.count)).collect();
    let now: HashMap<&str, u64> = list.iter().map(|(b, c)| (b.as_str(), *c)).collect();
    let mut places: Vec<Option<Drawn>> = Vec::new();
    let mut refill = true;
    let mut used: HashSet<String> = HashSet::new();
    if let Some(mix) = today.kept(true) {
        let before: HashMap<&str, u64> = mix.months.iter().flatten().map(|(b, c)| (b.as_str(), *c)).collect();
        // A month whose count is the same is not read again, so a picture that left it as another
        // came stays in the mix until tomorrow's draw.
        let changed: HashSet<&str> = mix.pictures.iter().map(|d| d.month.as_str()).filter(|m| now.get(m) != before.get(m)).collect();
        // With much of the album moved, a new draw costs no more than mending this one.
        if changed.len() <= MIX_MONTHS / 2 {
            let mut still: HashMap<&str, HashSet<String>> = HashMap::new();
            for &month in changed.iter().filter(|m| now.contains_key(*m)) {
                if let Some(pictures) = months.read(month)? {
                    still.insert(month, pictures.into_iter().map(|p| p.id).collect());
                }
            }
            places = mix
                .pictures
                .iter()
                .map(|d| {
                    let month = d.month.as_str();
                    let left = changed.contains(month) && (!now.contains_key(month) || still.get(month).is_some_and(|ids| !ids.contains(&d.picture.id)));
                    (!left).then(|| d.clone())
                })
                .collect();
            refill = mix.short || mix.months.as_ref() != Some(&list);
            used = mix.used.iter().filter(|m| now.get(m.as_str()).is_some_and(|c| before.get(m.as_str()) == Some(c))).cloned().collect();
        }
    }
    let taken: HashSet<String> = places.iter().flatten().map(|d| d.picture.id.clone()).collect();
    let need = if refill { today.max.saturating_sub(taken.len()) } else { 0 };
    let budget = MAX_MONTHS.saturating_sub(months.read.len());
    let open: Vec<(String, u64)> = list.iter().filter(|(m, _)| !used.contains(m)).cloned().collect();
    let mut touched = Vec::new();
    let drawn = if need > 0 && budget > 0 {
        draw(&open, need, budget, &taken, &mut today.chance(), |month| {
            touched.push(month.to_string());
            months.read(month)
        })?
    } else {
        Vec::new()
    };
    let mix = fill(places, drawn, today.max);
    let mix = months.not_empty(mix)?;
    sdk::info!("a mix of {} pictures from {} of {} months", mix.len(), mix.iter().map(|d| &d.month).collect::<HashSet<_>>().len(), list.len());
    // A draw that falls short has taken all its months had. The mix is filled further at each
    // refresh while months are left that were not used up.
    if mix.len() < today.max {
        used.extend(touched);
    }
    let short = months.spent || (mix.len() < today.max && list.iter().any(|(m, count)| *count > 0 && !used.contains(m)));
    today.keep(Some(list), short, used.into_iter().collect(), &mix);
    Ok(mix.into_iter().map(|d| d.picture).collect())
}

/// `drawn` put in the empty places, in order, and after the last place.
fn fill(places: Vec<Option<Drawn>>, drawn: Vec<Drawn>, max: usize) -> Vec<Drawn> {
    let mut drawn = drawn.into_iter();
    let mut out: Vec<Drawn> = places.into_iter().filter_map(|place| place.or_else(|| drawn.next())).collect();
    out.extend(drawn);
    out.truncate(max);
    out
}

/// `n` pictures drawn fairly from `months`, each a month and its count of assets, reading at
/// most `budget` months through `read`; `taken` are left out. Each round lays the months not yet
/// read end to end and gives each picture wanted a point, and a month gives as many pictures as
/// points land in it. A round's shortfall is drawn the same way from the months still unread,
/// and what is missing at the end comes from pictures read but not drawn.
fn draw(
    months: &[(String, u64)],
    n: usize,
    budget: usize,
    taken: &HashSet<String>,
    chance: &mut Chance,
    mut read: impl FnMut(&str) -> Result<Option<Vec<Picture>>, String>,
) -> Result<Vec<Drawn>, String> {
    let mut unread: Vec<usize> = (0..months.len()).filter(|&i| months[i].1 > 0).collect();
    let (mut out, mut done, mut seen, mut spare) = (Vec::new(), HashSet::new(), HashSet::new(), Vec::new());
    // With every month read and still too few, as in an album of many videos, the months already
    // read are laid out again; reading them again costs no fetch.
    for _ in 0..32 {
        if unread.is_empty() {
            unread = (0..months.len()).filter(|&i| months[i].1 > 0).collect();
        }
        let free = unread.iter().filter(|i| done.contains(*i)).count();
        let plan = plan(months, &unread, n - out.len(), budget - done.len() + free, chance);
        if plan.is_empty() {
            break;
        }
        unread.retain(|i| !plan.iter().any(|(j, _)| j == i));
        for (i, wanted) in plan {
            let (month, count) = (&months[i].0, months[i].1);
            let Some(pictures) = read(month)? else { return Ok(finish(out, spare, n, chance)) };
            done.insert(i);
            // The count includes videos, so a month gives in proportion to its share of images;
            // months with videos are evened out only roughly.
            let share = wanted as f64 * pictures.len() as f64 / count.max(pictures.len() as u64) as f64;
            let give = share as usize + usize::from(chance.unit() < share.fract());
            let mut pool: Vec<Drawn> = pictures.into_iter().filter(|p| !taken.contains(&p.id) && !seen.contains(&p.id)).map(|picture| Drawn { month: month.clone(), picture }).collect();
            let got = chance.take(&mut pool, give);
            seen.extend(got.iter().map(|d| d.picture.id.clone()));
            out.extend(got);
            spare.extend(pool);
        }
        if out.len() >= n {
            break;
        }
    }
    Ok(finish(out, spare, n, chance))
}

/// A draw in a random order, cut to `n`, or when it fell short, made up from `spare`, the
/// pictures of the months it read that it did not draw.
fn finish(mut out: Vec<Drawn>, spare: Vec<Drawn>, n: usize, chance: &mut Chance) -> Vec<Drawn> {
    if out.len() < n {
        let mut seen: HashSet<String> = out.iter().map(|d| d.picture.id.clone()).collect();
        let mut spare: Vec<Drawn> = spare.into_iter().filter(|d| seen.insert(d.picture.id.clone())).collect();
        out.extend(chance.take(&mut spare, n - out.len()));
    }
    chance.shuffle(&mut out);
    out.truncate(n);
    out
}

/// Which of the `unread` months to read for `n` pictures and how many each should give. Points a
/// picture apart are laid over the months in a random order; when they would hit more months
/// than `MIX_MONTHS`, or than `budget` allows, each point stands for several pictures of its month.
fn plan(months: &[(String, u64)], unread: &[usize], n: usize, budget: usize, chance: &mut Chance) -> Vec<(usize, usize)> {
    let total: u64 = unread.iter().map(|&i| months[i].1).sum();
    let n = n.min(total as usize);
    if n == 0 {
        return Vec::new();
    }
    let mut order = unread.to_vec();
    chance.shuffle(&mut order);
    let start = chance.unit();
    // With `k` pictures a point, a month of `c` is `n * c / total / min(k, c)` points long, so
    // it gives `n * c / total` pictures in all, whatever `k` is.
    let lay = |k: u64| {
        let (mut end, mut point, mut out) = (0.0, start, Vec::new());
        for &i in &order {
            let count = months[i].1;
            let per = k.min(count);
            end += n as f64 * count as f64 / total as f64 / per as f64;
            let mut hits = 0;
            while point < end {
                hits += 1;
                point += 1.0;
            }
            if hits > 0 {
                out.push((i, (hits * per).min(count) as usize));
            }
        }
        out
    };
    // Past `n` pictures a point, larger points change nothing that matters.
    let largest = unread.iter().map(|&i| months[i].1).max().unwrap_or(1).min(n as u64);
    // The grouping is chosen by how many months it hits on average, not by one layout's luck.
    let expected = |k: u64| unread.iter().map(|&i| (n as f64 * months[i].1 as f64 / total as f64 / k.min(months[i].1) as f64).min(1.0)).sum::<f64>();
    for most in [MIX_MONTHS.min(budget), budget] {
        if let Some(k) = (1..=largest).find(|&k| expected(k) <= most as f64) {
            let plan = lay(k);
            if plan.len() <= budget {
                return plan;
            }
        }
    }
    // Cut to the fetches, the months that give the most are kept, at the grouping that gives most.
    let cut = |k| {
        let mut plan = lay(k);
        plan.sort_by_key(|&(_, wanted)| std::cmp::Reverse(wanted));
        plan.truncate(budget);
        plan
    };
    (1..=largest).map(cut).rev().max_by_key(|plan| plan.iter().map(|(_, wanted)| wanted).sum::<usize>()).unwrap_or_default()
}

/// The pictures in one month of the timeline: columns of values from newer servers, or a list
/// of assets from older ones.
pub fn month_pictures(json: &str) -> Result<Vec<Picture>, String> {
    if let Ok(c) = serde_json::from_str::<Columns>(json) {
        let offset = |i: usize| c.local_offset_hours.get(i).copied().flatten().map_or(0, |h| (h * 3_600_000.0) as i64);
        return Ok((0..c.id.len())
            .filter(|&i| c.is_image.get(i).copied().unwrap_or(false))
            .map(|i| Picture {
                id: c.id[i].clone(),
                taken_ms: c.file_created_at.get(i).and_then(|t| t.as_deref()).and_then(sdk::parse_iso8601),
                local_offset_ms: offset(i),
                framed: c.ratio.get(i).is_some_and(|&r| r > 0.0 && r < FRAME_BELOW),
            })
            .collect());
    }
    let assets: Images = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(assets.0)
}

/// The newest `max`, each picture once.
fn newest(mut pictures: Vec<Picture>, max: usize) -> Vec<Picture> {
    pictures.sort_by_key(|p| std::cmp::Reverse(p.taken_ms));
    let mut seen = HashSet::new();
    pictures.retain(|p| seen.insert(p.id.clone()));
    pictures.truncate(max);
    pictures
}

sdk::export_plugin!(Immich);

#[derive(Deserialize, Default)]
struct SharedLink {
    #[serde(default)]
    album: Option<Album>,
    #[serde(default)]
    assets: Images,
}

#[derive(Deserialize, Default)]
struct Album {
    #[serde(default)]
    id: String,
    #[serde(rename = "albumName")]
    album_name: Option<String>,
    #[serde(default)]
    assets: Images,
}

#[derive(Deserialize)]
struct Month {
    #[serde(rename = "timeBucket")]
    time_bucket: String,
    /// Assets in the month, videos included.
    #[serde(default)]
    count: u64,
}

/// One month of the timeline as newer servers send it: a column per field.
#[derive(Deserialize)]
struct Columns {
    id: Vec<String>,
    #[serde(rename = "isImage")]
    is_image: Vec<bool>,
    #[serde(rename = "fileCreatedAt", default)]
    file_created_at: Vec<Option<String>>,
    #[serde(rename = "localOffsetHours", default)]
    local_offset_hours: Vec<Option<f64>>,
    /// Width over height, as the picture is shown.
    #[serde(default)]
    ratio: Vec<f64>,
}

/// A picture to show: its id and when it was taken, in UTC, with the offset to local time
/// where Immich knows it, and whether it is hung whole rather than filling the screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub id: String,
    #[serde(rename = "t", default)]
    pub taken_ms: Option<i64>,
    #[serde(rename = "o", default)]
    pub local_offset_ms: i64,
    #[serde(rename = "f", default)]
    pub framed: bool,
}

/// A list of assets kept as pictures: videos are dropped and each asset is cut down to what a
/// picture needs as it is read, so a long list with metadata stays small.
#[derive(Default)]
struct Images(Vec<Picture>);

impl<'de> Deserialize<'de> for Images {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Images, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Images;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of assets")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Images, A::Error> {
                let mut out = Vec::new();
                while let Some(a) = seq.next_element::<Asset>()? {
                    if a.kind == "IMAGE" {
                        let (taken_ms, framed) = (a.taken_ms(), a.framed());
                        out.push(Picture { id: a.id, taken_ms, local_offset_ms: 0, framed });
                    }
                }
                Ok(Images(out))
            }
        }
        d.deserialize_seq(Visitor)
    }
}

#[derive(Deserialize, Default, Clone)]
pub struct Asset {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "fileCreatedAt")]
    pub file_created_at: Option<String>,
    #[serde(rename = "exifInfo")]
    pub exif: Option<Exif>,
}

#[derive(Deserialize, Default, Clone)]
pub struct Exif {
    #[serde(rename = "dateTimeOriginal")]
    pub date_time_original: Option<String>,
    #[serde(rename = "exifImageWidth")]
    pub width: Option<f64>,
    #[serde(rename = "exifImageHeight")]
    pub height: Option<f64>,
    /// The EXIF orientation, as text or a number; 5 to 8 turn the picture on its side.
    pub orientation: Option<serde_json::Value>,
}

impl Asset {
    fn taken_ms(&self) -> Option<i64> {
        self.exif.as_ref().and_then(|e| e.date_time_original.as_deref()).or(self.file_created_at.as_deref()).and_then(sdk::parse_iso8601)
    }

    fn framed(&self) -> bool {
        let Some(e) = &self.exif else { return false };
        let (Some(w), Some(h)) = (e.width, e.height) else { return false };
        let turned = e.orientation.as_ref().and_then(|o| o.as_i64().or_else(|| o.as_str()?.trim().parse().ok())).is_some_and(|o| (5..=8).contains(&o));
        let ratio = if turned { h / w } else { w / h };
        ratio > 0.0 && ratio < FRAME_BELOW
    }
}

/// "https://photos.example.com/share/AbC123" → the server and how a request names the link: by
/// its key, or by the custom slug of a /s/ address.
pub fn parse_link(link: &str) -> Result<(String, String), String> {
    let link = link.trim().trim_end_matches('/');
    let token = |rest: &str| rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~')).collect::<String>();
    let (base, name) = match (link.split_once("/share/"), link.split_once("/s/")) {
        (Some((base, rest)), _) => (base, Some(token(rest)).filter(|k| !k.is_empty()).map(|k| format!("key={k}"))),
        (None, Some((base, rest))) => (base, Some(token(rest)).filter(|k| !k.is_empty()).map(|k| format!("slug={k}"))),
        (None, None) => return Err(t!("That isn't a shared album link, which has /share/ or /s/ in it. Copy the link again from Immich's Share menu into the plugin's settings.")),
    };
    match name {
        Some(name) if base.starts_with("http://") || base.starts_with("https://") => Ok((base.to_string(), name)),
        _ => Err(t!("That isn't a shared album link, which looks like https://photos.example.com/share/AbC123. Copy the link again from Immich's Share menu into the plugin's settings.")),
    }
}

fn query(name: &str, password: Option<&str>) -> String {
    match password {
        Some(p) => format!("{name}&password={}", url_encode(p)),
        None => name.to_string(),
    }
}

/// "October 2025" from epoch milliseconds, in UTC.
pub fn month_year(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let (y, m) = civil_from_days(days);
    // Translators: a month's name as written before a year, as in October 2025.
    const MONTHS: [&str; 12] = [mark!("January"), mark!("February"), mark!("March"), mark!("April"), mark!("May"), mark!("June"), mark!("July"), mark!("August"), mark!("September"), mark!("October"), mark!("November"), mark!("December")];
    // Translators: when a photo was taken, as in October 2025.
    t!("{month} {year}", month = sdk::tr(MONTHS[(m - 1) as usize]), year = y)
}

/// Howard Hinnant's days-to-civil, year and month only.
fn civil_from_days(z: i64) -> (i64, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m)
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;

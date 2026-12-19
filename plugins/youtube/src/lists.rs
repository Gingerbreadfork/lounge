//! The account's lists.

use super::*;

#[derive(Deserialize, Default)]
pub(crate) struct Page<T> {
    #[serde(default)]
    pub(crate) items: Vec<T>,
    #[serde(rename = "nextPageToken", default)]
    pub(crate) next: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct ApiError {
    #[serde(default)]
    pub(crate) error: ApiErrorBody,
}

#[derive(Deserialize, Default)]
pub(crate) struct ApiErrorBody {
    #[serde(default)]
    message: String,
    #[serde(default)]
    pub(crate) errors: Vec<ApiErrorDetail>,
}

#[derive(Deserialize, Default)]
pub(crate) struct ApiErrorDetail {
    #[serde(default)]
    pub(crate) reason: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct Subscription {
    #[serde(default)]
    pub(crate) snippet: SubscriptionSnippet,
}

#[derive(Deserialize, Default)]
pub(crate) struct SubscriptionSnippet {
    #[serde(default)]
    pub(crate) title: String,
    #[serde(rename = "resourceId", default)]
    pub(crate) resource: ResourceId,
}

#[derive(Deserialize, Default)]
pub(crate) struct ResourceId {
    #[serde(rename = "channelId", default)]
    pub(crate) channel_id: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct Playlist {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) snippet: PlaylistSnippet,
    #[serde(rename = "contentDetails", default)]
    pub(crate) details: PlaylistDetails,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlaylistSnippet {
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlaylistDetails {
    #[serde(rename = "itemCount", default)]
    pub(crate) item_count: Option<u32>,
}

#[derive(Deserialize, Default)]
pub(crate) struct LikedVideo {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) snippet: VideoSnippet,
    #[serde(rename = "contentDetails", default)]
    content: ContentDetails,
}

#[derive(Deserialize, Default)]
pub(crate) struct ContentDetails {
    /// The length as ISO 8601 writes one, such as PT1H2M3S.
    #[serde(default)]
    pub(crate) duration: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct VideoDetails {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) snippet: BroadcastSnippet,
    #[serde(rename = "contentDetails", default)]
    pub(crate) content: ContentDetails,
}

#[derive(Deserialize, Default)]
pub(crate) struct BroadcastSnippet {
    /// "live" for a stream on air, "upcoming" for one announced, "none" otherwise.
    #[serde(rename = "liveBroadcastContent", default)]
    pub(crate) broadcast: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlaylistItem {
    #[serde(default)]
    pub(crate) snippet: PlaylistItemSnippet,
    #[serde(rename = "contentDetails", default)]
    pub(crate) details: PlaylistItemDetails,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlaylistItemSnippet {
    #[serde(default)]
    pub(crate) title: String,
    #[serde(rename = "videoOwnerChannelTitle", default)]
    pub(crate) channel: String,
    #[serde(default)]
    pub(crate) thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlaylistItemDetails {
    #[serde(rename = "videoId", default)]
    pub(crate) video_id: String,
    /// Missing for a video that was deleted or made private.
    #[serde(rename = "videoPublishedAt", default)]
    pub(crate) published: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct VideoSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "channelTitle", default)]
    pub(crate) channel: String,
    #[serde(rename = "publishedAt", default)]
    pub(crate) published: Option<String>,
    #[serde(default)]
    thumbnails: Thumbnails,
}

#[derive(Deserialize, Default)]
pub(crate) struct Thumbnails {
    #[serde(default)]
    maxres: Option<Thumb>,
    #[serde(default)]
    standard: Option<Thumb>,
    #[serde(default)]
    high: Option<Thumb>,
    #[serde(default)]
    medium: Option<Thumb>,
    #[serde(default)]
    default: Option<Thumb>,
}

#[derive(Deserialize, Default)]
struct Thumb {
    #[serde(default)]
    url: String,
}

impl Thumbnails {
    /// The largest picture YouTube has; the 1280-wide one is only there for videos that have it.
    pub(crate) fn best(&self) -> Option<String> {
        [&self.maxres, &self.standard, &self.high, &self.medium, &self.default].into_iter().flatten().map(|t| t.url.clone()).find(|u| !u.is_empty())
    }
}

/// A subscribed channel, as the API names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribed {
    pub channel_id: String,
    pub title: String,
}

impl Client {
    /// One page of the API, or the sentence for what stopped it.
    pub(crate) fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str, budget: &mut Budget) -> Result<T, String> {
        if !budget.spend() {
            return Err(host::BUDGET_SPENT.into());
        }
        let r = sdk::fetch_online("YouTube", &HttpRequest::get(format!("{API}/{path}")).header("Authorization", &format!("Bearer {}", self.token)).header("Accept", "application/json"))?;
        let name = path.split('?').next().unwrap_or(path);
        match r.status {
            200..=299 => serde_json::from_str(&r.body).map_err(|e| {
                sdk::warn!("unexpected answer for {name}: {e}");
                sdk::unreadable("YouTube", API)
            }),
            401 => {
                expire_token();
                Err(sdk::tr(SIGNED_OUT))
            }
            s => {
                let e: ApiError = serde_json::from_str(&r.body).unwrap_or_default();
                let reason = e.error.errors.first().map(|d| d.reason.as_str()).unwrap_or("");
                sdk::warn!("HTTP {s} for {name}: {reason} {}", e.error.message);
                Err(match reason {
                    "quotaExceeded" | "dailyLimitExceeded" | "rateLimitExceeded" => sdk::tr(QUOTA),
                    "accessNotConfigured" => sdk::tr(API_OFF),
                    "playlistNotFound" => t!("YouTube has no such playlist, or it is private and belongs to another account. Check the playlist in the plugin's settings."),
                    _ => sdk::online_error("YouTube", s),
                })
            }
        }
    }

    /// The channels the account subscribes to, a few pages at most.
    fn subscriptions(&self, budget: &mut Budget) -> Result<Vec<Subscribed>, String> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_SUB_PAGES {
            let token = page_token.as_deref().map(|t| format!("&pageToken={}", sdk::url_encode(t))).unwrap_or_default();
            let page: Page<Subscription> = self.get_json(&format!("subscriptions?part=snippet&mine=true&maxResults=50&order=alphabetical{token}"), budget)?;
            out.extend(page.items.into_iter().filter_map(|s| Some(Subscribed { channel_id: s.snippet.resource.channel_id.filter(|c| !c.is_empty())?, title: s.snippet.title })));
            page_token = page.next.filter(|t| !t.is_empty());
            if page_token.is_none() {
                break;
            }
        }
        if page_token.is_some() {
            sdk::info!("the account has more than {} subscriptions; the rest are not followed", out.len());
        }
        Ok(out)
    }

    /// A playlist's name, asked for once in a while and kept. Nothing when it cannot be had,
    /// which leaves the row its plain title.
    pub(crate) fn playlist_title(&self, list: &str, now_ms: i64, budget: &mut Budget) -> Option<String> {
        let kept: Option<KeptTitle> = host::kv_get(QUEUE_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        if let Some(kept) = kept.filter(|k| k.id == list && (0..SUBS_LIST_FOR_MS).contains(&(now_ms - k.fetched_ms))) {
            return Some(kept.title);
        }
        let fields = sdk::url_encode("items(snippet/title)");
        let page: Page<Playlist> = self.get_json(&format!("playlists?part=snippet&fields={fields}&id={}", sdk::url_encode(list)), budget).ok()?;
        let title = page.items.into_iter().next().map(|p| p.snippet.title).filter(|t| !t.is_empty())?;
        let kept = KeptTitle { id: list.to_string(), title, fetched_ms: now_ms };
        host::kv_set(QUEUE_KEY, &serde_json::to_vec(&kept).unwrap_or_default());
        Some(kept.title)
    }

    /// The account's own playlists, in YouTube's order.
    pub(crate) fn playlists(&self, budget: &mut Budget) -> Result<Vec<Playlist>, String> {
        Ok(self.get_json::<Page<Playlist>>("playlists?part=snippet,contentDetails&mine=true&maxResults=50", budget)?.items)
    }

    /// A playlist's first fifty entries in its own order, less those deleted or made private.
    pub(crate) fn playlist_items(&self, list: &str, budget: &mut Budget) -> Result<Vec<Queued>, String> {
        let page: Page<PlaylistItem> = self.get_json(&format!("playlistItems?part=snippet,contentDetails&maxResults=50&playlistId={}", sdk::url_encode(list)), budget)?;
        Ok(page.items.into_iter().filter_map(Queued::listed).collect())
    }

    /// The videos the account liked, most recent like first.
    pub(crate) fn liked(&self, budget: &mut Budget, now_ms: i64) -> Result<Vec<Item>, String> {
        let page: Page<LikedVideo> = self.get_json("videos?part=snippet,contentDetails&myRating=like&maxResults=50", budget)?;
        let count = page.items.len() as i32;
        let recent = now_ms - 3 * 86_400_000;
        Ok(page
            .items
            .into_iter()
            .enumerate()
            .filter(|(_, v)| !v.id.is_empty())
            .map(|(i, v)| {
                let published_ms = v.snippet.published.as_deref().and_then(sdk::parse_iso8601);
                let detail = Detail { seconds: iso_duration_seconds(&v.content.duration), ..Default::default() };
                Item {
                    id: format!("liked:{}", v.id),
                    title: v.snippet.title.clone(),
                    subtitle: Some(subtitle(&v.snippet.channel, Some(&detail))).filter(|c| !c.is_empty()),
                    duration_ms: detail.length_ms(),
                    added_ms: published_ms,
                    is_new: published_ms.is_some_and(|p| p >= recent),
                    thumbnail: v.snippet.thumbnails.best().or_else(|| Some(thumbnail(&v.id, false))),
                    row: Some("liked".into()),
                    weight: count - i as i32,
                    action: watch(&v.id),
                    ..Default::default()
                }
            })
            .collect())
    }
}

/// The account's playlists as tiles, in YouTube's order.
pub(crate) fn playlist_tiles(listed: &[Playlist]) -> Vec<Item> {
    let count = listed.len() as i32;
    listed
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.id.is_empty())
        .map(|(i, p)| Item {
            id: format!("playlist:{}", p.id),
            title: p.snippet.title.clone(),
            subtitle: p.details.item_count.map(|n| tn!(n, "{n} video", "{n} videos")),
            thumbnail: p.snippet.thumbnails.best(),
            row: Some("playlists".into()),
            weight: count - i as i32,
            action: Action { view: Some(format!("https://www.youtube.com/playlist?list={}", sdk::url_encode(&p.id))), fallback_launch: Some(APP_PACKAGE.into()), ..Default::default() },
            ..Default::default()
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct KeptTitle {
    id: String,
    title: String,
    fetched_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct SubsList {
    fetched_ms: i64,
    channels: Vec<Subscribed>,
}

/// The account's subscriptions. YouTube is asked once in a while and the list kept, so most
/// refreshes spend their fetches on feeds.
pub(crate) fn subscriptions_kept(client: &Client, now_ms: i64, budget: &mut Budget) -> Result<Vec<Subscribed>, String> {
    let kept: Option<SubsList> = host::kv_get(SUBS_LIST_KEY).and_then(|v| serde_json::from_slice(&v).ok());
    if let Some(list) = kept.filter(|l| (0..SUBS_LIST_FOR_MS).contains(&(now_ms - l.fetched_ms))) {
        return Ok(list.channels);
    }
    let list = SubsList { fetched_ms: now_ms, channels: client.subscriptions(budget)? };
    host::kv_set(SUBS_LIST_KEY, &serde_json::to_vec(&list).unwrap_or_default());
    Ok(list.channels)
}

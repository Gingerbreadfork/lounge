//! What only the API knows of a video.

use super::*;

/// How long a video runs and whether it is a stream on air or yet to start.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Detail {
    #[serde(default)]
    pub(crate) seconds: i64,
    #[serde(default)]
    pub(crate) live: bool,
    #[serde(default)]
    pub(crate) upcoming: bool,
}

impl Detail {
    pub(crate) fn of(v: &VideoDetails) -> Detail {
        Detail { seconds: iso_duration_seconds(&v.content.duration), live: v.snippet.broadcast == "live", upcoming: v.snippet.broadcast == "upcoming" }
    }

    pub(crate) fn length_ms(&self) -> Option<i64> {
        (self.seconds > 0 && !self.live).then_some(self.seconds * 1000)
    }

    /// Whether it will read the same next time: a stream on air or yet to start will not.
    pub(crate) fn settled(&self) -> bool {
        !self.live && !self.upcoming
    }
}

/// The seconds in a length such as PT1H2M3S or P1DT30M. A stream on air has P0D, which is none.
pub(crate) fn iso_duration_seconds(s: &str) -> i64 {
    let (mut total, mut number, mut in_time) = (0i64, 0i64, false);
    for c in s.chars() {
        match c {
            '0'..='9' => number = number * 10 + i64::from(c as u8 - b'0'),
            'T' => in_time = true,
            _ => {
                total += number
                    * match (c, in_time) {
                        ('W', false) => 604_800,
                        ('D', false) => 86_400,
                        ('H', true) => 3_600,
                        ('M', true) => 60,
                        ('S', true) => 1,
                        _ => 0,
                    };
                number = 0;
            }
        }
    }
    total
}

/// What earlier refreshes were told of the videos.
pub(crate) fn kept_details() -> BTreeMap<String, Detail> {
    host::kv_get_string(DETAILS_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// What the API says of each of the videos, starting from what was `kept`. A refresh asks only
/// about videos it has not asked about, and streams that had not ended.
pub(crate) fn details<'a>(client: &Client, kept: &BTreeMap<String, Detail>, ids: impl Iterator<Item = &'a str>, budget: &mut Budget) -> BTreeMap<String, Detail> {
    let ids: Vec<&str> = ids.collect();
    let mut known = kept.clone();
    known.retain(|id, _| ids.contains(&id.as_str()));
    let ask: Vec<&str> = ids.iter().copied().filter(|id| !known.get(*id).is_some_and(Detail::settled)).collect();
    let fields = sdk::url_encode("items(id,snippet/liveBroadcastContent,contentDetails/duration)");
    let mut asked = false;
    for chunk in ask.chunks(DETAILS_PER_CALL) {
        if budget.left() == 0 {
            break;
        }
        match client.get_json::<Page<VideoDetails>>(&format!("videos?part=snippet,contentDetails&maxResults=50&fields={fields}&id={}", chunk.join(",")), budget) {
            Ok(page) => {
                asked = true;
                // A video YouTube no longer knows is not asked about again.
                for id in chunk {
                    known.insert(id.to_string(), Detail::default());
                }
                for v in &page.items {
                    known.insert(v.id.clone(), Detail::of(v));
                }
            }
            Err(e) => {
                sdk::warn!("video lengths: {e}");
                break;
            }
        }
    }
    if asked {
        host::kv_set(DETAILS_KEY, serde_json::to_string(&known).unwrap_or_default().as_bytes());
    }
    known
}

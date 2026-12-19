//! Signing in to Google: a code on the phone, one step per refresh.

use super::*;

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    expires_ms: i64,
}

/// Kept under the code's key once Google refused the account, so a refresh asks again only
/// after "Get a new code" deletes it or the Client ID changes.
#[derive(Serialize, Deserialize)]
struct Refused {
    refused: String,
    client_id: String,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Device {
    pub(crate) device_code: String,
    pub(crate) user_code: String,
    pub(crate) verification_url: String,
    pub(crate) expires_ms: i64,
}

#[derive(Deserialize)]
pub(crate) struct DeviceAnswer {
    pub(crate) device_code: String,
    pub(crate) user_code: String,
    pub(crate) verification_url: String,
    #[serde(default)]
    expires_in: i64,
}

#[derive(Deserialize)]
pub(crate) struct TokenAnswer {
    pub(crate) access_token: String,
    #[serde(default)]
    pub(crate) refresh_token: Option<String>,
    #[serde(default)]
    pub(crate) expires_in: i64,
}

#[derive(Deserialize, Default)]
pub(crate) struct OAuthError {
    #[serde(default)]
    pub(crate) error: String,
    #[serde(default)]
    error_description: String,
}

/// A signed-in client for the account's own lists.
pub(crate) struct Client {
    pub(crate) token: String,
}

/// The sign-in the settings ask for: none without a Client ID, else a client once the code
/// has been entered, with the sentence to show meanwhile as the error.
pub(crate) struct Account;

impl Account {
    pub(crate) fn connect(now_ms: i64, budget: &mut Budget) -> Result<Option<Client>, String> {
        let Some(client_id) = host::setting("client_id").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let secret = host::secret("client_secret").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(secret_not_set)?;
        let saved: Option<Token> = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice(&v).ok());
        let token = match saved {
            Some(t) if t.expires_ms - now_ms > 5 * MINUTE_MS => t,
            Some(t) => {
                match renew(&client_id, &secret, &t, now_ms, budget) {
                    Ok(t) => t,
                    Err(Refusal::Refused(why)) => {
                        sdk::warn!("Google refused to renew the sign-in ({why}); signing in again");
                        host::kv_delete(TOKEN_KEY);
                        device_step(&client_id, &secret, now_ms, budget)?
                    }
                    Err(Refusal::Failed(e)) if t.expires_ms > now_ms => {
                        sdk::warn!("could not renew the sign-in ({e}); using the current one");
                        t
                    }
                    Err(Refusal::Failed(e)) => {
                        sdk::warn!("could not renew the sign-in ({e})");
                        return Err(t!("Could not renew the Google sign-in. It tries again on the next refresh."));
                    }
                }
            }
            None => device_step(&client_id, &secret, now_ms, budget)?,
        };
        Ok(Some(Client { token: token.access }))
    }
}

fn secret_not_set() -> String {
    // Translators: names the setting inside "Add the {label} in the plugin's settings."
    sdk::not_set(&tc!("in a sentence", "Google Client secret"))
}

/// Why a renewal did not give a token: Google refused the refresh token, or nothing usable
/// came back.
enum Refusal {
    Refused(String),
    Failed(String),
}

fn post_form(url: &str, fields: &[(&str, &str)], budget: &mut Budget) -> Result<(u16, String), String> {
    if !budget.spend() {
        return Err(host::BUDGET_SPENT.into());
    }
    let body = fields.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
    let req = HttpRequest {
        method: "POST".into(),
        url: url.into(),
        headers: [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()), ("Accept".to_string(), "application/json".to_string())].into_iter().collect(),
        body: Some(body),
        timeout_ms: 0,
        ..Default::default()
    };
    let r = sdk::fetch_online("Google", &req)?;
    Ok((r.status, r.body))
}

pub(crate) fn oauth_error(body: &str) -> OAuthError {
    serde_json::from_str(body).unwrap_or_default()
}

fn save_token(t: TokenAnswer, keep_refresh: &str, now_ms: i64) -> Token {
    let lifetime_ms = if t.expires_in > 0 { t.expires_in * 1000 } else { 3_600_000 };
    let token = Token { access: t.access_token, refresh: t.refresh_token.filter(|r| !r.is_empty()).unwrap_or_else(|| keep_refresh.to_string()), expires_ms: now_ms + lifetime_ms };
    host::kv_set(TOKEN_KEY, serde_json::to_string(&token).unwrap_or_default().as_bytes());
    token
}

// Translators: "TVs and Limited Input devices" is the name of the type in the Google Cloud console.
const UNKNOWN_CLIENT: &str = mark!("Google does not know this Client ID. Check it, and that the OAuth client is of the type TVs and Limited Input devices.");

/// The token once the code has been entered, so the refresh goes on with it, or else the
/// sentence the plugin's page shows meanwhile. One poll per refresh is all the host's rhythm
/// allows, and Google's codes last long enough for that.
fn device_step(client_id: &str, secret: &str, now_ms: i64, budget: &mut Budget) -> Result<Token, String> {
    let refused: Option<Refused> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok());
    if let Some(r) = refused.filter(|r| r.client_id == client_id) {
        return Err(refused_account(&r.refused));
    }
    let pending: Option<Device> = host::kv_get(DEVICE_KEY).and_then(|v| serde_json::from_slice(&v).ok()).filter(|d: &Device| d.expires_ms > now_ms);
    if let Some(d) = pending {
        let (status, body) = post_form(TOKEN_URL, &[("client_id", client_id), ("client_secret", secret), ("device_code", &d.device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")], budget)?;
        if (200..300).contains(&status) {
            let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| {
                sdk::warn!("unexpected token answer: {e}");
                sdk::unreadable("Google", TOKEN_URL)
            })?;
            host::kv_delete(DEVICE_KEY);
            // Another account may have signed in, with other subscriptions and playlists.
            host::kv_delete(SUBS_LIST_KEY);
            host::kv_delete(OWN_ROWS_KEY);
            return Ok(save_token(t, "", now_ms));
        }
        let e = oauth_error(&body);
        match e.error.as_str() {
            "authorization_pending" | "slow_down" => return Err(instruction(&d)),
            "access_denied" => {
                host::kv_delete(DEVICE_KEY);
                // Translators: "Refresh now" is the button on the plugin's page on the TV.
                return Err(t!("The sign-in was declined on the phone. Press Refresh now for a new code."));
            }
            // Google gave this Client ID its code, so it is the secret it does not take.
            "invalid_client" => return Err(sdk::tr(REFUSED_SECRET)),
            // Rules of the account's or the project's organisation, which no wait changes.
            "admin_policy_enforced" | "org_internal" => {
                sdk::warn!("Google refused the account: {} {}", e.error, e.error_description);
                let said = refused_account(&e.error);
                host::kv_set(DEVICE_KEY, &serde_json::to_vec(&Refused { refused: e.error, client_id: client_id.into() }).unwrap_or_default());
                return Err(said);
            }
            "expired_token" | "invalid_grant" => {
                sdk::info!("the sign-in code is no longer good ({}); asking for a new one", e.error);
                host::kv_delete(DEVICE_KEY);
            }
            // Anything else may pass, and the person may be typing the code in.
            _ => {
                sdk::warn!("HTTP {status} while waiting for the sign-in: {} {}; keeping the code", e.error, e.error_description);
                return Err(instruction(&d));
            }
        }
    }
    let (status, body) = post_form(DEVICE_CODE_URL, &[("client_id", client_id), ("scope", SCOPE)], budget)?;
    if !(200..300).contains(&status) {
        let e = oauth_error(&body);
        sdk::warn!("HTTP {status} when asked for a sign-in code: {} {}", e.error, e.error_description);
        return Err(if e.error == "invalid_client" || status == 401 { sdk::tr(UNKNOWN_CLIENT) } else { sdk::online_error("Google", status) });
    }
    let a: DeviceAnswer = serde_json::from_str(&body).map_err(|e| {
        sdk::warn!("unexpected sign-in code answer: {e}");
        sdk::unreadable("Google", DEVICE_CODE_URL)
    })?;
    let d = Device { device_code: a.device_code, user_code: a.user_code, verification_url: a.verification_url, expires_ms: now_ms + a.expires_in.max(300) * 1000 };
    host::kv_set(DEVICE_KEY, serde_json::to_string(&d).unwrap_or_default().as_bytes());
    Err(instruction(&d))
}

/// Why Google keeps the account out, for `org_internal` or `admin_policy_enforced`. The page's
/// button for a new code starts over.
fn refused_account(error: &str) -> String {
    let say = if error == "org_internal" {
        // Translators: "External" is a name in the Google Cloud console. "Get a new code" is the button on the plugin's page that starts the sign-in over.
        t!("This Google Cloud project lets only accounts of its own organisation sign in. Set its audience to External or use such an account, then press Get a new code.")
    } else {
        // Translators: "Get a new code" is the button on the plugin's page that starts the sign-in over.
        t!("This Google account's organisation does not allow this sign-in. Press Get a new code and sign in with another Google account.")
    };
    sdk::ask(sdk::Ask { say, code_key: Some(DEVICE_KEY.into()), ..Default::default() })
}

pub(crate) fn instruction(d: &Device) -> String {
    sdk::sign_in_kept(&d.verification_url, &d.user_code, DEVICE_KEY)
}

fn renew(client_id: &str, secret: &str, old: &Token, now_ms: i64, budget: &mut Budget) -> Result<Token, Refusal> {
    if old.refresh.is_empty() {
        return Err(Refusal::Refused("no refresh token".into()));
    }
    let (status, body) = post_form(TOKEN_URL, &[("client_id", client_id), ("client_secret", secret), ("refresh_token", &old.refresh), ("grant_type", "refresh_token")], budget).map_err(Refusal::Failed)?;
    if (200..300).contains(&status) {
        let t: TokenAnswer = serde_json::from_str(&body).map_err(|e| Refusal::Failed(e.to_string()))?;
        return Ok(save_token(t, &old.refresh, now_ms));
    }
    let e = oauth_error(&body);
    // A refresh token Google has let lapse, which a consent screen left in Testing does after
    // a week, means signing in again.
    if matches!(status, 400 | 401) {
        return Err(Refusal::Refused(format!("HTTP {status} {} {}", e.error, e.error_description)));
    }
    Err(Refusal::Failed(format!("HTTP {status}")))
}

/// Marks the saved token as spent, so the next refresh renews it.
pub(crate) fn expire_token() {
    if let Some(mut t) = host::kv_get(TOKEN_KEY).and_then(|v| serde_json::from_slice::<Token>(&v).ok()) {
        t.expires_ms = 0;
        host::kv_set(TOKEN_KEY, serde_json::to_string(&t).unwrap_or_default().as_bytes());
    }
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

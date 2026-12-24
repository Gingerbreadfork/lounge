//! AI model: answers Ask AI through a server that speaks the OpenAI chat API, such as Ollama,
//! LM Studio, OpenRouter or OpenAI itself. The person names the server, and what is asked goes
//! there and nowhere else.
use lounge_plugin_sdk::{self as sdk, host, t, words, Action, ChatCall, ChatMessage, ChatReply, ChatRequest, ChatRole, ChatTool, HttpRequest, HttpResponse, Item, Kind, Manifest, RefreshContext, SettingKind, SettingSpec, Sheet, SheetRow};
use serde::Deserialize;
use serde_json::{json, Value};

pub struct Ai;

/// The model that answers now, kept so a question needs no list of models first.
const MODEL_KEY: &str = "model";
/// The models the server listed at the last refresh, as a JSON array of names.
const MODELS_KEY: &str = "models";
/// The model the person picked from that list.
const PICKED_KEY: &str = "picked";
/// The sheet that lists the models to pick from, which Ask AI's settings open.
const MODEL_SHEET: &str = "model";
/// How many models the sheet lists.
const MODELS_SHOWN: usize = 40;
/// How long the test question may take.
const TEST_MS: u32 = 10_000;
/// How long one answer may take. A model at home may have to be loaded first.
const ANSWER_MS: u32 = 60_000;
const LIST_MS: u32 = 10_000;

impl sdk::Plugin for Ai {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.ai".into(),
            name: t!("AI model"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Answers Ask AI with a model you choose, on your network or online. It works with any server that speaks the OpenAI chat API, such as Ollama, LM Studio, OpenRouter or OpenAI."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Assistant],
            fetch_hosts: vec!["$address".into()],
            refresh_minutes: 60,
            refresh_seconds: 0,
            rows: Vec::new(),
            settings: vec![
                SettingSpec {
                    key: "address".into(),
                    label: t!("Server address"),
                    kind: SettingKind::Url,
                    required: true,
                    help: Some(t!("Like http://192.168.0.20:11434 for Ollama at home, or https://api.openai.com for OpenAI.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "key".into(),
                    label: t!("API key"),
                    kind: SettingKind::Password,
                    required: false,
                    help: Some(t!("Leave it empty for a server that asks for none. It is easiest pasted from the phone companion.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "model".into(),
                    label: t!("Model"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("The model's name as the server lists it. Leave it empty to use the first one listed.")),
                    default: None,
                    ..Default::default()
                },
            ],
            homepage: None,
            self_signed_servers: true,
            for_apps: Vec::new(),
            sent_to: [("key".to_string(), "address".to_string())].into(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            ..Default::default()
        }
    }

    /// Brings nothing to the home. It checks the server and settles which model answers.
    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let base = base()?;
        let model = choose_model(&base)?;
        sdk::info!("answers come from {model} at {}", sdk::address(&base));
        Ok(Vec::new())
    }

    fn chat(request: &ChatRequest) -> Result<ChatReply, String> {
        let base = base()?;
        let model = match current_model() {
            Some(model) => model,
            None => choose_model(&base)?,
        };
        let response = post(&base, &model, request, ANSWER_MS)?;
        // A model may since have left the server. Where its list says so and the settings name
        // none, another is settled on and asked. One that only lacks tools is still there.
        if response.status == 404 && named_model().is_none() && !lacks_tools(response.status, &response.body) {
            let other = choose_model(&base)?;
            if other != model {
                sdk::warn!("the server no longer has {model}; asking {other}");
                return read(&post(&base, &other, request, ANSWER_MS)?, &base, &other);
            }
        }
        read(&response, &base, &model)
    }

    /// The models the server lists, to pick one from, and a question to try the choice with.
    fn sheet(id: &str) -> Result<Sheet, String> {
        if id != MODEL_SHEET {
            return Err(t!("This plugin has nothing more to show here."));
        }
        // A plugin that has not refreshed since it learnt to keep the list asks for it now.
        if host::kv_get_string(MODELS_KEY).is_none() {
            let _ = choose_model(&base()?);
        }
        let named = named_model();
        let current = current_model();
        let listed: Vec<String> = host::kv_get_string(MODELS_KEY).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        Ok(Sheet {
            title: t!("Model"),
            rows: model_rows(&listed, current.as_deref(), named.is_some()),
            subtitle: current.map(|model| t!("Answers come from {model}", model = model)),
            footnote: named.map(|model| t!("The plugin's settings name {model}, so that is the one used. Clear the name there to choose from this list.", model = model)),
        })
    }

    fn resolve(action: &str) -> Result<Action, String> {
        if let Some(name) = action.strip_prefix("pick:") {
            host::kv_set(PICKED_KEY, name.as_bytes());
            host::kv_set(MODEL_KEY, name.as_bytes());
            sdk::note(None);
            return Ok(Action::default());
        }
        if action != "test" {
            return Err(t!("This plugin can't open that."));
        }
        let base = base()?;
        let model = match current_model() {
            Some(model) => model,
            None => choose_model(&base)?,
        };
        // It carries a tool, since a model that cannot call one cannot answer Ask AI.
        let question = ChatRequest {
            messages: vec![ChatMessage { text: "Reply with the one word: ready".into(), ..Default::default() }],
            tools: vec![ChatTool { name: "nothing".into(), description: "Does nothing. Do not call it.".into(), parameters: json!({ "type": "object", "properties": {} }) }],
            ..Default::default()
        };
        let started = host::now_ms();
        read(&post(&base, &model, &question, TEST_MS)?, &base, &model)?;
        let seconds = (host::now_ms() - started).max(0) as f64 / 1000.0;
        Ok(Action::default().said(t!("{model} answered in {seconds} seconds.", model = model, seconds = words::decimal(seconds, 1))))
    }
}

/// The model that answers: the one named in the settings, else the one last settled on.
fn current_model() -> Option<String> {
    named_model().or_else(|| host::kv_get_string(MODEL_KEY))
}

/// The rows of the model sheet: the server's models, the one in use marked, then the test. With
/// a model named in the settings the list is only to read, since that name decides.
fn model_rows(listed: &[String], current: Option<&str>, named: bool) -> Vec<SheetRow> {
    let mut rows = vec![SheetRow::group("models", t!("On this server"))];
    if listed.is_empty() {
        rows.push(SheetRow::text("none", t!("The server lists no models.")));
    }
    for name in listed.iter().take(MODELS_SHOWN) {
        let row = if named { SheetRow::text(format!("model:{name}"), name.as_str()) } else { SheetRow::press(format!("model:{name}"), name.as_str(), format!("pick:{name}")) };
        rows.push(if current == Some(name.as_str()) { row.value(t!("In use")).on(true) } else { row });
    }
    rows.push(SheetRow::group("check", t!("Check it")));
    rows.push(SheetRow::press("test", t!("Ask a test question"), "test"));
    rows
}

/// Sends one turn to `model`, waiting at most `wait_ms` for the answer.
fn post(base: &str, model: &str, request: &ChatRequest, wait_ms: u32) -> Result<HttpResponse, String> {
    let url = format!("{base}/chat/completions");
    let mut post = authorized(HttpRequest { method: "POST".into(), body: Some(body_for(model, request).to_string()), timeout_ms: wait_ms, ..HttpRequest::get(url) });
    post.headers.insert("Content-Type".into(), "application/json".into());
    fetch(&post, base)
}

/// What `model` said in `response`, or why that is no answer.
fn read(response: &HttpResponse, base: &str, model: &str) -> Result<ChatReply, String> {
    if lacks_tools(response.status, &response.body) {
        sdk::warn!("status {} for {model}: {}", response.status, excerpt(&response.body));
        return Err(t!("The model {model} can't use the tools Ask AI needs. Choose another model in the plugin's settings.", model = model));
    }
    if response.status == 404 {
        sdk::warn!("status 404 for {model}: {}", excerpt(&response.body));
        if !names_model(&response.body, model) {
            return Err(t!("The server at {address} has no chat API, so the address in the plugin's settings may be wrong.", address = sdk::address(base)));
        }
        return Err(t!("The server at {address} has no model called {model}. Check the model's name in the plugin's settings.", address = sdk::address(base), model = model));
    }
    if response.status == 400 {
        sdk::warn!("status 400 for {model}: {}", excerpt(&response.body));
        return Err(t!("The server at {address} wouldn't take a question for {model}. Try another model in the plugin's settings.", address = sdk::address(base), model = model));
    }
    answered(response, base)?;
    let mut reply = read_reply(&response.body).map_err(|why| {
        sdk::warn!("unreadable answer ({why}): {}", excerpt(&response.body));
        t!("The AI model at {address} sent an answer this plugin can't read.", address = sdk::address(base))
    })?;
    if reply.text.is_empty() && reply.calls.is_empty() {
        return Err(t!("The AI model answered with nothing. Ask again in other words."));
    }
    reply.model.get_or_insert(model.to_string());
    Ok(reply)
}

/// Where the chat API starts: the address as given when it already names a version, and with
/// `/v1` after it otherwise.
fn base() -> Result<String, String> {
    // Translators: names the setting inside "Add the {label} in the plugin's settings."
    Ok(base_of(&host::server_setting("address", &t!("server address"))?))
}

fn base_of(address: &str) -> String {
    let address = sdk::server_address(address);
    let path = address.split_once("://").and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..])).unwrap_or("");
    let versioned = path.split('/').any(|part| part.strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())));
    if versioned { address } else { format!("{address}/v1") }
}

fn named_model() -> Option<String> {
    host::setting("model").map(|m| m.trim().to_string()).filter(|m| !m.is_empty())
}

fn authorized(mut request: HttpRequest) -> HttpRequest {
    if let Some(key) = host::secret("key").map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        request.headers.insert("Authorization".into(), format!("Bearer {key}"));
    }
    request
}

fn fetch(request: &HttpRequest, base: &str) -> Result<HttpResponse, String> {
    host::fetch(request).map_err(|why| {
        sdk::warn!("{why}");
        // A server that took the question and then kept quiet is most often still loading its model.
        if host::is_slow(&why) {
            t!("The AI model's server at {address} took too long to answer. It may still be loading the model. Try again in a moment.", address = sdk::address(base))
        } else {
            t!("The AI model's server didn't answer at {address}. Check that it is running, then try again.", address = sdk::address(base))
        }
    })
}

/// An error for an answer that is a refusal or a failure.
fn answered(response: &HttpResponse, base: &str) -> Result<(), String> {
    if response.ok() {
        return Ok(());
    }
    sdk::warn!("status {}: {}", response.status, excerpt(&response.body));
    Err(match response.status {
        401 | 403 => t!("The AI model's server at {address} didn't accept the API key. Check it in the plugin's settings.", address = sdk::address(base)),
        429 => t!("The AI model's server at {address} is taking no more questions for now. Try again in a while.", address = sdk::address(base)),
        status => t!("The AI model's server at {address} answered with error {status}. Check the server, then try again.", address = sdk::address(base), status = status),
    })
}

/// Whether a 404's body is about the model. OpenAI and Ollama name the model they lack and
/// OpenRouter says it found no endpoints for it, while a path the server does not have gets a
/// page that says neither.
fn names_model(body: &str, model: &str) -> bool {
    body.contains(model) || body.contains("model_not_found") || body.contains("No endpoints found")
}

/// Whether a server turned the question down because its model cannot call tools. OpenRouter
/// says so with a 404.
fn lacks_tools(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    matches!(status, 400 | 404) && body.contains("tool") && (body.contains("support") || body.contains("not available") || body.contains("unsupported"))
}

/// Whether a name is plainly not a model that chats, such as one that embeds or transcribes.
/// It goes by the words of the name, so a maker's name that only holds such a word is passed.
fn not_for_chat(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let kind = |word: &str| ["tts", "dall"].contains(&word) || ["embed", "rerank", "whisper", "moderation"].iter().any(|kind| word.starts_with(kind));
    name.split(|c: char| !c.is_ascii_alphanumeric()).any(kind)
}

/// The model that answers: the one named in the settings, else the one picked from the server's
/// list, else the one settled on before, each while the server still lists it, else the first
/// it lists that chats. The plugin's page says when the model changes with nobody choosing. A
/// name from the settings is not settled on, so clearing it leads back to the list.
fn choose_model(base: &str) -> Result<String, String> {
    let url = format!("{base}/models");
    let response = fetch(&authorized(HttpRequest { timeout_ms: LIST_MS, ..HttpRequest::get(url) }), base)?;
    let listed = if response.ok() { models_in(&response.body) } else { Vec::new() };
    let model = match named_model() {
        // A server that lists nothing may still answer for a model named outright.
        Some(named) => {
            answered(&response, base).or_else(|e| if matches!(response.status, 401 | 403 | 429) { Err(e) } else { Ok(()) })?;
            if !listed.is_empty() && !listed.contains(&named) {
                sdk::warn!("the server does not list {named}; it lists {}", listed.join(", "));
            }
            sdk::note(None);
            host::kv_delete(MODEL_KEY);
            named
        }
        None => {
            answered(&response, base)?;
            let picked = host::kv_get_string(PICKED_KEY).filter(|picked| listed.contains(picked));
            let own = picked.is_some();
            let before = host::kv_get_string(MODEL_KEY);
            let settled = before.clone().filter(|settled| listed.contains(settled) && !not_for_chat(settled));
            let first = || listed.iter().find(|name| !not_for_chat(name)).or(listed.first()).cloned();
            let model = picked.or(settled).or_else(first).ok_or_else(|| t!("The server at {address} lists no models. Add the model's name in the plugin's settings.", address = sdk::address(base)))?;
            if own {
                // The person's own pick answering needs no word, whatever answered meanwhile.
                sdk::note(None);
            } else if let Some(before) = before.filter(|before| *before != model) {
                sdk::warn!("answers came from {before} and now come from {model}");
                sdk::note(Some(&t!("Answers now come from {new} instead of {old}. To use another model, choose it in the plugin's settings.", new = model, old = before)));
            }
            host::kv_set(MODEL_KEY, model.as_bytes());
            model
        }
    };
    let shown: Vec<&String> = listed.iter().take(MODELS_SHOWN).collect();
    host::kv_set(MODELS_KEY, serde_json::to_string(&shown).unwrap_or_default().as_bytes());
    Ok(model)
}

/// The names in a server's list of models, in its order.
fn models_in(body: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Listing {
        #[serde(default)]
        data: Vec<Listed>,
    }
    #[derive(Deserialize)]
    struct Listed {
        id: String,
    }
    serde_json::from_str::<Listing>(body).map(|l| l.data.into_iter().map(|m| m.id).filter(|id| !id.trim().is_empty()).collect()).unwrap_or_default()
}

/// The request as the chat API reads it.
fn body_for(model: &str, request: &ChatRequest) -> Value {
    let messages: Vec<Value> = request.messages.iter().map(message).collect();
    let mut body = json!({ "model": model, "messages": messages, "stream": false });
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| json!({ "type": "function", "function": { "name": tool.name, "description": tool.description, "parameters": tool.parameters } }))
            .collect();
        body["tools"] = Value::Array(tools);
    }
    body
}

fn message(m: &ChatMessage) -> Value {
    match m.role {
        ChatRole::System => json!({ "role": "system", "content": m.text }),
        ChatRole::User | ChatRole::Other => json!({ "role": "user", "content": m.text }),
        ChatRole::Tool => json!({ "role": "tool", "tool_call_id": m.call_id.as_deref().unwrap_or_default(), "content": m.text }),
        ChatRole::Assistant => {
            let mut said = json!({ "role": "assistant", "content": if m.text.is_empty() { Value::Null } else { Value::String(m.text.clone()) } });
            if !m.calls.is_empty() {
                let calls: Vec<Value> = m.calls.iter().map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } })).collect();
                said["tool_calls"] = Value::Array(calls);
            }
            said
        }
    }
}

/// What the model said, from the first choice of a chat answer.
fn read_reply(body: &str) -> Result<ChatReply, String> {
    let answer: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let said = answer.pointer("/choices/0/message").ok_or("no choices")?;
    let text = match &said["content"] {
        Value::String(text) => text.clone(),
        // Some servers send the words in parts.
        Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join(""),
        _ => String::new(),
    };
    let calls = said["tool_calls"]
        .as_array()
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .filter_map(|(n, call)| {
                    let function = &call["function"];
                    let name = function["name"].as_str()?.to_string();
                    // The arguments come as text, or from some servers as the object itself.
                    let arguments = match &function["arguments"] {
                        Value::String(text) => text.clone(),
                        Value::Null => "{}".to_string(),
                        other => other.to_string(),
                    };
                    Some(ChatCall { id: call["id"].as_str().map_or_else(|| format!("call_{n}"), str::to_string), name, arguments })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(ChatReply { text: without_thinking(&text), calls, model: answer["model"].as_str().map(str::to_string) })
}

/// The words without what a model wrote to itself between `<think>` tags.
fn without_thinking(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        rest = match rest[start..].find("</think>") {
            Some(end) => &rest[start + end + "</think>".len()..],
            None => "",
        };
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// The start of a server's answer, for the log.
fn excerpt(body: &str) -> &str {
    let end = body.char_indices().nth(300).map_or(body.len(), |(at, _)| at);
    body[..end].trim()
}

sdk::export_plugin!(Ai);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_version_gets_one() {
        assert_eq!(base_of("192.168.0.20:11434"), "http://192.168.0.20:11434/v1");
        assert_eq!(base_of("https://api.openai.com/"), "https://api.openai.com/v1");
        assert_eq!(base_of("http://nas:8731/v1/"), "http://nas:8731/v1");
        assert_eq!(base_of("https://openrouter.ai/api/v1"), "https://openrouter.ai/api/v1");
        assert_eq!(base_of("https://example.com/v1beta/openai"), "https://example.com/v1beta/openai");
        assert_eq!(base_of("https://vault.example/models"), "https://vault.example/models/v1");
    }

    #[test]
    fn a_request_reads_as_the_chat_api_expects() {
        let request = ChatRequest {
            messages: vec![
                ChatMessage { role: ChatRole::System, text: "Be brief.".into(), ..Default::default() },
                ChatMessage { role: ChatRole::User, text: "Something new".into(), ..Default::default() },
                ChatMessage { role: ChatRole::Assistant, calls: vec![ChatCall { id: "c1".into(), name: "find".into(), arguments: r#"{"query":"new"}"#.into() }], ..Default::default() },
                ChatMessage { role: ChatRole::Tool, text: "[]".into(), call_id: Some("c1".into()), ..Default::default() },
            ],
            tools: vec![ChatTool { name: "find".into(), description: "Search the TV.".into(), parameters: json!({ "type": "object" }) }],
            ..Default::default()
        };
        let body = body_for("small", &request);
        assert_eq!(body["model"], "small");
        assert_eq!(body["stream"], false);
        assert_eq!(body["messages"][0], json!({ "role": "system", "content": "Be brief." }));
        assert_eq!(body["messages"][2]["content"], Value::Null);
        assert_eq!(body["messages"][2]["tool_calls"][0], json!({ "id": "c1", "type": "function", "function": { "name": "find", "arguments": r#"{"query":"new"}"# } }));
        assert_eq!(body["messages"][3], json!({ "role": "tool", "tool_call_id": "c1", "content": "[]" }));
        assert_eq!(body["tools"][0]["function"]["name"], "find");
        assert!(body_for("small", &ChatRequest::default()).get("tools").is_none(), "no tools, no list of them");
    }

    #[test]
    fn an_answer_is_its_words_or_its_calls() {
        let words = read_reply(r#"{"model":"m","choices":[{"message":{"role":"assistant","content":"<think>hm</think>14 degrees."}}]}"#).unwrap();
        assert_eq!(words, ChatReply { text: "14 degrees.".into(), calls: vec![], model: Some("m".into()) });
        let calls = read_reply(r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"a","type":"function","function":{"name":"find","arguments":"{\"query\":\"x\"}"}},{"function":{"name":"show","arguments":{"ids":["r1"]}}}]}}]}"#).unwrap();
        assert_eq!(calls.text, "");
        assert_eq!(calls.calls[0], ChatCall { id: "a".into(), name: "find".into(), arguments: r#"{"query":"x"}"#.into() });
        assert_eq!(calls.calls[1], ChatCall { id: "call_1".into(), name: "show".into(), arguments: r#"{"ids":["r1"]}"#.into() });
        let parts = read_reply(r#"{"choices":[{"message":{"content":[{"type":"text","text":"Two "},{"type":"text","text":"parts."}]}}]}"#).unwrap();
        assert_eq!(parts.text, "Two parts.");
        assert!(read_reply(r#"{"error":{"message":"no"}}"#).is_err());
        assert!(read_reply("<html>").is_err());
    }

    #[test]
    fn a_model_without_tools_is_told_apart_from_other_refusals() {
        assert!(lacks_tools(400, r#"{"error":{"message":"registry.ollama.ai/library/gemma3:4b does not support tools"}}"#));
        assert!(lacks_tools(400, r#"{"error":"Tool calling is unsupported for this model"}"#));
        assert!(!lacks_tools(400, r#"{"error":{"message":"messages must not be empty"}}"#));
        assert!(!lacks_tools(500, r#"{"error":"tools are not supported"}"#));
        assert!(lacks_tools(404, r#"{"error":{"message":"No endpoints found that support tool use.","code":404}}"#));
        assert!(!lacks_tools(404, "404 page not found"));
    }

    #[test]
    fn the_model_sheet_marks_the_one_in_use_and_lets_another_be_picked() {
        let listed = vec!["small".to_string(), "large".to_string()];
        let rows = model_rows(&listed, Some("large"), false);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["On this server", "small", "large", "Check it", "Ask a test question"]);
        assert_eq!(rows[1].resolve.as_deref(), Some("pick:small"));
        assert_eq!((rows[1].on, rows[1].value.as_deref()), (None, None));
        assert_eq!((rows[2].on, rows[2].value.as_deref()), (Some(true), Some("In use")));
        assert_eq!(rows[4].resolve.as_deref(), Some("test"));
        // Named in the settings, the list is only to read.
        let named = model_rows(&listed, Some("small"), true);
        assert!(named[1].resolve.is_none() && named[2].resolve.is_none());
        assert_eq!(named[1].on, Some(true));
        assert_eq!(model_rows(&[], None, false)[1].title, "The server lists no models.");
    }

    #[test]
    fn a_missing_model_is_told_from_a_wrong_address() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3");
        let chat = "http://nas:11434/v1/chat/completions";
        let not_found = |body: &str| sdk::HttpResponse { status: 404, body: body.into(), ..Default::default() };
        let ask = || <Ai as sdk::Plugin>::chat(&ChatRequest { messages: vec![ChatMessage { text: "Hi".into(), ..Default::default() }], ..Default::default() }).unwrap_err();
        let missing = "The server at nas:11434/v1 has no model called llama3. Check the model's name in the plugin's settings.";
        let wrong = "The server at nas:11434/v1 has no chat API, so the address in the plugin's settings may be wrong.";
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"model 'llama3' not found","type":"not_found_error","param":null,"code":null}}"#));
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"The model `llama3` does not exist or you do not have access to it.","type":"invalid_request_error","param":null,"code":"model_not_found"}}"#));
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"No endpoints found matching your data policy (Free model publication). Configure: https://openrouter.ai/settings/privacy","code":404}}"#));
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"No endpoints found that support tool use. To learn more about provider routing, visit: https://openrouter.ai/docs/provider-routing","code":404}}"#));
        tv.answer_with("POST", chat, not_found("404 page not found"));
        tv.answer_with("POST", chat, not_found("<html><body>Not Found</body></html>"));
        let no_tools = "The model llama3 can't use the tools Ask AI needs. Choose another model in the plugin's settings.";
        assert_eq!([ask(), ask(), ask(), ask(), ask(), ask()], [missing, missing, missing, no_tools, wrong, wrong]);
    }

    const MODELS: &str = "http://nas:11434/v1/models";

    fn listing(names: &[&str]) -> String {
        json!({ "object": "list", "data": names.iter().map(|name| json!({ "id": name })).collect::<Vec<_>>() }).to_string()
    }

    #[test]
    fn the_model_settled_on_stays_while_the_server_lists_it() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434");
        let lists: [&[&str]; 11] = [
            &["nomic-embed-text", "llama3", "qwen3"],
            &["gemma3", "nomic-embed-text", "llama3", "qwen3"],
            &["bge-reranker", "gemma3", "qwen3"],
            &["bge-reranker", "gemma3", "qwen3"],
            &["bge-reranker", "gemma3", "qwen3"],
            &["gemma3"],
            &["gemma3", "qwen3"],
            &["gemma3"],
            &["gemma3"],
            &["llama3", "gemma3"],
            &["llama3", "gemma3"],
        ];
        for names in lists {
            tv.answer(MODELS, &listing(names));
        }
        let refresh = || <Ai as sdk::Plugin>::refresh(&RefreshContext::default()).map(|_| current_model().unwrap());
        let note = || tv.kept(sdk::NOTE_KEY).map(|note| String::from_utf8(note).unwrap());
        // The first that chats is settled on, and a model pulled since does not take its place.
        assert_eq!((refresh().as_deref(), note()), (Ok("llama3"), None));
        assert_eq!((refresh().as_deref(), note()), (Ok("llama3"), None));
        // Once the server drops it another answers, and the plugin's page says so until one is chosen.
        assert_eq!(refresh().as_deref(), Ok("gemma3"));
        assert_eq!(note().as_deref(), Some("Answers now come from gemma3 instead of llama3. To use another model, choose it in the plugin's settings."));
        assert_eq!((refresh().as_deref(), note().is_some()), (Ok("gemma3"), true));
        <Ai as sdk::Plugin>::resolve("pick:qwen3").unwrap();
        assert_eq!((refresh().as_deref(), note()), (Ok("qwen3"), None));
        // A pick that leaves the server and comes back answers again, with nothing left to say.
        let instead = "Answers now come from gemma3 instead of qwen3. To use another model, choose it in the plugin's settings.";
        assert_eq!((refresh().as_deref(), note().as_deref()), (Ok("gemma3"), Some(instead)));
        assert_eq!((refresh().as_deref(), note()), (Ok("qwen3"), None));
        // A model named in the settings is the person's choice too, and is not what is settled on.
        assert_eq!((refresh().as_deref(), note().as_deref()), (Ok("gemma3"), Some(instead)));
        tv.set("model", "mistral");
        assert_eq!((refresh().as_deref(), note(), tv.kept(MODEL_KEY)), (Ok("mistral"), None, None));
        // With the name cleared, the first model listed answers, as the setting's help says, and
        // a test question asked before any refresh finds it too.
        tv.set("model", "").answer_with("POST", "http://nas:11434/v1/chat/completions", sdk::HttpResponse { status: 200, body: json!({ "choices": [{ "message": { "content": "ready" } }] }).to_string(), ..Default::default() });
        assert!(<Ai as sdk::Plugin>::resolve("test").unwrap().say.unwrap().starts_with("llama3 answered in"));
        assert_eq!((refresh().as_deref(), note()), (Ok("llama3"), None));
    }

    #[test]
    fn a_model_that_does_not_chat_is_passed_over_and_left_behind() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").keep(MODEL_KEY, "nomic-embed-text").answer(MODELS, &listing(&["nomic-embed-text", "llama3"])).answer(MODELS, &listing(&["whisper-1", "text-embedding-3-small"]));
        let refresh = || <Ai as sdk::Plugin>::refresh(&RefreshContext::default()).map(|_| current_model().unwrap());
        assert_eq!(refresh().as_deref(), Ok("llama3"));
        // With nothing else listed, the first is still what there is.
        assert_eq!(refresh().as_deref(), Ok("whisper-1"));
        for name in ["nomic-embed-text", "text-embedding-3-small", "snowflake-arctic-embed2:latest", "bge-reranker-v2-m3", "whisper-1", "gpt-4o-mini-tts", "tts-1-hd", "omni-moderation-latest", "dall-e-3"] {
            assert!(not_for_chat(name), "{name}");
        }
        for name in ["llama3.1:8b", "mattshumer/reflection-70b", "gpt-4o", "qwen3:14b", "openai/gpt-oss-20b"] {
            assert!(!not_for_chat(name), "{name}");
        }
        // One the person picks is theirs to pick.
        <Ai as sdk::Plugin>::resolve("pick:text-embedding-3-small").unwrap();
        assert_eq!(refresh().as_deref(), Ok("text-embedding-3-small"));
    }

    #[test]
    fn a_picked_model_is_swapped_only_once_the_server_no_longer_lists_it() {
        let tv = sdk::testing::Host::of::<Ai>();
        let chat = "http://nas:11434/v1/chat/completions";
        let not_found = |body: &str| sdk::HttpResponse { status: 404, body: body.into(), ..Default::default() };
        let said = |model: &str| sdk::HttpResponse { status: 200, body: json!({ "model": model, "choices": [{ "message": { "content": "Hello." } }] }).to_string(), ..Default::default() };
        let ask = || <Ai as sdk::Plugin>::chat(&ChatRequest { messages: vec![ChatMessage { text: "Hi".into(), ..Default::default() }], ..Default::default() });
        tv.set("address", "http://nas:11434").answer(MODELS, &listing(&["dear/model", "free/model"])).answer(MODELS, &listing(&["dear/model"]));
        <Ai as sdk::Plugin>::resolve("pick:free/model").unwrap();
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"No endpoints found that support tool use.","code":404}}"#));
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"No endpoints found for free/model.","code":404}}"#));
        tv.answer_with("POST", chat, not_found(r#"{"error":{"message":"No endpoints found for free/model.","code":404}}"#));
        tv.answer_with("POST", chat, said("dear/model"));
        // One that cannot use tools is said to be so, and stays the pick with no other asked.
        assert_eq!(ask().unwrap_err(), "The model free/model can't use the tools Ask AI needs. Choose another model in the plugin's settings.");
        assert_eq!((tv.kept(PICKED_KEY).as_deref(), tv.requests().len()), (Some(b"free/model".as_slice()), 1));
        // One the server still lists is not swapped for another either.
        assert_eq!(ask().unwrap_err(), "The server at nas:11434/v1 has no model called free/model. Check the model's name in the plugin's settings.");
        assert_eq!(current_model().as_deref(), Some("free/model"));
        // Gone from the list, it gives way, and the plugin's page says which model answers.
        assert_eq!(ask().unwrap().model.as_deref(), Some("dear/model"));
        assert_eq!(tv.kept(sdk::NOTE_KEY).as_deref(), Some(b"Answers now come from dear/model instead of free/model. To use another model, choose it in the plugin's settings.".as_slice()));
    }

    #[test]
    fn a_server_that_is_slow_is_told_from_one_that_is_off() {
        let tv = sdk::testing::Host::of::<Ai>();
        let chat = "http://nas:11434/v1/chat/completions";
        tv.set("address", "http://nas:11434").set("model", "llama3");
        tv.fail("POST", chat, &format!("The server at {chat} {}. Check it, then try again.", sdk::TOO_SLOW)).fail("POST", chat, &format!("Nothing answered at {chat}. Check that it is on and reachable, then try again."));
        let ask = || <Ai as sdk::Plugin>::chat(&ChatRequest { messages: vec![ChatMessage { text: "Hi".into(), ..Default::default() }], ..Default::default() }).unwrap_err();
        assert_eq!(ask(), "The AI model's server at nas:11434/v1 took too long to answer. It may still be loading the model. Try again in a moment.");
        assert_eq!(ask(), "The AI model's server didn't answer at nas:11434/v1. Check that it is running, then try again.");
    }

    #[test]
    fn thinking_aloud_is_left_out() {
        assert_eq!(without_thinking("<think>a</think> One. <think>b</think>Two."), "One. Two.");
        assert_eq!(without_thinking("<think>never closed"), "");
        assert_eq!(without_thinking("Plain."), "Plain.");
    }

    #[test]
    fn a_list_of_models_keeps_its_order() {
        assert_eq!(models_in(r#"{"object":"list","data":[{"id":"first"},{"id":"second"},{"id":" "}]}"#), ["first", "second"]);
        assert!(models_in("nonsense").is_empty());
    }
}

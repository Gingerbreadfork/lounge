//! AI model: answers Ask AI through a server that speaks the OpenAI chat API, such as Ollama,
//! LM Studio, OpenRouter or OpenAI itself. The person names the server, and what is asked goes
//! there and nowhere else.
use lounge_plugin_sdk::{self as sdk, host, t, ChatCall, ChatMessage, ChatReply, ChatRequest, ChatRole, HttpRequest, HttpResponse, Item, Kind, Manifest, RefreshContext, SettingKind, SettingSpec};
use serde::Deserialize;
use serde_json::{json, Value};

pub struct Ai;

/// The model last chosen, kept so a question needs no list of models first.
const MODEL_KEY: &str = "model";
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
                },
                SettingSpec {
                    key: "key".into(),
                    label: t!("API key"),
                    kind: SettingKind::Password,
                    required: false,
                    help: Some(t!("Leave it empty for a server that asks for none. It is easiest pasted from the phone companion.")),
                    default: None,
                },
                SettingSpec {
                    key: "model".into(),
                    label: t!("Model"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("The model's name as the server lists it. Leave it empty to use the first one listed.")),
                    default: None,
                },
            ],
            homepage: None,
            self_signed_servers: true,
            for_apps: Vec::new(),
            sent_to: [("key".to_string(), "address".to_string())].into(),
            locales: Default::default(),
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
        let model = match named_model().or_else(|| host::kv_get_string(MODEL_KEY)) {
            Some(model) => model,
            None => choose_model(&base)?,
        };
        let url = format!("{base}/chat/completions");
        let mut post = authorized(HttpRequest { method: "POST".into(), body: Some(body_for(&model, request).to_string()), timeout_ms: ANSWER_MS, ..HttpRequest::get(url.clone()) });
        post.headers.insert("Content-Type".into(), "application/json".into());
        let response = fetch(&post, &base)?;
        if response.status == 404 {
            sdk::warn!("status 404 for {model}: {}", excerpt(&response.body));
            return Err(t!("The server at {address} has no model called {model}. Check the model's name in the plugin's settings.", address = sdk::address(&base), model = model));
        }
        if lacks_tools(response.status, &response.body) {
            sdk::warn!("status {} for {model}: {}", response.status, excerpt(&response.body));
            return Err(t!("The model {model} can't use the tools Ask AI needs. Choose another model in the plugin's settings.", model = model));
        }
        answered(&response, &base)?;
        let mut reply = read_reply(&response.body).map_err(|why| {
            sdk::warn!("unreadable answer ({why}): {}", excerpt(&response.body));
            t!("The AI model at {address} sent an answer this plugin can't read.", address = sdk::address(&base))
        })?;
        if reply.text.is_empty() && reply.calls.is_empty() {
            return Err(t!("The AI model answered with nothing. Ask again in other words."));
        }
        reply.model.get_or_insert(model);
        Ok(reply)
    }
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
        t!("The AI model's server didn't answer at {address}. Check that it is running, then try again.", address = sdk::address(base))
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

/// Whether a server turned the question down because its model cannot call tools.
fn lacks_tools(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    status == 400 && body.contains("tool") && (body.contains("support") || body.contains("not available") || body.contains("unsupported"))
}

/// The model that answers: the one named in the settings, else the first the server lists.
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
            named
        }
        None => {
            answered(&response, base)?;
            listed.into_iter().next().ok_or_else(|| t!("The server at {address} lists no models. Add the model's name in the plugin's settings.", address = sdk::address(base)))?
        }
    };
    host::kv_set(MODEL_KEY, model.as_bytes());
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
        ChatRole::User => json!({ "role": "user", "content": m.text }),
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
    use lounge_plugin_sdk::ChatTool;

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

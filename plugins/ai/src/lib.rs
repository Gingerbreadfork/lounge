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
/// How many characters of an answer's words are read. One that runs past them is cut short.
const WORDS_READ: usize = 800;
/// The most bytes of an answer that are read as it is written.
const WRITTEN_BYTES: usize = 4 * 1024 * 1024;
/// The most bytes that are read of a server's refusal.
const REFUSAL_BYTES: u64 = 64 * 1024;
/// The tool whose `say` argument is the sentence of the answer.
const SHOW: &str = "show";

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
        let began = host::now_ms();
        let answer = ask(&base, &model, request, began)?;
        // A model may since have left the server. Where its list says so and the settings name
        // none, another is settled on and asked. One that only lacks tools is still there.
        let gone = matches!(&answer, Answer::Whole(response) if response.status == 404 && !lacks_tools(response.status, &response.body));
        if gone && named_model().is_none() {
            let other = choose_model(&base)?;
            if other != model {
                sdk::warn!("the server no longer has {model}; asking {other}");
                return settle(ask(&base, &other, request, began)?, &base, &other);
            }
        }
        settle(answer, &base, &model)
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
        read(&post(&base, &model, &question, false, TEST_MS)?, &base, &model)?;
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

/// The request that puts one turn to `model`, with `wait_ms` as the longest it may wait. With
/// `stream` the server is asked to send the answer as it is written.
fn turn(base: &str, model: &str, request: &ChatRequest, stream: bool, wait_ms: u32) -> HttpRequest {
    let url = format!("{base}/chat/completions");
    let mut post = authorized(HttpRequest { method: "POST".into(), body: Some(body_for(model, request, stream).to_string()), timeout_ms: wait_ms, ..HttpRequest::get(url) });
    post.headers.insert("Content-Type".into(), "application/json".into());
    post
}

/// Sends one turn to `model` and waits for the whole answer, at most `wait_ms`.
fn post(base: &str, model: &str, request: &ChatRequest, stream: bool, wait_ms: u32) -> Result<HttpResponse, String> {
    fetch(&turn(base, model, request, stream, wait_ms), base)
}

/// What a server sent for one turn.
enum Answer {
    /// The model's answer, read as it was written.
    Written(ChatReply),
    /// The server's whole answer, still to be read.
    Whole(HttpResponse),
}

/// What reading an answer as it was written came to.
enum Read {
    Reply(ChatReply),
    /// The body was not written in events. It is the whole answer.
    Whole(String),
    /// Neither words nor a call.
    Nothing,
}

/// How long is left of the wait for an answer that was asked for at `began`.
fn left_ms(began: i64, base: &str) -> Result<u32, String> {
    let left = i64::from(ANSWER_MS) - (host::now_ms() - began).max(0);
    if left <= 0 {
        return Err(unanswered(sdk::TOO_SLOW, base));
    }
    Ok(left as u32)
}

/// Puts one turn to `model` and tells the TV its words while they are written. A server that
/// will not write an answer so, or writes nothing that way, is asked once more for the whole
/// answer, within the time left since `began`.
fn ask(base: &str, model: &str, request: &ChatRequest, began: i64) -> Result<Answer, String> {
    let mut answer = host::fetch_as_it_comes(&turn(base, model, request, true, left_ms(began, base)?)).map_err(|why| unanswered(&why, base))?;
    if answer.ok() {
        match read_written(&mut answer, base, began)? {
            Read::Reply(reply) => return Ok(Answer::Written(reply)),
            Read::Whole(body) => return Ok(Answer::Whole(HttpResponse { status: answer.status, body, ..Default::default() })),
            Read::Nothing => sdk::warn!("{model} wrote neither words nor a call as it answered; asking for the whole answer"),
        }
    } else {
        let mut body = Vec::new();
        // A refusal that stops arriving is read as far as it came.
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(&mut answer, REFUSAL_BYTES), &mut body);
        let refused = HttpResponse { status: answer.status, body: String::from_utf8_lossy(&body).into_owned(), ..Default::default() };
        if !refuses_writing(refused.status, &refused.body) {
            return Ok(Answer::Whole(refused));
        }
        sdk::warn!("status {} for an answer as it is written: {}; asking for the whole answer", refused.status, excerpt(&refused.body));
    }
    Ok(Answer::Whole(post(base, model, request, false, left_ms(began, base)?)?))
}

/// The reply in `answer`, or why it is none.
fn settle(answer: Answer, base: &str, model: &str) -> Result<ChatReply, String> {
    match answer {
        Answer::Written(mut reply) => {
            reply.model.get_or_insert(model.to_string());
            Ok(reply)
        }
        Answer::Whole(response) => read(&response, base, model),
    }
}

/// Whether a refusal is about sending the answer as it is written: one of the request's shape
/// that names streaming as a word of its own.
fn refuses_writing(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    matches!(status, 400 | 422) && body.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| ["stream", "streaming", "streamed"].contains(&word))
}

/// Reads an answer the server sends as events while the model writes it, telling the TV the
/// words so far after each part that arrives. It waits no longer than is left since `began`.
fn read_written(answer: &mut impl std::io::Read, base: &str, began: i64) -> Result<Read, String> {
    let mut written = Written::default();
    // The bytes of a line that has not ended yet.
    let mut held: Vec<u8> = Vec::new();
    let mut part = vec![0u8; 16 * 1024];
    let (mut read, mut whole) = (0, None);
    while !written.done {
        let n = answer.read(&mut part).map_err(|why| unanswered(&why.to_string(), base))?;
        if n == 0 {
            break;
        }
        left_ms(began, base)?;
        read += n;
        if read > WRITTEN_BYTES {
            sdk::warn!("the answer ran past {WRITTEN_BYTES} bytes");
            return Err(unreadable(base));
        }
        held.extend_from_slice(&part[..n]);
        // A body that opens as JSON is a whole answer from a server that writes no events.
        if whole.is_none() {
            whole = held.iter().find(|byte| !byte.is_ascii_whitespace()).map(|first| *first == b'{');
        }
        if whole != Some(false) {
            continue;
        }
        let mut at = 0;
        while let Some(end) = held[at..].iter().position(|byte| *byte == b'\n').filter(|_| !written.done) {
            written.take_line(&held[at..at + end]);
            at += end + 1;
        }
        held.drain(..at);
        written.tell();
        if written.runs_on() {
            sdk::warn!("the answer ran past {WORDS_READ} characters and was cut short");
            written.cut = true;
            break;
        }
    }
    if whole == Some(true) {
        return Ok(Read::Whole(String::from_utf8_lossy(&held).into_owned()));
    }
    // A last line may come with no line end after it.
    if !written.done && !written.cut {
        written.take_line(&held);
    }
    let said = !written.said.is_empty();
    let reply = written.reply();
    // Words shown for an answer that came to nothing are taken back.
    if reply.is_none() && said {
        host::say("");
    }
    Ok(reply.map_or(Read::Nothing, Read::Reply))
}

/// A call the model is writing.
#[derive(Default)]
struct Calling {
    /// The place the server gives it among the answer's calls.
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
}

/// An answer as far as the model has written it.
#[derive(Default)]
struct Written {
    content: String,
    calls: Vec<Calling>,
    model: Option<String>,
    /// What the TV was last told the words are.
    said: String,
    /// The server said the answer is finished.
    done: bool,
    /// The server sent an error in place of the rest.
    failed: bool,
    /// The words ran on and reading stopped.
    cut: bool,
}

impl Written {
    /// Takes one line of the body. Only a line of data counts.
    fn take_line(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else { return };
        if data == "[DONE]" {
            self.done = true;
        } else if let Ok(event) = serde_json::from_str::<Value>(data) {
            self.take(&event);
        }
    }

    /// Adds what one event brings: more words, more of a call, the model's name.
    fn take(&mut self, event: &Value) {
        if self.model.is_none() {
            self.model = event["model"].as_str().filter(|name| !name.is_empty()).map(str::to_string);
        }
        // An error ends the answer, whatever else its event brings.
        if !event["error"].is_null() {
            sdk::warn!("the server ended the answer with an error: {}", excerpt(&event["error"].to_string()));
            (self.failed, self.done) = (true, true);
            return;
        }
        let Some(delta) = event.pointer("/choices/0/delta") else { return };
        match &delta["content"] {
            Value::String(text) => self.content.push_str(text),
            Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).for_each(|text| self.content.push_str(text)),
            _ => {}
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            self.take_call(call);
        }
    }

    /// Adds a part of a call to the call it belongs to. A part goes by its place. One that
    /// brings another id than the call there has, or a name for a call whose arguments are
    /// already whole, is the start of a new call.
    fn take_call(&mut self, part: &Value) {
        let index = part["index"].as_u64();
        let id = part["id"].as_str().filter(|id| !id.is_empty());
        let named = part["function"]["name"].as_str().is_some_and(|name| !name.is_empty());
        let another = |call: &Calling| id.is_some_and(|id| !call.id.is_empty() && call.id != id) || (named && serde_json::from_str::<Value>(&call.arguments).is_ok());
        let begun = self.calls.iter().rposition(|call| index.is_none() || call.index == index).filter(|at| !another(&self.calls[*at]));
        let at = begun.unwrap_or_else(|| {
            self.calls.push(Calling { index, ..Default::default() });
            self.calls.len() - 1
        });
        let call = &mut self.calls[at];
        if let Some(id) = id.filter(|_| call.id.is_empty()) {
            call.id = id.to_string();
        }
        let function = &part["function"];
        if let Some(name) = function["name"].as_str().filter(|_| call.name.is_empty()) {
            call.name = name.to_string();
        }
        match &function["arguments"] {
            Value::String(text) => call.arguments.push_str(text),
            Value::Null => {}
            // Some servers send the arguments as the object itself.
            other => call.arguments = other.to_string(),
        }
    }

    /// The words to show now, or nothing to leave what is shown. With no call they are the
    /// words written, a call to show brings its own sentence, and any other call takes them back.
    fn words(&self) -> Option<String> {
        if self.calls.is_empty() {
            return Some(shown(&self.content));
        }
        if self.calls.iter().any(|call| !call.name.is_empty() && call.name != SHOW) {
            return Some(String::new());
        }
        let show = self.calls.iter().find(|call| call.name == SHOW)?;
        written_string(&show.arguments, "say").map(|say| say.trim().to_string()).filter(|say| !say.is_empty())
    }

    /// Tells the TV the words so far, when they are not what it was last told.
    fn tell(&mut self) {
        let Some(mut words) = self.words() else { return };
        // The TV takes only so many bytes, so words past them change nothing it shows.
        let mut end = words.len().min(sdk::SAID_BYTES);
        while !words.is_char_boundary(end) {
            end -= 1;
        }
        words.truncate(end);
        if words != self.said {
            host::say(&words);
            self.said = words;
        }
    }

    /// Whether the words have run far past what an answer holds, with no call begun.
    fn runs_on(&self) -> bool {
        self.calls.is_empty() && shown(&self.content).chars().count() > WORDS_READ
    }

    /// The reply the events came to, or nothing when they brought neither words nor a call.
    fn reply(self) -> Option<ChatReply> {
        if self.failed {
            return None;
        }
        let text = without_thinking(&self.content);
        let text = if self.cut { whole_sentences(&text) } else { text };
        let calls: Vec<ChatCall> = self
            .calls
            .into_iter()
            .enumerate()
            .filter(|(_, call)| !call.name.is_empty())
            .map(|(n, call)| ChatCall { id: if call.id.is_empty() { format!("call_{n}") } else { call.id }, name: call.name, arguments: if call.arguments.trim().is_empty() { "{}".to_string() } else { call.arguments } })
            .collect();
        (!text.is_empty() || !calls.is_empty()).then_some(ChatReply { text, calls, model: self.model })
    }
}

/// The words to show of an answer still being written: none of what the model writes to
/// itself, finished or not, and not the start of a tag that the next part may finish.
fn shown(content: &str) -> String {
    let mut words = without_thinking(content);
    if let Some(at) = words.rfind('<').filter(|at| "<think>".starts_with(&words[*at..])) {
        words.truncate(at);
    }
    words.trim().to_string()
}

/// The first [WORDS_READ] characters of `text`, ended where their last whole sentence ends,
/// or failing that their last whole word.
fn whole_sentences(text: &str) -> String {
    let limit = text.char_indices().nth(WORDS_READ).map_or(text.len(), |(at, _)| at);
    let kept = &text[..limit];
    let ends = |c: char, next: Option<char>| "。！？".contains(c) || (".!?…".contains(c) && next.is_none_or(char::is_whitespace));
    let sentence = kept.char_indices().filter(|(at, c)| ends(*c, text[at + c.len_utf8()..].chars().next())).map(|(at, c)| at + c.len_utf8()).last();
    let end = sentence.or_else(|| kept.rfind(char::is_whitespace)).unwrap_or(limit);
    text[..end].trim().to_string()
}

/// The value of the string `key` of a JSON object whose text may stop anywhere, as far as it
/// is written. Nothing until the value's opening quote has come.
fn written_string(json: &str, key: &str) -> Option<String> {
    let mut chars = json.chars().peekable();
    let (mut depth, mut named, mut value) = (0, None, false);
    while let Some(c) = chars.next() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            ':' if depth == 1 => value = true,
            ',' if depth == 1 => (named, value) = (None, false),
            '"' => {
                let (text, closed) = string_so_far(&mut chars);
                if depth != 1 {
                    continue;
                }
                if !value {
                    named = closed.then_some(text);
                } else if named.as_deref() == Some(key) {
                    return Some(text);
                }
            }
            _ => {}
        }
    }
    None
}

/// Reads a JSON string whose opening quote has been read, and says whether it closed. An
/// escape that is not whole yet is left out.
fn string_so_far(chars: &mut std::iter::Peekable<std::str::Chars>) -> (String, bool) {
    let mut text = String::new();
    let hex = |chars: &mut std::iter::Peekable<std::str::Chars>| -> Option<u32> {
        let digits: String = chars.by_ref().take(4).collect();
        if digits.len() == 4 { u32::from_str_radix(&digits, 16).ok() } else { None }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => return (text, true),
            '\\' => {
                let Some(escaped) = chars.next() else { break };
                match escaped {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    'r' => text.push('\r'),
                    'b' => text.push('\u{8}'),
                    'f' => text.push('\u{c}'),
                    'u' => {
                        let Some(high) = hex(chars) else { break };
                        if !(0xD800..0xDC00).contains(&high) {
                            text.push(char::from_u32(high).unwrap_or('\u{FFFD}'));
                            continue;
                        }
                        // Half of a pair waits for its other half.
                        if chars.next() != Some('\\') || chars.next() != Some('u') {
                            break;
                        }
                        let Some(low) = hex(chars) else { break };
                        let pair = (0xDC00..0xE000).contains(&low).then(|| 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00));
                        text.push(pair.and_then(char::from_u32).unwrap_or('\u{FFFD}'));
                    }
                    other => text.push(other),
                }
            }
            c => text.push(c),
        }
    }
    (text, false)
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
        unreadable(base)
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
    host::fetch(request).map_err(|why| unanswered(&why, base))
}

/// What to say of a server that gave no answer, or stopped part way through one, for `why`.
fn unanswered(why: &str, base: &str) -> String {
    sdk::warn!("{why}");
    // A server that took the question and then kept quiet is most often still loading its model.
    if host::is_slow(why) || why == host::BUDGET_SPENT {
        t!("The AI model's server at {address} took too long to answer. It may still be loading the model. Try again in a moment.", address = sdk::address(base))
    } else {
        t!("The AI model's server didn't answer at {address}. Check that it is running, then try again.", address = sdk::address(base))
    }
}

/// What to say of an answer that cannot be read.
fn unreadable(base: &str) -> String {
    t!("The AI model at {address} sent an answer this plugin can't read.", address = sdk::address(base))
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

/// The request as the chat API reads it, asking for the answer as it is written when `stream`.
fn body_for(model: &str, request: &ChatRequest, stream: bool) -> Value {
    let messages: Vec<Value> = request.messages.iter().map(message).collect();
    let mut body = json!({ "model": model, "messages": messages, "stream": stream });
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
        let body = body_for("small", &request, false);
        assert_eq!(body["model"], "small");
        assert_eq!((&body["stream"], &body_for("small", &request, true)["stream"]), (&json!(false), &json!(true)));
        assert_eq!(body["messages"][0], json!({ "role": "system", "content": "Be brief." }));
        assert_eq!(body["messages"][2]["content"], Value::Null);
        assert_eq!(body["messages"][2]["tool_calls"][0], json!({ "id": "c1", "type": "function", "function": { "name": "find", "arguments": r#"{"query":"new"}"# } }));
        assert_eq!(body["messages"][3], json!({ "role": "tool", "tool_call_id": "c1", "content": "[]" }));
        assert_eq!(body["tools"][0]["function"]["name"], "find");
        assert!(body_for("small", &ChatRequest::default(), false).get("tools").is_none(), "no tools, no list of them");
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

    const CHAT: &str = "http://nas:11434/v1/chat/completions";

    /// A body of events as a server writes them, one for each of `events`, then the end.
    fn written(events: &[Value]) -> sdk::HttpResponse {
        let body: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
        sdk::HttpResponse { status: 200, body: format!("{body}data: [DONE]\n\n"), ..Default::default() }
    }

    /// An event that brings more words.
    fn words(text: &str) -> Value {
        json!({ "model": "m", "choices": [{ "index": 0, "delta": { "content": text } }] })
    }

    /// An event that brings part of the call at `index`.
    fn call(index: u64, id: Option<&str>, name: Option<&str>, arguments: &str) -> Value {
        let mut function = json!({ "arguments": arguments });
        if let Some(name) = name {
            function["name"] = json!(name);
        }
        let mut call = json!({ "index": index, "function": function });
        if let Some(id) = id {
            call["id"] = json!(id);
        }
        json!({ "model": "m", "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] })
    }

    fn whole(text: &str) -> sdk::HttpResponse {
        sdk::HttpResponse { status: 200, body: json!({ "model": "m", "choices": [{ "message": { "content": text } }] }).to_string(), ..Default::default() }
    }

    fn refused(status: u16, message: &str) -> sdk::HttpResponse {
        sdk::HttpResponse { status, body: json!({ "error": { "message": message } }).to_string(), ..Default::default() }
    }

    fn asked() -> Result<ChatReply, String> {
        <Ai as sdk::Plugin>::chat(&ChatRequest { messages: vec![ChatMessage { text: "Hi".into(), ..Default::default() }], ..Default::default() })
    }

    /// Whether each request the plugin made asked for the answer as it is written.
    fn streamed(tv: &sdk::testing::Host) -> Vec<bool> {
        tv.requests().iter().map(|request| serde_json::from_str::<Value>(request.body.as_deref().unwrap_or("{}")).unwrap()["stream"] == true).collect()
    }

    #[test]
    fn an_answer_is_told_to_the_tv_as_it_is_written() {
        let tv = sdk::testing::Host::of::<Ai>();
        let events = [json!({ "model": "m", "choices": [{ "delta": { "role": "assistant", "content": "" } }] }), words("<think>They ask"), words(" how warm.</think>\n"), words("It is "), words("14 °C"), words(" outside. <"), words("3")];
        tv.set("address", "http://nas:11434").set("model", "llama3").answer_with("POST", CHAT, written(&events));
        let answer = ChatReply { text: "It is 14 °C outside. <3".into(), calls: vec![], model: Some("m".into()) };
        // A byte at a time, every event ends in a read of its own, and the TV is told after each
        // that changed the words: never the thinking, and no tag that is only half there.
        tv.pieces_of(1);
        assert_eq!(asked(), Ok(answer.clone()));
        assert_eq!(tv.said(), ["It is", "It is 14 °C", "It is 14 °C outside.", "It is 14 °C outside. <3"]);
        assert_eq!(streamed(&tv), [true]);
        // However the body is cut the answer is the same, and so is the last the TV is told.
        for size in [3, 50, 4096] {
            tv.pieces_of(size);
            assert_eq!(asked(), Ok(answer.clone()), "in pieces of {size}");
            assert_eq!(tv.said().last().map(String::as_str), Some("It is 14 °C outside. <3"));
        }
        // An older Lounge hands the body over whole once it has ended, and the answer is the same.
        let before = tv.said().len();
        tv.whole_answers();
        assert_eq!(asked(), Ok(answer));
        assert_eq!(tv.said()[before..], ["It is 14 °C outside. <3"]);
    }

    #[test]
    fn calls_written_in_parts_are_put_together() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").pieces_of(1);
        let find = ChatCall { id: "c1".into(), name: "find".into(), arguments: r#"{"query":"x"}"#.into() };
        let whole_calls = json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "find", "arguments": { "query": "x" } } }] } }] });
        tv.answer_with("POST", CHAT, written(&[call(0, Some("c1"), Some("find"), ""), call(0, None, None, r#"{"que"#), call(0, None, None, r#"ry":"x"}"#), call(1, None, Some("about"), "")]))
            .answer_with("POST", CHAT, written(&[words("Let me look."), call(0, Some("c1"), Some("find"), r#"{"query":"x"}"#)]))
            .answer_with("POST", CHAT, written(&[whole_calls.clone(), whole_calls.to_string().replace(r#""a""#, r#""b""#).replace("find", "volume").parse().unwrap()]));
        // A call with no id gets one, and one with no arguments an empty object.
        let about = ChatCall { id: "call_1".into(), name: "about".into(), arguments: "{}".into() };
        assert_eq!(asked(), Ok(ChatReply { text: String::new(), calls: vec![find.clone(), about], model: Some("m".into()) }));
        // Nothing was shown, so there is nothing to take back.
        assert!(tv.said().is_empty());
        // Words written before a call are taken back once it begins, and still come with the answer.
        assert_eq!(asked(), Ok(ChatReply { text: "Let me look.".into(), calls: vec![find.clone()], model: Some("m".into()) }));
        assert_eq!(tv.said(), ["Let me look.", ""]);
        // A server that numbers every call 0 tells them apart by their ids, and one may send
        // the arguments as the object itself.
        let reply = asked().unwrap();
        assert_eq!(reply.calls, [ChatCall { id: "a".into(), ..find.clone() }, ChatCall { id: "b".into(), name: "volume".into(), ..find }]);
        // With no name from the server, the model is the one that was asked.
        assert_eq!(reply.model.as_deref(), Some("llama3"));
    }

    #[test]
    fn calls_with_no_id_at_one_place_stay_apart() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").pieces_of(1);
        let open = |id: &str, arguments: &str| ChatCall { id: id.into(), name: "open".into(), arguments: arguments.into() };
        // Two whole calls sent with no id and the same place are two calls, as in a whole answer.
        tv.answer_with("POST", CHAT, written(&[call(0, None, Some("open"), r#"{"id":"r1"}"#), call(0, None, Some("open"), r#"{"id":"r2"}"#)]));
        // A server that says the name again with every part of one call is still writing one call.
        tv.answer_with("POST", CHAT, written(&[call(0, None, Some("open"), ""), call(0, None, Some("open"), r#"{"id":"#), call(0, None, Some("open"), r#""r1"}"#)]));
        assert_eq!(asked().unwrap().calls, [open("call_0", r#"{"id":"r1"}"#), open("call_1", r#"{"id":"r2"}"#)]);
        assert_eq!(asked().unwrap().calls, [open("call_0", r#"{"id":"r1"}"#)]);
    }

    #[test]
    fn the_sentence_of_a_call_to_show_is_told_as_it_is_written() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").pieces_of(1);
        let parts = [r#"{"ids":["r1","r2"],"s"#, r#"ay":""#, r#"Two \"g"#, r#"ood\" films\nfor"#, r#" tonight \ud83c"#, r#"\udf7f."}"#];
        let mut events = vec![words("Here."), call(0, Some("c1"), Some("show"), "")];
        events.extend(parts.iter().map(|part| call(0, None, None, part)));
        tv.answer_with("POST", CHAT, written(&events)).answer_with("POST", CHAT, written(&[call(0, Some("c1"), Some("show"), r#"{"say":"Here they are."#), call(1, Some("c2"), Some("volume"), "{}")]));
        let reply = asked().unwrap();
        assert_eq!(reply.calls, [ChatCall { id: "c1".into(), name: "show".into(), arguments: parts.concat() }]);
        // What was shown stays until the sentence has begun, and half of an escape is held back.
        assert_eq!(tv.said(), ["Here.", "Two \"g", "Two \"good\" films\nfor", "Two \"good\" films\nfor tonight", "Two \"good\" films\nfor tonight 🍿."]);
        // A call beside it that does something else takes the words back.
        let before = tv.said().len();
        assert_eq!(asked().unwrap().calls.len(), 2);
        assert_eq!(tv.said()[before..], ["Here they are.", ""]);
    }

    #[test]
    fn a_string_of_a_call_is_read_as_far_as_it_is_written() {
        let say = |json: &str| written_string(json, "say");
        assert_eq!(say(""), None);
        assert_eq!(say(r#"{"say"#), None);
        assert_eq!(say(r#"{"say":"#), None);
        assert_eq!(say(r#"{"say": ""#).as_deref(), Some(""));
        assert_eq!(say(r#"{"say": "Two fi"#).as_deref(), Some("Two fi"));
        assert_eq!(say(r#"{"say":"Done.","ids":["#).as_deref(), Some("Done."));
        // Only the object's own key counts, wherever it stands, and not a value that reads like it.
        assert_eq!(say(r#"{"ids":["say","r1"],"note":{"say":"inner"},"other":"say","say":"Ou"#).as_deref(), Some("Ou"));
        assert_eq!(say(r#"{"note":"say","count":2"#), None);
        // An escape counts once it is whole.
        assert_eq!(say(r#"{"say":"a\"#).as_deref(), Some("a"));
        assert_eq!(say(r#"{"say":"a\\b\/c\u00e9\u00"#).as_deref(), Some("a\\b/cé"));
        assert_eq!(say(r#"{"say":"x\ud83c"#).as_deref(), Some("x"));
        assert_eq!(say(r#"{"say":"x\ud83c\udf7f!"#).as_deref(), Some("x🍿!"));
    }

    #[test]
    fn an_answer_that_runs_on_is_cut_at_its_last_whole_sentence() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").pieces_of(200);
        let sentences: Vec<Value> = (0..200).map(|n| words(&format!("Sentence {n} goes on. "))).collect();
        let long = format!("<think>{}</think>{}", "hm ".repeat(1_000), "A word. ".repeat(90));
        tv.answer_with("POST", CHAT, written(&sentences)).answer_with("POST", CHAT, written(&[words(&long)]));
        let reply = asked().unwrap();
        assert!(reply.text.starts_with("Sentence 0 goes on. Sentence 1 goes on.") && reply.text.ends_with(" goes on."), "{}", reply.text);
        assert!((700..=WORDS_READ).contains(&reply.text.chars().count()), "{}", reply.text.chars().count());
        // Reading stopped there: the TV was never told of the sentences after.
        assert!(!tv.said().iter().any(|said| said.contains("Sentence 199")));
        assert_eq!(streamed(&tv), [true]);
        // One within the length is left whole, and thinking does not count toward it.
        assert_eq!(asked().unwrap().text, "A word. ".repeat(90).trim());
        // With no sentence to end at, the last whole word ends it.
        assert_eq!(whole_sentences(&"word ".repeat(400)).chars().count(), 799);
        assert_eq!(whole_sentences("It is 3.5 degrees. And then"), "It is 3.5 degrees.");
        assert_eq!(whole_sentences("今日は晴れです。明日は"), "今日は晴れです。");
    }

    #[test]
    fn a_server_that_will_not_write_as_it_goes_is_asked_for_the_whole_answer() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3");
        // A refusal that names streaming is followed by the same question asked whole, once.
        tv.answer_with("POST", CHAT, refused(400, "Streaming is not supported for this model.")).answer_with("POST", CHAT, whole("Hello."));
        // A server that takes no notice and answers whole is read as it answered.
        tv.answer_with("POST", CHAT, whole("Hello again."));
        // Events that bring nothing but thinking are followed by the whole answer too.
        tv.answer_with("POST", CHAT, written(&[words("<think>hm</think>")])).answer_with("POST", CHAT, whole("Sunny."));
        tv.answer_with("POST", CHAT, written(&[words("<think>hm</think>")])).answer_with("POST", CHAT, whole(""));
        assert_eq!(asked().unwrap().text, "Hello.");
        assert_eq!(streamed(&tv), [true, false]);
        assert_eq!(asked().unwrap().text, "Hello again.");
        assert_eq!(streamed(&tv), [true, false, true]);
        assert_eq!(asked().unwrap().text, "Sunny.");
        assert_eq!(streamed(&tv), [true, false, true, true, false]);
        // What the whole answer comes to is the answer, here that there is none.
        assert_eq!(asked().unwrap_err(), "The AI model answered with nothing. Ask again in other words.");
        assert_eq!(tv.requests().len(), 7);
    }

    #[test]
    fn only_a_refusal_of_writing_as_it_goes_is_asked_again() {
        for body in [r#"{"error":"stream must be false with tools"}"#, r#"{"error":{"message":"Streaming is not supported."}}"#, r#"{"detail":"streamed responses are off","param":"stream_options"}"#] {
            assert!(refuses_writing(400, body) && refuses_writing(422, body), "{body}");
            // A server that is busy, or has no such address, is not refusing how the question was put.
            assert!(![401, 404, 429, 500, 503].iter().any(|status| refuses_writing(*status, body)), "{body}");
        }
        // The word has to stand by itself, whatever the model is called.
        for body in [r#"{"error":{"message":"Provider returned error: rate-limited upstream"}}"#, r#"{"error":{"message":"model 'livestream-7b' is loading"}}"#, r#"{"error":"am is not a model: mainstream only"}"#] {
            assert!(!refuses_writing(400, body), "{body}");
        }
        // A busy server that happens to say the word is asked once and its own sentence said.
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "am");
        tv.answer_with("POST", CHAT, refused(429, "Rate-limited upstream. The stream of requests is too fast.")).answer_with("POST", CHAT, whole("Never asked for."));
        assert_eq!(asked().unwrap_err(), "The AI model's server at nas:11434/v1 is taking no more questions for now. Try again in a while.");
        assert_eq!(streamed(&tv), [true]);
    }

    #[test]
    fn an_answer_that_fails_as_it_is_written_says_what_a_whole_one_would() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").pieces_of(1);
        // An error sent in place of the rest takes back what was shown, and the whole answer says why.
        let failed = json!({ "error": { "message": "llama3 does not support tools", "code": 400 } });
        tv.answer_with("POST", CHAT, written(&[words("One mo"), failed])).answer_with("POST", CHAT, refused(400, "llama3 does not support tools"));
        let both = json!({ "error": { "message": "Provider returned error", "code": 502 }, "choices": [{ "index": 0, "delta": { "content": " boy who" }, "finish_reason": "error" }] });
        tv.answer_with("POST", CHAT, written(&[words("The film is about a"), both])).answer_with("POST", CHAT, refused(502, "Provider returned error"));
        let refusals = [
            (401, "The AI model's server at nas:11434/v1 didn't accept the API key. Check it in the plugin's settings."),
            (429, "The AI model's server at nas:11434/v1 is taking no more questions for now. Try again in a while."),
            (500, "The AI model's server at nas:11434/v1 answered with error 500. Check the server, then try again."),
            (400, "The server at nas:11434/v1 wouldn't take a question for llama3. Try another model in the plugin's settings."),
        ];
        for (status, _) in refusals {
            tv.answer_with("POST", CHAT, refused(status, "No."));
        }
        let answer = written(&[words("It is 14 degrees outside.")]);
        tv.answer_with("POST", CHAT, answer.clone()).answer_with("POST", CHAT, answer);
        tv.answer_with("POST", CHAT, sdk::HttpResponse { status: 200, body: "<html>".into(), ..Default::default() });
        assert_eq!(asked().unwrap_err(), "The model llama3 can't use the tools Ask AI needs. Choose another model in the plugin's settings.");
        assert_eq!((tv.said(), streamed(&tv)), (vec!["One mo".to_string(), String::new()], vec![true, false]));
        // An error that comes with words in the same event is an error all the same.
        assert_eq!(asked().unwrap_err(), "The AI model's server at nas:11434/v1 answered with error 502. Check the server, then try again.");
        assert_eq!(tv.said()[2..], ["The film is about a", ""]);
        // What a server refuses with is said as before, with nothing asked twice.
        for (status, said) in refusals {
            let before = tv.requests().len();
            assert_eq!(asked().unwrap_err(), said);
            assert_eq!(tv.requests().len(), before + 1, "{status}");
        }
        // An answer that stops arriving is slow when the wait ran out, and gone otherwise.
        tv.stop_pieces_after(60, sdk::testing::SPENT);
        assert_eq!(asked().unwrap_err(), "The AI model's server at nas:11434/v1 took too long to answer. It may still be loading the model. Try again in a moment.");
        tv.stop_pieces_after(60, "Nothing answered at http://nas:11434/v1/chat/completions. Check that it is on and reachable, then try again.");
        assert_eq!(asked().unwrap_err(), "The AI model's server didn't answer at nas:11434/v1. Check that it is running, then try again.");
        // A body with no events in it is no answer, and neither is what the whole one then holds.
        assert_eq!(asked().unwrap_err(), "The AI model at nas:11434/v1 sent an answer this plugin can't read.");
    }

    #[test]
    fn the_wait_for_an_answer_is_one_wait_however_it_is_asked() {
        let tv = sdk::testing::Host::of::<Ai>();
        tv.set("address", "http://nas:11434").set("model", "llama3").at(1_000_000);
        assert_eq!(left_ms(1_000_000, "http://nas:11434/v1"), Ok(ANSWER_MS));
        assert_eq!(left_ms(1_000_000 - 45_000, "http://nas:11434/v1"), Ok(15_000));
        let slow = "The AI model's server at nas:11434/v1 took too long to answer. It may still be loading the model. Try again in a moment.";
        assert_eq!(left_ms(1_000_000 - 60_000, "http://nas:11434/v1").unwrap_err(), slow);
        // The whole answer asked for after a refusal waits the same as the first asking, less
        // what has gone by, which here is nothing.
        tv.answer_with("POST", CHAT, refused(400, "stream is not supported")).answer_with("POST", CHAT, whole("Hello."));
        assert!(asked().is_ok());
        assert_eq!(tv.requests().iter().map(|request| request.timeout_ms).collect::<Vec<_>>(), [ANSWER_MS, ANSWER_MS]);
    }

    #[test]
    fn events_are_read_whatever_stands_between_them() {
        let read = |body: &str| match read_written(&mut body.as_bytes(), "http://nas:11434/v1", 0).unwrap() {
            Read::Reply(reply) => Some(reply.text),
            Read::Whole(_) | Read::Nothing => None,
        };
        let event = words("Hello.");
        // Comments, other fields, line ends of either kind, and no space after the colon.
        assert_eq!(read(&format!(": keep-alive\r\n\r\nevent: message\r\nid: 1\r\ndata:{event}\r\n\r\ndata: [DONE]\r\n\r\n")).as_deref(), Some("Hello."));
        // A body that ends with no end said, even with no line end, is read to where it stops.
        assert_eq!(read(&format!("data: {event}")).as_deref(), Some("Hello."));
        // What follows the end is not read, and a line that is no JSON is passed over.
        assert_eq!(read(&format!("data: {event}\n\ndata: not json\n\ndata: [DONE]\n\ndata: {event}\n\n")).as_deref(), Some("Hello."));
        assert_eq!(read("data: [DONE]\n\n"), None);
        assert!(matches!(read_written(&mut " {\"choices\":[]}".as_bytes(), "http://nas:11434/v1", 0), Ok(Read::Whole(body)) if body.contains("choices")));
    }

    #[test]
    fn words_still_being_written_show_no_thinking_and_no_half_tag() {
        assert_eq!(shown("Plain words"), "Plain words");
        assert_eq!(shown("<think>never closed, so far"), "");
        assert_eq!(shown("<think>a</think> One. <thi"), "One.");
        assert_eq!(shown("One. <"), "One.");
        assert_eq!(shown("One < two"), "One < two");
        assert_eq!(shown("<think>a</think>One.</thi"), "One.</thi");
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

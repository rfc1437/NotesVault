//! An endpoint for tests: a listener on this machine that answers each request with what
//! the test wrote for it, in the order the requests come, and keeps what it was asked. No
//! test reaches the network.
//!
//! The answers are written in the two wire formats as their makers document them
//! (`openai`, `anthropic`): streams of server-sent events, and the lists of models.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// A piece of a streamed answer.
pub enum Part {
    /// these bytes are sent
    Send(String),
    /// nothing more is sent until the test lets it go on (`Stub::release`), or the one who
    /// asked is gone (`Stub::closed`)
    Hold,
}

/// What a request is answered with.
pub enum Reply {
    /// a status and a JSON body
    Json(u16, Value),
    /// a stream of server-sent events, in pieces
    Stream(Vec<Part>),
    /// no answer: the connection is closed, as by a server that is down behind its address
    Hangup,
}

impl Reply {
    /// A stream sent in one piece.
    pub fn stream(events: String) -> Reply {
        Reply::Stream(vec![Part::Send(events)])
    }
}

/// A request as it arrived.
#[derive(Clone, Debug)]
pub struct Asked {
    pub method: String,
    pub path: String,
    /// its headers, the names in lower case
    pub headers: Vec<(String, String)>,
    /// its body, where that is JSON
    pub body: Value,
}

impl Asked {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

struct Shared {
    replies: Mutex<VecDeque<Reply>>,
    asked: Mutex<Vec<Asked>>,
    /// one message for every `Part::Hold` that may go on
    go: Mutex<Receiver<()>>,
    /// told once for every request whose asker went away while it was held
    closed: Mutex<Sender<()>>,
    over: AtomicBool,
}

/// The endpoint. Gone with the value.
pub struct Stub {
    /// where it listens: `http://127.0.0.1:<port>`
    pub url: String,
    shared: Arc<Shared>,
    go: Sender<()>,
    closed: Receiver<()>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Stub {
    /// An endpoint that answers the requests to come with `replies`, one each, in order; a
    /// request beyond them is answered with an error.
    pub fn start(replies: Vec<Reply>) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on this machine");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let (go, gone) = channel();
        let (closed_tx, closed) = channel();
        let shared = Arc::new(Shared {
            replies: Mutex::new(replies.into()),
            asked: Mutex::new(vec![]),
            go: Mutex::new(gone),
            closed: Mutex::new(closed_tx),
            over: AtomicBool::new(false),
        });
        let served = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if served.over.load(Ordering::SeqCst) {
                    return;
                }
                let (Ok(stream), served) = (stream, served.clone()) else {
                    continue;
                };
                std::thread::spawn(move || {
                    let _ = serve(stream, &served);
                });
            }
        });
        Stub {
            url,
            shared,
            go,
            closed,
        }
    }

    /// The requests that arrived so far.
    pub fn asked(&self) -> Vec<Asked> {
        lock(&self.shared.asked).clone()
    }

    /// A stream that is held goes on.
    pub fn release(&self) {
        let _ = self.go.send(());
    }

    /// Wait until the asker of a held stream went away: true where it did within `within`
    /// (a bound for a test that would hang otherwise, not a time it depends on).
    pub fn closed(&self, within: Duration) -> bool {
        self.closed.recv_timeout(within).is_ok()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::SeqCst);
        // (the listener waits for a connection: this is its last)
        let _ = TcpStream::connect(self.url.trim_start_matches("http://"));
    }
}

fn serve(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut first = line.split_whitespace();
    let (Some(method), Some(path)) = (
        first.next().map(str::to_string),
        first.next().map(str::to_string),
    ) else {
        return Ok(());
    };
    let mut headers = vec![];
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        headers.push((name.trim().to_lowercase(), value.trim().to_string()));
    }
    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    lock(&shared.asked).push(Asked {
        method,
        path,
        headers,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    });
    let reply = lock(&shared.replies).pop_front().unwrap_or_else(|| {
        Reply::Json(
            500,
            json!({"error": {"message": "the test wrote no answer for this request"}}),
        )
    });
    match reply {
        Reply::Hangup => return Ok(()),
        Reply::Json(status, body) => {
            let body = body.to_string();
            write!(
                stream,
                "HTTP/1.1 {status} Stub\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
        }
        Reply::Stream(parts) => {
            // (no length: the stream ends where the connection does)
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
            )?;
            stream.flush()?;
            for part in parts {
                match part {
                    Part::Send(text) => {
                        stream.write_all(text.as_bytes())?;
                        stream.flush()?;
                    }
                    Part::Hold => {
                        if !held(&mut stream, shared)? {
                            let _ = lock(&shared.closed).send(());
                            return Ok(());
                        }
                    }
                }
            }
        }
    }
    stream.flush()
}

/// Wait until the test lets the stream go on (true), or its asker is gone (false).
fn held(stream: &mut TcpStream, shared: &Shared) -> std::io::Result<bool> {
    stream.set_read_timeout(Some(Duration::from_millis(10)))?;
    loop {
        if lock(&shared.go).try_recv().is_ok() {
            return Ok(true);
        }
        if shared.over.load(Ordering::SeqCst) {
            return Ok(false);
        }
        // (an asker that is there sends nothing more, and one that left reads as the end)
        match stream.read(&mut [0; 16]) {
            Ok(0) => return Ok(false),
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return Ok(false),
        }
    }
}

/// Answers as an endpoint that speaks OpenAI's chat completions gives them.
pub mod openai {
    use super::*;

    fn chunk(delta: Value, finish: Value) -> String {
        format!(
            "data: {}\n\n",
            json!({"id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1, "model": "stub", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        )
    }

    /// The start of an answer.
    pub fn open() -> String {
        chunk(json!({"role": "assistant", "content": ""}), Value::Null)
    }

    /// The answer grows by `text`.
    pub fn text(text: &str) -> String {
        chunk(json!({"content": text}), Value::Null)
    }

    /// The model calls the tool `name` with `args`, as call `index` of this answer; the
    /// arguments come in two pieces, as servers send them.
    pub fn call(index: usize, id: &str, name: &str, args: &Value) -> String {
        let args = args.to_string();
        let (a, b) = args.split_at(args.len() / 2);
        let piece = |f: Value, id: Option<&str>| {
            let mut call = json!({"index": index, "function": f});
            if let Some(id) = id {
                call["id"] = id.into();
                call["type"] = "function".into();
            }
            chunk(json!({"tool_calls": [call]}), Value::Null)
        };
        piece(json!({"name": name, "arguments": ""}), Some(id))
            + &piece(json!({"arguments": a}), None)
            + &piece(json!({"arguments": b}), None)
    }

    /// The end of an answer: why it ended (`stop`, `tool_calls`), and what it took.
    pub fn close(reason: &str, input: u64, output: u64) -> String {
        let usage = json!({"id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1, "model": "stub", "choices": [], "usage": {"prompt_tokens": input, "completion_tokens": output, "total_tokens": input + output}});
        format!(
            "{}data: {usage}\n\ndata: [DONE]\n\n",
            chunk(json!({}), reason.into())
        )
    }

    /// The end of an answer from a server that tells nothing of what it took.
    pub fn close_uncounted(reason: &str) -> String {
        format!("{}data: [DONE]\n\n", chunk(json!({}), reason.into()))
    }

    /// An answer that is not streamed: `text`, whole.
    pub fn whole(text: &str) -> Value {
        json!({"id": "chatcmpl-2", "object": "chat.completion", "created": 1, "model": "stub", "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 20, "completion_tokens": 5, "total_tokens": 25}})
    }

    /// The list of models, as `GET /models` gives it; `context` where the server tells one.
    pub fn models(models: &[(&str, Option<u32>)]) -> Value {
        let data: Vec<Value> = models
            .iter()
            .map(|(id, context)| {
                let mut m = json!({"id": id, "object": "model", "created": 1, "owned_by": "stub"});
                if let Some(c) = context {
                    m["context_length"] = (*c).into();
                }
                m
            })
            .collect();
        json!({"object": "list", "data": data})
    }
}

/// Answers as an endpoint that speaks Anthropic's messages gives them.
pub mod anthropic {
    use super::*;

    fn event(name: &str, data: Value) -> String {
        format!("event: {name}\ndata: {data}\n\n")
    }

    /// The start of an answer, which took `input` tokens to ask.
    pub fn open(input: u64) -> String {
        event(
            "message_start",
            json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "model": "stub", "content": [], "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": input, "output_tokens": 1}}}),
        )
    }

    /// Block `index` of the answer is text, sent in the pieces `texts`.
    pub fn text(index: usize, texts: &[&str]) -> String {
        let mut out = event(
            "content_block_start",
            json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}),
        );
        for t in texts {
            out += &event(
                "content_block_delta",
                json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": t}}),
            );
        }
        out + &event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": index}),
        )
    }

    /// Block `index` of the answer calls the tool `name` with `args`, which come in two pieces.
    pub fn call(index: usize, id: &str, name: &str, args: &Value) -> String {
        let args = args.to_string();
        let (a, b) = args.split_at(args.len() / 2);
        let mut out = event(
            "content_block_start",
            json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}}),
        );
        for piece in [a, b] {
            out += &event(
                "content_block_delta",
                json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": piece}}),
            );
        }
        out + &event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": index}),
        )
    }

    /// The end of an answer: why it ended (`end_turn`, `tool_use`), and what it took to give.
    pub fn close(reason: &str, output: u64) -> String {
        event(
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": reason, "stop_sequence": null}, "usage": {"output_tokens": output}}),
        ) + &event("message_stop", json!({"type": "message_stop"}))
    }

    /// An answer that is not streamed: `text`, whole.
    pub fn whole(text: &str) -> Value {
        json!({"id": "msg_2", "type": "message", "role": "assistant", "model": "stub", "content": [{"type": "text", "text": text}], "stop_reason": "end_turn", "stop_sequence": null, "usage": {"input_tokens": 20, "output_tokens": 5}})
    }

    /// The list of models, as `GET /v1/models` gives it. (It tells no context sizes.)
    pub fn models(models: &[(&str, &str)]) -> Value {
        let data: Vec<Value> = models.iter().map(|(id, name)| json!({"type": "model", "id": id, "display_name": name, "created_at": "2025-01-01T00:00:00Z"})).collect();
        json!({"data": data, "has_more": false, "first_id": data.first().map(|m| m["id"].clone()), "last_id": data.last().map(|m| m["id"].clone())})
    }
}

/// A host of the web for tests (`notes_core::web::Host`): it answers the pages asked for
/// with what the test wrote for them, in the order they are asked, and keeps what it was
/// asked and which of its tickets were let go. Its clones are one host: one goes into the
/// core (`Core::web`), the test looks through another. No page of the web is loaded.
#[derive(Clone, Default)]
pub struct Web(Arc<Mutex<WebState>>);

#[derive(Default)]
struct WebState {
    /// what the next pages asked for are answered with
    pages: VecDeque<Result<notes_core::web::Page, String>>,
    /// what was asked, under its ticket
    asked: Vec<(u64, notes_core::web::Request)>,
    /// the answers that are there and not taken yet
    ready: Vec<(u64, Result<notes_core::web::Page, String>)>,
    /// the tickets let go (`drop_ticket`)
    dropped: Vec<u64>,
    /// what is asked is not answered: it waits, as a page that is slow to load
    held: bool,
}

impl Web {
    /// A host that answers with `pages`, one for each page asked for, in their order.
    pub fn new(pages: Vec<Result<notes_core::web::Page, String>>) -> Web {
        let web = Web::default();
        web.state().pages = pages.into();
        web
    }

    fn state(&self) -> std::sync::MutexGuard<'_, WebState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A page at `url` called `title`, of the text `markdown`.
    pub fn page(url: &str, title: &str, markdown: &str) -> Result<notes_core::web::Page, String> {
        Ok(notes_core::web::Page {
            url: url.into(),
            title: title.into(),
            markdown: markdown.into(),
            shot: None,
        })
    }

    /// What is asked from now on is not answered: it waits, as a page that is slow to load.
    pub fn hold(&self) {
        self.state().held = true;
    }

    /// The addresses asked for, in their order.
    pub fn asked(&self) -> Vec<String> {
        self.state()
            .asked
            .iter()
            .map(|(_, r)| r.url.clone())
            .collect()
    }

    /// What was asked, in its order.
    pub fn requests(&self) -> Vec<notes_core::web::Request> {
        self.state().asked.iter().map(|(_, r)| r.clone()).collect()
    }

    /// The tickets of what was asked, in their order.
    pub fn tickets(&self) -> Vec<u64> {
        self.state().asked.iter().map(|(t, _)| *t).collect()
    }

    /// The tickets let go, in their order.
    pub fn dropped(&self) -> Vec<u64> {
        self.state().dropped.clone()
    }
}

impl notes_core::web::Host for Web {
    fn ask(&mut self, request: notes_core::web::Request) -> u64 {
        let mut s = self.state();
        let ticket = s.asked.len() as u64 + 1;
        s.asked.push((ticket, request));
        if !s.held {
            let page = s
                .pages
                .pop_front()
                .unwrap_or_else(|| Err("the test wrote no page for this".into()));
            s.ready.push((ticket, page));
        }
        ticket
    }

    fn take(&mut self, ticket: u64) -> Option<Result<notes_core::web::Page, String>> {
        let mut s = self.state();
        let at = s.ready.iter().position(|(t, _)| *t == ticket)?;
        Some(s.ready.remove(at).1)
    }

    fn drop_ticket(&mut self, ticket: u64) {
        let mut s = self.state();
        s.ready.retain(|(t, _)| *t != ticket);
        s.dropped.push(ticket);
    }
}

//! The provider for an OpenAI-compatible chat endpoint
//! (`docs/adr/0013-http-narrator-provider.md`). It gives the core the text of an answer, or an
//! error. What a text is worth is for the core to say.

mod config;

use std::{
    io,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use palimpsest_core::narrator::{Answer, Provider, Request};
use serde_json::{Value, json};
use ureq::{Agent, Body, http::Response};

pub use config::Config;

/// The longest body of an answer, in bytes. The core has no limit of its own.
const MOST_BODY: u64 = 1 << 20;

/// A request, and when it came.
type Job = (Request, Instant);

/// The narrator behind an HTTP endpoint. A thread waits for the endpoint, so no call here does.
/// Dropping this does not wait for the thread, which ends with the request that it is in. One that
/// waits behind that is not sent.
pub struct HttpProvider {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
}

impl HttpProvider {
    /// Starts the thread. It opens no connection before the first request.
    pub fn new(config: Config) -> io::Result<Self> {
        let (jobs, waiting) = mpsc::channel();
        let (finished, answers) = mpsc::channel();
        let thread = thread::Builder::new().name("narrator".to_owned());
        thread.spawn(move || work(&config, &waiting, &finished))?;
        Ok(Self { jobs, answers })
    }
}

impl Provider for HttpProvider {
    fn submit(&mut self, request: Request) -> Result<(), String> {
        let job = (request, Instant::now());
        let sent = self.jobs.send(job);
        sent.map_err(|_| "the thread of the provider has ended".to_owned())
    }

    fn poll(&mut self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

fn work(config: &Config, jobs: &Receiver<Job>, answers: &Sender<Answer>) {
    let mut model = config.model.clone();
    while let Ok(job) = jobs.recv() {
        // Only the newest: when the player asks again, the time of the consult before is over.
        let (request, start) = jobs.try_iter().last().unwrap_or(job);
        let consult = request.consult;
        let result = ask(config, &mut model, request, start);
        if answers.send(Answer { consult, result }).is_err() {
            return;
        }
    }
}

/// `model` is empty until the endpoint has said which one it has.
fn ask(
    config: &Config,
    model: &mut String,
    request: Request,
    start: Instant,
) -> Result<String, String> {
    let agent = || agent(config.timeout().saturating_sub(start.elapsed()));
    if model.is_empty() {
        let list = body(agent().get(config.url("models")).call())?;
        let first = list.pointer("/data/0/id").and_then(Value::as_str);
        first
            .ok_or("the endpoint lists no model")?
            .clone_into(model);
    }
    let chat = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": request.system},
            {"role": "user", "content": request.prompt},
        ],
        "max_completion_tokens": config.max_completion_tokens,
        "temperature": 0,
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "proposal", "schema": request.schema},
        },
    });
    let url = config.url("chat/completions");
    let answer = body(agent().post(url).send_json(chat))?;
    let choice = &answer["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("the answer was cut off at max_completion_tokens".to_owned());
    }
    let text = choice["message"]["content"].as_str();
    Ok(text.ok_or("the answer has no text")?.to_owned())
}

/// For one request, which has this time for everything. Each gets a connection of its own: the
/// endpoint may have closed the last one since.
fn agent(time: Duration) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(time))
        // `ureq` takes one from the environment otherwise.
        .proxy(None)
        // A redirect is a status like another, and the prompt goes to no other address.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build()
        .into()
}

/// The JSON in the body of a response.
fn body(response: Result<Response<Body>, ureq::Error>) -> Result<Value, String> {
    let mut response = response.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("the endpoint answered with status {status}"));
    }
    let body = response.body_mut().with_config().limit(MOST_BODY);
    body.read_json().map_err(|error| error.to_string())
}

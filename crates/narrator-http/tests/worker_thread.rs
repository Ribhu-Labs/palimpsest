//! The thread of the provider ends. A file of its own, because it counts the threads of the
//! process: a second test here would make its own.

use std::{
    fs, thread,
    time::{Duration, Instant},
};

use palimpsest_core::narrator::{Provider, Request};
use palimpsest_narrator_http::HttpProvider;
use serde_json::Value;

#[allow(dead_code)]
#[path = "support/server.rs"]
mod server;

use server::{LIMIT, Server, completion};

fn threads() -> usize {
    fs::read_dir("/proc/self/task").unwrap().count()
}

#[test]
fn the_thread_ends_when_the_provider_is_dropped_and_its_request_is_over() {
    let server = Server::start();
    let before = threads();
    for with_request in [false, true] {
        let config = format!("endpoint = \"{}\"\nmodel = \"local\"", server.endpoint());
        let mut provider = HttpProvider::new(toml::from_str(&config).unwrap()).unwrap();
        assert_eq!(threads(), before + 1);
        if with_request {
            let request = Request {
                consult: 1,
                system: String::new(),
                prompt: String::new(),
                schema: Value::Null,
            };
            provider.submit(request).unwrap();
            let open = server.next();
            drop(provider);
            open.answer(200, &completion("x"));
        } else {
            drop(provider);
        }
        let start = Instant::now();
        while threads() > before {
            assert!(start.elapsed() < LIMIT, "the thread is still there");
            thread::sleep(Duration::from_millis(1));
        }
    }
}

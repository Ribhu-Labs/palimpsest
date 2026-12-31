# The HTTP narrator provider

`VISION.md` names the first provider: an OpenAI-compatible HTTP endpoint, the owner's vLLM instance
on the machine that runs the game, with the endpoint and the model as configuration. A10 asks for
the proof against a local test server. The interface, the validator and the fallback are in
[ADR 0011](0011-narrator-interface.md).

The research team made decisions D1 to D8 on 2026-12-22 under AGENTS.md rule 12 (#35), and added to
them in comments there up to 2026-12-25. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

This file has what was decided and why. What the code does is in `crates/narrator-http/src/`, and
the tests of it are in `crates/narrator-http/tests/`. The names below are those of tests in
`provider.rs` there, where no other file is named.

## Decisions

- **D1. A crate of its own,** so that the core has no socket, no HTTP and no thread for the
  narrator, and stays small in the run for x86_64.
- **D2. `ureq` without TLS, on one thread.** The research team tried it (run): 10 crates against 71
  for `reqwest` with `tokio`, and a time limit on the whole request that held. The provider is told
  to use no proxy, because `ureq` would take one from the environment, and a request for this
  machine would leave it (`a_proxy_of_the_environment_is_not_used`).
- **D3. The request asks for the schema with `response_format`,** which is the portable form. vLLM
  took its older `guided_json` out in 0.12.0 (read). The temperature is 0: the narrator is asked
  for a proposal and not for variety. The whole request is in
  `a_request_has_what_the_core_asks_and_the_configuration_and_no_more`.
- **D4. The provider judges the envelope, and the core the text.** What is no complete answer is an
  error, and then the core takes the fallback. An answer that was cut off is one of them, though it
  has a text: half a proposal is none. The cases are in `what_is_no_answer_is_an_error`.
  - **A redirect is an error too.** Else an endpoint could send the prompt on to another address,
    against D7 (`a_redirect_is_not_followed`).
  - **A body has a limit of 1 MiB,** `MOST_BODY`. The core parses an answer whole, in the frame, and
    has no limit of its own, so this is the one that there is
    (`the_body_of_an_answer_has_a_limit`).
- **D5. The configuration is a file `narrator.toml` next to the setting's file.** The game is
  complete without it: then the caller sets no provider.

  | Field | Default | Why |
  | :--- | :--- | :--- |
  | `endpoint` | `http://127.0.0.1:8000/v1` | the owner's instance (`VISION.md`) |
  | `model` | empty: the first one that the endpoint lists | the name of the one model there need not be known |
  | `timeout_ms` | 20000 | less than the 25 s that a consult has in live play (ADR 0011, D5) |
  | `max_completion_tokens` | 512 | a proposal is short |

  - **No connection before the first request.** The client sets the provider for each game that it
    starts or loads ([ADR 0016](0016-client-rendering-and-floating-origin.md#the-rest-of-milestone-1),
    M6), and the demo ships the file. So a session that opens the client in
    `settings/demo/setting.toml` has a provider too, and would otherwise reach for port 8000, which is
    a real model on one machine and nothing on another
    (`there_is_no_connection_before_the_first_request`).
  - **`timeout_ms` is for all that one request of the core causes,** the question for the model
    included. Two limits of 20 s would pass the 25 s
    (`the_time_limit_covers_all_that_a_request_causes`). It counts from `submit`, also for a request
    that has to wait, because the 25 s run from there too
    (`the_time_that_a_request_waits_counts_too`).
  - **After a list that did not come or has no model, the next request asks again.** Else a server
    that starts after the game is never found
    (`without_a_list_of_models_the_request_fails_and_the_next_one_asks_again`).
  - **A field that is not known is a mistake, and so is a 0 for a limit.** A misspelt field would
    otherwise be ignored without a word (`a_mistake_names_the_file_and_the_field` in
    `tests/config.rs`).
  - **The file has the stack that a pack has, and a bound of 64 KiB.** Somebody else may have made
    it, and a short text that is nested deep ended the process, as it did for a pack
    ([ADR 0004](0004-content-pack-format.md), D2). 64 KiB is a first value: a higher one later
    refuses no file that loads today
    (`the_deepest_file_gives_an_error_and_does_not_overflow_the_stack` and
    `no_more_of_a_file_is_read_than_the_bound` in `tests/config.rs`).
  - **The provider crate reads and checks the file with code of its own,** though the core has the
    like for a pack, because nothing of the core becomes public for it (#250, D6).
  - **Only a regular file is read, or a link to one** (#252). Opening a FIFO to read it waits for a
    writer, which may never come, and the file lies next to a setting that somebody else may have
    made. The kind is asked before the file is opened, so a file that is swapped in between is not
    covered (`a_fifo_is_refused_and_so_is_a_link_to_one`, `a_directory_is_refused` and
    `a_link_to_a_regular_file_is_read` in `tests/config.rs`).
- **D6. `http` only.** The first provider is on the same machine, and TLS would bring in a tree of
  crates for cryptography. An `https` endpoint is refused when the file is read, so that nobody
  takes it for a server that does not answer
  (`an_https_endpoint_is_refused_and_the_message_says_so` in `tests/config.rs`).
  - **An endpoint that could lead elsewhere is refused then too.** A typing error in the port must not
    send the prompt to a service that nobody named. A query or a fragment is refused because a path is
    added at the end. The cases are in `an_endpoint_that_could_lead_elsewhere_is_refused` and
    `an_endpoint_has_a_host_and_can_have_a_port_and_a_path`, in `tests/config.rs`.
  - **No API key in milestone 1, and no user or password in the endpoint.** The first provider is on
    the same machine, and plain `http` would show the key. So `api_key` is a field that is not known
    (`a_mistake_names_the_file_and_the_field` there).
- **D7. The endpoint learns what the core asks, and nothing of the machine.** For the completion the
  test named at D3 compares the whole body, and the names and values of the headers. For the question
  for the model, `without_a_model_the_first_one_listed_is_used_and_asked_for_once` compares the names
  of the headers only.
  - **No body of an answer is logged above debug level.** No test shows it; the crate logs nothing
    itself (read).
- **D8. Severity** medium, for the reasons in #35.
- **Of the requests that wait, only the newest is sent.** A player can ask, wait an hour and ask
  again while the first request is still open. The time of an older one is over by then, and a
  player could otherwise pile up requests of 20 s each
  (`of_the_requests_that_wait_only_the_newest_is_sent`).
- **Dropping the provider does not wait for its thread, and a request that waits behind another is not
  sent.** A new game or a load would else stand still for up to 20 s
  (`dropping_the_provider_does_not_wait_and_a_request_that_waits_is_not_sent`, and
  `tests/worker_thread.rs` for the end of the thread).
  - **The request under way runs to its end.** A drop during the question for the model is still
    followed by the one for the completion (run; no test shows it). Accepted for milestone 1: the
    prompt goes to the endpoint that the player chose for it, the answer is thrown away, and
    `timeout_ms` bounds it.
- **Each HTTP request has a connection of its own.** Consults are rare, and a connection that was
  kept may be dead by the next one.

## What A10 relies on

The test `crates/narrator-http/tests/acceptance/a10_http_provider.rs` is the owner's from the merge
on. It proves the third sentence of A10. It needs all of this:

- **the world** of the sample save, `crates/core/tests/fixtures/saves/v1-narrator/setting.toml`,
  with the market and the lamp at one site. ADR 0011, "What A10 relies on", has more of it;
- **the recorded consult,** `crates/core/tests/fixtures/narrator/market-news.json`: the system text,
  the prompt and the schema of the first consult after one teleport to the lamp, and an answer that
  the validator takes. It can be recorded again when the request changes;
- **of the core:**
  - `Setting::load`, `Core::new_game`, `command`, `step`, `pump`, `set_provider`, `entity`, `time`
    and `facts`, and the commands `Teleport` and `ConsultNarrator { market }`;
  - `NarratorConsulted { market }` alone from a consult whose request was taken, and
    `DemandShifted { shift, source }` alone from the `pump` that finds the outcome;
  - `ShiftDemand`, also as the JSON of an answer; `ShiftSource::{Narrator, Fallback}`;
    `NoAnswer::{Failed, Late}`; `MacroFact::{NarratorShift, FallbackShift}`; `AcceptedShift::shift`;
    `Cause::Narrator`, and the rule `narrator-fallback`;
  - `ANSWER_TIME` is more than 100 live steps, and the outcome at the deadline comes from the step
    that reaches it;
- **of the provider:**
  - `HttpProvider::new`, which takes a `Config` and gives a `Result`, and a `Config` that `toml` can
    read, with the four fields of D5 by these names. A field that the test leaves out has a default;
  - with a model in the configuration, the request for the completion comes first: a `POST` to
    `<endpoint>/chat/completions`, with the type `application/json`, a `Content-Length` and a body
    that is not compressed. It has `model`, `messages`, `max_completion_tokens` and `temperature` as
    D3 has them, and may have more. Of `response_format` it needs `type` and `json_schema.schema`,
    and more fields may be there;
  - the text is taken from `choices[0].message.content` of an answer with the status 200 and a
    `finish_reason` of `stop`;
  - `poll` does not wait: 1,400 frames, each with a `pump` and a step, take less than 30 s;
  - a refused connection and a status 500 each give an error within 30 s, though `timeout_ms` is
    60 s: there is no other try;
  - with a `timeout_ms` of 200 a server that does not answer gives an error within 30 s, and not
    before the 200 ms are over;
- **the helper** `crates/narrator-http/tests/support/server.rs`, which is not the owner's: `Server`
  with `start`, `endpoint` and `next`; the fields and `answer` of what `next` gives; `completion`,
  `refusing` and `LIMIT`.

Not looked at: the question for the model, `https`, overlapping requests, the other errors of D4 and
the file on disk. The tests beside the directory have those.

## Considered options

- **`reqwest` with `tokio` (rejected).** Seven times as many crates, for one request at a time.
- **A list of requests that wait, sent in order (rejected).** Each but the newest would be answered
  for a consult that is over, and the core drops such an answer.
- **A longer limit for the second of two requests (rejected),** counted from when it is sent: its
  consult runs since `submit`.
- **Streaming, another try after an error, and a second provider (not in milestone 1).** The next
  consult is another try.

## Consequences

- **Whoever writes `narrator.toml` decides where the prompts go,** and in plain text. It lies next
  to a setting that somebody else may have made.
- **An error for the file quotes none of its lines and no value,** because a secret can be there
  (`an_error_quotes_neither_a_line_nor_an_address_nor_a_model` in `tests/config.rs`). It does quote
  the name of a field that is not known, because a misspelt field has to be found
  (`a_mistake_names_the_file_and_the_field` there).
- **That name is escaped** (#256): raw, a newline in it could draw a false row in the client, a
  bidirectional control could turn a part of the line, and a U+200B could make a wrong name look
  like that of a field (read). `visible` in `src/config.rs` uses `char::escape_debug` of the standard
  library, so the core's API does not grow. It escapes a combining accent too, though that can be
  seen: that is accepted. It does not escape all that looks blank: U+2800, a blank Braille pattern,
  stays (run). Quotes and `\` stay, because messages of the parser have them
  (`what_could_turn_break_or_hide_a_line_is_escaped_in_a_name` and
  `an_ordinary_message_reads_as_before` there).
- A model that the endpoint has named stays until the provider is dropped. If the server then
  changes its model, consults can fail until another provider is set, or `model` is set.
- No test sends a request through a provider made from the demo's file or with the default endpoint.
  A new test keeps to that: port 8000 can be a real model.

## Not verified

- Any real model or server. Whether vLLM honours the schema for the owner's model was read in its
  documentation (0.35.0) and not run.
- Whether 512 tokens and 20 s are enough for a model that reasons before it answers.
- The provider on x86_64, and on a Mac.

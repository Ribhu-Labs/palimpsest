//! The narrator interface: what the core asks, and what may become of an answer
//! (`docs/adr/0011-narrator-interface.md`; AGENTS.md, rule 9).

use std::{
    collections::VecDeque,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    clock::GameTime,
    determinism::{Rng, child_seed},
    fact::{Consult, State},
    market::Market,
    pack::shown,
    path_id::{MOST_SEGMENT, PathId},
    record::RecordType,
    setting::Setting,
};

/// How long the narrator has for an answer, in game time: 10 game minutes. After that the
/// fallback runs.
pub const ANSWER_TIME: GameTime = GameTime(600 * GameTime::SECOND.0);

/// The largest shift that the narrator can propose, in percent, up or down.
pub const MOST_PERCENT: i32 = 20;

/// The ID of the one `narrator_prompt` record that a setting can have.
pub(crate) const PROMPT: &str = "market-news";

/// The most characters in the text of a shift.
pub const MOST_TEXT: usize = 280;

/// The largest shift of the fallback, up or down.
const MOST_FALLBACK: i32 = 10;

/// The name of the rule that makes a shift where the narrator does not.
pub(crate) const FALLBACK: &str = "narrator-fallback";

/// What the request of a consult is. `None` if no pack has the texts for it.
/// `{market}`, `{good}`, `{stock}` and `{price}` in the template are filled in.
pub(crate) fn request(
    setting: &Setting,
    number: u64,
    id: &PathId,
    market: &Market,
) -> Option<Request> {
    let text = |field| prompt(setting, field);
    let prompt = text("request")?
        .replace("{market}", id.as_str())
        .replace("{good}", &market.good)
        .replace("{stock}", &market.stock.to_string())
        .replace("{price}", &market.price.to_string());
    Some(Request {
        consult: number,
        system: text("system")?.to_owned(),
        prompt,
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["market", "percent", "text"],
            "properties": {
                "market": {"type": "string", "enum": [id]},
                "percent": {"type": "integer", "minimum": -MOST_PERCENT, "maximum": MOST_PERCENT},
                "text": {"type": "string", "minLength": 1, "maxLength": MOST_TEXT},
            },
        }),
    })
}

/// A field of the record of the texts.
fn prompt<'a>(setting: &'a Setting, field: &str) -> Option<&'a str> {
    let record = setting.record(RecordType::NarratorPrompt, PROMPT)?;
    record.get(field)?.as_str()
}

/// The proposal in the text of an answer: one JSON object with the fields of a [`ShiftDemand`].
pub(crate) fn parse(text: &str) -> Result<ShiftDemand, Rejection> {
    // `serde` would take a list of the three values too.
    if !text.trim_start().starts_with('{') {
        return Err(Rejection::NoProposal("not a JSON object".to_owned()));
    }
    serde_json::from_str(text).map_err(|error| Rejection::NoProposal(error.to_string()))
}

/// The validator: the one way from a proposal to a fact of the narrator, in a game, a replay and
/// a load. It asks only what follows from the log, up to now: the open consult, and when the
/// narrator last changed the market.
pub(crate) fn validate(
    proposal: ShiftDemand,
    consult: &Consult,
    state: &State,
    now: GameTime,
) -> Result<AcceptedShift, Rejection> {
    let ShiftDemand {
        market,
        percent,
        text,
    } = &proposal;
    if *market != consult.market {
        return Err(Rejection::OtherMarket(market.clone()));
    }
    if !(-MOST_PERCENT..=MOST_PERCENT).contains(percent) {
        return Err(Rejection::Percent(*percent));
    }
    if !is_text(text) {
        return Err(Rejection::Text);
    }
    let day = |time: GameTime| time.0 / GameTime::DAY.0;
    if state
        .narrated(market)
        .is_some_and(|last| day(last) == day(now))
    {
        return Err(Rejection::SameDay);
    }
    Ok(AcceptedShift(proposal))
}

/// What the rule `narrator-fallback` makes of a consult.
pub(crate) fn fallback(setting: &Setting, seed: u64, consult: &Consult) -> ShiftDemand {
    let Consult { number, market, .. } = consult;
    let seed = child_seed(seed, market.as_str(), FALLBACK, &number.to_string());
    let steps = 2 * MOST_FALLBACK as u64 + 1;
    let percent = Rng::from_seed(seed).below(steps) as i32 - MOST_FALLBACK;
    let template = match percent {
        1.. => "fallback_more",
        0 => "fallback_same",
        _ => "fallback_less",
    };
    let good = setting.record(RecordType::Market, market.as_str());
    let good = good.and_then(|record| record.get("good")?.as_str());
    let text = prompt(setting, template)
        .zip(good)
        .map(|(template, good)| fill(template, good, percent));
    ShiftDemand {
        market: market.clone(),
        percent,
        // The packs changed while the consult was open in a save.
        text: text.unwrap_or_else(|| "No news.".to_owned()),
    }
}

/// Whether the rule `narrator-fallback` can have made this of the consult, as far as the log says
/// that.
pub(crate) fn can_be_fallback(shift: &ShiftDemand, consult: &Consult) -> bool {
    shift.market == consult.market
        && (-MOST_FALLBACK..=MOST_FALLBACK).contains(&shift.percent)
        && is_text(&shift.text)
}

/// Whoever answers for the narrator: an HTTP endpoint, or [`FakeProvider`]. Neither call may
/// wait, because the game does. A provider does its waiting somewhere else, and has a time limit
/// of its own for it. The core parses an answer whole, in the frame, so a provider also bounds its
/// size.
///
/// Requests can overlap: when the time for an answer is over, the player can ask again while the
/// provider still works on the first request. The core drops an answer that comes too late, by its
/// number, also if another consult is open then.
pub trait Provider: Send {
    /// Takes a request, or says why it cannot. With an error the fallback runs at once, and an
    /// answer to this request would be dropped.
    fn submit(&mut self, request: Request) -> Result<(), String>;

    /// The next finished answer, once, whichever request it is for. `None` if there is none yet.
    /// Each [`Core::pump`](crate::command::Core::pump) asks once.
    fn poll(&mut self) -> Option<Answer>;
}

/// What the core asks a provider.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The number of the consult's fact. The answer has to have it too.
    pub consult: u64,
    /// What the narrator is told of itself and its world.
    pub system: String,
    pub prompt: String,
    /// The JSON schema of the answer, which is a [`ShiftDemand`].
    pub schema: Value,
}

/// What a provider has for a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub consult: u64,
    /// The text that the narrator gave, or what went wrong.
    pub result: Result<String, String>,
}

/// The one type of a proposal: what a market uses in each tick changes by a percentage. That of
/// its record counts, and a later shift takes the place of this one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftDemand {
    pub market: PathId,
    pub percent: i32,
    /// For the player.
    pub text: String,
}

/// A proposal of the narrator that the validator took. Only the validator makes one of a proposal,
/// so there is no fact of the narrator without it:
///
/// ```compile_fail,E0423
/// use palimpsest_core::narrator::{AcceptedShift, ShiftDemand};
///
/// fn past_the_validator(proposal: ShiftDemand) -> AcceptedShift {
///     AcceptedShift(proposal)
/// }
/// ```
///
/// It cannot be read from a text either:
///
/// ```compile_fail,E0277
/// use palimpsest_core::narrator::AcceptedShift;
///
/// fn past_the_validator(text: &str) -> AcceptedShift {
///     serde_json::from_str(text).unwrap()
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AcceptedShift(ShiftDemand);

impl AcceptedShift {
    pub fn shift(&self) -> &ShiftDemand {
        &self.0
    }
}

/// Who a shift came from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShiftSource {
    Narrator,
    /// The rule `narrator-fallback`, for this reason.
    Fallback(NoAnswer),
}

/// Why the narrator changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoAnswer {
    /// The game has no provider.
    NoProvider,
    /// The provider said this. The text can be anything; [`fmt::Display`] cuts it and escapes what
    /// rule 4 of D3 in ADR 0011 refuses.
    Failed(String),
    Rejected(Rejection),
    /// There was no answer within [`ANSWER_TIME`].
    Late,
}

/// The rule that an answer broke.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rejection {
    /// It is not the JSON of a [`ShiftDemand`]. The text says why, and can quote the answer;
    /// [`fmt::Display`] cuts it and escapes what rule 4 of D3 in ADR 0011 refuses.
    NoProposal(String),
    /// It is about another market than the one that the player asked about.
    OtherMarket(PathId),
    /// The percentage is more than [`MOST_PERCENT`], up or down.
    Percent(i32),
    /// The text breaks rule 4 of D3 in ADR 0011: it is empty or longer than [`MOST_TEXT`], has no
    /// letter or digit, or has a character that the rule refuses.
    Text,
    /// The narrator has already changed this market on this standard day.
    SameDay,
}

impl fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoProvider => f.write_str("there is no provider"),
            Self::Failed(message) => write!(f, "the provider failed: {}", shown(message)),
            Self::Rejected(rejection) => rejection.fmt(f),
            Self::Late => f.write_str("the narrator did not answer in time"),
        }
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoProposal(message) => write!(f, "no proposal: {}", shown(message)),
            Self::OtherMarket(id) => write!(f, "{id} is not the market of the consult"),
            Self::Percent(percent) => write!(
                f,
                "a shift is from -{MOST_PERCENT} to {MOST_PERCENT} percent, not {percent}"
            ),
            Self::Text => write!(
                f,
                "a text has 1 to {MOST_TEXT} characters with a letter or a digit among them, and \
                 {REFUSED}"
            ),
            Self::SameDay => {
                f.write_str("the narrator has already changed this market on this standard day")
            }
        }
    }
}

/// The recorded fake: a provider that plays a transcript.
///
/// The transcript is a JSON list. Each part has the `request` that it expects next, whole, and the
/// `reply`: `{"answer": "..."}` with the text of the narrator, `{"error": "..."}`, or `"never"`.
/// Another request than the next one is refused, and so is one after the last. A part without a
/// `request` takes any, for a test of what becomes of an answer.
pub struct FakeProvider {
    transcript: VecDeque<Part>,
    finished: VecDeque<Answer>,
    calls: Calls,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    request: Option<Request>,
    reply: Reply,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Answer(String),
    Error(String),
    Never,
}

/// How often a [`FakeProvider`] was called. A copy goes on counting when a game has the fake.
#[derive(Clone, Debug, Default)]
pub struct Calls {
    submits: Arc<AtomicU64>,
    polls: Arc<AtomicU64>,
}

impl Calls {
    pub fn submits(&self) -> u64 {
        self.submits.load(Ordering::Relaxed)
    }

    pub fn polls(&self) -> u64 {
        self.polls.load(Ordering::Relaxed)
    }
}

impl FakeProvider {
    pub fn from_transcript(text: &str) -> serde_json::Result<Self> {
        Ok(Self {
            transcript: serde_json::from_str(text)?,
            finished: VecDeque::new(),
            calls: Calls::default(),
        })
    }

    pub fn calls(&self) -> Calls {
        self.calls.clone()
    }
}

impl Provider for FakeProvider {
    fn submit(&mut self, request: Request) -> Result<(), String> {
        self.calls.submits.fetch_add(1, Ordering::Relaxed);
        let next = self.transcript.pop_front_if(|part| {
            let expected = part.request.as_ref();
            expected.is_none_or(|expected| *expected == request)
        });
        let Some(Part { reply, .. }) = next else {
            return Err("the transcript does not have this request next".to_owned());
        };
        let result = match reply {
            Reply::Answer(text) => Ok(text),
            Reply::Error(message) => Err(message),
            Reply::Never => return Ok(()),
        };
        let consult = request.consult;
        self.finished.push_back(Answer { consult, result });
        Ok(())
    }

    fn poll(&mut self) -> Option<Answer> {
        self.calls.polls.fetch_add(1, Ordering::Relaxed);
        self.finished.pop_front()
    }
}

/// Whether a shift can have this text: rule 4 of D3 in ADR 0011.
fn is_text(text: &str) -> bool {
    text.chars().count() <= MOST_TEXT
        && text.contains(char::is_alphanumeric)
        && !text.contains(is_refused)
}

/// Whether the text of a shift may not have this character, nor the `name` of a record. It is also
/// what [`crate::pack::shown`] escapes. Rule 4 of D3 in ADR 0011 says why they are a list of numbers,
/// and why U+200C and U+200D are not in it.
pub(crate) fn is_refused(c: char) -> bool {
    let listed = matches!(
        c as u32,
        0x61c | 0x200b | 0x200e..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfeff
            | 0xe0000..=0xe007f
    );
    listed || c.is_control()
}

/// The characters of [`is_refused`], for a message.
pub(crate) const REFUSED: &str = "no control character, and none of U+061C, U+200B, U+200E, \
     U+200F, U+2028 to U+202E, U+2060 to U+206F, U+FEFF and U+E0000 to U+E007F";

/// Whether the text of a fallback made from `template` is always one that a shift can have.
pub(crate) fn is_template(template: &str) -> bool {
    // A good is a plain name.
    is_text(&fill(template, &"x".repeat(MOST_SEGMENT), MOST_FALLBACK))
}

/// Fills in a template of the fallback.
fn fill(template: &str, good: &str, percent: i32) -> String {
    let percent = percent.unsigned_abs().to_string();
    template
        .replace("{good}", good)
        .replace("{percent}", &percent)
}

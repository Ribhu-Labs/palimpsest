//! The core: one game, which changes by commands, live steps and answers of the narrator, and
//! is read by queries (`docs/adr/0005-core-api-facts-and-state.md`; taking, dropping and saves:
//! `docs/adr/0006-save-format.md`; live steps: `docs/adr/0008-live-level-and-gravity.md`; the
//! narrator: `docs/adr/0011-narrator-interface.md`; throwing, attack and hunting, the condition
//! of the player and their death: `docs/adr/0022-life-wildlife-and-combat.md`; take-off, landing
//! and jumps: `docs/adr/0020-ships-flight-and-the-drive.md`).

use std::{cell::Cell, collections::BTreeMap, fmt, iter};

use crate::{
    clock::GameTime,
    combat::{self, Attack, Target, UNARMED, Weapon},
    environment::Environment,
    fact::{
        Fact, FactKind, Found, MacroFact, Place, Player, PlayerFact, Position, State, StoredItem,
        StoredResident,
    },
    flight::Input,
    galaxy_map::{LightYears, MapError},
    generators::{GenerateError, GeneratorSet},
    life::{self, Condition, Harm, LEAST_SLEEP},
    live::{self, Live},
    lookup::{
        Entity, EntityKind, LookupError, Parents, World, dot, has_direction, is_step, unit, within,
    },
    market::{self, Market},
    narrator::{self, NoAnswer, Provider, Request, ShiftDemand, ShiftSource},
    pack::shown,
    path_id::PathId,
    record::RecordType,
    save::{self, LoadError, LoadReport, SaveError},
    schedule::Now,
    setting::Setting,
    ship::{self, FlightState, SHIP_REACH},
    transport::{Boarding, KeptLines, STOP_REACH, Ticket, Track},
    trip::{Trip, TripError},
    wildlife::{Acting, Hunter},
};

/// How far the player reaches to take an item, in metres.
pub const REACH: f64 = 3.0;

/// How near the player has to be to the centre of an anomaly to use it, in metres.
pub const ANOMALY_REACH: f64 = 5.0;

/// The longest [`Command::Wait`]: 30 standard days. A longer wait is several commands. Why it is
/// this long is in `docs/adr/0010-macro-tick-and-market.md`, D8.
pub const MOST_WAIT: GameTime = GameTime(30 * GameTime::DAY.0);

/// A game: all its truth, for one setting and one seed.
pub struct Core {
    setting: Setting,
    generators: GeneratorSet,
    /// As the last commit left it.
    state: State,
    live: Live,
    /// The way of the vehicle that the player is on, made when the ride starts. `None` without a
    /// ride, and on one for which the world no longer has a way.
    track: Option<Track>,
    /// The generated lines of one body (ADR 0021, D23). In no save.
    kept_lines: KeptLines,
    /// Whether the wait that runs is a walk of [`Command::Travel`]. Only during that command.
    walking: bool,
    /// How many schedules were evaluated. In no save, as the two below.
    evaluations: Cell<u64>,
    /// How many macro ticks ran.
    ticks: u64,
    /// How many markets they visited.
    visits: u64,
    provider: Option<Box<dyn Provider>>,
    /// The consult that the provider has the request of. In no save: after a load nobody has it.
    asked: Option<u64>,
}

/// What the player does.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Command {
    /// Puts the player at `to`, in no time. It need not be on the ground. Aboard the ship, the
    /// ship goes with them, and is at rest and level there. On foot the body of `to` has to have
    /// regions; aboard it need not.
    Teleport { to: Position },
    /// Lets `duration` pass, at most [`MOST_WAIT`], or as much of it as the player lives
    /// (ADR 0022, E5).
    Wait { duration: GameTime },
    /// Takes an item at most [`REACH`] from the player, out of whatever it is in. The player
    /// then carries it. An item that is in the air is refused with `InTheAir`, here, by
    /// [`Command::Drop`], [`Command::Use`], [`Core::throw`] and [`Core::attack`]. Aboard the ship
    /// a take of an item that is not in the air is refused with `Aboard`.
    Take { item: PathId },
    /// Puts an item that the player carries where the player is: in the building there, or
    /// else in the site, or else in the region. Refused with `NoSuchBody` where the world has no
    /// body with regions under the player: there is nothing to put the item in. Aboard the ship
    /// it is refused as a take is.
    Drop { item: PathId },
    /// Asks for news at `market`, at whose site the player has to be. The provider gets the
    /// request, and the outcome comes later: from [`Core::pump`], or from the step or the wait
    /// that reaches the end of [`ANSWER_TIME`](crate::narrator::ANSWER_TIME). With no provider,
    /// or if it does not take the request, the outcome comes at once. One consult is open at a
    /// time. Refused with `Riding`, `Aboard`, `NoSuchMarket`, `NoPrompt`, `NotAtMarket`,
    /// `ConsultOpen`, `EndOfTime` or `Lookup`.
    ConsultNarrator { market: PathId },
    /// Takes the player, who is at most [`ANOMALY_REACH`] from an anomaly, to the ground at the
    /// centre of the one that it leads to, as a teleport there does. Of several in reach it is the
    /// one whose ID comes first. Refused with `Riding` on a ride, with `Aboard` while the player
    /// is aboard, with
    /// `NoAnomaly` where none is in reach, with `NoSuchPlace` where the ground at the far side is
    /// too far from the centre of the body for a number, and with `Lookup` where a generator
    /// fails.
    UseAnomaly,
    /// Uses up an item that the player carries: it feeds, waters or heals them, as the fields of
    /// its `item_kind` record say ([`Core::condition`]). Refused with `NotCarried`, or with
    /// `GivesNothing` if its kind gives none of the three.
    Use { item: PathId },
    /// Lets `duration` pass as [`Command::Wait`] does, and leaves the player rested, if they
    /// live through it. At least
    /// [`LEAST_SLEEP`], else refused with `SleepTooShort`. On a ride the player sleeps in their
    /// seat for `duration`, but not past one time unit before the arrival, and the sleep is
    /// refused with `Riding` where that leaves less than [`LEAST_SLEEP`].
    Sleep { duration: GameTime },
    /// Takes off in the ship, which the player is at most [`SHIP_REACH`](crate::ship::SHIP_REACH)
    /// from: lets 30 game minutes pass as [`Command::Wait`] does, and puts ship and player
    /// straight up, at the [`arrival_radius`](crate::flight::arrival_radius) of the body, or at
    /// the floor of a flown ship where that is higher (ADR 0020, D8). The player is then aboard.
    /// Refused with `Riding`, `Aboard`, `NoShip`, `TooFarFromShip`, `TooHeavy`, `Lacks`,
    /// `NoSuchBody`,
    /// `NoSuchPlace` where the ground or that height is more than any number, `EndOfTime` or
    /// `Lookup`. Where the player dies in the 30 minutes, the time passes to there and nothing
    /// takes off.
    ///
    /// The ship is then at rest and level. While the player is aboard, a live step flies it, as
    /// [`Core::step`] says, and moves the clock, and
    /// [`Command::Take`], [`Command::Drop`], [`Command::ConsultNarrator`],
    /// [`Command::UseAnomaly`], [`Command::Travel`], [`Core::throw`] and [`Core::attack`] are
    /// refused with `Aboard`. An item that was thrown before flies on, and until it lands it is
    /// refused as `InTheAir`.
    TakeOff,
    /// Jumps with the drive to another body. One of the system that the ship is in takes
    /// [`jump::IN_SYSTEM`](crate::jump::IN_SYSTEM) of game time and no fuel, and needs no jump
    /// drive. One of another system needs a drive whose range reaches it, and takes time and fuel
    /// by the distance (ADR 0020, D36). [`Core::jump_plan`] says what it takes. The time passes
    /// with its ticks and outcomes as in a wait. The ship arrives at rest: in its system on the
    /// line to the body that it left (D26, also for where that line cannot be told), in another
    /// over the same place of the goal as it was over that body (D37); at the arrival radius, or
    /// at the floor of a flown ship there where that is higher ([`flight`](crate::flight)).
    /// Refused with `NotAboard`, `NoShip`, `NoSuchBody`, `AlreadyThere`, `NoJumpDrive`, `Map`,
    /// `OffTheMap`, `OutOfRange`, `Lacks`, `TooLittleFuel`, `NoSuchPlace`, `Lookup` or
    /// `EndOfTime`.
    JumpTo { body: PathId },
    /// Lands the ship, with the player aboard, at `site`, which is one of the body that the
    /// ship is at: lets 30 game minutes pass, and puts ship and player on the ground 50 m from
    /// the centre of the site. Refused with `NotAboard`, `NoSuchSite`, `TooHeavy`, `Lacks`,
    /// `EndOfTime` or `Lookup`.
    Land { site: PathId },
    /// Buys a ticket for one ride on `line` to its stop `to`, at its fare, for a player on foot
    /// who is at another of its stops. A held ticket of a suspended line does not stand in the
    /// way: the new one takes its place, and its fare is not paid back (ADR 0021, D44). Refused
    /// with `Riding`, `Aboard`, `TicketHeld`, `NoSuchLine`, `NoSuchStop`, `NotAtStop`,
    /// `AtDestination`, `NoSeats`, `NotEnoughMoney`, `LineSuspended` or `Lookup`.
    BuyTicket { line: PathId, to: PathId },
    /// Boards a vehicle with the ticket, for a player on foot at a stop of its line. It takes the
    /// first departure from now on, now included, that goes towards the destination with a free
    /// seat: lets the time to it pass as [`Command::Wait`] does, and puts the player on the ride
    /// ([`Core::ride`]), which uses up the ticket. [`Core::boarding`] says which departure that
    /// is. Where the player dies before it, or a macro tick suspends the line, the time passes
    /// and nothing is boarded.
    /// Refused with `Riding`, `Aboard`, `NoTicket`, `LineSuspended`, `NoSuchLine`,
    /// `NoSuchStop`, `NotAtStop`, `AtDestination`, `NoSeats`, `BetweenBodies`, `NoDeparture`,
    /// `EndOfTime` or `Lookup`.
    ///
    /// While the player rides, a live step only passes time, and [`Command::Teleport`],
    /// [`Command::Take`], [`Command::Drop`], [`Command::ConsultNarrator`],
    /// [`Command::UseAnomaly`], [`Command::TakeOff`],
    /// [`Command::BuyTicket`], [`Command::Travel`], this command, [`Core::throw`] and
    /// [`Core::attack`] are refused with `Riding`. A [`Command::Sleep`] ends before the arrival.
    /// The ride ends at its arrival, in the wait or the live step that reaches it.
    Board,
    /// Changes the module in a bay of the landed ship, which the player is at most
    /// [`SHIP_REACH`](crate::ship::SHIP_REACH) from, at a settlement: a fitted bay gets `module`
    /// in place of what it has, the first empty one is filled with it, and with an empty `module`
    /// the bay is emptied, and those behind it move forward. The bays count from 0, at the front.
    /// The player pays the price of the new module and gets that of the old one, and the tanks
    /// are then full. No time passes. [`Core::refit_plan`] says what it would give. Refused with
    /// `Riding`, `Aboard`, `NoShip`, `TooFarFromShip`, `NotAtSettlement`, `NoSuchBay`,
    /// `NoSuchModuleKind`, `AlreadyFitted`, `NoJoint`, `CannotPayFor`, `TooMuchMoney` or
    /// `Lookup`.
    Refit { bay: u32, module: String },
    /// The sim-first flavour of fast travel: makes the trip that [`Core::trip`] plans to the
    /// site `to`, by what a player would do for it, and leaves their facts (ADR 0021, D39 to
    /// D41). For a walk of the plan it lets the time of the walk pass, with no building in the
    /// way of a harm, and then does as [`Command::Teleport`] to the site. For a ride it does as
    /// [`Command::BuyTicket`], but not for a held ticket of the first ride, then as
    /// [`Command::Board`], at the departure of the plan, and waits to the arrival. It ends where
    /// the player dies, where it would ride a line that a macro tick has suspended on the way, or
    /// where the line of another held ticket runs again on the way (D45), and says what happened
    /// up to there.
    ///
    /// Refused with `Riding`, `Aboard`, `Trip`, `AtDestination` where the plan has no leg,
    /// `TicketHeld`, `NotEnoughMoney`, what `BuyTicket` and `Board` give for a ride of the plan
    /// from where and when the player would be there, or `Lookup`.
    Travel { to: PathId },
}

/// What a command, a live step or a [`Core::pump`] made happen.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    PlayerMoved {
        to: Position,
    },
    TimePassed {
        now: GameTime,
    },
    ItemTaken {
        item: PathId,
    },
    ItemDropped {
        item: PathId,
    },
    /// The player used up an item.
    ItemUsed {
        item: PathId,
    },
    /// The player, who was in the air, is on the ground.
    Landed,
    /// An item that the player threw is on the ground.
    ItemLanded {
        item: PathId,
    },
    /// An attack hit this animal or resident, who lives.
    Hit {
        target: PathId,
    },
    /// An attack killed this animal or resident.
    Killed {
        target: PathId,
    },
    /// This animal attacked the player and hit them (ADR 0022, N6).
    Hurt {
        by: PathId,
    },
    /// The player asked for news at this market. The outcome comes behind it at once, or later.
    NarratorConsulted {
        market: PathId,
    },
    /// The player took off in the ship, and is aboard.
    TookOff,
    /// The ship jumped, and is at another body with the player aboard. Time passed before it.
    Jumped,
    /// The player landed the ship at this site, and stands there.
    SetDown {
        site: PathId,
    },
    /// The player bought a ticket for one ride on this line to this stop.
    TicketBought {
        line: PathId,
        to: PathId,
    },
    /// The player boarded a vehicle of this line, to this stop.
    Boarded {
        line: PathId,
        to: PathId,
    },
    /// The ride ended at this stop.
    Arrived {
        to: PathId,
    },
    /// The modules of the ship were changed.
    Refitted,
    /// The outcome of a consult: what a market uses changed.
    DemandShifted {
        shift: ShiftDemand,
        source: ShiftSource,
    },
}

/// What an attack hits in a step.
struct Blow {
    target: Target,
    damage: u32,
    /// The fact, if this kills the target.
    death: PlayerFact,
    /// What the death would copy into the save: the target, if it is a resident.
    resident: Option<StoredResident>,
}

/// Why a command or a live step did nothing, or why [`Core::gravity`] has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommandError {
    /// The game has no body with this ID, or, where a body with regions is needed, as for a step
    /// on foot, none that has regions.
    NoSuchBody(PathId),
    /// The coordinates are the centre of the body, or not all finite. They can be those of the
    /// ground at the far side of an anomaly, or of where a take-off or a jump would bring the
    /// ship or of the ground under it there. Or a step aboard would give the ship a velocity that
    /// is no number.
    NoSuchPlace,
    /// The clock cannot count so far.
    EndOfTime,
    /// The wait is longer than [`MOST_WAIT`].
    WaitTooLong,
    /// Nothing in the world has this ID, or it is no item.
    NoSuchItem(PathId),
    /// The item is farther than [`REACH`] from the player, or on another body.
    OutOfReach(PathId),
    /// The player carries the item already.
    AlreadyCarried(PathId),
    /// The player does not carry the item.
    NotCarried(PathId),
    /// No pack has a market with this ID.
    NoSuchMarket(PathId),
    /// The player is not at the site of this market.
    NotAtMarket(PathId),
    /// No pack has the `narrator_prompt` that a consult needs.
    NoPrompt,
    /// The consult about this market has no outcome yet.
    ConsultOpen(PathId),
    /// The player is farther than [`ANOMALY_REACH`] from every anomaly.
    NoAnomaly,
    /// A use of this item feeds, waters and heals nobody.
    GivesNothing(PathId),
    /// The sleep is shorter than [`LEAST_SLEEP`].
    SleepTooShort,
    /// The player threw this item, and it has not landed.
    InTheAir(PathId),
    /// The heading or the pitch of a throw or of an attack is not finite.
    NoAim,
    /// This item is no weapon.
    NoWeapon(PathId),
    /// A `killed` of this target cannot be in the log where it is, which only a save that no game
    /// wrote, or a log that no game made, can say.
    BadKill(PathId),
    /// The player is aboard the ship.
    Aboard,
    /// The player is not aboard the ship.
    NotAboard,
    /// No call gives this since a jump can go to another system, and why it cannot is one of
    /// [`NoJumpDrive`](Self::NoJumpDrive), [`Map`](Self::Map),
    /// [`OffTheMap`](Self::OffTheMap), [`OutOfRange`](Self::OutOfRange) and
    /// [`TooLittleFuel`](Self::TooLittleFuel).
    NotInSystem(PathId),
    /// The drive is asked for another system, and no module of the ship has a jump range.
    NoJumpDrive,
    /// The map has no answer. [`MapError::NotOnMap`] is that the system that the ship is in has
    /// no place in its realm.
    Map(MapError),
    /// The body with this ID is in a system that is not on the map of the realm that the ship
    /// is in.
    OffTheMap(PathId),
    /// The system of `body` is `distance` from that of the ship, more than its jump range.
    OutOfRange {
        body: PathId,
        distance: LightYears,
        range: LightYears,
    },
    /// The jump takes `needed` units of fuel and the tank has `there`. `ready` is the time at
    /// which it has them, if it ever does.
    TooLittleFuel {
        needed: u32,
        there: u32,
        ready: Option<GameTime>,
    },
    /// No system with a body to jump to is within `reach` light years of that of the ship: the
    /// range of the drive, or less where a full tank does not take it so far.
    NothingInReach { reach: LightYears },
    /// The ship is at the body with this ID.
    AlreadyThere(PathId),
    /// The game has no ship.
    NoShip,
    /// The player is farther than [`SHIP_REACH`](crate::ship::SHIP_REACH) from the ship.
    TooFarFromShip,
    /// The body that the ship is at has no site with this ID.
    NoSuchSite(PathId),
    /// The ship cannot lift off this body, so it neither takes off from it nor lands on it.
    TooHeavy(PathId),
    /// What the item of a take is, what is at the place of a drop or a consult, where an anomaly,
    /// the ship or a site to land at is, the ground where a jump ends, the ground under a live
    /// step, or what an attack could hit, cannot be told.
    Lookup(LookupError),
    /// A live step on foot but not on a ride, a throw, an attack, a take-off, a landing and
    /// [`Core::gravity`] need this field of the body that the player is on, and a jump of the body
    /// that it goes to, and no pack gives it.
    Lacks { body: PathId, field: &'static str },
    /// The player is dead, so no command, live step, throw or attack goes on. A load does.
    Dead,
    /// No game can have a condition as an `endured` says it: with more health than the needs
    /// leave, or with a harm that no environment gives. A command does not give this.
    BadCondition,
    /// No line of the game has this ID.
    NoSuchLine(PathId),
    /// The line of a ticket has no stop with this ID.
    NoSuchStop(PathId),
    /// The player is at no stop of the line with this ID.
    NotAtStop(PathId),
    /// The player is at this stop, which a ticket was asked to, or at this site, which
    /// [`Command::Travel`] was asked to.
    AtDestination(PathId),
    /// The line with this ID has no seats.
    NoSeats(PathId),
    /// The fare of the line with this ID is more than the player has, for [`Command::Travel`]
    /// after the fares of the rides before it.
    NotEnoughMoney(PathId),
    /// The player already holds a ticket, for the line with this ID.
    TicketHeld(PathId),
    /// The player is on a ride.
    Riding,
    /// The player is on no ride.
    NotRiding,
    /// The player holds no ticket.
    NoTicket,
    /// The line with this ID is suspended: the market that supplies it has no stock.
    LineSuspended(PathId),
    /// The ride on the line with this ID goes between two bodies.
    BetweenBodies(PathId),
    /// No vehicle of the line with this ID has a free seat within [`MOST_WAIT`].
    NoDeparture(PathId),
    /// The ship stands at a site that is no settlement, or that the world no longer has.
    NotAtSettlement,
    /// The ship has no module in this bay, counted from 0, and it is not the first empty one that
    /// a module can be put in.
    NoSuchBay(u32),
    /// No pack has a module kind with this ID.
    NoSuchModuleKind(String),
    /// The bay has a module of this kind already.
    AlreadyFitted(String),
    /// A refit would put these two next to each other, the first in front, and they have no
    /// joint there.
    NoJoint { front: String, rear: String },
    /// The player cannot pay for a module of this kind, also with what they get for the old one.
    CannotPayFor(String),
    /// The player would have more money than the game can count.
    TooMuchMoney,
    /// A [`Command::Travel`] that [`Core::trip`] has no plan for.
    Trip(TripError),
}

/// Why no game starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NewGameError {
    /// No pack of the setting has a `player` record.
    NoPlayer,
    /// The ground is too far from the centre of the body for a number.
    NoGround,
    Generate(GenerateError),
}

/// Why a fact log cannot be replayed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReplayError {
    NewGame(NewGameError),
    /// The game of this setting cannot have this fact after those before it, or it has another
    /// one there and the log ends.
    Fact {
        seq: u64,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoSuchBody(id) => write!(f, "no body with regions has the ID {id}"),
            Self::NoSuchPlace => {
                f.write_str("a position has three finite coordinates that are not all zero")
            }
            Self::EndOfTime => f.write_str("the clock cannot count so far"),
            Self::WaitTooLong => {
                let days = MOST_WAIT.0 / GameTime::DAY.0;
                write!(f, "a wait is at most {days} standard days")
            }
            Self::NoSuchItem(id) => write!(f, "no item has the ID {id}"),
            Self::OutOfReach(id) => write!(f, "{id} is more than {REACH} m away"),
            Self::AlreadyCarried(id) => write!(f, "the player already carries {id}"),
            Self::NotCarried(id) => write!(f, "the player does not carry {id}"),
            Self::NoSuchMarket(id) => write!(f, "no market has the ID {id}"),
            Self::NotAtMarket(id) => write!(f, "the player is not at the site of {id}"),
            Self::NoPrompt => f.write_str("no pack has the texts for the narrator"),
            Self::ConsultOpen(id) => write!(f, "the player already waits for news at {id}"),
            Self::NoAnomaly => write!(f, "no anomaly is within {ANOMALY_REACH} m"),
            Self::GivesNothing(id) => write!(f, "a use of {id} gives nothing"),
            Self::SleepTooShort => {
                let hours = LEAST_SLEEP.0 / GameTime::HOUR.0;
                write!(f, "a sleep is at least {hours} standard hours")
            }
            Self::InTheAir(id) => write!(f, "{id} is in the air"),
            Self::NoAim => f.write_str("a throw and an attack need a finite heading and pitch"),
            Self::NoWeapon(id) => write!(f, "{id} is no weapon"),
            Self::BadKill(id) => write!(f, "no game can have killed {id} here"),
            Self::Aboard => f.write_str("the player is aboard the ship"),
            Self::NotAboard => f.write_str("the player is not aboard the ship"),
            Self::NoShip => f.write_str("there is no ship"),
            Self::NotInSystem(id) => write!(f, "{id} is in another system than the ship"),
            Self::NoJumpDrive => f.write_str("the ship has no jump drive"),
            // The map's own text speaks of the player's system, and a jump measures from the ship's.
            Self::Map(MapError::NotOnMap) => {
                f.write_str("the system that the ship is in is not on the map")
            }
            Self::Map(error) => error.fmt(f),
            Self::OffTheMap(id) => {
                write!(
                    f,
                    "{id} is in no system on the map of the realm of the ship"
                )
            }
            Self::OutOfRange {
                body,
                distance: LightYears(distance),
                range: LightYears(range),
            } => write!(
                f,
                "{body} is {distance:.2} light years away, and the drive reaches {range}"
            ),
            Self::TooLittleFuel {
                needed,
                there,
                ready,
            } => {
                write!(
                    f,
                    "the jump needs {needed} units of fuel, and the tank has {there}"
                )?;
                match ready {
                    Some(_) => Ok(()),
                    None => f.write_str(", and never holds so many"),
                }
            }
            Self::NothingInReach {
                reach: LightYears(reach),
            } => {
                write!(f, "no other system is within {reach} light years")
            }
            Self::AlreadyThere(id) => write!(f, "the ship is already at {id}"),
            Self::TooFarFromShip => write!(f, "the ship is more than {SHIP_REACH} m away"),
            Self::NoSuchSite(id) => write!(f, "{id} is no site of the body that the ship is at"),
            Self::TooHeavy(id) => write!(f, "the ship is too heavy to lift off from {id}"),
            Self::Lookup(error) => error.fmt(f),
            Self::Lacks { body, field } => write!(f, "{body} has no {field}"),
            Self::Dead => f.write_str("the player is dead"),
            Self::BadCondition => f.write_str("no game has a condition like this"),
            Self::NoSuchLine(id) => write!(f, "no line has the ID {id}"),
            Self::NoSuchStop(id) => write!(f, "the line has no stop {id}"),
            Self::NotAtStop(id) => {
                write!(f, "no stop of {id} is within {STOP_REACH} m of the player")
            }
            Self::AtDestination(id) => write!(f, "the player is at {id} already"),
            Self::NoSeats(id) => write!(f, "{id} has no seats"),
            Self::NotEnoughMoney(id) => write!(f, "the player cannot pay the fare of {id}"),
            Self::TicketHeld(id) => write!(f, "the player already holds a ticket for {id}"),
            Self::Riding => f.write_str("the player is on a ride"),
            Self::NotRiding => f.write_str("the player is on no ride"),
            Self::NoTicket => f.write_str("the player holds no ticket"),
            Self::LineSuspended(id) => write!(f, "the line {id} is suspended"),
            Self::BetweenBodies(id) => write!(f, "the ride on {id} goes between two bodies"),
            Self::NoDeparture(id) => {
                let days = MOST_WAIT.0 / GameTime::DAY.0;
                write!(
                    f,
                    "no vehicle of {id} has a free seat within {days} standard days"
                )
            }
            Self::NotAtSettlement => f.write_str("the ship is at no settlement"),
            Self::NoSuchBay(bay) => write!(f, "the ship has no bay {bay} to change"),
            Self::NoSuchModuleKind(id) => write!(f, "no module kind has the ID {}", shown(id)),
            Self::AlreadyFitted(id) => write!(f, "the bay has the module {id} already"),
            Self::NoJoint { front, rear } => {
                write!(
                    f,
                    "the module {rear} does not join behind the module {front}"
                )
            }
            Self::CannotPayFor(id) => write!(f, "the player cannot pay for the module {id}"),
            Self::TooMuchMoney => f.write_str("the player cannot hold that much money"),
            Self::Trip(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CommandError {}

impl From<LookupError> for CommandError {
    fn from(error: LookupError) -> Self {
        Self::Lookup(error)
    }
}

impl fmt::Display for NewGameError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoPlayer => f.write_str("no pack of the setting has a player"),
            Self::NoGround => f.write_str("the player cannot stand on the ground of its body"),
            Self::Generate(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NewGameError {}

impl From<GenerateError> for NewGameError {
    fn from(error: GenerateError) -> Self {
        Self::Generate(error)
    }
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NewGame(error) => error.fmt(f),
            Self::Fact { seq } => {
                write!(
                    f,
                    "fact {seq} cannot follow the facts before it in this game"
                )
            }
        }
    }
}

impl std::error::Error for ReplayError {}

impl Core {
    /// Starts a game. The player is on the ground, above or below the place that the
    /// `player` record gives: how high the ground is depends on the seed.
    pub fn new_game(setting: Setting, seed: u64) -> Result<Self, NewGameError> {
        let mut core = Self::start(setting, seed)?;
        // A game that starts in a harm says so in its first fact.
        let harm = core.harm(&core.world());
        core.endure(harm, 0);
        Ok(core)
    }

    /// A new game without a fact.
    fn start(setting: Setting, seed: u64) -> Result<Self, NewGameError> {
        let generators = GeneratorSet::standard();
        let (id, start) = setting.player().ok_or(NewGameError::NoPlayer)?;
        let world = World::new(&setting, &generators, seed);
        let position = world.on_ground(&start)?;
        let position = position.ok_or(NewGameError::NoGround)?;
        let state = State::new(seed, id, position);
        Ok(Self {
            live: Live::new(state.player()),
            track: None,
            kept_lines: KeptLines::default(),
            walking: false,
            state,
            setting,
            generators,
            evaluations: Cell::new(0),
            ticks: 0,
            visits: 0,
            provider: None,
            asked: None,
        })
    }

    /// The game in which `facts` happened, from its start. They are the whole fact log
    /// of a game with this setting and this seed.
    pub fn replay(setting: Setting, seed: u64, facts: &[Fact]) -> Result<Self, ReplayError> {
        // Each `endured` is taken from the log, and none is made here.
        let mut core = Self::start(setting, seed).map_err(ReplayError::NewGame)?;
        let mut at = 0;
        // The macro ticks have run up to here.
        let mut ticked = GameTime(0);
        while let Some(fact) = facts.get(at) {
            let wrong = |at: usize| ReplayError::Fact { seq: at as u64 };
            let now = core.time();
            let done = match fact.kind().clone() {
                FactKind::Player(kind) => match kind {
                    PlayerFact::Moved { to } => core.apply(Command::Teleport { to }).map(drop),
                    // Not by a command: waits that were joined can be longer than one, and what
                    // they reach can come after the next fact. The wait of a sleep is in such a
                    // fact, and `State::act` asks that it is there.
                    PlayerFact::Waited { .. } | PlayerFact::Slept => core.state.act(kind, None),
                    // Nor this: what harms the player is taken from the log, and `State::act`
                    // checks its range.
                    PlayerFact::Endured { .. } => core.state.act(kind, None),
                    PlayerFact::Took { item } => core.apply(Command::Take { item }).map(drop),
                    PlayerFact::Dropped { item, .. } => {
                        core.apply(Command::Drop { item }).map(drop)
                    }
                    PlayerFact::Used { item, .. } => core.apply(Command::Use { item }).map(drop),
                    PlayerFact::Bought { line, to, .. } => {
                        core.apply(Command::BuyTicket { line, to }).map(drop)
                    }
                    // Nor this: the command would have the outcome at once.
                    PlayerFact::Consulted { market } => core.consult(&market).map(drop),
                    // Not by the command, which would wait for the departure: the waits before
                    // this fact did that. The departure has to be now.
                    PlayerFact::Boarded { .. } => core.boarding().and_then(|found| {
                        if found.departure.time != now {
                            return Err(CommandError::NoDeparture(found.departure.line));
                        }
                        core.board(found)
                    }),
                    // The fact does not have the bay and the module of the command.
                    PlayerFact::Refitted { ref modules, .. } => {
                        core.refit_to(modules).and_then(|(bay, module)| {
                            core.apply(Command::Refit { bay, module }).map(drop)
                        })
                    }
                    // The replay makes this itself, as what is due: one found here is not.
                    PlayerFact::Arrived => Err(CommandError::NotRiding),
                    // Nor these: their wait is applied already, as that of a sleep. The
                    // rest is checked as by the command.
                    PlayerFact::TookOff { .. } => core.departure().and_then(|(to, found)| {
                        if !core.state.waited(ship::SEQUENCE) {
                            return Err(CommandError::NoShip);
                        }
                        let fact = PlayerFact::TookOff { to };
                        let done = core.state.act_on_ship(fact, Some(found));
                        core.live.follow(core.state.player());
                        done
                    }),
                    PlayerFact::Jumped { ref to, .. } => {
                        core.course(&to.body, true).and_then(|(plan, to, fuel)| {
                            if !core.state.aboard() {
                                return Err(CommandError::NotAboard);
                            }
                            if !core.state.waited(plan.time) {
                                return Err(CommandError::NoShip);
                            }
                            let done = core.state.act(PlayerFact::Jumped { to, fuel }, None);
                            core.live.follow(core.state.player());
                            done
                        })
                    }
                    PlayerFact::SetDown { ref site, .. } => {
                        core.arrival(site, true).and_then(|(position, fuel)| {
                            if !core.state.waited(ship::SEQUENCE) {
                                return Err(CommandError::NoShip);
                            }
                            let site = site.clone();
                            let kind = PlayerFact::SetDown {
                                site,
                                position,
                                fuel,
                            };
                            let done = core.state.act(kind, None);
                            core.live.follow(core.state.player());
                            done
                        })
                    }
                    // Nor this: how the fight went is not in the log.
                    PlayerFact::Killed { ref target, .. } => {
                        let target = target.clone();
                        (core.check_kill(&kind)).and_then(|()| {
                            let resident = core.world().resident(&target);
                            let resident = resident.map_err(LookupError::from)?;
                            core.state.act(kind, resident.map(Found::Resident))
                        })
                    }
                    // Nor this: how it flew is not in the log. What it lies in is checked
                    // against the world, as for a drop.
                    PlayerFact::Threw {
                        ref parent,
                        ref position,
                        ..
                    } => match core.world().parent_at(position) {
                        Ok(Some(here)) if here == *parent => {
                            let done = core.state.act(kind, None);
                            core.live.follow(core.state.player());
                            done
                        }
                        _ => Err(CommandError::NoSuchPlace),
                    },
                },
                // The replay makes what is due at a time itself. What is left is an outcome before
                // the deadline: that it came now is only in the log.
                FactKind::Macro(kind) => {
                    let consult = core.state.consult().ok_or_else(|| wrong(at))?;
                    if let MacroFact::NarratorShift(accepted) = kind {
                        let proposal = accepted.shift().clone();
                        let valid = narrator::validate(proposal, consult, &core.state, now);
                        let accepted = valid.map_err(|_| wrong(at))?;
                        core.state.tick(now, MacroFact::NarratorShift(accepted));
                    } else {
                        core.fall_back(now, NoAnswer::NoProvider);
                    }
                    Ok(())
                }
            };
            // The same place in the log, and the same time. Its number too: a fact
            // that takes the place of the one before it is the last one as well.
            let made = core.facts().last();
            if done.is_err() || made != Some(fact) || fact.seq() != at as u64 {
                return Err(wrong(at));
            }
            at += 1;

            // A step that reached an hour or a deadline made this wait and the move behind it, and
            // then what was due. Or a `pump` with an answer made them, and then the outcome.
            let next = [facts.get(at), facts.get(at + 1)].map(|fact| fact.map(Fact::kind));
            let stepped = matches!(
                (fact.kind(), next),
                (
                    FactKind::Player(PlayerFact::Waited { .. }),
                    [
                        Some(FactKind::Player(PlayerFact::Moved { .. })),
                        Some(FactKind::Macro(_))
                    ]
                )
            );
            let now = core.time();
            let to = if stepped {
                // What a load lets be there is in `save::read`.
                let consult = core.state.consult();
                let deadline = consult.map_or(u64::MAX, |consult| consult.deadline.0);
                let before = market::before_last_hour(now).min(GameTime(deadline - 1));
                ticked.max(before)
            } else {
                now
            };
            core.run_due(ticked, to);
            ticked = to;
            if core.state.arrival_due() {
                // A game splits a wait at the arrival, so a clock past it here is that of no game.
                if core.state.ride().map(|ride| ride.arrival) != Some(core.time()) {
                    return Err(wrong(at));
                }
                core.arrive();
            }
            for made in &core.facts()[at..] {
                if facts.get(at) != Some(made) {
                    return Err(wrong(at));
                }
                at += 1;
            }
        }
        // The waits of a ride moved its vehicle.
        core.follow();
        Ok(core)
    }

    /// Does what the game does by itself after `from` and up to `to`, in the order of time: the
    /// macro ticks, and the fallback of a consult whose deadline that reaches. At the same time
    /// the tick is first.
    fn run_due(&mut self, from: GameTime, to: GameTime) -> Option<Event> {
        let deadline = self.state.consult().map(|consult| consult.deadline);
        let Some(deadline) = deadline.filter(|deadline| *deadline <= to) else {
            self.run_ticks(from, to);
            return None;
        };
        self.run_ticks(from, deadline);
        let event = self.fall_back(deadline, NoAnswer::Late);
        self.run_ticks(deadline, to);
        event
    }

    /// Runs the macro ticks of the whole hours after `from` and up to `to`.
    fn run_ticks(&mut self, from: GameTime, to: GameTime) {
        let (ticks, visits) = market::run_ticks(&self.setting, &mut self.state, from, to);
        self.ticks += ticks;
        self.visits += visits;
    }

    /// Does what the player wants and says what happened, or changes nothing. In both cases
    /// the live steps before it go into the fact log first. A command that changes what harms the
    /// player writes `endured` behind what it did. Every command of a dead player is refused.
    pub fn command(&mut self, command: Command) -> Result<Vec<Event>, CommandError> {
        self.live.commit(&mut self.state);
        if self.dead() {
            return Err(CommandError::Dead);
        }
        // A fight goes on only while the player stays and no time passes (ADR 0022, C4).
        let keeps = matches!(
            command,
            Command::Take { .. }
                | Command::Drop { .. }
                | Command::Use { .. }
                | Command::ConsultNarrator { .. }
                | Command::BuyTicket { .. }
                | Command::Refit { .. }
        );
        let events = self.apply(command)?;
        if !keeps {
            self.live.calm();
        }
        let harm = self.harm(&self.world());
        self.endure(harm, 0);
        Ok(events)
    }

    /// The command itself, after the live steps before it, or nothing.
    fn apply(&mut self, command: Command) -> Result<Vec<Event>, CommandError> {
        // The stored state still has an item in the air as carried.
        if let Command::Take { item } | Command::Drop { item } | Command::Use { item } = &command
            && self.live.flight(item).is_some()
        {
            return Err(CommandError::InTheAir(item.clone()));
        }
        // Before anything is worked out or a time passes. Their facts are refused too.
        if matches!(
            command,
            Command::Teleport { .. }
                | Command::Take { .. }
                | Command::Drop { .. }
                | Command::ConsultNarrator { .. }
                | Command::UseAnomaly
                | Command::TakeOff
                | Command::BuyTicket { .. }
                | Command::Board
                | Command::Travel { .. }
        ) {
            self.state.on_foot()?;
        }
        // What a player aboard the ship is not near.
        if self.state.aboard()
            && matches!(
                command,
                Command::Take { .. }
                    | Command::Drop { .. }
                    | Command::UseAnomaly
                    | Command::BuyTicket { .. }
                    | Command::Travel { .. }
            )
        {
            return Err(CommandError::Aboard);
        }
        // What became due in a time that this command lets pass.
        let mut outcome = Vec::new();
        let event = match command {
            Command::Teleport { to } => {
                check_place(&self.world(), &to, self.state.aboard())?;
                self.state.act(PlayerFact::Moved { to: to.clone() }, None)?;
                self.live.stop();
                Event::PlayerMoved { to }
            }
            Command::Wait { duration } => {
                outcome = self.wait(duration)?;
                Event::TimePassed { now: self.time() }
            }
            Command::Sleep { mut duration } => {
                if duration < LEAST_SLEEP {
                    return Err(CommandError::SleepTooShort);
                }
                // On a ride the player wakes in their seat, before the arrival (ADR 0021, D35).
                if let Some(ride) = self.state.ride() {
                    // A living rider has not reached their arrival.
                    duration = duration.min(GameTime(ride.arrival.0 - self.time().0 - 1));
                    if duration < LEAST_SLEEP {
                        return Err(CommandError::Riding);
                    }
                }
                outcome = self.wait(duration)?;
                if !self.dead() {
                    self.state.act(PlayerFact::Slept, None)?;
                }
                Event::TimePassed { now: self.time() }
            }
            Command::Use { item } => {
                let kind = self.state.items().get(&item).map(|item| &item.item_kind);
                let kind = kind.ok_or_else(|| CommandError::NotCarried(item.clone()))?;
                let (feeds, waters, heals) = self.setting.use_of(kind);
                let fact = PlayerFact::Used {
                    item: item.clone(),
                    feeds,
                    waters,
                    heals,
                };
                self.state.act(fact, None)?;
                Event::ItemUsed { item }
            }
            Command::Take { item } => {
                let Some(Entity {
                    kind: EntityKind::Item(kind),
                    position,
                    ..
                }) = self.entity(&item)?
                else {
                    return Err(CommandError::NoSuchItem(item));
                };
                if !in_reach(&position, &self.player().position) {
                    return Err(CommandError::OutOfReach(item));
                }
                let fact = PlayerFact::Took { item: item.clone() };
                self.state.act(fact, Some(Found::Item(&kind)))?;
                Event::ItemTaken { item }
            }
            Command::Drop { item } => {
                if !self.player().carried.contains(&item) {
                    return Err(CommandError::NotCarried(item));
                }
                let position = self.player().position.clone();
                let parent = self.world().parent_at(&position)?;
                let no_regions = || CommandError::NoSuchBody(position.body.clone());
                let fact = PlayerFact::Dropped {
                    item: item.clone(),
                    parent: parent.ok_or_else(no_regions)?,
                    position,
                };
                self.state.act(fact, None)?;
                Event::ItemDropped { item }
            }
            Command::ConsultNarrator { market } => {
                let request = self.consult(&market)?;
                let consulted = Event::NarratorConsulted { market };
                return Ok([consulted].into_iter().chain(self.ask(request)).collect());
            }
            Command::TakeOff => {
                let (to, found) = self.departure()?;
                outcome = self.wait(ship::SEQUENCE)?;
                let passed = Event::TimePassed { now: self.time() };
                if self.dead() {
                    return Ok(outcome.into_iter().chain([passed]).collect());
                }
                let fact = PlayerFact::TookOff { to };
                self.state.act_on_ship(fact, Some(found))?;
                self.live.stop();
                self.live.follow(self.state.player());
                let events = [passed, Event::TookOff];
                return Ok(outcome.into_iter().chain(events).collect());
            }
            Command::JumpTo { body } => {
                if !self.state.aboard() {
                    return Err(CommandError::NotAboard);
                }
                let (plan, to, fuel) = self.course(&body, false)?;
                outcome = self.wait(plan.time)?;
                let passed = Event::TimePassed { now: self.time() };
                debug_assert!(!self.dead(), "nothing harms a player aboard (ADR 0022)");
                self.state.act(PlayerFact::Jumped { to, fuel }, None)?;
                self.live.stop();
                self.live.follow(self.state.player());
                let events = [passed, Event::Jumped];
                return Ok(outcome.into_iter().chain(events).collect());
            }
            Command::Land { site } => {
                let (position, fuel) = self.arrival(&site, false)?;
                outcome = self.wait(ship::SEQUENCE)?;
                let fact = PlayerFact::SetDown {
                    site: site.clone(),
                    position,
                    fuel,
                };
                self.state.act(fact, None)?;
                self.live.follow(self.state.player());
                let passed = Event::TimePassed { now: self.time() };
                let events = [passed, Event::SetDown { site }];
                return Ok(outcome.into_iter().chain(events).collect());
            }
            Command::BuyTicket { line, to } => {
                // A held ticket of a suspended line does not stand in the way of another.
                if let Some(ticket) = self.ticket()
                    && self.state.runs(&ticket.line).is_ok()
                {
                    return Err(CommandError::TicketHeld(ticket.line));
                }
                let price = self.world().fare_at(&self.player().position, &line, &to)?;
                let balance = self.money().checked_sub(price.into());
                let fact = PlayerFact::Bought {
                    balance: balance.ok_or_else(|| CommandError::NotEnoughMoney(line.clone()))?,
                    line: line.clone(),
                    to: to.clone(),
                    price,
                };
                self.state.act(fact, None)?;
                Event::TicketBought { line, to }
            }
            Command::Refit { bay, module } => {
                let found = self.refit(bay, &module)?;
                self.state.act_on_ship(found.fact, Some(found.ship))?;
                Event::Refitted
            }
            Command::Board => {
                let found = self.boarding()?;
                // No wait of 0 where the departure is now.
                let wait = found.departure.time.0 - self.time().0;
                if wait > 0 {
                    outcome = self.wait(GameTime(wait))?;
                    let passed = Event::TimePassed { now: self.time() };
                    outcome.push(passed);
                    // Where a tick of the wait suspended the line, the player stays on foot
                    // with the ticket.
                    if self.dead() || self.state.runs(&found.departure.line).is_err() {
                        return Ok(outcome);
                    }
                }
                let line = found.departure.line.clone();
                self.board(found)?;
                let to = self.state.ride().expect("boarded").to.clone();
                Event::Boarded { line, to }
            }
            Command::Travel { to } => return self.travel(&to),
            Command::UseAnomaly => {
                let to = self.other_anomaly()?;
                return self.apply(Command::Teleport { to });
            }
        };
        self.follow();
        Ok(outcome.into_iter().chain([event]).collect())
    }

    /// Makes the trip to the site `to` that [`Core::trip`] plans, by the commands that a player
    /// would give for it, each as their own (ADR 0021, D39), or refuses before the first one.
    fn travel(&mut self, to: &PathId) -> Result<Vec<Event>, CommandError> {
        let (trip, ends) = self.foresee(to)?;
        let mut events = Vec::new();
        for (leg, end) in trip.legs.into_iter().zip(ends) {
            match leg.line {
                None => {
                    let duration = GameTime(leg.arrival.0 - leg.departure.0);
                    // A walk of no time, to a site at the same place, is no wait.
                    if duration.0 > 0 {
                        self.walking = true;
                        let lives = self.part(&mut events, Command::Wait { duration });
                        self.walking = false;
                        if !lives? {
                            break;
                        }
                    }
                    self.part(&mut events, Command::Teleport { to: end })?;
                }
                Some(line) => {
                    let ticket = Ticket {
                        line,
                        to: leg.to.clone(),
                    };
                    // The trip ends where a tick on the way has suspended the line of the ride.
                    // So it does where the line of another held ticket runs again.
                    if self.state.runs(&ticket.line).is_err() {
                        break;
                    }
                    if self.ticket().as_ref() != Some(&ticket) {
                        if (self.ticket()).is_some_and(|held| self.state.runs(&held.line).is_ok()) {
                            break;
                        }
                        let Ticket { line, to } = ticket.clone();
                        self.part(&mut events, Command::BuyTicket { line, to })?;
                    }
                    // Where a line names a stop twice, or two of its stops are within reach of one
                    // place, `Board` can take a departure before that of the plan (D39).
                    if self.boarding()?.departure.time < leg.departure {
                        let duration = GameTime(leg.departure.0 - self.time().0);
                        if !self.part(&mut events, Command::Wait { duration })?
                            || self.state.runs(&ticket.line).is_err()
                        {
                            break;
                        }
                    }
                    if !self.part(&mut events, Command::Board)? {
                        break;
                    }
                    // Not where the line was suspended during the wait of `Board`.
                    let Some(ride) = self.ride() else {
                        break;
                    };
                    let duration = GameTime(ride.arrival.0 - self.time().0);
                    if !self.part(&mut events, Command::Wait { duration })? {
                        break;
                    }
                }
            }
        }
        Ok(events)
    }

    /// One command of a trip. Says whether the player lives.
    fn part(&mut self, events: &mut Vec<Event>, command: Command) -> Result<bool, CommandError> {
        events.extend(self.command(command)?);
        Ok(!self.dead())
    }

    /// The plan of a trip to `to` and where each of its legs ends, or why `Travel` does not set
    /// out: what a command of one of its rides would refuse is asked of the code of that command
    /// now, for the place and the time that the plan has the player there, so that a refusal
    /// changes nothing.
    fn foresee(&self, to: &PathId) -> Result<(Trip, Vec<Position>), CommandError> {
        let trip = self.trip(to).map_err(CommandError::Trip)?;
        if trip.legs.is_empty() {
            return Err(CommandError::AtDestination(to.clone()));
        }
        let world = self.world();
        // A held ticket of a suspended line is in the way of none.
        let held = (self.ticket()).filter(|held| self.state.runs(&held.line).is_ok());
        let (mut money, mut held) = (self.money(), held);
        let mut here = self.player().position.clone();
        let mut ends = Vec::with_capacity(trip.legs.len());
        for leg in &trip.legs {
            let site = world.entity(&leg.to, self.now());
            let site = site.map_err(LookupError::from)?;
            let end = site.expect("a leg ends at a site").position;
            if let Some(line) = &leg.line {
                let ticket = Ticket {
                    line: line.clone(),
                    to: leg.to.clone(),
                };
                // A held ticket is for the first ride or in its way.
                match held.take() {
                    Some(held) if held == ticket => {}
                    Some(held) => return Err(CommandError::TicketHeld(held.line)),
                    None => {
                        let fare = world.fare_at(&here, line, &leg.to)?;
                        let left = money.checked_sub(fare.into());
                        money = left.ok_or_else(|| CommandError::NotEnoughMoney(line.clone()))?;
                    }
                }
                // The plan can ride over a stop on another body, which `Board` does not.
                let found = world.boarding_at(&here, &ticket, leg.departure.0)?;
                if found.arrival > leg.arrival {
                    return Err(CommandError::BetweenBodies(line.clone()));
                }
            }
            ends.push(end.clone());
            here = end;
        }
        Ok((trip, ends))
    }

    /// What harms the player where they are now, unless something protects them (ADR 0022, E1
    /// and E2). `world` is the one of this game.
    fn harm(&self, world: &World) -> Harm {
        if self.state.aboard() {
            return Harm::default();
        }
        let player = self.player();
        let environment = world.bodies().environment(&player.position.body);
        let mut harm = environment.map_or_else(Harm::default, |e| life::harm_of(&e));
        // Not what is in the air: the live player does not carry it.
        for item in &player.carried {
            let Some(stored) = self.state.items().get(item) else {
                continue;
            };
            let protects = self.setting.protects(&stored.item_kind);
            for (harm, protects) in harm.iter_mut().zip(protects) {
                if protects {
                    *harm = 0;
                }
            }
        }
        // Last, as it reads the sites about the player: a live step asks each time.
        // A ride, and a walk of `Travel`, go through what stands on their way, which protects
        // nobody.
        if harm != Harm::default()
            && self.state.ride().is_none()
            && !self.walking
            && world.in_building(&player.position)
        {
            return Harm::default();
        }
        harm
    }

    /// Writes `endured` where `harm`, what harms the player now, is not what the last one says,
    /// or where animals have hit them and taken `hurt` points. Of a dead player it writes none.
    fn endure(&mut self, harm: Harm, hurt: u32) {
        if harm == self.state.life().harm() && hurt == 0 || self.dead() {
            return;
        }
        self.live.commit(&mut self.state);
        let [oxygen, temperature, radiation, toxins] = harm;
        let fact = PlayerFact::Endured {
            health: self.state.life().health_after(self.time(), hurt),
            oxygen,
            temperature,
            radiation,
            toxins,
        };
        let done = self.state.act(fact, None);
        done.expect("a living player, and a harm of an environment or a hit");
    }

    pub(crate) fn dead(&self) -> bool {
        self.state.life().dead(self.time())
    }

    /// Lets `duration` pass, at most [`MOST_WAIT`], as [`Core::pass`] does, or changes nothing.
    /// The arrival of a ride splits it: the time up to that, the arrival, and the rest.
    fn wait(&mut self, duration: GameTime) -> Result<Vec<Event>, CommandError> {
        let from = self.time();
        let ends = from.0.checked_add(duration.0).is_some();
        if ends && duration > MOST_WAIT {
            return Err(CommandError::WaitTooLong);
        }
        // Not before a wait that is refused for its end: that would leave the arrival behind.
        let arrival = self.state.ride().filter(|_| ends).map(|ride| ride.arrival);
        let first = arrival.and_then(|arrival| arrival.0.checked_sub(from.0));
        let Some(first) = first.filter(|first| *first <= duration.0) else {
            return Ok(self.pass(duration)?.into_iter().collect());
        };
        let mut events: Vec<Event> = self.pass(GameTime(first))?.into_iter().collect();
        events.extend(self.arrive());
        if first < duration.0 && !self.dead() {
            events.extend(self.pass(GameTime(duration.0 - first))?);
        }
        Ok(events)
    }

    /// Lets `duration` pass, or what of it the player lives, and runs what is due in that, or
    /// changes nothing.
    fn pass(&mut self, duration: GameTime) -> Result<Option<Event>, CommandError> {
        let ends = self.time().0.checked_add(duration.0).is_some();
        // A throw or another pack can have changed the harm since the last `endured`. Not
        // before a wait that is refused for its end: that would leave the fact behind.
        if ends {
            let harm = self.harm(&self.world());
            self.endure(harm, 0);
        }
        let from = self.time();
        // A wait ends where the player dies (ADR 0022, E5).
        let duration = match self.state.life().dies() {
            Some(dies) if ends => duration.min(GameTime(dies.0 - from.0)),
            _ => duration,
        };
        self.state.act(PlayerFact::Waited { duration }, None)?;
        Ok(self.run_due(from, self.time()))
    }

    /// Puts the player on the ride of `found`, which is the departure that is there now.
    fn board(&mut self, found: Boarding) -> Result<(), CommandError> {
        let to = self.ticket().ok_or(CommandError::NoTicket)?.to;
        let Boarding {
            departure,
            arrival,
            place,
        } = found;
        let fact = PlayerFact::Boarded {
            line: departure.line,
            vehicle: departure.vehicle,
            to,
            arrival,
            place,
        };
        self.state.act(fact, None)?;
        self.live.stop();
        self.set_off();
        Ok(())
    }

    /// Makes the fact `arrived` of the ride, unless the player died on the way.
    fn arrive(&mut self) -> Option<Event> {
        let to = self.state.ride()?.to.clone();
        self.state.act(PlayerFact::Arrived, None).ok()?;
        self.track = None;
        // The place alone, not `follow`: in a live step the `Threw` of an item that landed is still
        // to come, and the stored player carries it until then.
        self.live.player.position = self.state.player().position.clone();
        Some(Event::Arrived { to })
    }

    /// Takes up the way of the vehicle of the ride, if the player is on one: after a boarding,
    /// and after a load, whose world may no longer have it.
    fn set_off(&mut self) {
        let body = &self.state.player().position.body;
        // shortcut: an error of a generator leaves the player where they boarded until they
        // arrive; give it to the caller if a generator can fail for a setting that loaded.
        self.track = self.state.ride().and_then(|ride| {
            let track = self.world().track(body, &ride.line, ride.vehicle);
            track.ok().flatten()
        });
        self.follow();
    }

    /// Where the vehicle of the ride is at `time`: where the player boarded, if it has no way.
    fn vehicle_place(&self, time: GameTime) -> Position {
        let place = self.track.as_ref().and_then(|track| track.at(time));
        place.unwrap_or_else(|| self.state.player().position.clone())
    }

    /// Takes the stored player into the live level. On a ride they are where the vehicle is now.
    fn follow(&mut self) {
        self.live.follow(self.state.player());
        if self.state.ride().is_some() {
            self.live.player.position = self.vehicle_place(self.time());
        }
    }

    /// Where the anomaly that the player is at leads to.
    fn other_anomaly(&self) -> Result<Position, CommandError> {
        let place = |id: &str| -> Result<Position, CommandError> {
            let checked = "checked when the setting loaded";
            // Not `Core::entity`: a save can have an item under the ID of an anomaly.
            let site = self.world().entity(&id.parse().expect(checked), self.now());
            let site = site.map_err(LookupError::from)?;
            Ok(site.expect(checked).position)
        };
        let here = &self.player().position;
        // shortcut: this works out the place of each anomaly of the setting, on any body, until one
        // is in reach; index them by body when a setting has many.
        for (id, site) in self.setting.records(RecordType::Site) {
            if let Some(other) = site.get("leads_to").and_then(|id| id.as_str())
                && within(&place(id)?, here, ANOMALY_REACH)
            {
                return place(other);
            }
        }
        Err(CommandError::NoAnomaly)
    }

    /// Opens a consult about a market, if the player can ask there. Gives its request.
    fn consult(&mut self, id: &PathId) -> Result<Request, CommandError> {
        if self.state.aboard() {
            return Err(CommandError::Aboard);
        }
        let market = self.market(id);
        let market = market.ok_or_else(|| CommandError::NoSuchMarket(id.clone()))?;
        let number = self.facts().len() as u64;
        let request = narrator::request(&self.setting, number, id, &market);
        let request = request.ok_or(CommandError::NoPrompt)?;
        let here = self.world().building_or_site(&self.player().position)?;
        // A market is directly under its site, and a building too.
        let site = id.as_str().rsplit_once('/').map_or("", |(site, _)| site);
        if !here.is_some_and(|here| is_step(site, here.as_str())) {
            return Err(CommandError::NotAtMarket(id.clone()));
        }
        let market = id.clone();
        self.state.act(PlayerFact::Consulted { market }, None)?;
        Ok(request)
    }

    /// Gives the provider the request of the open consult. If none takes it, the outcome is there
    /// at once.
    fn ask(&mut self, request: Request) -> Option<Event> {
        let number = request.consult;
        let taken = match &mut self.provider {
            Some(provider) => provider.submit(request).map_err(NoAnswer::Failed),
            None => Err(NoAnswer::NoProvider),
        };
        if let Err(reason) = taken {
            return self.fall_back(self.time(), reason);
        }
        self.asked = Some(number);
        None
    }

    /// Ends the open consult now with what the provider had for it.
    fn answered(&mut self, result: Result<String, String>) -> Option<Event> {
        let now = self.time();
        let consult = self.state.consult()?;
        let accepted = result.map_err(NoAnswer::Failed).and_then(|text| {
            let proposal = narrator::parse(&text);
            let valid = proposal.and_then(|p| narrator::validate(p, consult, &self.state, now));
            valid.map_err(NoAnswer::Rejected)
        });
        let accepted = match accepted {
            Ok(accepted) => accepted,
            Err(reason) => return self.fall_back(now, reason),
        };
        self.asked = None;
        let shift = accepted.shift().clone();
        self.state.tick(now, MacroFact::NarratorShift(accepted));
        let source = ShiftSource::Narrator;
        Some(Event::DemandShifted { shift, source })
    }

    /// Ends the open consult with the rule `narrator-fallback`.
    fn fall_back(&mut self, time: GameTime, reason: NoAnswer) -> Option<Event> {
        self.asked = None;
        let consult = self.state.consult()?;
        let shift = narrator::fallback(&self.setting, self.state.seed(), consult);
        self.state
            .tick(time, MacroFact::FallbackShift(shift.clone()));
        let source = ShiftSource::Fallback(reason);
        Some(Event::DemandShifted { shift, source })
    }

    /// What the next steps do: the player walks in `direction`, which has a part to the right
    /// and a part forward, as seen from `heading`. That is an angle in radians from north to
    /// east, along the axes of the region that the player is in when a step is taken: after a
    /// step into another region it is measured along that one's. A `direction` of length 1 is as
    /// fast as the player walks, a shorter one is slower, and a longer one is no faster. If one
    /// of the three numbers is not finite, the player stands still. The input stays until the
    /// next call, also after a teleport. Aboard the ship and on a ride no step moves the player
    /// by it.
    pub fn set_move_input(&mut self, direction: [f64; 2], heading: f64) {
        self.live.set_move_input(direction, heading);
    }

    /// What the next steps aboard do with the ship: the form is that of [`Input`], and what a
    /// step makes of it is [`flight::step`](crate::flight::step). The input stays until the next
    /// call, also after a teleport, a take-off, a jump and a landing. On foot no step reads it.
    /// No save
    /// has it: after a load there is no thrust and no turn, and assistance is on.
    pub fn set_flight_input(&mut self, input: Input) {
        self.live.input = input;
    }

    /// The flight of the ship, as the next step starts with it. `None` on foot. An error says
    /// that the terrain of the body cannot be made.
    pub fn flight(&self) -> Result<Option<FlightState>, LookupError> {
        if !self.state.aboard() {
            return Ok(None);
        }
        let position = &self.player().position;
        let world = self.world();
        let up = unit(position.coordinates);
        let ground = match world.ground(&position.body)? {
            Some(ground) => Some(ground.radius_at(up)),
            // Without terrain the radius is the ground (ADR 0020, D7).
            None => world.bodies().radius(&position.body)?,
        };
        let height = ground.map(|ground| dot(position.coordinates, up) - ground);
        Ok(Some(FlightState {
            body: position.body.clone(),
            velocity: self.live.velocity,
            attitude: self.live.attitude(),
            height: height.filter(|height| height.is_finite()),
            assistance: self.live.input.assistance,
        }))
    }

    /// In the next step that is not refused the player jumps, if they are on the ground then.
    /// In the air it does nothing, and it is not kept for the landing. Aboard the ship and on a
    /// ride nobody jumps: that step takes the jump, and nothing comes of it.
    pub fn jump(&mut self) {
        self.live.jump();
    }

    /// Throws `item`, which the player carries, at 10 m/s from where they are: toward
    /// `heading`, which is as that of [`Core::set_move_input`], at the angle `pitch` in radians
    /// above their horizon. Both are any finite number. This is input and no fact: the live
    /// steps move the item, and the one in which it lands writes [`PlayerFact::Threw`]. Until
    /// then it is not in [`Player::carried`], but a save has it as carried. Refused with `Dead`,
    /// `InTheAir`, `Riding`, `Aboard`, `NotCarried`, `NoAim`, `NoSuchPlace`, `Lookup` where a drop
    /// would be, and with `Lacks` or `NoSuchBody` as a step on foot.
    pub fn throw(&mut self, item: PathId, heading: f64, pitch: f64) -> Result<(), CommandError> {
        if self.dead() {
            return Err(CommandError::Dead);
        }
        if self.live.flight(&item).is_some() {
            return Err(CommandError::InTheAir(item));
        }
        self.state.on_foot()?;
        if self.state.aboard() {
            return Err(CommandError::Aboard);
        }
        if !self.player().carried.contains(&item) {
            return Err(CommandError::NotCarried(item));
        }
        if !heading.is_finite() || !pitch.is_finite() {
            return Err(CommandError::NoAim);
        }
        let world = World::new(&self.setting, &self.generators, self.state.seed());
        // The step in which it lands must not fail for want of what it is in.
        // shortcut: asked of the start only; ask it of the whole way if a setting ever has a body
        // where a drop can tell what is there in one place and not in another.
        world.parent_at(&self.live.player.position)?;
        self.live.throw(&world, item, heading, pitch)
    }

    /// Attacks with `item`, a weapon that the player carries, or with none, toward `heading`
    /// and `pitch`, which are as those of [`Core::throw`]. This is input and no fact: the next
    /// live step resolves it, or drops it if that step is refused, and a later call before that
    /// step takes its place (ADR 0022, C1). A command that passes time or moves the player, and a
    /// load, drop it too and make every target whole again (C4). Refused with `Dead`, `InTheAir`,
    /// `Riding`, `Aboard`, `NotCarried`, `NoWeapon`, `NoAim`, `NoSuchPlace`, and with `Lacks` or
    /// `NoSuchBody` as a step on foot.
    pub fn attack(
        &mut self,
        item: Option<PathId>,
        heading: f64,
        pitch: f64,
    ) -> Result<(), CommandError> {
        if self.dead() {
            return Err(CommandError::Dead);
        }
        if let Some(item) = &item
            && self.live.flight(item).is_some()
        {
            return Err(CommandError::InTheAir(item.clone()));
        }
        self.state.on_foot()?;
        if self.state.aboard() {
            return Err(CommandError::Aboard);
        }
        if let Some(item) = &item {
            if !self.player().carried.contains(item) {
                return Err(CommandError::NotCarried(item.clone()));
            }
            if self.weapon(item).is_none() {
                return Err(CommandError::NoWeapon(item.clone()));
            }
        }
        if !heading.is_finite() || !pitch.is_finite() {
            return Err(CommandError::NoAim);
        }
        let world = World::new(&self.setting, &self.generators, self.state.seed());
        let aim = self.live.aim(&world, heading, pitch)?;
        self.live.attack = Some(Attack { weapon: item, aim });
        Ok(())
    }

    /// The weapon that an item which the player has taken is.
    fn weapon(&self, item: &PathId) -> Option<Weapon> {
        let stored = self.state.items().get(item)?;
        self.setting.weapon(&stored.item_kind)
    }

    /// What an attack hits at `time`, from where the player is, if it hits, and what its death
    /// would then be.
    fn strike(&self, attack: &Attack, now: Now) -> Result<Option<Blow>, CommandError> {
        let player = self.player();
        let weapon = match &attack.weapon {
            None => UNARMED,
            // It can have left the player's hands since the call.
            Some(item) if !player.carried.contains(item) => return Ok(None),
            Some(item) => match self.weapon(item) {
                Some(weapon) => weapon,
                None => return Ok(None),
            },
        };
        let world = self.world();
        // Far enough that whatever a part of is in reach of the eyes has its position within.
        let radius = weapon.reach + combat::WIDEST + combat::EYES;
        let found = world.nearby(&player.position, radius, now)?;
        let species = self.species(&player.position.body);
        let species = species.map_err(LookupError::from)?;
        let targets = found.into_iter().filter_map(|one| match one.kind {
            EntityKind::Resident => Some(Target::resident(one.id, &one.position)),
            EntityKind::Animal => {
                let slot = one.parent.slot().strip_prefix("herd-")?;
                let species = species.iter().find(|species| species.id.slot() == slot)?;
                Some(Target::animal(one.id, &one.position, species.size))
            }
            _ => None,
        });
        let eyes = combat::eyes(&player.position);
        let seed = self.state.seed();
        let found = combat::hit(
            seed,
            now.time.0,
            eyes,
            attack.aim,
            weapon,
            targets.collect(),
        );
        let Some(target) = found else { return Ok(None) };
        let left = match combat::herd_of(&target.id) {
            Some((herd, _)) => Some(self.left_of(&herd, now)?),
            None => None,
        };
        let death = PlayerFact::Killed {
            target: target.id.clone(),
            weapon: attack.weapon.clone(),
            ranged: weapon.ranged,
            position: target.position.clone(),
            left,
        };
        let resident = match left {
            None => world.resident(&target.id).map_err(LookupError::from)?,
            Some(_) => None,
        };
        Ok(Some(Blow {
            target,
            damage: weapon.damage,
            death,
            resident,
        }))
    }

    /// What a kill at `now` leaves of the herd with this ID, which has an animal then.
    fn left_of(&self, herd: &PathId, now: Now) -> Result<u64, CommandError> {
        let region = herd
            .as_str()
            .rsplit_once('/')
            .map_or("", |(region, _)| region);
        let region: PathId = region.parse().expect("the ID of a herd of the game");
        let herds = self.herds_at(&region, now).map_err(LookupError::from)?;
        let found = herds.into_iter().find(|found| found.id == *herd);
        Ok(found.map_or(0, |found| found.count.saturating_sub(1)))
    }

    /// Whether the world has the kill that this `killed` says, at the time it is (C8). What the
    /// log alone can tell of it is in [`State::act`].
    fn check_kill(&self, fact: &PlayerFact) -> Result<(), CommandError> {
        let PlayerFact::Killed {
            target,
            weapon,
            ranged,
            position,
            left,
        } = fact
        else {
            return Ok(());
        };
        // `State::act` does not ask this, as a load asks it of the log and `Core::attack` of the
        // state. A replay goes neither way, so it asks here.
        if self.state.aboard() {
            return Err(CommandError::Aboard);
        }
        let wrong = || CommandError::BadKill(target.clone());
        let with = match weapon {
            None => Some(UNARMED),
            Some(item) => self.weapon(item),
        };
        if with.is_none_or(|with| with.ranged != *ranged) {
            return Err(wrong());
        }
        let found = self.world().entity(target, self.now());
        let found = found.map_err(LookupError::from)?;
        // An animal that acted died elsewhere than where it roams (ADR 0022, N1).
        // `Kills::add` refuses what is neither an animal nor a resident.
        let there = found
            .is_some_and(|found| found.kind != EntityKind::Resident || found.position == *position);
        if !there {
            return Err(wrong());
        }
        let herd = combat::herd_of(target);
        let now = match herd {
            Some((herd, _)) => Some(self.left_of(&herd, self.now())?),
            None => None,
        };
        if *left != now {
            return Err(wrong());
        }
        Ok(())
    }

    /// Takes one live step, a sixtieth of a second of the player's motion, in which the game
    /// clock moves 24 time units, and says what happened in it, or changes nothing. Aboard the
    /// ship it flies the ship, and the player with it, by the input of
    /// [`Core::set_flight_input`]; the ship holds still over a body that is gone, or has no
    /// `gm`, and without thrust (ADR 0020). On a ride it takes the player along with the vehicle,
    /// and they walk and hop nowhere. It resolves the pending [`Core::attack`], which a refused
    /// step drops. It is refused with `Dead` where the player is dead, with
    /// `EndOfTime` at the end of time, with `Lacks` for a player on foot on a body without `gm`,
    /// with `NoSuchBody` for one on foot on a body that is gone or has no regions (neither of the
    /// two on a ride), with `Lookup` where the ground, or what an attack could hit, cannot be
    /// told, and with `NoSuchPlace` where
    /// it leads to no place or, aboard, to a velocity that is no number. The
    /// next command, a save, a [`Core::pump`] with an outcome, or a step that reaches a whole game
    /// hour, the end of the time for an answer or the arrival of a ride, or in which a thrown item
    /// lands, an attack kills, an animal hurts the player, the player dies or what harms them
    /// changes, makes facts of all the steps before it. Such a step then runs what is due, makes
    /// the arrival, writes where each item lies, writes `killed`, and writes `endured` where the
    /// harm has changed or the player is hurt.
    ///
    /// On foot and not on a ride, the animals near the player act, and those that hunt attack
    /// (ADR 0022, N1 to N6).
    pub fn step(&mut self) -> Result<Vec<Event>, CommandError> {
        if self.dead() {
            return Err(CommandError::Dead);
        }
        let now = self.time();
        let aboard = self.state.ship().filter(|_| self.state.aboard());
        let aboard = aboard.map(|(id, ship)| self.mass_and_thrust(id, ship));
        let riding = self.state.ride().is_some();
        // At the end of time the step is refused.
        let ride = riding.then(|| self.vehicle_place(GameTime(now.0.saturating_add(live::STEP))));
        // Taken first, so that one that cannot be resolved does not stop every later step.
        let attack = self.live.attack.take();
        let then = GameTime(now.0.saturating_add(live::STEP));
        // The animals move by where the player is when the step begins (ADR 0022, N4).
        let on_foot = aboard.is_none() && !riding;
        let (acting, hunters) = if on_foot {
            self.act(then)
        } else {
            Default::default()
        };
        let blow = match attack {
            Some(attack) => {
                // It aims at the animals where this step has brought them.
                let seen = Now {
                    time: then,
                    acting: &acting,
                    ..self.now()
                };
                self.strike(&attack, seen)?
            }
            None => None,
        };
        let world = World::new(&self.setting, &self.generators, self.state.seed());
        let (landed, threw) = self.live.step(&world, now, aboard, ride)?;
        // Only now: a refused step changes nothing.
        self.live.acting = acting;
        self.live.wounds.keep_near(&self.live.player.position);
        let mut harm = self.harm(&world);
        let to = self.time();
        let consult = self.state.consult();
        let is_late = consult.is_some_and(|consult| consult.deadline <= to);
        let arrives = self.state.ride().is_some_and(|ride| ride.arrival <= to);
        let is_due = is_late || arrives || to.0 / GameTime::HOUR.0 > now.0 / GameTime::HOUR.0;
        let mut outcome = Vec::new();
        let mut down = Vec::new();
        // A step in which a harm kills the player resolves no attack.
        let mut struck = None;
        let mut death = None;
        let mut bites = Vec::new();
        let mut hurt = 0_u32;
        let alive = !self.dead();
        if let Some(blow) = blow.filter(|_| alive) {
            let from = &self.live.player.position;
            if self.live.wounds.hurt(&blow.target, blow.damage, from) {
                let target = blow.target.id;
                death = Some((blow.death, blow.resident, Event::Killed { target }));
            } else {
                let target = blow.target.id;
                struck = Some(Event::Hit { target });
            }
        }
        // Then the animals attack, of which the one that the blow killed does not.
        let slain = death.as_ref().map(|(fact, ..)| fact);
        for hunter in hunters.into_iter().filter(|_| alive) {
            let killed =
                matches!(slain, Some(PlayerFact::Killed { target, .. }) if *target == hunter.id);
            let at = &self.live.player.position;
            let bite = combat::bite(self.state.seed(), &hunter, at, now.0, to.0);
            if let Some(points) = bite.filter(|_| !killed) {
                hurt = hurt.saturating_add(points);
                bites.push(Event::Hurt { by: hunter.id });
            }
        }
        // The step in which the player dies goes into the log.
        if is_due || !threw.is_empty() || death.is_some() || self.dead() {
            if arrives {
                // The steps since the last commit are a wait, which the arrival splits.
                let passed = self.live.take_time();
                outcome = self.wait(passed)?;
                harm = self.harm(&self.world());
            } else {
                self.live.commit(&mut self.state);
                outcome.extend(self.run_due(now, to));
            }
            // Behind what was due: a replay and a load know a step by the move before that.
            for fact in threw {
                if let PlayerFact::Threw { item, .. } = &fact {
                    down.push(Event::ItemLanded { item: item.clone() });
                }
                let done = self.state.act(fact, None);
                done.expect("an item in the air is carried");
            }
            if let Some((fact, resident, event)) = death {
                let done = self.state.act(fact, resident.map(Found::Resident));
                done.expect("a living target, and a weapon that the player carries");
                struck = Some(event);
            }
            self.follow();
        }
        self.endure(harm, hurt);
        let landed = landed.then_some(Event::Landed);
        let events = outcome.into_iter().chain(down).chain(struck);
        Ok(events.chain(bites).chain(landed).collect())
    }

    /// What a step that ends at `time` makes of the animals near the player: those that act
    /// after it, and those that can attack. Nothing where they cannot be made.
    fn act(&self, time: GameTime) -> (Acting, Vec<Hunter>) {
        let world = self.world();
        let from = &self.live.player.position;
        let Ok(Some(ground)) = world.ground(&from.body) else {
            return Default::default();
        };
        let now = Now { time, ..self.now() };
        let found = world.act(&ground, from.coordinates, now);
        found.unwrap_or_default()
    }

    /// Whom a consult asks from now on. `None`, as at the start of a game, after a load and in a
    /// game from [`Core::replay`], means that the fallback runs at once. A consult that is open when
    /// this is called is for the one before, so it takes the fallback when its time is over.
    pub fn set_provider(&mut self, provider: Option<Box<dyn Provider>>) {
        self.provider = provider;
        self.asked = None;
    }

    /// Takes a finished answer from the provider, if there is one, and says what came of it. The
    /// caller does this in each frame: nothing else asks for an answer, and it never waits. With
    /// an answer to the open consult the live steps go into the fact log first, as before a
    /// command. Without one it changes nothing.
    pub fn pump(&mut self) -> Vec<Event> {
        let answer = self.provider.as_mut().and_then(|provider| provider.poll());
        let Some(answer) = answer.filter(|answer| self.asked == Some(answer.consult)) else {
            return vec![];
        };
        self.live.commit(&mut self.state);
        self.answered(answer.result).into_iter().collect()
    }

    pub(crate) fn state(&self) -> &State {
        &self.state
    }

    pub(crate) fn world(&self) -> World<'_> {
        World {
            kept_lines: Some(&self.kept_lines),
            ..World::new(&self.setting, &self.generators, self.state.seed())
        }
    }

    /// The setting that the game was made with or loaded into. With it a caller asks the other
    /// functions of the core about this game. [`sky`](crate::sky::sky) is one, which knows the
    /// bodies of the packs alone: [`Core::sky`] has the generated ones too.
    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    /// The game time, after the live steps too.
    pub fn time(&self) -> GameTime {
        self.live.time(self.state.time())
    }

    /// The player, where the live steps have brought them.
    pub fn player(&self) -> &Player {
        &self.live.player
    }

    /// The fact log, in order, without the live steps since the last commit, which a command, a
    /// step and a [`Core::pump`] can make. Each can change the moves, waits and `endured`s at its
    /// end (ADR 0005, D13).
    pub fn facts(&self) -> &[Fact] {
        self.state.facts()
    }

    /// The hash of all state that a save now would store but the fact log, which is how that
    /// state came about. It compares two games of one setting.
    pub fn state_hash(&self) -> String {
        let hash = self.live.committed(&self.state, State::hash);
        hash.expect("a position is checked before it is stored")
    }

    /// The ID of the region that a position is in, above or below its ground. `None` if
    /// it is the centre of its body or not finite, or if the game has no such body with
    /// regions, and for a generated body where the generator fails.
    pub fn region(&self, position: &Position) -> Option<PathId> {
        self.world().region_id(position)
    }

    /// The place on the ground straight above or below a position. `None` where
    /// [`Core::region`] gives `None`, and where the ground is too far from the centre of the
    /// body for a number. An error says that the terrain of the body cannot be made.
    pub fn ground(&self, position: &Position) -> Result<Option<Position>, LookupError> {
        Ok(self.world().on_ground(position)?)
    }

    /// [`Core::ground`] of each of these places of one body, in their order, as coordinates.
    /// The body and its terrain are made once for all of them.
    pub fn grounds(
        &self,
        body: &PathId,
        places: &[[f64; 3]],
    ) -> Result<Vec<Option<[f64; 3]>>, LookupError> {
        let ground = self.world().ground(body)?;
        let under = |&place: &[f64; 3]| {
            let found = ground.as_ref()?.at(unit(place)).coordinates;
            has_direction(found).then_some(found)
        };
        Ok(places.iter().map(under).collect())
    }

    /// The gravity under the player, in metres per second squared, as the next live step uses it
    /// if it moves the player or the ship. It points at the centre of the body. On foot it is the
    /// same at every height, that at the radius; aboard it is that at the height of the ship.
    /// Where a step on foot is refused for want of it, this gives the same error, and so it does
    /// aboard, where the ship then holds still. A ship has a gravity at a body without regions
    /// too. A pack can give a `gm` and a radius with which it is infinite or 0.
    pub fn gravity(&self) -> Result<f64, CommandError> {
        let world = self.world();
        let bodies = world.bodies();
        let position = &self.player().position;
        let body = &position.body;
        if !self.state.aboard() {
            return live::gravity(bodies, body);
        }
        let radius = bodies.radius(body).map_err(LookupError::from)?;
        radius.ok_or_else(|| CommandError::NoSuchBody(body.clone()))?;
        let gm = live::gm_of(bodies, body)?;
        let height = dot(position.coordinates, unit(position.coordinates));
        // Not by the square of the height, which can be no number.
        Ok(gm / height / height)
    }

    /// The health, hunger, thirst and fatigue of the player at [`Core::time`], what each harm
    /// takes from them, and whether they are dead. It follows from the facts of use, sleep,
    /// exposure and hurts and the time since, and is stored nowhere.
    pub fn condition(&self) -> Condition {
        self.state.life().at(self.time())
    }

    /// The environment of the body with this ID. `None` for a body of a pack that gives it
    /// none, which means that the body is harmless, for an ID that is no body of the game, and
    /// for a generated body where the generator fails.
    pub fn environment(&self, body: &PathId) -> Option<Environment> {
        self.world().bodies().environment(body)
    }

    /// How often the game has worked out where a resident is, since it was made or loaded. Only
    /// [`Core::entity`], [`Core::nearby`] and [`Core::contents`] do that, a take, which looks
    /// its item up, a live step that has an attack to resolve, which asks what is near, and
    /// [`Core::replay`] where it checks the kill of a resident. A wait does not, however long it
    /// is.
    pub fn schedule_evaluations(&self) -> u64 {
        self.evaluations.get()
    }

    /// How many macro ticks the game has run, since it was made or loaded.
    pub fn macro_ticks(&self) -> u64 {
        self.ticks
    }

    /// How often a macro tick has worked out what becomes of a market, since the game was made or
    /// loaded.
    pub fn market_visits(&self) -> u64 {
        self.visits
    }

    /// The market with this ID, if a pack has it. [`Setting::records`] gives the IDs. A market is
    /// no [`Entity`]: the queries of these do not give it.
    pub fn market(&self, id: &PathId) -> Option<Market> {
        let record = self.setting.record(RecordType::Market, id.as_str())?;
        Market::of(record, self.state.markets().get(id))
    }

    pub(crate) fn now(&self) -> Now<'_> {
        Now {
            time: self.time(),
            evaluations: &self.evaluations,
            kills: self.state.kills(),
            acting: &self.live.acting,
            suspended: self.state.suspended(),
        }
    }

    /// The site, building, container, item, resident, vehicle, ship or animal with this ID, if
    /// it is in the world. A promoted item or ship is given as long as the game has its body,
    /// but for an item that is used up.
    pub fn entity(&self, id: &PathId) -> Result<Option<Entity>, LookupError> {
        if self.state.used().contains_key(id) {
            return Ok(None);
        }
        if let Some((id, item)) = self.state.items().get_key_value(id) {
            let flying = self.flying(id, item);
            let item = flying.as_ref().unwrap_or(item);
            let parents = Parents::new(&self.world(), iter::once(item))?;
            return Ok(self.stored(id, item, &parents));
        }
        if self.ship_id().as_ref() == Some(id) {
            let Some((id, thing)) = self.ship_thing()? else {
                return Ok(None);
            };
            let parents = Parents::new(&self.world(), iter::once(&thing))?;
            return self.stored_ship(&id, &thing, &parents);
        }
        Ok(self.world().entity(id, self.now())?)
    }

    /// The sites, buildings, containers, items, residents, vehicles, animals and the ship within
    /// `radius` metres of the player, in a straight line, in the order of their IDs. Of the
    /// animals only those that [`MOST_ANIMALS`](crate::wildlife::MOST_ANIMALS) and
    /// [`ANIMAL_DISTANCE`](crate::wildlife::ANIMAL_DISTANCE) allow. The residents, the vehicles
    /// and the animals are where they are at [`Core::time`]. What the player carries is not
    /// among them: [`Player::carried`] has it.
    pub fn nearby(&self, radius: f64) -> Result<Vec<Entity>, LookupError> {
        let here = &self.player().position;
        let below = self.world().nearby(here, radius, self.now())?;
        self.with_stored(below, |place| match place {
            Place::Carried => false,
            Place::In { position, .. } => within(position, here, radius),
        })
    }

    /// What is directly in the region, site, building, container or line with this ID, in the
    /// order of the IDs. A resident is in the building where they are at [`Core::time`], or in
    /// the site when they are on the way between two. For the ID of the player, what they carry.
    /// For the ID of a body, the promoted items whose region the world no longer has, and the
    /// ship where the world has no region for it. It gives no animal: [`Core::herds`] counts
    /// them.
    pub fn contents(&self, id: &PathId) -> Result<Vec<Entity>, LookupError> {
        let below = self.world().contents(id, self.now())?;
        // What an item is in now is a step of what it was dropped in or landed in, or its body.
        // One in the air is in the region under it.
        let mut found = self.with_stored(below, |place| match place {
            Place::Carried => *id == self.player().id,
            Place::In { parent, position } => {
                is_step(id.path(), parent.path()) || *id == position.body
            }
        })?;
        found.retain(|entity| entity.parent == *id);
        Ok(found)
    }

    /// The state of an item in the air as the queries give it: where its flight has brought it,
    /// in the region under it. `None` if it is not in the air.
    fn flying(&self, id: &PathId, item: &StoredItem) -> Option<StoredItem> {
        let position = self.live.flight(id)?.at.clone();
        let parent = self.region(&position);
        let parent = parent.expect("an item in the air is in a region");
        Some(StoredItem {
            item_kind: item.item_kind.clone(),
            place: Place::In { parent, position },
        })
    }

    /// A promoted item, as its stored state has it, in what the world has around it now. `None`
    /// if the game has no such body.
    fn stored(&self, id: &PathId, item: &StoredItem, parents: &Parents) -> Option<Entity> {
        let player = self.player();
        let (parent, position) = match &item.place {
            Place::Carried => (Some(player.id.clone()), &player.position),
            Place::In { parent, position } => (parents.now(parent, &position.body), position),
        };
        parent.map(|parent| Entity {
            id: id.clone(),
            kind: EntityKind::Item(item.item_kind.clone()),
            parent,
            position: position.clone(),
            direction: None,
        })
    }

    /// The ship as [`Core::stored`] gives an item, with its direction.
    fn stored_ship(
        &self,
        id: &PathId,
        ship: &StoredItem,
        parents: &Parents,
    ) -> Result<Option<Entity>, LookupError> {
        let Some(entity) = self.stored(id, ship, parents) else {
            return Ok(None);
        };
        let direction = if self.state.aboard() {
            self.live.attitude()
        } else {
            self.landed_attitude(ship)?
        };
        Ok(Some(Entity {
            kind: EntityKind::Ship,
            direction: Some(direction),
            ..entity
        }))
    }

    /// Puts the saved layer over what the layers below give: the promoted items go, and those
    /// in a `wanted` place come back as they are stored.
    /// shortcut: this looks at every promoted item; index them by region when a player has
    /// touched hundreds of thousands.
    fn with_stored(
        &self,
        mut found: Vec<Entity>,
        wanted: impl Fn(&Place) -> bool,
    ) -> Result<Vec<Entity>, LookupError> {
        let (items, used) = (self.state.items(), self.state.used());
        found.retain(|entity| !items.contains_key(&entity.id) && !used.contains_key(&entity.id));
        let flying: BTreeMap<&PathId, StoredItem> = (self.live.flights())
            .filter_map(|(id, _)| Some((id, self.flying(id, items.get(id)?)?)))
            .collect();
        let stored = || {
            let now = items
                .iter()
                .map(|(id, item)| (id, flying.get(id).unwrap_or(item)));
            now.filter(|(_, item)| wanted(&item.place))
        };
        let ship = self.ship_thing()?.filter(|(_, ship)| wanted(&ship.place));
        let things = stored().map(|(_, item)| item);
        let things = things.chain(ship.iter().map(|(_, ship)| ship));
        let parents = Parents::new(&self.world(), things)?;
        found.extend(stored().filter_map(|(id, item)| self.stored(id, item, &parents)));
        if let Some((id, ship)) = &ship {
            found.extend(self.stored_ship(id, ship, &parents)?);
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    /// The save of this game (`docs/adr/0006-save-format.md`), with the live steps in its fact
    /// log, though not in that of the game. How fast the player falls is not in it, nor how fast
    /// the ship flies, how it is turned or what [`Core::set_flight_input`] set. Nor is what a
    /// target of an attack has lost, where an animal that acts is, or an attack that no step has
    /// resolved. The caller decides where the bytes live.
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        let write = |state: &State| save::write(&self.setting, &self.generators, state);
        self.live.committed(&self.state, write)
    }

    /// The game of a save, which can be any bytes, in this setting. A save of another setting is
    /// an error, and so is one that no game wrote, as far as a load checks that
    /// (`docs/adr/0006-save-format.md`, D13). What this world does not have as the save has it
    /// is no error: the game loads with all that the save has, and the report says what differs,
    /// with no line for the ship, a hunted herd or a dead resident.
    pub fn load(setting: Setting, bytes: &[u8]) -> Result<(Self, LoadReport), LoadError> {
        Self::load_with(setting, GeneratorSet::standard(), bytes)
    }

    /// As [`Core::load`], with these generators in place of the standard ones. If one gives an
    /// error, the save does not load ([`LoadError::Generate`]). A generator that gives another
    /// kind of content than its name stands for is a fault of the caller: this call, or a later
    /// one that meets it, panics.
    pub fn load_with(
        setting: Setting,
        generators: GeneratorSet,
        bytes: &[u8],
    ) -> Result<(Self, LoadReport), LoadError> {
        let (state, report) = save::read(&setting, &generators, bytes)?;
        let mut core = Self {
            setting,
            generators,
            live: Live::new(state.player()),
            track: None,
            kept_lines: KeptLines::default(),
            walking: false,
            state,
            evaluations: Cell::new(0),
            ticks: 0,
            visits: 0,
            provider: None,
            asked: None,
        };
        core.set_off();
        Ok((core, report))
    }
}

/// Whether a player who is `here` can take what lies at `position`.
pub(crate) fn in_reach(position: &Position, here: &Position) -> bool {
    within(position, here, REACH)
}

/// Refuses a place that the player cannot be at. `aboard`: in a flown ship, which can be at a
/// body without regions, such as a star.
pub(crate) fn check_place(
    world: &World,
    place: &Position,
    aboard: bool,
) -> Result<(), CommandError> {
    let bodies = world.bodies();
    let found = if aboard {
        bodies.radius(&place.body).map(|radius| radius.is_some())
    } else {
        bodies.try_shape(&place.body).map(|shape| shape.is_some())
    };
    if !found.map_err(LookupError::from)? {
        return Err(CommandError::NoSuchBody(place.body.clone()));
    }
    has_direction(place.coordinates)
        .then_some(())
        .ok_or(CommandError::NoSuchPlace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// D13 of issue 29. The test puts the clock there itself: no wait is so long.
    #[test]
    fn a_step_past_the_end_of_time_changes_nothing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let setting = Setting::load(&root.join("settings/demo/setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let mut core = Core::new_game(setting, 7).unwrap();
        let waited = |units| PlayerFact::Waited {
            duration: GameTime(units),
        };
        core.state.act(waited(u64::MAX - 47), None).unwrap();
        core.set_move_input([0.0, 1.0], 0.0);
        assert_eq!(core.step(), Ok(vec![]));
        let read = |core: &Core| {
            let place = core.player().position.clone();
            (core.facts().to_vec(), core.time(), place, core.state_hash())
        };
        let before = read(&core);
        assert_eq!(before.1, GameTime(u64::MAX - 23));
        assert_eq!(core.step(), Err(CommandError::EndOfTime));
        assert_eq!(read(&core), before);

        // The steps that were taken can still be logged.
        let duration = GameTime(23);
        core.command(Command::Wait { duration }).unwrap();
        assert_eq!(core.time(), GameTime(u64::MAX));
        assert_eq!(
            core.facts()[0].kind(),
            &FactKind::Player(waited(u64::MAX - 23))
        );
        assert_eq!(core.facts().len(), 3);
    }

    /// A flight step can end at a place and still have no velocity: the ceiling takes away a speed
    /// that is more than any number. The test sets the speed itself.
    #[test]
    fn a_flight_step_to_no_velocity_changes_nothing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let setting = Setting::load(&root.join("settings/demo/setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let mut core = Core::new_game(setting, 7).unwrap();
        let to = core.ship().unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        core.command(Command::TakeOff).unwrap();
        core.set_flight_input(Input {
            thrust: [0.0; 3],
            turn: [0.0; 3],
            assistance: false,
        });
        core.live.velocity = [f64::MAX; 3];
        let read = |core: &Core| (core.time(), core.state_hash(), core.flight());
        let before = read(&core);
        assert_eq!(core.step(), Err(CommandError::NoSuchPlace));
        assert_eq!(read(&core), before);
    }

    /// The clock cannot count to the end of this jump. The test puts the clock there itself.
    #[test]
    fn a_jump_past_the_end_of_time_changes_nothing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-jump");
        let setting = Setting::load(&root.join("setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let mut core = Core::new_game(setting, 7).unwrap();
        let to = core.ship().unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        core.command(Command::TakeOff).unwrap();
        let duration = GameTime(u64::MAX - core.time().0 - 1);
        core.state
            .act(PlayerFact::Waited { duration }, None)
            .unwrap();
        let body: PathId = "auth:/rim/lode/pebble-2".parse().unwrap();
        let read = |core: &Core| (core.facts().to_vec(), core.time(), core.state_hash());
        let before = read(&core);
        assert_eq!(core.jump_plan(&body), Err(CommandError::EndOfTime));
        let jump = Command::JumpTo { body };
        assert_eq!(core.command(jump), Err(CommandError::EndOfTime));
        assert_eq!(read(&core), before);
    }

    /// ADR 0020, D32. No game and no save reaches so much money, so the test puts the balance
    /// there itself, with a purchase of nothing.
    #[test]
    fn a_refit_that_would_bring_more_money_than_can_be_counted_is_refused() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-refit");
        let setting = Setting::load(&root.join("setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        // The tank brings 30.
        for (balance, fits) in [(u64::MAX - 30, true), (u64::MAX - 29, false)] {
            let mut core = Core::new_game(setting.clone(), 7).unwrap();
            let to = core.ship().unwrap().unwrap().position;
            core.command(Command::Teleport { to }).unwrap();
            let line: PathId = "auth:/rim/lode/pebble/loop".parse().unwrap();
            let bought = PlayerFact::Bought {
                to: line.clone(),
                line,
                price: 0,
                balance,
            };
            core.state.act(bought, None).unwrap();
            let sold = core.command(Command::Refit {
                bay: 1,
                module: String::new(),
            });
            if fits {
                assert_eq!(sold, Ok(vec![Event::Refitted]));
                assert_eq!(core.money(), u64::MAX);
            } else {
                assert_eq!(sold, Err(CommandError::TooMuchMoney));
                assert_eq!(core.money(), balance);
                assert_eq!(core.ship().unwrap().unwrap().modules.len(), 3);
            }
        }
    }

    /// A2 of issue 292. No command opens a consult aboard, and a take-off takes longer than the
    /// time for an answer. So the test sets the take-off itself, which takes no time.
    #[test]
    fn a_consult_that_falls_due_in_a_jump_has_its_outcome_before_the_jump() {
        const HOUR: u64 = GameTime::HOUR.0;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-jump");
        let setting = Setting::load(&root.join("setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let mut core = Core::new_game(setting, 7).unwrap();
        let site = "auth:/rim/lode/pebble/r0-3-3/site-1";
        let market: PathId = format!("{site}/market").parse().unwrap();
        let lamp: PathId = format!("{site}/lamp").parse().unwrap();
        // 5 minutes before a whole hour, so that the answer is due between two ticks.
        let duration = GameTime(HOUR - HOUR / 12);
        core.command(Command::Wait { duration }).unwrap();
        let to = core.entity(&lamp).unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        let silent = narrator::FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
        core.set_provider(Some(Box::new(silent)));
        core.command(Command::ConsultNarrator { market }).unwrap();
        let to = core.ship().unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        let (to, ship) = core.departure().unwrap();
        let fact = PlayerFact::TookOff { to };
        core.state.act_on_ship(fact, Some(ship)).unwrap();
        let seq = core.facts().len();

        let body = "auth:/rim/lode/pebble-2".parse().unwrap();
        let events = core.command(Command::JumpTo { body }).unwrap();
        let end = 3 * HOUR - HOUR / 12;
        assert!(
            matches!(
                events.as_slice(),
                [
                    Event::DemandShifted { .. },
                    Event::TimePassed { .. },
                    Event::Jumped
                ]
            ),
            "{events:?}"
        );
        let found: Vec<_> = core.facts()[seq..]
            .iter()
            .map(|fact| match fact.kind() {
                FactKind::Player(PlayerFact::Waited { duration }) => ("waited", duration.0),
                FactKind::Macro(MacroFact::Markets(_)) => ("tick", fact.time().0),
                FactKind::Macro(MacroFact::FallbackShift(_)) => ("fallback", fact.time().0),
                FactKind::Player(PlayerFact::Jumped { .. }) => ("jumped", fact.time().0),
                _ => ("another", fact.time().0),
            })
            .collect();
        let expected = [
            ("waited", 2 * HOUR),
            ("tick", HOUR),
            ("fallback", HOUR + HOUR / 12),
            ("tick", 2 * HOUR),
            ("jumped", end),
        ];
        assert_eq!(found, expected);
    }

    /// Point 3 of the ruling on issue 33: a deadline is never past the largest `u64`. A consult at
    /// that time would have no time for an answer.
    #[test]
    fn a_consult_near_the_end_of_time_ends_there() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-narrator");
        let setting = Setting::load(&root.join("setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let market = setting.records(RecordType::Market).next();
        let market: PathId = market.unwrap().0.parse().unwrap();
        let mut core = Core::new_game(setting, 7).unwrap();
        let lamp = market.as_str().replace("/market", "/lamp").parse().unwrap();
        let to = core.entity(&lamp).unwrap().unwrap().position;
        core.command(Command::Teleport { to }).unwrap();
        let duration = GameTime(u64::MAX - 100);
        core.state
            .act(PlayerFact::Waited { duration }, None)
            .unwrap();

        let silent = narrator::FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
        core.set_provider(Some(Box::new(silent)));
        let consult = Command::ConsultNarrator { market };
        core.command(consult.clone()).unwrap();
        for _ in 0..4 {
            assert_eq!(core.step(), Ok(vec![]));
        }
        assert_eq!(core.step(), Err(CommandError::EndOfTime));
        let duration = GameTime(4);
        core.command(Command::Wait { duration }).unwrap();
        let last = core.facts().last().unwrap();
        assert_eq!(last.time(), GameTime(u64::MAX));
        assert!(matches!(
            last.kind(),
            FactKind::Macro(MacroFact::FallbackShift(_))
        ));
        assert_eq!(core.command(consult), Err(CommandError::EndOfTime));
    }
}

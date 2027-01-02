//! The transport network, as a player at a stop uses it (ADR 0016, D14).

use std::collections::BTreeSet;

use godot::prelude::*;
use palimpsest_core::{
    command::Command,
    lookup::{EntityKind, LookupError},
    path_id::PathId,
    record::RecordType,
    transport::{Departure, MOST_DEPARTURES, STOP_REACH},
};

use crate::{
    Core,
    shared::{answer, path_id},
};

#[godot_api(secondary)]
impl Core {
    /// What the player has, in the smallest unit of money.
    #[func]
    fn money(&self) -> i64 {
        i64::try_from(self.game.money()).unwrap_or(i64::MAX)
    }

    /// The next `count` departures at the stops that the player is at, of all lines that run, in the
    /// order of their times: an `Array[Dictionary]`, each with the path IDs `line` and `to`, the
    /// stop that the vehicle goes to next, their names `name` and `to_name`, the `time` that it
    /// leaves at, in time units, and the `fare` of the line.
    #[func]
    fn departures(&self, count: i64) -> Variant {
        let count = usize::try_from(count).unwrap_or(0);
        answer(self.stops_here().map(|stops| {
            let found = self.leaving(&stops, count).into_iter().filter_map(|it| {
                // Always there: the departure is of a line of the game.
                let line = self.game.line(&it.line)?;
                Some(vdict! {
                    "line" => it.line.as_str(),
                    "name" => line.name.as_str(),
                    "to" => it.to.as_str(),
                    "to_name" => self.stop_name(&it.to).as_str(),
                    "time" => it.time.0.cast_signed(),
                    "fare" => i64::from(line.fare),
                })
            });
            found.collect::<Array<VarDictionary>>()
        }))
    }

    /// What the client marks of the site with this path ID (ADR 0018, D1), as seen from `origin`:
    /// a `Dictionary` of `lines`, a `PackedStringArray` of the names of those that stop there, and,
    /// for a site, `landing`, the place where a landing at it puts a ship.
    #[func]
    fn marks(&self, site: GString, origin: PackedFloat64Array) -> Variant {
        answer(path_id(&site).and_then(|site| {
            let view = self.view(&origin)?;
            let lines = self
                .game
                .lines_at(&site)
                .map_err(|error| error.to_string())?;
            let lines = lines.iter().map(|line| GString::from(&line.name));
            let mut found = vdict! { "lines" => &lines.collect::<PackedStringArray>() };
            let landing = self.game.landing_place(&site);
            if let Some(landing) = landing.map_err(|error| error.to_string())? {
                found.set("landing", view.place(landing.coordinates));
            }
            Ok(found)
        }))
    }

    /// The other stops of the lines that leave the stops that the player is at, in the order of
    /// their IDs: an `Array[Dictionary]`, each with the path ID `id` and the `name`.
    #[func]
    fn goals(&self) -> Variant {
        answer(self.stops_here().map(|here| {
            // shortcut: a line that leaves so rarely that it is not among the most departures that
            // one query gives is left out; if it happens, ask `Core::lines_at`, which gives
            // suspended ones too.
            let found = self.leaving(&here, MOST_DEPARTURES).into_iter();
            let lines: BTreeSet<PathId> = found.map(|it| it.line).collect();
            let stops = lines.iter().filter_map(|id| self.game.line(id));
            let stops = stops.flat_map(|line| line.stops);
            let goals: BTreeSet<PathId> = stops.filter(|stop| !here.contains(stop)).collect();
            let goals = goals.iter().map(|id| {
                vdict! {
                    "id" => id.as_str(),
                    "name" => self.stop_name(id).as_str(),
                }
            });
            goals.collect::<Array<VarDictionary>>()
        }))
    }

    /// The ticket that the player holds: a `Dictionary`, empty without one, with the `name` of its
    /// line and the `to_name` of the stop that it goes to.
    #[func]
    fn ticket(&self) -> VarDictionary {
        let Some(ticket) = self.game.ticket() else {
            return VarDictionary::new();
        };
        vdict! {
            "name" => self.line_name(&ticket.line).as_str(),
            "to_name" => self.stop_name(&ticket.to).as_str(),
        }
    }

    /// Buys a ticket for one ride on the line with this path ID to its stop `to`.
    #[func]
    fn buy_ticket(&mut self, line: GString, to: GString) -> GString {
        let command =
            path_id(&line).and_then(|line| path_id(&to).map(|to| Command::BuyTicket { line, to }));
        self.act(command)
    }

    /// What boarding would do now, unless a tick of its wait suspends the line: a `Dictionary` with
    /// the `departure` that it takes and the `arrival` at the destination of the ticket, both in
    /// time units.
    #[func]
    fn boarding(&self) -> Variant {
        answer(self.game.boarding().map(|boarding| {
            vdict! {
                "departure" => boarding.departure.time.0.cast_signed(),
                "arrival" => boarding.arrival.0.cast_signed(),
            }
        }))
    }

    /// Boards with the ticket: time passes to the departure that `boarding` gives. Nothing is
    /// boarded where a tick on the way suspends the line.
    #[func]
    fn board(&mut self) -> GString {
        self.act(Ok(Command::Board))
    }

    /// The ride that the player is on: a `Dictionary`, empty if they are on none, with the path ID
    /// `line` of its line, the path ID `to` of the stop that they leave it at and the time units
    /// that are `left` until they are there.
    #[func]
    fn ride(&self) -> VarDictionary {
        let Some(ride) = self.game.ride() else {
            return VarDictionary::new();
        };
        vdict! {
            "line" => ride.line.as_str(),
            "to" => ride.to.as_str(),
            "left" => ride.arrival.0.saturating_sub(self.game.time().0).cast_signed(),
        }
    }

    /// The name of the line of the ride that the player is on, and that of the stop that they leave
    /// it at: a `PackedStringArray`, empty if they are on none. Apart from `ride`, which the client
    /// asks on every frame: the names change only with the ride.
    #[func]
    fn ride_names(&self) -> PackedStringArray {
        let names = self.game.ride().map(|ride| {
            let names = [self.line_name(&ride.line), self.stop_name(&ride.to)];
            names.iter().map(GString::from).collect()
        });
        names.unwrap_or_default()
    }

    /// The trip of the core's plan from here to the stop `to`: a `Dictionary` with the `fare` of
    /// its rides together, its `risk` in parts per thousand and its `legs` in order, each with the
    /// path ID `line`, which is empty for a walk, the line's `name`, the path ID `to` where it
    /// ends, its `to_name`, and its `departure` and `arrival` in time units.
    #[func]
    fn trip(&self, to: GString) -> Variant {
        let plan = path_id(&to).and_then(|to| {
            let plan = self.game.trip(&to);
            plan.map_err(|error| error.to_string())
        });
        answer(plan.map(|plan| {
            let legs = plan.legs.iter().map(|leg| {
                let line = leg.line.as_ref();
                vdict! {
                    "line" => line.map_or("", |id| id.as_str()),
                    "name" => line.map_or_else(String::new, |id| self.line_name(id)).as_str(),
                    "to" => leg.to.as_str(),
                    "to_name" => self.stop_name(&leg.to).as_str(),
                    "departure" => leg.departure.0.cast_signed(),
                    "arrival" => leg.arrival.0.cast_signed(),
                }
            });
            vdict! {
                "fare" => plan.fare.cast_signed(),
                "risk" => i64::from(plan.risk),
                "legs" => &legs.collect::<Array<VarDictionary>>(),
            }
        }))
    }
}

impl Core {
    /// The sites within `STOP_REACH` of the player, which is where the core lets them buy and
    /// board at a stop. A site that no vehicle leaves is among them and has no departures.
    fn stops_here(&self) -> Result<Vec<PathId>, LookupError> {
        let near = self.game.nearby(STOP_REACH)?.into_iter();
        let sites = near.filter(|it| matches!(it.kind, EntityKind::Site(_)));
        Ok(sites.map(|it| it.id).collect())
    }

    fn leaving(&self, stops: &[PathId], count: usize) -> Vec<Departure> {
        let all = stops
            .iter()
            .flat_map(|stop| self.game.departures(stop, count));
        let mut all: Vec<Departure> = all.collect();
        all.sort_by(|a, b| (a.time, &a.line, &a.to).cmp(&(b.time, &b.line, &b.to)));
        all.truncate(count);
        all
    }

    fn line_name(&self, id: &PathId) -> String {
        let line = self.game.line(id);
        line.map_or_else(|| id.to_string(), |line| line.name)
    }

    /// The name that a pack gives a stop, or else the region and the slot at the end of its ID:
    /// the whole ID of a generated site is longer than a row of the page.
    fn stop_name(&self, id: &PathId) -> String {
        let name = self.name(RecordType::Site, id.as_str());
        if name != id.as_str() {
            return name.to_owned();
        }
        let mut parts = name.rsplit('/');
        let (slot, region) = (parts.next(), parts.next());
        format!(
            "{}/{}",
            region.unwrap_or_default(),
            slot.unwrap_or_default()
        )
    }
}

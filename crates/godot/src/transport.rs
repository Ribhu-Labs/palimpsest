//! The transport network, as a player at a stop uses it (ADR 0016, D14).

use godot::prelude::*;
use palimpsest_core::{
    lookup::{EntityKind, LookupError},
    path_id::PathId,
    record::RecordType,
    transport::{Departure, STOP_REACH},
};

use crate::{Core, shared::answer};

#[godot_api(secondary)]
impl Core {
    /// What the player has, in the smallest unit of money.
    #[func]
    fn money(&self) -> i64 {
        i64::try_from(self.game.money()).unwrap_or(i64::MAX)
    }

    /// The next `count` departures at the stops that the player is at, of all lines, in the order
    /// of their times: an `Array[Dictionary]`, each with the path IDs `line` and `to`, the stop that
    /// the vehicle goes to next, their names `name` and `to_name`, the `time` that it leaves at, in
    /// time units, and the `fare` of the line.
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
}

impl Core {
    /// The sites within `STOP_REACH` of the player, which is where the core lets them buy and
    /// board at a stop. Those that no vehicle leaves are no stops.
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

    /// The name that a pack gives a stop, or else the region and the slot at the end of its ID:
    /// the whole ID of a generated site is longer than a row of the page.
    fn stop_name(&self, id: &PathId) -> String {
        let name = self.name(RecordType::Site, id.as_str());
        if name != id.as_str() {
            return name.to_owned();
        }
        let mut parts = name.rsplit('/');
        let (slot, region) = (parts.next(), parts.next());
        format!("{}/{}", region.unwrap_or_default(), slot.unwrap_or_default())
    }
}

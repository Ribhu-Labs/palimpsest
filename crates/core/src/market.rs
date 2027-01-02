//! The macro level in milestone 1: what the rule `market` makes of a market in one macro tick
//! (`docs/adr/0010-macro-tick-and-market.md`).

use crate::{
    clock::GameTime,
    fact::{ChangedMarket, MacroFact, State, StoredMarket},
    path_id::PathId,
    record::RecordType,
    setting::{Record, Setting},
    transport,
};

/// A market as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Market {
    /// What is sold there, a plain name.
    pub good: String,
    pub stock: u32,
    /// Of one unit of the good, in the smallest unit of money.
    pub price: u32,
}

impl Market {
    pub(crate) fn of(record: &Record, stored: Option<&StoredMarket>) -> Option<Self> {
        let StoredMarket { stock, price } = match stored {
            Some(stored) => *stored,
            None => Rates::of(record)?.start(),
        };
        let good = record.get("good")?.as_str()?.to_owned();
        Some(Self { good, stock, price })
    }
}

/// The numbers of a `market` record.
struct Rates {
    stock: u32,
    target_stock: u32,
    capacity: u32,
    production: u32,
    consumption: u32,
    base_price: u32,
    min_price: u32,
    max_price: u32,
}

impl Rates {
    /// Those of every market of the setting, in the order of the IDs.
    fn all(setting: &Setting) -> Vec<(PathId, Self)> {
        let markets = setting.records(RecordType::Market);
        let checked = "checked when the setting loaded";
        let rates = |(id, record): (&str, _)| {
            let id = id.parse().expect(checked);
            (id, Self::of(record).expect(checked))
        };
        markets.map(rates).collect()
    }

    fn of(record: &Record) -> Option<Self> {
        Some(Self {
            stock: record.integer("stock")?,
            target_stock: record.integer("target_stock")?,
            capacity: record.integer("capacity")?,
            production: record.integer("production_per_tick")?,
            consumption: record.integer("consumption_per_tick")?,
            base_price: record.integer("base_price")?,
            min_price: record.integer("min_price")?,
            max_price: record.integer("max_price")?,
        })
    }

    /// The market before its first tick.
    fn start(&self) -> StoredMarket {
        self.with_stock(self.stock)
    }

    /// The market after a tick that found this stock, with this shift in percent, which is not
    /// below -100.
    fn next(&self, stock: u32, percent: i32) -> StoredMarket {
        let all = u64::from(stock) + u64::from(self.production);
        let part = u64::from(100_u32.saturating_add_signed(percent));
        let left = all.saturating_sub(u64::from(self.consumption) * part / 100);
        self.with_stock(left.min(self.capacity.into()) as u32)
    }

    /// The market with this stock and the price that goes with it.
    fn with_stock(&self, stock: u32) -> StoredMarket {
        // The largest product of two `u32` still fits.
        let price = u64::from(self.base_price) * u64::from(self.target_stock);
        let price = price / u64::from(stock.max(1));
        let price = price.clamp(self.min_price.into(), self.max_price.into()) as u32;
        StoredMarket { stock, price }
    }
}

/// Of the hours that a wait up to `now` reached, only those after this can still tick behind the
/// move that comes after it: the last one. The step that reached it made the wait and the move.
pub(crate) fn before_last_hour(now: GameTime) -> GameTime {
    let last = now.0 - now.0 % GameTime::HOUR.0;
    GameTime(last.saturating_sub(1))
}

/// Runs the macro tick of each whole hour after `from` and up to `to`, one after another: the
/// rule `market`, and then the rule `transport`. Gives how many there were, and how many markets
/// they visited.
pub(crate) fn run_ticks(
    setting: &Setting,
    state: &mut State,
    from: GameTime,
    to: GameTime,
) -> (u64, u64) {
    let hour = GameTime::HOUR.0;
    let ticks = (to.0 / hour).saturating_sub(from.0 / hour);
    if ticks == 0 {
        return (0, 0);
    }
    let markets = Rates::all(setting);
    let supplies = transport::supplies(setting);
    let mut visits = 0;
    for tick in from.0 / hour + 1..=to.0 / hour {
        let mut changed = Vec::new();
        for (id, rates) in &markets {
            let before = state.markets().get(id).copied();
            let before = before.unwrap_or_else(|| rates.start());
            let percent = state.demand().get(id).map_or(0, |shift| shift.percent);
            let after = rates.next(before.stock, percent);
            visits += 1;
            if after != before {
                let (id, StoredMarket { stock, price }) = (id.clone(), after);
                changed.push(ChangedMarket { id, stock, price });
            }
        }
        if !changed.is_empty() {
            state.tick(GameTime(tick * hour), MacroFact::Markets(changed));
        }
        // The rules of a tick run in the order of their names: `market`, then `transport`.
        let lines = transport::changes(&supplies, state);
        if !lines.is_empty() {
            state.tick(GameTime(tick * hour), MacroFact::Lines(lines));
        }
    }
    (ticks, visits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// P7 of issue 32, whatever a pack has, and "Invariants" of `docs/verification.md`.
        #[test]
        fn a_tick_works_out_the_stock_and_then_the_price(
            numbers: [u32; 6],
            stock: u32,
            small in 0..4u32,
            bounds: [u32; 2],
            percent in prop_oneof![Just(0), -20..=20i32],
        ) {
            let [at_start, target_stock, capacity, production, consumption, base_price] = numbers;
            let [min_price, max_price] = [bounds[0].min(bounds[1]), bounds[0].max(bounds[1])];
            // Small stocks too: any `u32` is hardly ever 0.
            for stock in [stock, small] {
                let rates = Rates {
                    stock: at_start,
                    target_stock,
                    capacity,
                    production,
                    consumption,
                    base_price,
                    min_price,
                    max_price,
                };
                let wide = u128::from;
                let price = |stock: u128| {
                    let price = wide(base_price) * wide(target_stock) / stock.max(1);
                    price.clamp(wide(min_price), wide(max_price))
                };
                let all = wide(stock) + wide(production);
                // Point 1 of the ruling on issue 33. Without a shift it is what the record gives.
                let used = wide(consumption) * (100 + percent) as u128 / 100;
                prop_assert!(percent != 0 || used == wide(consumption));
                let left = all.saturating_sub(used);
                let expected = left.min(wide(capacity));
                let next = rates.next(stock, percent);
                prop_assert_eq!(wide(next.stock), expected);
                prop_assert_eq!(wide(next.price), price(expected));
                prop_assert!(next.stock <= capacity);
                prop_assert!((min_price..=max_price).contains(&next.price));

                // At the start only the price is worked out.
                let start = rates.start();
                prop_assert_eq!(start.stock, at_start);
                prop_assert_eq!(wide(start.price), price(wide(at_start)));
            }
        }
    }
}

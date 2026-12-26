//! Markets and their news.

use godot::prelude::*;
use palimpsest_core::{
    command::Command,
    fact::{FactKind, MacroFact, PlayerFact},
    lookup::EntityKind,
    record::RecordType,
};

use crate::{
    Core,
    shared::{answer, path_id},
};

#[godot_api(secondary)]
impl Core {
    /// The markets that have the centre of their site within `radius` metres of the player, in the
    /// order of the IDs of the sites: an `Array[Dictionary]`. Each has the path ID `id`, the `name`
    /// of its site, the `good`, the `stock` and the `price`. Near is not at: the core decides where a
    /// consult can be.
    #[func]
    fn markets_near(&self, radius: f64) -> Variant {
        let setting = self.game.setting();
        let markets = || setting.records(RecordType::Market).map(|(id, _)| id);
        answer(self.game.nearby(radius).map(|near| {
            let sites = near
                .iter()
                .filter(|it| matches!(it.kind, EntityKind::Site(_)));
            let near = sites
                .flat_map(|site| markets().filter(|id| site_of(id) == site.id.as_str()))
                .filter_map(|id| Some((id, self.game.market(&id.parse().ok()?)?)));
            let near = near.map(|(id, market)| {
                vdict! {
                    "id" => id,
                    "name" => self.name(RecordType::Site, site_of(id)),
                    "good" => market.good.as_str(),
                    "stock" => market.stock,
                    "price" => market.price,
                }
            });
            near.collect::<Array<VarDictionary>>()
        }))
    }

    /// The last news of a market: a `Dictionary` with the path ID `market`, the `name` of its site,
    /// and whether the consult is still `open`. If it is not, the `text` is what the player was
    /// told, and the `source` is `narrator` or `fallback`; else both are empty. The whole is empty
    /// if the player never asked. It is read from the fact log, so a load has it too.
    #[func]
    fn news(&self) -> VarDictionary {
        // shortcut: a game with no consult reads the whole log each time, until the log is so long
        // that a frame feels it. Then the core has to say which fact it was.
        for fact in self.game.facts().iter().rev() {
            let (market, source, text) = match fact.kind() {
                FactKind::Player(PlayerFact::Consulted { market }) => (market, "", ""),
                FactKind::Macro(MacroFact::NarratorShift(accepted)) => {
                    let shift = accepted.shift();
                    (&shift.market, "narrator", shift.text.as_str())
                }
                FactKind::Macro(MacroFact::FallbackShift(shift)) => {
                    (&shift.market, "fallback", shift.text.as_str())
                }
                _ => continue,
            };
            return vdict! {
                "market" => market.as_str(),
                "name" => self.name(RecordType::Site, site_of(market.as_str())),
                "open" => source.is_empty(),
                "source" => source,
                "text" => text,
            };
        }
        VarDictionary::new()
    }

    /// Asks for news at the market with this path ID. `news` has what comes of it, at once or after
    /// a `pump`, a step or a wait.
    #[func]
    fn consult(&mut self, market: GString) -> GString {
        self.act(path_id(&market).map(|market| Command::ConsultNarrator { market }))
    }
}

/// The site of a market, which is directly under it.
fn site_of(market: &str) -> &str {
    market.rsplit_once('/').map_or("", |(site, _)| site)
}

//! A mana ability a static ability gives to permanents ("Lands you control have '{T}: Add one mana of any color'", CR
//! 113.10, 604.1): each permanent it reaches can be tapped for that mana too, by the moves of any mana ability.
//!
//! The ability is walked as a card of its own (a piece, as one an Aura gives), so its costs and its mana are built by
//! `mana_ability`; `granted_mana` then makes its moves with each permanent that has it. What is not read exactly keeps the
//! declaration of its modifier (`modifier:grantActivatedAbility`).

use super::core::{Builder, card_of};
use super::statics::{IN_PLAY, READY, while_untapped};
use crate::cards::card_fields::symbols;
use crate::cards::graph::other;
use crate::cards::readers::{controller_of_self, is_type};
use crate::kinds::UNKNOWN_KINDS;
use crate::net::{BIG_GUARD, renamed_arcs};
use crate::{Guard, Ir, Kind, Map, Sym, ir, lin, sym};

/// The declaration of such a modifier when nothing plays it.
const DECLARED: &str = "modifier:grantActivatedAbility";

/// The types a permanent that is no creature may have.
const PERMANENTS: [&str; 5] = ["Land", "Artifact", "Enchantment", "Planeswalker", "Battle"];

/// A mana ability a card gives to a player's permanents.
#[derive(Clone, Debug)]
pub struct ManaGrant {
    /// The card that gives it, and its player.
    side: Sym,
    pub name: Sym,
    /// It gives it from its owner's graveyard (CR 113.6b), not from the battlefield.
    buried: bool,
    condition: Ir,
    objects: Ir,
    /// The player whose permanents have it.
    pub holder: Sym,
    /// The ability, walked as a card of that player.
    pub piece: Sym,
}

/// A permanent that may have the ability: the name its places have, the card it is, what it is as a creature.
struct Holder {
    place: Sym,
    card: Sym,
    definition: Ir,
    creature: Option<Kind>,
}

/// A card that gives it, the place marked while it is where it does, and what else must hold.
type Giving<'a> = (&'a ManaGrant, Sym, Option<Guard>);

/// A mana ability given to lands of a player (`mana_given_to_lands`).
pub struct GivenToLands {
    pub holder: Sym,
    pub piece: Sym,
    pub ability: Ir,
    /// Marked while the card that gives it is where it does.
    pub marker: Sym,
    /// Its condition: while it holds, while it does not.
    pub gate: Option<(Guard, Guard)>,
    pub lands: Vec<Sym>,
}

/// Has this object no other field than these?
fn only(node: &Ir, known: &[&str]) -> bool {
    let mut fields = node.entries().iter();
    fields.all(|(key, value)| known.contains(&key.as_str()) || value.is_null())
}
fn whole(amount: &Ir) -> bool {
    let value = if amount.kind() == "integer" {
        amount.get("value")
    } else {
        amount
    };
    matches!(value, Ir::Int(n) if *n > 0)
}
/// `{G}`, `{C}{C}`: symbols of one colour each.
fn plain_mana(mana: &Ir) -> bool {
    let each = symbols(mana.text());
    !each.is_empty()
        && each
            .iter()
            .all(|s| matches!(*s, "W" | "U" | "B" | "R" | "G" | "C"))
}

/// Is this filter one the net reads on every permanent, by its types?
fn read_filter(where_: &Ir) -> bool {
    match where_.kind() {
        "and" | "or" => {
            let operands = where_.get("operands").items();
            !operands.is_empty() && operands.iter().all(read_filter)
        }
        "not" => read_filter(where_.get("operand")),
        "cardTypeContains" | "subtypeContains" => !where_.get("value").text().is_empty(),
        "isToken" => true,
        _ => false,
    }
}
fn asks_subtype(where_: &Ir) -> bool {
    where_.walk().iter().any(|n| n.kind() == "subtypeContains")
}

/// "{T}(, a cost): Add mana", whose cost and mana are the same whichever permanent has it.
fn read_ability(ability: &Ir) -> bool {
    let costs = ability.get("costs").items();
    let taps = |cost: &Ir| cost.kind() == "tap" && cost.get("object").kind() == "self";
    let paid = |cost: &Ir| match cost.kind() {
        "payMana" => {
            let cost = cost.get("manaCost").text();
            !cost.is_empty() && !cost.contains(['X', '/'])
        }
        "payLife" => whole(cost.get("amount")),
        _ => false,
    };
    let [adds] = ability.get("effects").items() else {
        return false;
    };
    let mana = adds.get("mana");
    let makes = match mana.kind() {
        "chooseColor" => {
            only(mana, &["kind", "amount"])
                && (mana.get("amount").is_null() || whole(mana.get("amount")))
        }
        "chooseOne" => {
            let options = mana.get("options").items();
            only(mana, &["kind", "options"])
                && !options.is_empty()
                && options
                    .iter()
                    .all(|o| plain_mana(o) && symbols(o.text()).len() == 1)
        }
        _ => plain_mana(mana),
    };
    ability.kind() == "manaAbility"
        && only(ability, &["kind", "source", "costs", "effects"])
        && costs.iter().filter(|c| taps(c)).count() == 1
        && costs.iter().all(|c| taps(c) || paid(c))
        && adds.kind() == "addMana"
        && only(adds, &["kind", "mana", "player", "spendRestriction"])
        && (adds.get("player").is_null() || controller_of_self(adds.get("player")))
        && !adds
            .get("spendRestriction")
            .get("chosenCreatureTypeFromSource")
            .truthy()
        && makes
}

/// Whether a static of this rule works from its owner's graveyard; None when it is another rule, or works elsewhere.
fn works_buried(rule: &Ir) -> Option<bool> {
    let from = rule.get("activeWhile");
    let known = rule.kind() == "staticAbility"
        && only(
            rule,
            &["kind", "source", "activeWhile", "condition", "modifiers"],
        );
    if !known || from.is_null() {
        return known.then_some(false);
    }
    match from.get("zone").kind() {
        _ if from.kind() != "inZone" || from.get("object").kind() != "self" => None,
        "battlefield" => Some(false),
        "graveyard" => Some(true),
        _ => None,
    }
}

/// The players whose permanents this modifier reaches (it reaches none when it is not read).
fn reached_players(objects: &Ir, side: Sym) -> Vec<Sym> {
    let whose = objects.get("controller");
    match objects.kind() {
        "self" if only(objects, &["kind"]) => vec![side],
        "permanents"
            if only(objects, &["kind", "controller", "where", "excludeSource"])
                && (objects.get("where").is_null() || read_filter(objects.get("where"))) =>
        {
            match whose.kind() {
                "" | "eachPlayer" => vec![side, other(side)],
                "controllerOf" if controller_of_self(whose) => vec![side],
                "opponentsOf" if controller_of_self(whose.get("player")) => vec![other(side)],
                _ => vec![],
            }
        }
        _ => vec![],
    }
}

/// The players a modifier of this rule gives a mana ability the net builds; none when it is not such a modifier.
fn given_to(rule: &Ir, modifier: &Ir, side: Sym) -> Vec<Sym> {
    let own = modifier.get("objects").kind() == "self";
    let read = modifier.kind() == "grantActivatedAbility"
        && only(modifier, &["kind", "objects", "ability"])
        && read_ability(modifier.get("ability"))
        && works_buried(rule).is_some_and(|buried| !(buried && own));
    if read {
        reached_players(modifier.get("objects"), side)
    } else {
        vec![]
    }
}

/// Does this static give a mana ability that `granted_mana` builds? (`gated`: the net reads its condition)
pub fn gives_mana(rule: &Ir, modifier: &Ir, side: Sym, gated: bool) -> bool {
    let condition = rule.get("condition");
    let holds = !condition.truthy()
        || gated
        || while_untapped(condition) && works_buried(rule) == Some(false);
    holds && !given_to(rule, modifier, side).is_empty()
}

/// The mana abilities the cards of a player give, and the definition each ability is walked by. An ability several cards
/// give is one ability: having it twice gives no other choice.
pub fn mana_grants(cards: &[(Sym, Vec<(Sym, Ir)>)]) -> (Vec<ManaGrant>, Vec<(Sym, Sym, Ir)>) {
    let (mut grants, mut pieces): (Vec<ManaGrant>, Vec<(Sym, Sym, Ir)>) = (vec![], vec![]);
    for (side, cards) in cards {
        for (name, definition) in cards {
            for rule in definition.get("rules").items() {
                for modifier in rule.get("modifiers").items() {
                    let ability = modifier.get("ability");
                    for holder in given_to(rule, modifier, *side) {
                        let known = pieces
                            .iter()
                            .find(|(q, _, held)| *q == holder && held == ability)
                            .map(|(_, piece, _)| *piece);
                        let piece = known.unwrap_or_else(|| {
                            let piece = sym!("{name}:gives:{}", pieces.len());
                            pieces.push((holder, piece, ability.clone()));
                            piece
                        });
                        grants.push(ManaGrant {
                            side: *side,
                            name: *name,
                            buried: works_buried(rule) == Some(true),
                            condition: rule.get("condition").clone(),
                            objects: modifier.get("objects").clone(),
                            holder,
                            piece,
                        });
                    }
                }
            }
        }
    }
    (grants, pieces)
}

/// `n` or more of these are there.
fn there(places: &[Sym], n: f64) -> Guard {
    let rest = places[1..].iter().map(|p| (-1.0, *p, false));
    Guard::ge(places[0], lin(n, rest, -BIG_GUARD))
}
/// None of these is there.
fn not_there(places: &[Sym]) -> Guard {
    let rest = places[1..].iter().map(|p| (-1.0, *p, false));
    Guard::le(places[0], lin(0.0, rest, -BIG_GUARD))
}

impl Builder {
    /// Each permanent that a static ability gives a mana ability is tapped for that mana while the card that gives it is
    /// there. The permanent is taken from where its own {T} abilities take it: one tap pays for one ability, and a
    /// creature that came under its player's control this turn is not there yet (CR 302.6). Run once every kind is
    /// registered, before what reads the moves that tap a permanent for mana.
    pub fn granted_mana(&mut self) {
        let grants = std::mem::take(&mut self.mana_grants);
        let mut pieces: Vec<(Sym, Sym)> = grants.iter().map(|g| (g.holder, g.piece)).collect();
        pieces.sort();
        pieces.dedup();
        for (side, piece) in pieces {
            let mut moves = self.net.transitions.all();
            moves.retain(|t| t.side == Some(side) && t.card == Some(piece));
            for t in &moves {
                self.net.transitions.remove(t.id); // (nobody has the ability by itself)
            }
            let given: Vec<Giving> = grants
                .iter()
                .filter(|g| (g.holder, g.piece) == (side, piece))
                .filter_map(|g| {
                    let (marker, condition) = self.gives_now(g)?;
                    Some((g, marker, condition))
                })
                .collect();
            for holder in self.mana_holders(side) {
                let taken: Vec<&Giving> = given
                    .iter()
                    .filter(|(g, ..)| self.has_given(g, side, &holder))
                    .collect();
                if taken.is_empty() {
                    continue;
                }
                if holder.creature.as_ref().is_some_and(|info| info.blank) {
                    // it lost its abilities, those given before that too (CR 613.7): which came first is not known
                    self.said(sym!("{DECLARED}:lost"));
                    continue;
                }
                for (n, guards) in Self::ways_given(&taken, side, holder.card)
                    .iter()
                    .enumerate()
                {
                    for t in &moves {
                        let to: Map<Sym, Sym> = ["bf", "tapped"]
                            .map(|zone| {
                                (
                                    sym!("{zone}:{side}:{piece}"),
                                    sym!("{zone}:{side}:{}", holder.place),
                                )
                            })
                            .into_iter()
                            .collect();
                        let mut made = (**t).clone();
                        made.id = if n == 0 {
                            sym!("{}^{}", t.id, holder.place)
                        } else {
                            sym!("{}:if{n}^{}", t.id, holder.place)
                        };
                        let does = t.label.as_str().strip_prefix(piece.as_str());
                        let does = does.unwrap_or(t.label.as_str());
                        made.label = if holder.place == holder.card {
                            sym!("{}{does}", holder.card)
                        } else {
                            sym!("{}{does} ({})", holder.card, holder.place)
                        };
                        made.card = Some(holder.card);
                        made.inputs = renamed_arcs(&t.inputs, &to);
                        made.reads = renamed_arcs(&t.reads, &to);
                        made.outputs = renamed_arcs(&t.outputs, &to);
                        made.paid = t.paid_renamed(&to);
                        made.guards.extend(guards.iter().copied());
                        made.tell("manaGiven", true); // (`card` and `ability` tell the ability, not the permanent)
                        if holder.place != holder.card {
                            made.tell("sourceKind", holder.place);
                        }
                        self.net.add(made);
                    }
                }
            }
        }
        self.mana_grants = grants;
    }

    /// The lands that have a mana ability from a static the net plays, and while what: what `mana_colors` reads of them.
    pub fn mana_given_to_lands(&mut self) -> Vec<GivenToLands> {
        let mut out = vec![];
        for grant in self.mana_grants.clone() {
            let Some((marker, _)) = self.gives_now(&grant) else {
                continue; // (declared with its modifier)
            };
            let mut lands: Vec<Sym> = vec![];
            for holder in self.mana_holders(grant.holder) {
                let itself = (grant.side, grant.name) == (grant.holder, holder.card);
                if !is_type(&holder.definition, "Land".into())
                    || lands.contains(&holder.card)
                    || !self.has_given(&grant, grant.holder, &holder)
                {
                    continue;
                }
                if itself && grant.objects.get("excludeSource").truthy() {
                    self.said("manaColors:anotherSource"); // (two of them give it to each other)
                    continue;
                }
                lands.push(holder.card);
            }
            if lands.is_empty() {
                continue;
            }
            let rules = self.card_def(grant.holder, grant.piece);
            out.push(GivenToLands {
                holder: grant.holder,
                piece: grant.piece,
                ability: rules.get("rules").items()[0].clone(),
                marker,
                gate: self.static_gate(grant.side, &grant.condition),
                lands,
            });
        }
        out
    }

    /// The place that is marked while the card is where it gives the ability, and what else must hold; None when the net
    /// does not read its condition (`gives_mana`: it is declared).
    fn gives_now(&mut self, grant: &ManaGrant) -> Option<(Sym, Option<Guard>)> {
        let (side, name) = (grant.side, grant.name);
        let condition = &grant.condition;
        let gate = self.static_gate(side, condition).map(|(holds, _)| holds);
        let untapped = !grant.buried && while_untapped(condition);
        if condition.truthy() && gate.is_none() && !untapped {
            return None;
        }
        let zone = match (grant.buried, untapped) {
            (true, _) => "gy",
            (_, true) => READY,
            _ => IN_PLAY,
        };
        Some((sym!("{zone}:{side}:{name}"), gate))
    }

    /// The permanents a player may have.
    fn mana_holders(&self, side: Sym) -> Vec<Holder> {
        let mut out = vec![];
        for ((q, kind), info) in self.sorted_kinds() {
            if q != side {
                continue;
            }
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                out.push(Holder {
                    place: kind,
                    card: kind,
                    definition: ir!({"name": kind, "typeLine": "Creature"}),
                    creature: Some(info),
                });
                continue;
            }
            // (the back of a transforming card has a definition of its own: what is in play is that face)
            let named = [Some(kind), info.base, Some(card_of(&info, kind))];
            let card = named
                .into_iter()
                .flatten()
                .find(|name| self.defined(side, *name).is_some_and(Ir::truthy))
                .unwrap_or_else(|| card_of(&info, kind));
            let definition = match self.defined(side, card) {
                Some(definition) => definition.clone(),
                None => self.definition_of(side, kind, &info),
            };
            out.push(Holder {
                place: kind,
                card,
                definition,
                creature: Some(info),
            });
        }
        for (card, definition) in self.sorted_definitions(side) {
            if !is_type(&definition, "Creature".into())
                && PERMANENTS.iter().any(|t| is_type(&definition, (*t).into()))
                && self.net.has(sym!("bf:{side}:{card}"))
            {
                out.push(Holder {
                    place: card,
                    card,
                    definition,
                    creature: None,
                });
            }
        }
        out
    }

    /// Does this card give the ability to that permanent, while it is where it works?
    fn has_given(&mut self, grant: &ManaGrant, side: Sym, holder: &Holder) -> bool {
        if grant.objects.kind() == "self" {
            return (grant.side, grant.name) == (side, holder.card);
        }
        let where_ = grant.objects.get("where");
        match &holder.creature {
            Some(info) => {
                let accepted = self.kind_accepts(Some(&holder.definition), info, where_);
                if !accepted && info.animated && asks_subtype(where_) {
                    // the subtypes the animation gives it are not on its card
                    self.said(sym!("{DECLARED}:animated"));
                }
                accepted
            }
            None => self.matches(&holder.definition, where_),
        }
    }

    /// What must be there for a permanent to have the ability, one list per way: one of the cards that give it whatever
    /// happens; else one of those that ask for more, while none of the first is there (the choice would be the same one).
    fn ways_given(taken: &[&Giving], side: Sym, card: Sym) -> Vec<Vec<Guard>> {
        let itself = |g: &ManaGrant| g.objects.kind() == "self";
        // "other creatures you control": two of them give it to each other
        let another = |g: &ManaGrant| {
            g.objects.get("excludeSource").truthy() && (g.side, g.name) == (side, card)
        };
        let (free, asking): (Vec<&&Giving>, Vec<&&Giving>) = taken
            .iter()
            .partition(|(g, _, condition)| condition.is_none() && !another(g));
        if free.iter().any(|(g, ..)| itself(g)) {
            return vec![vec![]]; // it is its own: there, and untapped, as it is tapped
        }
        let mut always: Vec<Sym> = free.iter().map(|(_, marker, _)| *marker).collect();
        always.sort();
        always.dedup();
        let mut ways: Vec<Vec<Guard>> = vec![];
        if !always.is_empty() {
            ways.push(vec![there(&always, 1.0)]);
        }
        for (g, marker, condition) in asking {
            let least = if another(g) { 2.0 } else { 1.0 };
            let mut guards = vec![there(&[*marker], least)];
            guards.extend(*condition);
            if !always.is_empty() {
                guards.push(not_there(&always));
            }
            ways.push(guards);
        }
        ways
    }
}

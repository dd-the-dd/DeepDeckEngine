//! Permanents that enter as a copy of a creature in play (CR 614.12, 707.2, 707.9).
//!
//! What such a card becomes is a creature of its own: the copied one's body, abilities and mana value, with the exceptions
//! ("except it's a Bird in addition to its other types and it has flying"). So each creature it may copy gives it a form: a
//! definition walked like a card's, whose statics, triggers and abilities the net builds like any other's. A form is only on
//! the battlefield; anywhere else it is the card itself (`forms_leave`).

use super::core::{Builder, creatures, front, name_of};
use super::tools::{parts, variant};
use crate::cards::graph::other;
use crate::cards::readers::{
    is_type, mana_value, number, power, split_faces, toughness, x_entering,
};
use crate::kinds::{FORM, Form, Kind, UNKNOWN_KINDS, in_play_places, line_words};
use crate::net::{BIG_GUARD, Family, Op};
use crate::zones::IDLE_ZONES;
use crate::{Arcs, Expr, Guard, Ir, Map, Set, Sym, Transition, constant, ir, lin, sym};

type Pick = (Ir, Sym, Sym);

/// Where a form is the card itself.
const CARD_ZONES: [&str; 7] = ["hand", "lib", "gy", "exile", "flash", "recast", "adventure"];

/// Told of a cast whose creature's enter triggers a permanent in play stops.
pub const TRIGGERS_STOPPED: &str = "triggersStopped";

/// How a card enters as a copy.
#[derive(Clone, Debug)]
pub struct Copying {
    /// What the copied permanent must be, its mana value against the mana spent left out.
    pub filter: Ir,
    /// Its mana value is at most the mana spent to cast the card.
    pub by_mana: bool,
    /// Only one its controller controls.
    pub own: bool,
    pub optional: bool,
    /// What the copy is besides the copied values.
    pub effect: Ir,
}

fn within_mana_spent(node: &Ir) -> bool {
    node.kind() == "compare"
        && node.get("operator").text() == "<="
        && node.get("left").kind() == "manaValueOf"
        && node.get("right").kind() == "manaSpentToCast"
}

/// How the card enters as a copy of a permanent on the battlefield; None for any other card.
pub fn copying(definition: &Ir) -> Option<Copying> {
    for rule in definition.get("rules").items() {
        let event = rule.get("event");
        if rule.kind() != "replacementEffect"
            || event.kind() != "wouldEnterBattlefield"
            || event.get("object").kind() != "self"
        {
            continue;
        }
        let found = rule.get("replacement").items().iter().find_map(|effect| {
            let decision = rule.get("decisions").items().iter().find(|d| {
                d.kind() == "chooseBattlefieldPermanent" && d.get("id") == effect.get("decisionId")
            })?;
            (effect.kind() == "copyEnteringPermanent").then_some((effect, decision))
        });
        let Some((effect, decision)) = found else {
            continue;
        };
        let asked = decision.get("where");
        let (filter, by_mana) = if !asked.truthy() {
            (creatures(), false)
        } else if within_mana_spent(asked) {
            (ir!({"kind": "any"}), true)
        } else if asked.kind() == "and" {
            let parts = asked.get("operands").items();
            let kept: Vec<Ir> = parts
                .iter()
                .filter(|p| !within_mana_spent(p))
                .cloned()
                .collect();
            let by_mana = kept.len() < parts.len();
            (asked.with("operands", Ir::list(kept)), by_mana)
        } else {
            (asked.clone(), false)
        };
        return Some(Copying {
            filter,
            by_mana,
            own: decision.get("controlledByEnteringController").truthy(),
            optional: decision.get("optional").truthy(),
            effect: effect.clone(),
        });
    }
    None
}

/// The type line in its two halves, and what is between them.
fn halves(line: &str) -> (String, String) {
    for dash in [" — ", " - "] {
        if let Some((types, subtypes)) = line.split_once(dash) {
            return (types.to_owned(), subtypes.to_owned());
        }
    }
    (line.to_owned(), String::new())
}

fn with_word(half: &mut String, word: &str) {
    if !half.split_whitespace().any(|w| w == word) {
        if !half.is_empty() {
            half.push(' ');
        }
        half.push_str(word);
    }
}

/// The copied creature's definition with the copy's exceptions (CR 707.9b), as the Engine applies them.
fn copied_with(name: Sym, copied: &Ir, effect: &Ir) -> Ir {
    let (mut types, mut subtypes) = halves(&front(copied.get("typeLine")));
    let without = |half: &str, word: &str| -> String {
        half.split_whitespace()
            .filter(|w| *w != word)
            .collect::<Vec<_>>()
            .join(" ")
    };
    types = without(&types, "Token");
    let mut rules: Vec<Ir> = copied
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map() && !matches!(r.kind(), "adventureSpell" | "rulesMarker"))
        .cloned()
        .collect();
    let keyword = |keyword: &Ir| ir!({"kind": "keywordAbility", "source": ir!({"kind": "self"}), "ability": ir!({"kind": keyword})});
    let mut out = copied
        .without(&["isToken", "transformedFrom"])
        .with("name", name)
        .with("manaCost", front(copied.get("manaCost")));
    if effect.get("removeLegendary").truthy() {
        types = without(&types, "Legendary");
    }
    rules.extend(effect.get("grantKeywords").items().iter().map(keyword));
    for except in effect.get("except").items() {
        match except.kind() {
            "setBasePowerToughness" => {
                let size = |key: &str| {
                    let n = except.get(key);
                    if n.is_map() {
                        n.get("value").clone()
                    } else {
                        n.clone()
                    }
                };
                out = out
                    .with("power", size("power").py_str())
                    .with("toughness", size("toughness").py_str());
                rules.retain(|r| {
                    let sets = |m: &Ir| {
                        matches!(
                            m.kind(),
                            "setBasePowerToughness" | "setPower" | "setToughness"
                        ) && m.get("object").or(m.get("objects")).kind() == "self"
                    };
                    r.kind() != "staticAbility" || !r.get("modifiers").items().iter().any(sets)
                });
            }
            "removeManaCost" => out = out.with("manaCost", "").without(&["manaValue"]),
            "addSupertype" => {
                let added = except.get("supertype").text();
                if !types.split_whitespace().any(|w| w == added) {
                    types = format!("{added} {types}");
                }
            }
            "removeSupertype" => types = without(&types, except.get("supertype").text()),
            "addCardType" => with_word(&mut types, except.get("cardType").text()),
            "addSubtypes" => {
                for subtype in except.get("subtypes").items() {
                    with_word(&mut subtypes, subtype.text());
                }
            }
            "setCreatureSubtypes" => {
                subtypes.clear();
                for subtype in except.get("subtypes").items() {
                    with_word(&mut subtypes, subtype.text());
                }
            }
            "grantKeyword" => rules.push(keyword(except.get("keyword"))),
            "grantAbility" => rules.push(except.get("ability").clone()),
            _ => {}
        }
    }
    let line = if subtypes.is_empty() {
        types
    } else {
        format!("{types} — {subtypes}")
    };
    out.with("typeLine", line).with("rules", Ir::list(rules))
}

/// `arcs` without one of each of `gone`.
fn taken_out(arcs: &mut Arcs, gone: &[(Sym, Expr)]) {
    for arc in gone {
        if let Some(at) = arcs.iter().position(|held| held == arc) {
            arcs.remove(at);
        }
    }
}

impl Builder {
    /// The form `name` is, for `side`.
    pub fn form(&self, side: Sym, name: Sym) -> Option<Form> {
        self.forms.get(&side)?.get(&name).copied()
    }

    /// The creatures of the two lists, as what a copy of them copies: the faces of a card with several.
    pub fn creatures_listed(&self, decks: &Map<Sym, Vec<Ir>>) -> Vec<Ir> {
        let mut out = vec![];
        for definition in decks.values().flatten() {
            let faces = split_faces(definition);
            if faces.is_empty() {
                out.push(definition.clone());
            } else {
                out.extend(faces);
            }
        }
        out.retain(|d| front(d.get("typeLine")).contains("Creature"));
        out
    }

    /// Give each card of the lists that enters as a copy its forms of `copied`; the forms made, by side.
    pub fn make_forms(&mut self, copied: &[Ir]) -> Vec<(Sym, Ir)> {
        let mut made = vec![];
        for (side, deck) in self.decks.clone() {
            for card in &deck {
                let Some(how) = copying(card) else {
                    continue;
                };
                for definition in copied {
                    let (shown, card_name) = (name_of(definition), name_of(card));
                    // (a copy of one that may itself enter as a copy is that card again)
                    if shown == card_name || copying(definition).is_some() {
                        continue;
                    }
                    let shown_line = front(definition.get("typeLine"));
                    if !self.matches(
                        &definition.with("typeLine", shown_line.clone()),
                        &how.filter,
                    ) {
                        continue;
                    }
                    let whole = |name: Sym| front(&Ir::Str(name));
                    let name = sym!("{}{FORM}{}", whole(shown), whole(card_name));
                    if self.defines(side, name) {
                        continue;
                    }
                    let form = copied_with(name, definition, &how.effect);
                    let line = line_words(&form.get("typeLine").py_str());
                    let held = Form {
                        card: card_name,
                        copied: shown,
                        line,
                        plain: line == line_words(&shown_line),
                        mana_value: mana_value(definition) as i64,
                    };
                    self.forms.entry(side).or_default().insert(name, held);
                    self.piece(side, name, form.clone());
                    made.push((side, form));
                }
            }
        }
        made
    }

    /// The kinds of `q`'s creatures a card copies for `form`: the copied card, a token copy with its values, and one that
    /// is this form already. The root kinds only, or every one derived from them too.
    fn copied_kinds(&self, q: Sym, name: Sym, form: Form) -> Vec<Sym> {
        let printed = |info: &Kind| {
            info.copy_of.is_none_or(|card| {
                let definition = self.defined(q, card).cloned().unwrap_or_default();
                !(info.not_legendary && super::legends::is_legendary(&definition))
                    && info.power == power(&definition)
                    && info.toughness == toughness(&definition).max(1.0)
            })
        };
        let mut out: Vec<Sym> = self
            .net
            .kinds
            .iter()
            .filter(|((s, kind), info)| {
                *s == q
                    && !UNKNOWN_KINDS.contains(&kind.as_str())
                    && !info.animated
                    && self
                        .shown_of(q, *kind, info)
                        .is_some_and(|shown| shown == form.copied || shown == name)
                    && printed(info)
            })
            .map(|((_, kind), _)| *kind)
            .collect();
        out.sort_unstable();
        out
    }

    /// Where the creatures of `copied_guards`' entry are.
    fn copied_places(&self, wanted: &[(Sym, Sym, Form)]) -> Vec<Sym> {
        let mut out: Vec<Sym> = wanted
            .iter()
            .flat_map(|(q, name, form)| {
                self.copied_kinds(*q, *name, *form)
                    .into_iter()
                    .flat_map(|kind| in_play_places(&self.net, *q, kind))
            })
            .collect::<Set<Sym>>()
            .into_iter()
            .collect();
        out.sort_unstable();
        out
    }

    /// The right side of a guard on how many creatures there are to copy.
    pub fn copied_rhs(&self, anchor: Sym, wanted: &[(Sym, Sym, Form)], n: f64) -> Expr {
        let others = self
            .copied_places(wanted)
            .into_iter()
            .filter(|p| *p != anchor);
        lin(n, others.map(|p| (-1.0, p, false)), -BIG_GUARD)
    }

    /// There is a creature to copy among `wanted`, or there is none.
    fn copied_guard(&mut self, wanted: Vec<(Sym, Sym, Form)>, there: bool) -> Option<Guard> {
        let anchor = *self.copied_places(&wanted).first()?;
        let (op, n) = if there { (Op::Ge, 1.0) } else { (Op::Le, 0.0) };
        let rhs = self.copied_rhs(anchor, &wanted, n);
        let guard = self.late(Guard::new(anchor, op, rhs, Family::Structural));
        self.copied_guards.push((guard, wanted, n));
        Some(guard)
    }

    /// The mana a cast spends (CR 202.3's "mana spent to cast it"): its coloured part and what its generic part comes to.
    fn mana_spent(t: &Transition, side: Sym) -> Option<Expr> {
        let paid = sym!("mana:{side}");
        let mut sum = 0.0;
        for (_, w) in t.inputs.iter().filter(|(p, _)| *p == paid) {
            sum += w.constant()?;
        }
        let Some((_, generic)) = t.generic else {
            return Some(constant(sum));
        };
        let held = generic.as_lin()?;
        Some(lin(held.constant + sum, held.terms.iter().copied(), sum))
    }

    /// What must hold for the cast to spend `least` mana: None when it never does.
    fn spends(&mut self, t: &Transition, side: Sym, least: f64) -> Option<Vec<Guard>> {
        let Some(spent) = Self::mana_spent(t, side) else {
            self.said("entersAsCopy:manaSpent");
            return None;
        };
        if let Some(n) = spent.constant() {
            return (n >= least).then(Vec::new);
        }
        let held = spent.as_lin()?;
        if held.floor >= least {
            return Some(vec![]);
        }
        // sum + a*p + the rest >= least, read on the first place
        let first = held.terms[0];
        let rest = held.terms[1..]
            .iter()
            .map(|t| (-t.coef / first.coef, t.place, false));
        let rhs = lin((least - held.constant) / first.coef, rest, -BIG_GUARD);
        Some(vec![if first.coef > 0.0 {
            Guard::ge(first.place, rhs)
        } else {
            Guard::le(first.place, rhs)
        }])
    }

    /// One cast per creature it may enter as a copy of, on either side, and the one that copies nothing (the first), each
    /// with what its enter triggers pick and the creature it is once there. Each X is a cast of its own already: a copy is
    /// left out where its mana value is more than the mana spent.
    ///
    /// Told: `copies`, the copied creature's name; `copiesOf`, who controls it; `enters`, the form it takes.
    pub fn copy_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
        definition: &Ir,
        picks: &[Pick],
    ) -> Vec<(Transition, Vec<Pick>, Sym)> {
        let plain = |t: Transition| (t, picks.to_vec(), name);
        let Some(how) = copying(definition) else {
            return vec![plain(base.clone())];
        };
        self.copies_unread(side, &how);
        let mut itself = self.enter_arcs(side, name, definition, true);
        let (mut asked, key) = (vec![], sym!("{side}:{name}"));
        if !self.quiet {
            for (ins, outs, _) in self.etb.get(&key).into_iter().flatten() {
                asked.extend(ins.iter().copied());
                itself.extend(outs.iter().copied());
            }
        }
        let own_quiet = if self.has_enter_triggers(key) {
            self.quiet_places(side, name, side, false).0
        } else {
            vec![]
        };
        let mut forms: Vec<(Sym, Form)> = self
            .forms
            .get(&side)
            .into_iter()
            .flatten()
            .filter(|(_, form)| form.card == name)
            .map(|(n, form)| (*n, *form))
            .collect();
        forms.sort_unstable_by_key(|(n, _)| *n);
        let (mut out, mut all) = (vec![], vec![]);
        let holders = if how.own {
            vec![side]
        } else {
            vec![side, other(side)]
        };
        for (form_name, form) in forms {
            let guards = if how.by_mana {
                let Some(guards) = self.spends(base, side, form.mana_value as f64) else {
                    continue;
                };
                guards
            } else {
                vec![]
            };
            let body = self.card_def(side, form_name);
            for q in holders.iter().copied() {
                let wanted = (q, form_name, form);
                let Some(there) = self.copied_guard(vec![wanted], true) else {
                    continue;
                };
                all.push(wanted);
                let (copied, theirs) = (form.copied, if q == side { "" } else { ":theirs" });
                let mut t = variant(
                    base,
                    sym!("{}~copy:{copied}{theirs}", base.id),
                    sym!("{}, as a copy of {copied}", base.label),
                );
                taken_out(&mut t.outputs, &itself);
                taken_out(&mut t.inputs, &asked);
                t.guards.extend(guards.iter().copied());
                t.guards.push(there);
                t.tell("copies", copied);
                t.tell("copiesOf", q);
                t.tell("enters", form_name);
                if how.by_mana {
                    t.tell("copySpends", form.mana_value);
                }
                let entered = self.enter_arcs(side, form_name, &body, true);
                t.outputs.extend(entered);
                self.form_x(&mut t, side, form_name, &body);
                out.extend(self.form_triggers(t, side, form_name, &own_quiet));
            }
        }
        let mut first = base.clone(); // it copies nothing: it enters as itself (`zero_toughness_dies`)
        if !how.optional {
            first.guards.extend(self.copied_guard(all, false));
        }
        out.insert(0, plain(first));
        out
    }

    /// The counters a copy of a creature with {X} enters with, for the X its own cast chose (CR 107.3m).
    fn form_x(&mut self, t: &mut Transition, side: Sym, name: Sym, body: &Ir) {
        let chosen = number(t.told("x")) as i64;
        let option = x_entering(body, chosen)
            .into_iter()
            .rfind(|o| number(o.get("x")) as i64 <= chosen)
            .or_else(|| {
                // (no counter for this X: what it enters as without any)
                x_entering(body, crate::moves::WRITTEN).into_iter().next()
            });
        if let Some(option) = option {
            self.x_entered(t, side, name, body, &option);
        }
    }

    /// Its form's enter triggers, and the cast where a suppression in play stops them (`quiet_places`).
    fn form_triggers(
        &mut self,
        mut t: Transition,
        side: Sym,
        name: Sym,
        own_quiet: &[Sym],
    ) -> Vec<(Transition, Vec<Pick>, Sym)> {
        let key = sym!("{side}:{name}");
        if self.quiet || !self.has_enter_triggers(key) {
            return vec![(t, vec![], name)];
        }
        let (quiet, always) = self.quiet_places(side, name, side, false);
        if always {
            return vec![(t, vec![], name)];
        }
        let mut out = vec![];
        if !quiet.is_empty() && quiet != own_quiet {
            let (off, on) = self.quiet_guards(&quiet);
            let mut stopped = variant(&t, sym!("{}~quiet", t.id), t.label);
            stopped.guards.push(on);
            // (`conditioned` reads nothing more of a move whose triggers are stopped)
            stopped.tell(TRIGGERS_STOPPED, true);
            out.push((stopped, vec![], name));
            t.guards.push(off);
        }
        let mut picks = vec![];
        for (ins, outs, more) in self.etb.get(&key).into_iter().flatten() {
            t.inputs.extend(ins);
            t.outputs.extend(outs);
            picks.extend(more.iter().cloned());
        }
        out.push((t, picks, name));
        out
    }

    /// Say what the net leaves aside of a card that enters as a copy.
    fn copies_unread(&mut self, side: Sym, how: &Copying) {
        let mut out: Vec<&str> = vec!["notCast"]; // put onto the battlefield, it enters as itself
        let q = other(side);
        let sides = if how.own { vec![side] } else { vec![side, q] };
        let noncreature = |d: &Ir| {
            !["Creature", "Instant", "Sorcery"]
                .iter()
                .any(|t| is_type(d, (*t).into()))
                && !d.get("typeLine").text().starts_with("Ability")
        };
        if sides.iter().any(|s| {
            self.sorted_definitions(*s)
                .iter()
                .any(|(_, d)| noncreature(d) && self.matches(d, &how.filter))
        }) {
            out.push("noncreature");
        }
        if how
            .filter
            .walk()
            .iter()
            .any(|n| n.kind() == "manaSpentToCast")
        {
            out.push("manaSpent");
        }
        if how.effect.get("copyCounters").truthy() {
            out.push("copyCounters");
        }
        out.extend(
            how.effect
                .get("except")
                .items()
                .iter()
                .map(Ir::kind)
                .filter(|k| matches!(*k, "setName" | "setColors")),
        );
        let copiers: Set<Sym> = self
            .forms
            .values()
            .flat_map(|forms| forms.values().map(|f| f.card))
            .collect();
        if copiers.len() > 1 {
            out.push("anotherCopy"); // a copy of what another card became
        }
        for part in out {
            self.said(sym!("entersAsCopy:{part}"));
        }
    }

    /// Off the battlefield a form is its card. What would take a form from a hand, a library or a graveyard has nothing to
    /// take; what puts it back onto the battlefield from there (undying) puts the card itself.
    pub fn forms_leave(&mut self) {
        if self.forms.is_empty() {
            return;
        }
        let found = |b: &Self, place: Sym| -> Option<(Sym, Sym, Form)> {
            let (_, side, name) = parts(place);
            let (side, name) = (Sym::new(side), Sym::new(name));
            Some((side, name, b.form(side, name)?))
        };
        let away = |b: &Self, place: Sym| -> Option<Sym> {
            let zone = parts(place).0;
            if !CARD_ZONES.contains(&zone) {
                return None;
            }
            let (side, _, form) = found(b, place)?;
            Some(sym!("{zone}:{side}:{}", form.card))
        };
        for t in self.net.transitions.all() {
            let moved = |b: &Self, p: Sym| away(b, p).is_some();
            let takes = t.inputs.iter().any(|(p, w)| w.needs() && moved(self, *p));
            if !takes
                && !t.outputs.iter().any(|(p, _)| moved(self, *p))
                && !t.transfers.iter().any(|(_, p)| moved(self, *p))
            {
                continue;
            }
            let mut v = (*t).clone();
            if takes {
                let entering = v.outputs.iter().find_map(|(p, _)| {
                    found(self, *p).filter(|_| IDLE_ZONES.contains(&parts(*p).0))
                });
                let Some((side, name, form)) = entering else {
                    self.net.transitions.remove(t.id);
                    continue;
                };
                let (as_form, as_card) =
                    (self.card_def(side, name), self.card_def(side, form.card));
                let gone = self.enter_arcs(side, name, &as_form, false);
                taken_out(&mut v.outputs, &gone);
                let entered = self.enter_arcs(side, form.card, &as_card, false);
                v.outputs.extend(entered);
                for (p, _) in v.inputs.iter_mut().chain(&mut v.outputs) {
                    if let Some((q, _, form)) = found(self, *p) {
                        *p = sym!("{}:{q}:{}", parts(*p).0, form.card);
                    }
                }
            } else {
                for (p, _) in &mut v.outputs {
                    *p = away(self, *p).unwrap_or(*p);
                }
                for (_, p) in &mut v.transfers {
                    *p = away(self, *p).unwrap_or(*p);
                }
            }
            *self.at(t.id) = v;
        }
    }

    /// A cast made cheaper after its copies were written spends less mana: the copies it does not reach any more go.
    pub fn copies_paid(&mut self) {
        for t in self.net.transitions.all() {
            let Some((least, side)) = t
                .told("copySpends")
                .num()
                .zip(t.side)
                .filter(|_| t.is("cast"))
            else {
                continue;
            };
            let spent = Self::mana_spent(&t, side).and_then(|w| w.constant());
            if spent.is_some_and(|n| n < least) {
                self.net.transitions.remove(t.id);
            }
        }
    }
}

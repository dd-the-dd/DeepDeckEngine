//! `petri_kinds.py`: creature kinds, their keywords, and the kinds derived from another one.

use crate::expr::{Expr, Term, lin};
use crate::ir::Ir;
use crate::net::{Guard, PetriNet};
use crate::pynum::{fmt_plus_g, pymax};
use crate::sym;
use crate::sym::Sym;
use crate::zones::{BATTLEFIELD_ZONES, BONUS_ZONES, IN_PLAY_ZONES, WUBRG, other};
use crate::{Map, Set};
use std::sync::Arc;

pub const BLOCKS_ONLY_FLYERS: &str = "blocksOnlyFlyers";
pub const DESTROYS_DAMAGED: &str = "destroysDamaged";
pub const LIFE_ON_DAMAGE: &str = "lifeOnDamage";
pub const ALL_MUST_BLOCK: &str = "allMustBlockIfAble";
pub const RESTRICTIONS: [&str; 3] = [BLOCKS_ONLY_FLYERS, "cantBlock", "cantAttack"];
pub const COUNTER_DAMAGE: [&str; 2] = ["infect", "wither"];
pub const MUST_BE_BLOCKED: [&str; 2] = ["mustBeBlockedIfAble", ALL_MUST_BLOCK];
/// `SHOWN_KEYWORDS`: those the Engine lists on a creature and that make a kind of their own.
pub const SHOWN_KEYWORDS: [&str; 12] = [
    "flying",
    "reach",
    "shadow",
    "menace",
    "trample",
    "deathtouch",
    "lifelink",
    "firstStrike",
    "doubleStrike",
    "vigilance",
    "infect",
    "wither",
];
const UNSHOWN: [&str; 5] = [
    "haste",
    "unblockable",
    "maxOneBlocker",
    LIFE_ON_DAMAGE,
    DESTROYS_DAMAGED,
];
pub const PROTECTION: &str = "protection:";
pub const UNTARGETABLE: [&str; 2] = ["hexproof", "shroud"];
pub const UNKNOWN_KIND: &str = "unlisted";
pub const UNKNOWN_TOKEN: &str = "unlistedToken";
pub const UNKNOWN_KINDS: [&str; 2] = [UNKNOWN_KIND, UNKNOWN_TOKEN];
pub const SELF_PUMP_COPIES: usize = 4;
pub const STACKED_PROTECTIONS: usize = 2;
pub const EARTH: &str = "+earth";
pub const ANIMATED: &str = "+creature";

/// `keyword in COMBAT_KEYWORDS`.
pub fn in_combat_keywords(keyword: &str) -> bool {
    SHOWN_KEYWORDS.contains(&keyword)
        || UNSHOWN.contains(&keyword)
        || RESTRICTIONS.contains(&keyword)
        || MUST_BE_BLOCKED.contains(&keyword)
}
/// `GRANTED.get(keyword, keyword)`: an IR keyword under the kind's name for it.
pub fn granted(keyword: &str) -> &str {
    if keyword == "cantBeBlocked" {
        "unblockable"
    } else {
        keyword
    }
}
/// `COLOR_WORDS.get(word)`.
pub fn color_word(word: &str) -> Option<char> {
    Some(match word {
        "white" => 'W',
        "blue" => 'U',
        "black" => 'B',
        "red" => 'R',
        "green" => 'G',
        _ => return None,
    })
}
/// `MADE_TOKEN`: what the net knows of a creature token with no kind of its own.
pub fn made_token() -> Ir {
    Ir::map([
        ("name", Ir::from("")),
        ("typeLine", "Token Creature".into()),
        ("types", Ir::list(["Creature"])),
        ("rules", Ir::list(Vec::<Ir>::new())),
    ])
}

/// A frozenset of names, held in alphabetical order (a Python set has no order of its own to match).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Keywords(Arc<[Sym]>);

impl Default for Keywords {
    fn default() -> Self {
        Self(Arc::from([]))
    }
}
impl FromIterator<Sym> for Keywords {
    fn from_iter<I: IntoIterator<Item = Sym>>(items: I) -> Self {
        let mut held: Vec<Sym> = items.into_iter().collect();
        held.sort_unstable();
        held.dedup();
        Self(held.into())
    }
}
impl Keywords {
    pub fn of(items: &[&str]) -> Self {
        items.iter().map(|k| Sym::new(k)).collect()
    }
    pub fn has(&self, keyword: &str) -> bool {
        self.0.iter().any(|k| *k == *keyword)
    }
    pub fn iter(&self) -> impl Iterator<Item = Sym> + '_ {
        self.0.iter().copied()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `self <= other`.
    pub fn within(&self, other: &Self) -> bool {
        self.0.iter().all(|k| other.0.contains(k))
    }
    /// `self | other`.
    pub fn with(&self, more: impl IntoIterator<Item = Sym>) -> Self {
        self.iter().chain(more).collect()
    }
}

/// Between the copied creature's name and the card's, in the name of what a card is once it entered as a copy.
pub const FORM: &str = " <- ";

/// The name a creature shows on the battlefield: a card that entered as a copy has the copied one's.
pub fn shown_name(name: &str) -> &str {
    name.split(FORM).next().unwrap_or(name)
}

/// What a card is once it entered as a copy of a creature (`build::copies`): a kind of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    /// The card it is anywhere but on the battlefield.
    pub card: Sym,
    /// The creature it is a copy of.
    pub copied: Sym,
    /// What it is printed with (`shown_as`).
    pub line: Sym,
    /// It is printed with what the copied creature is.
    pub plain: bool,
    /// The copied creature's mana value.
    pub mana_value: i64,
}

/// The words of a creature's type line, sorted, and its size: what a form is known by in play, beside its name.
pub fn shown_as(definition: &Ir) -> Sym {
    let line = definition.get("typeLine").py_str();
    let front = line.split(" // ").next().unwrap_or_default();
    let mut words: Vec<&str> = front
        .split_whitespace()
        .filter(|w| !matches!(*w, "—" | "-" | "Token"))
        .collect();
    words.sort_unstable();
    let size = |key: &str| definition.get(key).py_str();
    sym!(
        "{} {}/{}",
        words.join(" "),
        size("power"),
        size("toughness")
    )
}

/// The form of `side`'s that a creature with this name and definition is; None for a card of its list. The type line and
/// the size tell a copy from the card, when the copy has exceptions; a name `side` has no card of is a copy's.
pub fn form_shown(net: &PetriNet, side: Sym, name: Sym, definition: &Ir) -> Option<(Sym, Form)> {
    let listed = net
        .kinds
        .get(&(side, name))
        .is_some_and(|info| info.card_copy && !info.token);
    let line = shown_as(definition);
    let forms = net.kinds.iter().filter_map(|((s, kind), info)| {
        info.form
            .filter(|f| *s == side && f.copied == name && info.card == Some(*kind))
            .map(|f| (*kind, f))
    });
    let mut forms: Vec<(Sym, Form)> = forms.collect();
    forms.sort_unstable_by_key(|(kind, _)| *kind);
    let same = forms.iter().find(|(_, f)| f.line == line);
    match same {
        Some((_, form)) if listed && form.plain => None,
        Some(form) => Some(*form),
        None if listed => None,
        None => forms.first().copied(),
    }
}

/// What the net knows of a kind of creature (`net.kinds[(side, kind)]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind {
    pub power: f64,
    pub toughness: f64,
    pub keywords: Keywords,
    pub card: Option<Sym>,
    pub card_copy: bool,
    pub token: bool,
    pub parents: Vec<Sym>,
    pub pumped: bool,
    pub base: Option<Sym>,
    pub blank: bool,
    pub animated: bool,
    pub counted: Option<i64>,
    pub uncounted: Option<Sym>,
    /// The colour letters an effect gave it.
    pub colors_set: Option<Keywords>,
    /// Its colour letters, for protection in blocks (`Builder::kind_colors`; None before it ran).
    pub colors: Option<Keywords>,
    pub may_attack: Option<bool>,
    /// None: not said; `Some(None)`: said to be nobody's.
    pub turn_of: Option<Option<Sym>>,
    pub copy_of: Option<Sym>,
    pub not_legendary: bool,
    /// A card that entered as a copy.
    pub form: Option<Form>,
}

impl Kind {
    pub fn to_ir(&self, side: Sym, kind: Sym) -> Ir {
        let mut out = Ir::map([
            ("side", Ir::Str(side)),
            ("kind", Ir::Str(kind)),
            ("power", self.power.into()),
            ("toughness", self.toughness.into()),
            ("card", self.card.into()),
            ("cardCopy", self.card_copy.into()),
            ("token", self.token.into()),
        ]);
        for (key, value) in [
            ("parents", Ir::tuple(self.parents.iter().copied())),
            ("base", self.base.into()),
            ("pumped", self.pumped.into()),
            ("blank", self.blank.into()),
            ("animated", self.animated.into()),
            ("counted", self.counted.into()),
            ("uncounted", self.uncounted.into()),
            (
                "colorsSet",
                self.colors_set.as_ref().map(|c| Ir::list(c.iter())).into(),
            ),
            ("mayAttack", self.may_attack.into()),
            ("turnOf", self.turn_of.flatten().into()),
            ("copyOf", self.copy_of.into()),
            ("notLegendary", self.not_legendary.into()),
            ("formOf", self.form.map(|f| f.card).into()),
        ] {
            if value.truthy() {
                out = out.with(key, value);
            }
        }
        out.with("keywords", Ir::list(self.keywords.iter()))
    }
}

/// `is_combat_keyword`.
pub fn is_combat_keyword(keyword: &str) -> bool {
    in_combat_keywords(keyword) || keyword.starts_with(PROTECTION)
}
/// `protection_keyword`: these colour letters, in WUBRG order.
pub fn protection_keyword(colors: impl IntoIterator<Item = char>) -> Sym {
    let held: Vec<char> = colors.into_iter().collect();
    let letters: String = WUBRG.chars().filter(|c| held.contains(c)).collect();
    sym!("{PROTECTION}{letters}")
}
/// `protected_colors`, in WUBRG order.
pub fn protected_colors(keywords: impl IntoIterator<Item = Sym>) -> Vec<char> {
    let held: String = keywords
        .into_iter()
        .filter_map(|k| k.as_str().strip_prefix(PROTECTION))
        .collect();
    WUBRG.chars().filter(|c| held.contains(*c)).collect()
}
/// `merged_keywords`: the protections from colours as one keyword.
pub fn merged_keywords(keywords: impl IntoIterator<Item = Sym>) -> Keywords {
    let held: Keywords = keywords.into_iter().collect();
    let colors = protected_colors(held.iter());
    let plain = held.iter().filter(|k| !k.starts_with(PROTECTION));
    plain
        .chain((!colors.is_empty()).then(|| protection_keyword(colors.iter().copied())))
        .collect()
}
/// `has_keyword`: protection from colours is had from each of them.
pub fn has_keyword(keywords: &Keywords, keyword: &str) -> bool {
    match keyword.strip_prefix(PROTECTION) {
        Some(asked) => {
            let held = protected_colors(keywords.iter());
            asked.chars().all(|c| held.contains(&c))
        }
        None => keywords.has(keyword),
    }
}

/// `_protection_choices`: the keywords an IR `protection` ability may give, one per outcome.
pub fn protection_choices(ability: &Ir, effects: &[Ir]) -> Option<Vec<Sym>> {
    let from = ability.get("from");
    if ability.kind() != "protection" || !matches!(from, Ir::List(_)) || !from.truthy() {
        return None;
    }
    let ids: Vec<String> = effects
        .iter()
        .filter(|e| e.kind() == "chooseColor")
        .map(|e| e.get("id").py_str())
        .collect();
    let (mut fixed, mut chosen) = (Vec::new(), false);
    for quality in from.items() {
        if let Some(color) = quality.sym().and_then(|q| color_word(&q.to_lowercase())) {
            fixed.push(color);
        } else if quality.kind() == "chosenColor"
            && ids.contains(&quality.get("decisionId").py_str())
        {
            chosen = true;
        } else {
            return None;
        }
    }
    let options: Set<Sym> = if chosen {
        WUBRG
            .chars()
            .map(|c| protection_keyword(fixed.iter().copied().chain([c])))
            .collect()
    } else {
        Set::from_iter([protection_keyword(fixed)])
    };
    Some(options.into_iter().collect())
}

/// `register_kind`: the kind, its zones and its bonus places. A known kind is written anew.
pub fn register_kind(
    net: &mut PetriNet,
    side: Sym,
    kind: Sym,
    power: f64,
    toughness: f64,
    keywords: impl IntoIterator<Item = Sym>,
    card: Option<Sym>,
) -> Sym {
    let unknown = UNKNOWN_KINDS.contains(&kind.as_str());
    let info = Kind {
        power,
        toughness: pymax(1.0, toughness),
        keywords: merged_keywords(keywords.into_iter().filter(|k| is_combat_keyword(k))),
        card: card
            .filter(|c| !c.is_empty())
            .or((!unknown).then_some(kind)),
        card_copy: !kind.starts_with("token:") && !unknown,
        token: kind.starts_with("token:") || kind == *UNKNOWN_TOKEN,
        ..Kind::default()
    };
    net.kinds_mut().insert((side, kind), info);
    for zone in [
        "bf", "tapped", "new", "atk", "struck", "done", "blocking", "dmg",
    ]
    .into_iter()
    .chain(BONUS_ZONES)
    {
        let what = if matches!(zone, "bf" | "tapped" | "new") {
            "card"
        } else {
            "combat"
        };
        net.place_as(
            sym!("{zone}:{side}:{kind}"),
            what,
            Some(side),
            "",
            !BONUS_ZONES.contains(&zone),
        );
    }
    kind
}

/// `in_play_places`: the places a creature of the kind is in while it is on the battlefield.
pub fn in_play_places(net: &PetriNet, side: Sym, kind: Sym) -> Vec<Sym> {
    let mut pairs: Vec<Sym> = net
        .pairs
        .iter()
        .filter(|(_, held)| **held == (side, kind))
        .map(|(p, _)| *p)
        .collect();
    pairs.sort_unstable();
    IN_PLAY_ZONES
        .iter()
        .map(|zone| (zone, sym!("{zone}:{side}:{kind}")))
        .filter(|(zone, place)| **zone == "bf" || net.has(*place))
        .map(|(_, place)| place)
        .chain(pairs)
        .collect()
}

/// What names a node of the kind lattice (`same_kind`'s arguments).
#[derive(Clone, Debug)]
pub struct Body {
    pub card: Option<Sym>,
    pub token: bool,
    pub stolen: bool,
    pub keywords: Keywords,
    pub power: f64,
    pub toughness: f64,
    pub pumped: bool,
}

/// `same_kind`: a kind of `side` that is this node already.
pub fn same_kind(net: &PetriNet, side: Sym, body: &Body) -> Option<Sym> {
    let toughness = pymax(1.0, body.toughness);
    net.kinds
        .iter()
        .find(|((q, other), info)| {
            *q == side
                && !info.blank
                && info.card == body.card
                && info.token == body.token
                && other.starts_with("stolen:") == body.stolen
                && info.keywords == body.keywords
                && info.power == body.power
                && info.toughness == toughness
                && info.pumped == body.pumped
        })
        .map(|((_, other), _)| *other)
}

/// `owner_of`: the other side for a stolen kind.
pub fn owner_of(side: Sym, kind: Sym) -> Sym {
    if kind.starts_with("stolen:") {
        other(&side).into()
    } else {
        side
    }
}

/// `lineage`: a kind and the kinds it was derived from.
pub fn lineage(kind: Sym, info: &Kind) -> Vec<Sym> {
    std::iter::once(kind)
        .chain(info.parents.iter().copied())
        .collect()
}

/// `known`'s parents then the new ones of `parents`, the root last.
pub fn joined_parents(
    known: &[Sym],
    parents: impl IntoIterator<Item = Sym>,
    root: Sym,
) -> Vec<Sym> {
    let mut joined: Vec<Sym> = known[..known.len().saturating_sub(1)].to_vec();
    joined.extend(parents.into_iter().filter(|k| !known.contains(k)));
    if joined.last() != Some(&root) {
        joined.push(root);
    }
    joined
}

/// `derive_kind`: the kind a creature of `kind` becomes with the keywords `added` and this body.
pub fn derive_kind(
    net: &mut PetriNet,
    side: Sym,
    kind: Sym,
    added: &[Sym],
    power: f64,
    toughness: f64,
) -> Sym {
    let info = net.kinds[&(side, kind)].clone();
    let keywords = merged_keywords(
        info.keywords
            .iter()
            .chain(added.iter().copied().filter(|k| is_combat_keyword(k))),
    );
    let parents = lineage(kind, &info);
    let root = parents[parents.len() - 1];
    let body = Body {
        card: info.card,
        token: info.token,
        stolen: kind.starts_with("stolen:"),
        keywords: keywords.clone(),
        power,
        toughness,
        pumped: info.pumped,
    };
    if let Some(other) = same_kind(net, side, &body).filter(|k| *k != kind) {
        if let Some(held) = net
            .kinds_mut()
            .get_mut(&(side, other))
            .filter(|h| !h.parents.is_empty())
        {
            held.parents = joined_parents(&held.parents, parents, root);
        }
        return other;
    }
    let names: Set<Sym> = added.iter().copied().collect();
    let names: Vec<&str> = names.iter().map(|k| k.as_str()).collect();
    let derived = register_kind(
        net,
        side,
        sym!("{kind}+{}", names.join("+")),
        power,
        toughness,
        keywords.iter(),
        info.card,
    );
    if let Some(held) = net.kinds_mut().get_mut(&(side, derived)) {
        (held.card_copy, held.token, held.parents) = (info.card_copy, info.token, parents);
        held.pumped = info.pumped;
    }
    derived
}

/// `pumped_kind`: the kind one creature is in while a pump until end of turn aimed at it alone lasts.
pub fn pumped_kind(net: &mut PetriNet, side: Sym, kind: Sym, pump: (f64, f64)) -> Sym {
    let info = net.kinds[&(side, kind)].clone();
    let name = sym!("{kind}+pump{}{}", fmt_plus_g(pump.0), fmt_plus_g(pump.1));
    if !net.kinds.get(&(side, name)).is_some_and(|k| k.pumped) {
        register_kind(
            net,
            side,
            name,
            info.power + pump.0,
            info.toughness + pump.1,
            info.keywords.iter(),
            info.card,
        );
        if let Some(held) = net.kinds_mut().get_mut(&(side, name)) {
            (held.card_copy, held.token, held.pumped) = (info.card_copy, info.token, true);
            held.parents = lineage(kind, &info);
            held.base = Some(info.base.unwrap_or(kind));
        }
    }
    name
}

/// `counted_kind`: the kind of a creature that entered with this many +1/+1 counters (-1/-1 below 0).
pub fn counted_kind(net: &mut PetriNet, side: Sym, kind: Sym, counters: i64) -> Sym {
    let name = sym!("{kind} [{counters}]");
    if !net.kinds.contains_key(&(side, name)) {
        let info = net.kinds[&(side, kind)].clone();
        let more = counters as f64;
        register_kind(
            net,
            side,
            name,
            info.power + more,
            info.toughness + more,
            info.keywords.iter(),
            info.card,
        );
        if let Some(held) = net.kinds_mut().get_mut(&(side, name)) {
            (held.card_copy, held.token) = (info.card_copy, info.token);
            (held.counted, held.uncounted) = (Some(counters), Some(kind));
        }
    }
    name
}

/// Each protection from a colour apart, to tell which of two sets is in the other.
fn apart(keywords: &Keywords) -> Keywords {
    let plain = keywords.iter().filter(|k| !k.starts_with(PROTECTION));
    let colors = protected_colors(keywords.iter()).into_iter();
    plain
        .chain(colors.map(|c| protection_keyword([c])))
        .collect()
}

/// `_keyword_kind`: the kind a creature is in when the Engine shows it with the keywords `shown`.
pub fn keyword_kind(
    net: &PetriNet,
    side: Sym,
    kind: Sym,
    shown: impl IntoIterator<Item = Sym>,
) -> Sym {
    let info = &net.kinds[&(side, kind)];
    let (own, line) = (&apart(&info.keywords), lineage(kind, info));
    let root = line[line.len() - 1];
    let want = own.with(shown.into_iter().filter(|k| {
        SHOWN_KEYWORDS.contains(&k.as_str())
            || k.len() > PROTECTION.len() && k.starts_with(PROTECTION)
    }));
    let length = |k: Sym| -(k.chars().count() as i64);
    let (mut best, mut rank) = (kind, (true, own.len(), length(kind)));
    for ((q, other), info) in net.kinds.iter() {
        if *q != side {
            continue;
        }
        let line = lineage(*other, info);
        let held = apart(&info.keywords);
        if !own.within(&held)
            || own.len() == held.len()
            || !held.within(&want)
            || line[line.len() - 1] != root
        {
            continue;
        }
        let candidate = (line.contains(&kind), held.len(), length(*other));
        if candidate > rank || best == kind {
            (best, rank) = (*other, candidate);
        }
    }
    best
}

pub fn lasting(side: Sym, kind: Sym, info: &Kind, zone: &str) -> impl Iterator<Item = Term> {
    lineage(kind, info)
        .into_iter()
        .map(move |k| Term {
            coef: 1.0,
            place: sym!("{zone}:{side}:{k}"),
            harmful: k != kind,
        })
        .collect::<Vec<_>>()
        .into_iter()
}

/// `power_of`: a kind's power as an arc weight.
pub fn power_of(side: Sym, kind: Sym, info: &Kind) -> Expr {
    let anthem = Term {
        coef: 1.0,
        place: sym!("anthem:{side}"),
        harmful: false,
    };
    lin(
        info.power,
        std::iter::once(anthem)
            .chain(lasting(side, kind, info, "boost"))
            .chain(lasting(side, kind, info, "boostEot")),
        0.0,
    )
}
/// `toughness_of`.
pub fn toughness_of(side: Sym, kind: Sym, info: &Kind) -> Expr {
    lin(
        info.toughness,
        lasting(side, kind, info, "tough").chain(lasting(side, kind, info, "toughEot")),
        0.0,
    )
}
/// `toughness_left`: what damage it still needs to be lethal.
pub fn toughness_left(side: Sym, kind: Sym, info: &Kind) -> Expr {
    let marked = Term {
        coef: -1.0,
        place: sym!("dmgEach:{side}:{kind}"),
        harmful: false,
    };
    lin(
        info.toughness,
        lasting(side, kind, info, "tough")
            .chain(lasting(side, kind, info, "toughEot"))
            .chain([marked]),
        0.0,
    )
}

/// `_present`: a creature of the kind is on the battlefield, in any of its places there.
pub fn present(side: Sym, kind: Sym) -> Guard {
    let others = BATTLEFIELD_ZONES
        .iter()
        .filter(|z| **z != "bf")
        .map(|z| (-1.0, sym!("{z}:{side}:{kind}"), false));
    Guard::ge(sym!("bf:{side}:{kind}"), lin(1.0, others, -1e9))
}

/// `_land_aura_kind`.
pub fn land_aura_kind(land: &str, aura: &str) -> Sym {
    sym!("{land}+{aura}")
}

/// The kinds of `side`, in the order they were made.
pub fn kinds_of(net: &PetriNet, side: Sym) -> Map<Sym, Kind> {
    net.kinds
        .iter()
        .filter(|((q, _), _)| *q == side)
        .map(|((_, k), info)| (*k, info.clone()))
        .collect()
}

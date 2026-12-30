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
/// The qualities a protection keyword of the net names, by letter: the five colours, then having none ("C").
pub const PROTECTIONS: &str = "WUBRGC";
pub const COLORLESS: char = 'C';
pub const UNTARGETABLE: [&str; 2] = ["hexproof", "shroud"];
pub const UNKNOWN_KIND: &str = "unlisted";
pub const UNKNOWN_TOKEN: &str = "unlistedToken";
pub const UNKNOWN_KINDS: [&str; 2] = [UNKNOWN_KIND, UNKNOWN_TOKEN];
pub const SELF_PUMP_COPIES: usize = 4;
pub const STACKED_PROTECTIONS: usize = 2;
/// How many attachments that give a creature the same protection are told apart.
pub const WORN_TWICE: usize = 2;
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

/// The protections of a creature that an Equipment or an Aura on it gives: they last as long as it is worn, and are not those
/// it has until end of turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worn {
    /// Their letters, once for each that gives it (at most `WORN_TWICE`), in the order of `PROTECTIONS`.
    pub colors: Vec<char>,
    /// Those of them it was also given until end of turn.
    pub lent: Vec<char>,
}
impl Worn {
    /// Whether one more that gives this could not be told apart from those it wears.
    pub fn full(&self, keyword: &str) -> bool {
        let times = |c: char| self.colors.iter().filter(|held| **held == c).count();
        keyword
            .strip_prefix(PROTECTION)
            .is_some_and(|letters| letters.chars().any(|c| times(c) >= WORN_TWICE))
    }
}

/// What the net knows of a kind of creature (`net.kinds[(side, kind)]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind {
    pub power: f64,
    pub toughness: f64,
    pub keywords: Keywords,
    /// Its protections (among `keywords`) that come from what it wears.
    pub worn: Worn,
    pub card: Option<Sym>,
    pub card_copy: bool,
    pub token: bool,
    pub parents: Vec<Sym>,
    pub pumped: bool,
    pub base: Option<Sym>,
    pub blank: bool,
    pub animated: bool,
    /// The player whose next turn ends it, for a permanent an ability made a creature until then (`targets_animated`).
    pub until: Option<Sym>,
    /// Whose abilities make it one: (player, card).
    pub animators: Vec<(Sym, Sym)>,
    pub counted: Option<i64>,
    pub uncounted: Option<Sym>,
    /// The colour letters an effect gave it.
    pub colors_set: Option<Keywords>,
    /// Its colour letters, for protection in blocks (`Builder::kind_colors`): none for a colourless creature, None where the
    /// net does not know them (and before it ran).
    pub colors: Option<Keywords>,
    pub may_attack: Option<bool>,
    /// None: not said; `Some(None)`: said to be nobody's.
    pub turn_of: Option<Option<Sym>>,
    pub copy_of: Option<Sym>,
    pub not_legendary: bool,
}

impl Kind {
    /// What this kind is once the turn is over: its base, or itself when it lasts longer (`until`).
    pub fn ends_as(&self, kind: Sym) -> Sym {
        self.base
            .filter(|b| !b.is_empty() && self.until.is_none())
            .unwrap_or(kind)
    }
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
            ("until", self.until.into()),
            (
                "animators",
                Ir::list(
                    self.animators
                        .iter()
                        .map(|(q, c)| Ir::from(sym!("{q}:{c}"))),
                ),
            ),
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
            ("worn", self.worn.colors.iter().collect::<String>().into()),
            ("lent", self.worn.lent.iter().collect::<String>().into()),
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
/// `protection_keyword`: the letters of these qualities (`PROTECTIONS`), in their order.
pub fn protection_keyword(colors: impl IntoIterator<Item = char>) -> Sym {
    let held: Vec<char> = colors.into_iter().collect();
    let letters: String = PROTECTIONS.chars().filter(|c| held.contains(c)).collect();
    sym!("{PROTECTION}{letters}")
}
/// `protected_colors`, in the order of `PROTECTIONS`.
pub fn protected_colors(keywords: impl IntoIterator<Item = Sym>) -> Vec<char> {
    let held: String = keywords
        .into_iter()
        .filter_map(|k| k.as_str().strip_prefix(PROTECTION))
        .collect();
    PROTECTIONS.chars().filter(|c| held.contains(*c)).collect()
}
/// Whether these keywords protect from a source of these colours: one of them is a quality held, or it has none and
/// protection from colourless is held (CR 702.16a, 105.2c).
pub fn protects<'a>(keywords: &Keywords, colors: impl IntoIterator<Item = &'a str>) -> bool {
    let held = protected_colors(keywords.iter());
    if held.is_empty() {
        return false;
    }
    let mut colors = colors.into_iter().peekable();
    match colors.peek() {
        None => held.contains(&COLORLESS),
        Some(_) => colors.any(|color| held.iter().any(|c| color.starts_with(*c))),
    }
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
    let choices: Map<String, bool> = effects
        .iter()
        .filter(|e| e.kind() == "chooseColor")
        .map(|e| (e.get("id").py_str(), e.get("includeColorless").truthy()))
        .collect();
    let (mut fixed, mut chosen) = (Vec::new(), None);
    for quality in from.items() {
        if let Some(color) = quality.sym().and_then(|q| color_word(&q.to_lowercase())) {
            fixed.push(color);
        } else if let Some(colorless) = choices
            .get(&quality.get("decisionId").py_str())
            .filter(|_| quality.kind() == "chosenColor")
        {
            chosen = Some(*colorless);
        } else {
            return None;
        }
    }
    let options: Set<Sym> = if let Some(colorless) = chosen {
        WUBRG
            .chars()
            .chain(colorless.then_some(COLORLESS))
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

/// The kinds a noncreature permanent is while it is a creature: one until end of turn, one per player whose next turn ends it
/// (`targets_animated`).
pub fn animated_kinds(net: &PetriNet, side: Sym, card: Sym) -> Vec<Sym> {
    let own = sym!("{card}{ANIMATED}");
    std::iter::once(own)
        .chain(net.players.iter().map(|q| sym!("{own} (until {q})")))
        .filter(|kind| net.kinds.contains_key(&(side, *kind)))
        .collect()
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
    pub worn: Worn,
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
                && info.worn == body.worn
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
    derive_worn(net, side, kind, added, &[], power, toughness)
}

/// The kind a creature of `kind` becomes with what an Equipment or an Aura gives it: its protections stay apart from those
/// that end with the turn (`Kind::worn`).
pub fn worn_kind(
    net: &mut PetriNet,
    side: Sym,
    kind: Sym,
    given: &[Sym],
    power: f64,
    toughness: f64,
) -> Sym {
    let (worn, added): (Vec<Sym>, Vec<Sym>) = given
        .iter()
        .copied()
        .partition(|k: &Sym| k.starts_with(PROTECTION));
    derive_worn(net, side, kind, &added, &worn, power, toughness)
}

/// Whether a creature of this kind has what an Equipment or an Aura gives: its protections are had from what it wears.
pub fn wears(info: &Kind, given: &[Sym]) -> bool {
    given.iter().all(|k| {
        if k.starts_with(PROTECTION) {
            let mut asked = k.as_str()[PROTECTION.len()..].chars();
            asked.all(|c| info.worn.colors.contains(&c))
        } else {
            info.keywords.has(k)
        }
    })
}

/// Whether a keyword given until end of turn changes nothing for a creature of this kind: it has it, and not only from what
/// it wears.
pub fn given_already(info: &Kind, keyword: &str) -> bool {
    has_keyword(&info.keywords, keyword)
        && keyword.strip_prefix(PROTECTION).is_none_or(|asked| {
            let kept = |c| !info.worn.colors.contains(&c) || info.worn.lent.contains(&c);
            asked.chars().all(kept)
        })
}

/// The protections this kind was given, which end with the turn: neither its card's nor only those of what it wears.
pub fn lent_colors(net: &PetriNet, side: Sym, kind: Sym) -> Vec<char> {
    let info = &net.kinds[&(side, kind)];
    let root = info.parents.last().copied().unwrap_or(kind);
    let own =
        (net.kinds.get(&(side, root))).map_or(vec![], |k| protected_colors(k.keywords.iter()));
    let held = protected_colors(info.keywords.iter());
    held.into_iter()
        .filter(|c| info.worn.lent.contains(c) || !info.worn.colors.contains(c) && !own.contains(c))
        .collect()
}

/// The keywords and the worn protections of a creature of `kind` given `added`, once it wears what gives `given`.
fn with_worn(
    net: &PetriNet,
    side: Sym,
    kind: Sym,
    added: &[Sym],
    given: &[Sym],
) -> (Keywords, Worn) {
    let info = &net.kinds[&(side, kind)];
    let more = added.iter().chain(given).copied();
    let keywords =
        merged_keywords((info.keywords.iter()).chain(more.filter(|k| is_combat_keyword(k))));
    let mut colors = info.worn.colors.clone();
    for letters in given
        .iter()
        .filter_map(|k| k.as_str().strip_prefix(PROTECTION))
    {
        colors.extend(letters.chars());
    }
    let colors: Vec<char> = PROTECTIONS
        .chars()
        .flat_map(|c| {
            let times = colors.iter().filter(|held| **held == c).count();
            std::iter::repeat_n(c, times.min(WORN_TWICE))
        })
        .collect();
    let mut lent = lent_colors(net, side, kind);
    lent.extend(protected_colors(added.iter().copied()));
    let lent = PROTECTIONS
        .chars()
        .filter(|c| lent.contains(c) && colors.contains(c))
        .collect();
    (keywords, Worn { colors, lent })
}

fn derive_worn(
    net: &mut PetriNet,
    side: Sym,
    kind: Sym,
    added: &[Sym],
    given: &[Sym],
    power: f64,
    toughness: f64,
) -> Sym {
    let info = net.kinds[&(side, kind)].clone();
    let (keywords, worn) = with_worn(net, side, kind, added, given);
    let added: Vec<Sym> = added.iter().chain(given).copied().collect();
    let parents = lineage(kind, &info);
    let root = parents[parents.len() - 1];
    let body = Body {
        card: info.card,
        token: info.token,
        stolen: kind.starts_with("stolen:"),
        keywords: keywords.clone(),
        worn: worn.clone(),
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
    let names: Set<Sym> = added
        .iter()
        .map(|k| {
            if given.contains(k) {
                sym!("worn:{k}")
            } else {
                *k
            }
        })
        .collect();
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
        (held.pumped, held.worn) = (info.pumped, worn);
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
            held.base = Some(info.ends_as(kind));
            held.worn = info.worn;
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
            held.worn = info.worn;
        }
    }
    name
}

/// Each protection from a colour apart, to tell which of two sets is in the other; those worn and given too are there twice.
fn apart(info: &Kind) -> Keywords {
    let plain = info.keywords.iter().filter(|k| !k.starts_with(PROTECTION));
    let colors = protected_colors(info.keywords.iter()).into_iter();
    plain
        .chain(colors.map(|c| protection_keyword([c])))
        .chain(info.worn.lent.iter().map(|c| sym!("lent:{c}")))
        .collect()
}

/// The kind a creature of `kind` is in once it wears what gives `given` (`worn_kind`), when the net has it.
pub fn kind_worn(net: &PetriNet, side: Sym, kind: Sym, given: &[Sym]) -> Option<Sym> {
    let info = &net.kinds[&(side, kind)];
    let (worn, added): (Vec<Sym>, Vec<Sym>) = given
        .iter()
        .copied()
        .partition(|k: &Sym| k.starts_with(PROTECTION));
    let (keywords, worn) = with_worn(net, side, kind, &added, &worn);
    let body = Body {
        card: info.card,
        token: info.token,
        stolen: kind.starts_with("stolen:"),
        keywords,
        worn,
        power: info.power,
        toughness: info.toughness,
        pumped: info.pumped,
    };
    same_kind(net, side, &body)
}

/// `_keyword_kind`: the kind a creature is in when the Engine shows it with the keywords `shown`.
pub fn keyword_kind(
    net: &PetriNet,
    side: Sym,
    kind: Sym,
    shown: impl IntoIterator<Item = Sym>,
) -> Sym {
    let info = &net.kinds[&(side, kind)];
    let (own, line, worn) = (&apart(info), lineage(kind, info), &info.worn.colors);
    let root = line[line.len() - 1];
    let printed = net.kinds.get(&(side, root)).map(|k| &k.keywords);
    let shown: Vec<Sym> = shown.into_iter().collect();
    // a protection given that what it wears gives too
    let lent = protected_colors(shown.iter().copied())
        .into_iter()
        .filter(|c| {
            worn.contains(c) && !printed.is_some_and(|k| has_keyword(k, &protection_keyword([*c])))
        })
        .map(|c| sym!("lent:{c}"));
    let want = own
        .with(shown.into_iter().filter(|k| {
            SHOWN_KEYWORDS.contains(&k.as_str())
                || k.len() > PROTECTION.len() && k.starts_with(PROTECTION)
        }))
        .with(lent);
    let length = |k: Sym| -(k.chars().count() as i64);
    let (mut best, mut rank) = (kind, (true, own.len(), length(kind)));
    for ((q, other), info) in net.kinds.iter() {
        if *q != side {
            continue;
        }
        let line = lineage(*other, info);
        let held = apart(info);
        if !own.within(&held)
            || own.len() == held.len()
            || !held.within(&want)
            || line[line.len() - 1] != root
            || info.worn.colors != *worn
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

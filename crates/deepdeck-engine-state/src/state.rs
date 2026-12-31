use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A player's maximum hand size when no effect changes it (CR 402.2).
pub const DEFAULT_MAX_HAND_SIZE: usize = 7;
/// The opening hand size of a setup that does not state one (CR 103.5).
pub const DEFAULT_OPENING_HAND_SIZE: usize = 7;

fn default_opening_hand_size() -> usize {
    DEFAULT_OPENING_HAND_SIZE
}

fn default_max_hand_size() -> usize {
    DEFAULT_MAX_HAND_SIZE
}

/// CR 103.4: a two-player game's starting life total, for a state recorded
/// before the player kept their own.
fn default_starting_life() -> i32 {
    20
}

fn is_default_starting_life(value: &i32) -> bool {
    *value == default_starting_life()
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", from = "CardDefinitionWire")]
pub struct CardDefinition {
    pub id: String,
    pub name: String,
    pub type_line: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_commander: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_token: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_game_piece: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_sideboard: bool,
    #[serde(default)]
    pub mana_cost: String,
    #[serde(default)]
    pub power: Option<String>,
    #[serde(default)]
    pub toughness: Option<String>,
    #[serde(default)]
    pub rules: Vec<Value>,
}

/// The number of counters a printed loyalty (CR 306.5b) or defense (CR 310.4b)
/// states: a number, or the `X` chosen as the card was cast. Anything else is
/// not a printed value the rules can read.
pub fn printed_counter_value(printed: &str) -> Option<Value> {
    let printed = printed.trim();
    if printed.eq_ignore_ascii_case("X") {
        return Some(serde_json::json!({ "kind": "printedX" }));
    }
    let value = printed.parse::<i32>().ok()?;
    Some(serde_json::json!({ "kind": "integer", "value": value }))
}

/// The `rulesMarker` that carries a card's color identity (CR 903.4) as card
/// data. Every deck path builds it here so its shape stays the same.
pub fn color_identity_marker<S: AsRef<str>>(colors: impl IntoIterator<Item = S>) -> Value {
    let colors = colors
        .into_iter()
        .filter_map(|color| color.as_ref().trim().chars().next())
        .map(|color| color.to_ascii_uppercase())
        .collect::<std::collections::BTreeSet<_>>();
    let ordered = ['W', 'U', 'B', 'R', 'G']
        .into_iter()
        .filter(|color| colors.contains(color))
        .map(String::from)
        .collect::<Vec<_>>();
    serde_json::json!({
        "kind": "rulesMarker",
        "text": "Color identity",
        "colorIdentity": ordered,
    })
}

fn is_commander_marker(rule: &Value) -> bool {
    rule.get("kind").and_then(Value::as_str) == Some("rulesMarker")
        && rule.get("text").and_then(Value::as_str) == Some("Commander")
}

fn has_color_identity_marker(rules: &[Value]) -> bool {
    rules.iter().any(|rule| {
        rule.get("kind").and_then(Value::as_str) == Some("rulesMarker")
            && rule.get("colorIdentity").is_some_and(Value::is_array)
    })
}

/// Wire form of [`CardDefinition`]. Deck payloads built from card data (the
/// Learner's local and competition decks, League deck versions) state a
/// card's color identity as a top-level `colorIdentity` array. The engine
/// keeps it as the commander's identity marker, so effects that read the
/// commander's color identity (CR 903.4, e.g. Command Tower) work whatever
/// path built the deck.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardDefinitionWire {
    id: String,
    name: String,
    type_line: String,
    #[serde(default)]
    is_commander: bool,
    #[serde(default)]
    is_token: bool,
    #[serde(default)]
    is_game_piece: bool,
    #[serde(default)]
    is_sideboard: bool,
    #[serde(default)]
    mana_cost: String,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    rules: Vec<Value>,
    #[serde(default)]
    color_identity: Option<Vec<String>>,
}

impl From<CardDefinitionWire> for CardDefinition {
    fn from(wire: CardDefinitionWire) -> Self {
        let mut rules = wire.rules;
        if let Some(identity) = wire.color_identity
            && (wire.is_commander || rules.iter().any(is_commander_marker))
            && !has_color_identity_marker(&rules)
        {
            rules.push(color_identity_marker(identity));
        }
        Self {
            id: wire.id,
            name: wire.name,
            type_line: wire.type_line,
            is_commander: wire.is_commander,
            is_token: wire.is_token,
            is_game_piece: wire.is_game_piece,
            is_sideboard: wire.is_sideboard,
            mana_cost: wire.mana_cost,
            power: wire.power,
            toughness: wire.toughness,
            rules,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerDeck {
    pub id: String,
    pub name: String,
    pub starting_life: i32,
    pub cards: Vec<CardDefinition>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSetup {
    pub players: Vec<PlayerDeck>,
    #[serde(default = "default_opening_hand_size")]
    pub opening_hand_size: usize,
    #[serde(default)]
    pub starting_player: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeterministicPlayerPosition {
    pub player_id: String,
    pub life: i32,
    pub battlefield_definition_ids: Vec<String>,
    pub hand_definition_ids: Vec<String>,
    pub library_size: usize,
    #[serde(default)]
    pub mana_pool: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeterministicGamePosition {
    pub turn_number: u32,
    pub active_player_id: String,
    pub step: GameStep,
    pub players: Vec<DeterministicPlayerPosition>,
}

/// A complete game position. Every card a player owns that is not listed in
/// one of the zones below is removed from the game (sideboards are kept).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GamePosition {
    pub turn_number: u32,
    pub active_player_id: String,
    /// The step the game resumes in.
    pub step: GameStep,
    /// `false` (default): the step has already begun. Its turn-based actions
    /// (the draw, attack or block declarations) and beginning-of-step
    /// triggers are over, and the active player receives priority.
    /// `true`: the step begins now, so those actions and triggers happen.
    #[serde(default)]
    pub begin_step: bool,
    pub players: Vec<GamePositionPlayer>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GamePositionPlayer {
    pub player_id: String,
    pub life: i32,
    /// Player counters such as `poison`.
    #[serde(default)]
    pub counters: BTreeMap<String, i32>,
    /// Lands the active player has already played this turn.
    #[serde(default)]
    pub lands_played_this_turn: u32,
    #[serde(default)]
    pub mana_pool: Vec<String>,
    #[serde(default)]
    pub hand: Vec<GamePositionCard>,
    /// Ordered from the top card to the bottom card.
    #[serde(default)]
    pub library: Vec<GamePositionCard>,
    /// Players who know this library's cards and their order, as after
    /// looking at all of them (CR 401.2). The library stays hidden from
    /// everyone else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_known_to: Vec<String>,
    /// Ordered from the bottom card to the top (most recent) card.
    #[serde(default)]
    pub graveyard: Vec<GamePositionCard>,
    #[serde(default)]
    pub exile: Vec<GamePositionCard>,
    #[serde(default)]
    pub command: Vec<GamePositionCard>,
    /// Permanents this player controls.
    #[serde(default)]
    pub battlefield: Vec<GamePositionCard>,
}

/// One card. Exactly one of `definitionId` and `definition` is required.
/// Permanent fields are accepted only in `battlefield`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GamePositionCard {
    /// A card of the owner's setup deck. Each listed card consumes one copy,
    /// except tokens, which copy the definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    /// An inline definition, for cards outside the setup deck and tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<CardDefinition>,
    /// A name other cards of the position use to refer to this card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_id: Option<String>,
    /// Owner when different from the controller (battlefield only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    #[serde(default)]
    pub tapped: bool,
    #[serde(default)]
    pub counters: BTreeMap<String, i32>,
    /// Damage marked on the permanent this turn.
    #[serde(default)]
    pub damage: i32,
    /// Local id of the permanent this Aura, Equipment or Fortification is
    /// attached to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<String>,
    #[serde(default)]
    pub is_token: bool,
    /// Entered the battlefield this turn: summoning sick and observed by
    /// "entered this turn" conditions.
    #[serde(default)]
    pub entered_this_turn: bool,
    /// Put onto the battlefield without its enters-the-battlefield event,
    /// so no enters trigger fires for it.
    #[serde(default)]
    pub no_enter_triggers: bool,
    /// Shows its back face (transforming double-faced cards).
    #[serde(default)]
    pub transformed: bool,
    /// Attacking the given player id, or the planeswalker or battle with the
    /// given local id. Requires step `declareAttackers` or `declareBlockers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attacking: Option<String>,
    /// Blocking the attacker with the given local id. Requires step
    /// `declareBlockers` with `beginStep` false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking: Option<String>,
    /// Exiled on an adventure (CR 715.3d): an adventurer card whose
    /// Adventure resolved. For as long as it stays exiled, its owner may cast
    /// it as its creature, with normal timing and costs. Exile only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_adventure: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameStatus {
    InProgress,
    Completed,
    TurnLimitReached,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UntapBoundaryStatus {
    Reached,
    GameEnded,
    TurnLimitReached,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameStep {
    Untap,
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningOfCombat,
    DeclareAttackers,
    DeclareBlockers,
    CombatDamage,
    PostcombatMain,
    EndStep,
    Cleanup,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameEndReason {
    LifeTotal,
    DrawFromEmptyLibrary,
    CommanderDamage,
    Poison,
    Simultaneous,
    MandatoryLoop,
    SimulationLimit,
    SpellOrAbility,
    UnpaidPact,
    Time,
    /// A player conceded the game (CR 104.3a).
    Concession,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameMode {
    #[default]
    Free,
    Legacy,
    Commander,
    DuelCommander,
    Training,
    Training2,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderState {
    pub card_instance_id: String,
    pub name: String,
    pub owner_id: String,
    pub casts_from_command_zone: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderDamage {
    pub commander_id: String,
    pub commander_name: String,
    pub owner_id: String,
    pub controller_id: String,
    pub amount: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOutcome {
    pub winner: Option<String>,
    pub losers: Vec<String>,
    pub reason: GameEndReason,
    pub turn_number: u32,
}

/// A value several game states hold together: copying a state only counts one
/// more holder, and changing it here leaves the other holders as they are.
#[derive(Clone, Debug, Default)]
pub struct Shared<T>(std::sync::Arc<T>);

/// A card's definition, shared by the copies of a game.
pub type SharedCardDefinition = Shared<CardDefinition>;

/// A recorded event, shared by the copies of a game: the log only grows.
pub type SharedGameEvent = Shared<GameEvent>;

impl SharedCardDefinition {
    /// The definition itself, for a caller that needs to own it.
    pub fn to_definition(&self) -> CardDefinition {
        CardDefinition::clone(&self.0)
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self(std::sync::Arc::new(value))
    }
}

impl From<SharedCardDefinition> for CardDefinition {
    fn from(shared: SharedCardDefinition) -> Self {
        std::sync::Arc::unwrap_or_clone(shared.0)
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl PartialEq<CardDefinition> for SharedCardDefinition {
    fn eq(&self, other: &CardDefinition) -> bool {
        *self.0 == *other
    }
}

impl<T: Serialize> Serialize for Shared<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Shared<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(Self::from)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardInstance {
    pub instance_id: String,
    pub definition: SharedCardDefinition,
    #[serde(skip)]
    pub printed_definition: Option<SharedCardDefinition>,
    pub owner: String,
    pub controller: String,
    #[serde(default)]
    pub tapped: bool,
    #[serde(default)]
    pub summoning_sick: bool,
    #[serde(default)]
    pub damage_marked: i32,
    #[serde(default)]
    pub power_modifier: i32,
    #[serde(default)]
    pub toughness_modifier: i32,
    #[serde(default)]
    pub counters: BTreeMap<String, i32>,
    #[serde(default)]
    pub flags: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle_protector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectivePowerToughness {
    pub current_power: i32,
    pub current_toughness: i32,
}

/// Who sees the top card a static ability shows (CR 401.5).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LibraryTopAudience {
    /// `You may look at the top card of your library any time.`
    Owner,
    /// `Play with the top card of your library revealed.`
    Everyone,
}

/// What a view shows of one battlefield permanent beyond its printed card:
/// the current power and toughness of a creature (or of a permanent with
/// printed stats), and the combat-visible keywords it has now (CR 702),
/// whether printed, granted or left after a loss. Non-creature permanents
/// carry no stats; empty fields are omitted to keep frames small.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalculatedPermanentStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_power: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_toughness: Option<i32>,
    /// Sorted camelCase ids among [`VIEW_KEYWORDS`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
}

/// The keywords a view reports for each permanent, sorted. `ward` and
/// `protection` report presence only, whatever their cost or quality.
pub const VIEW_KEYWORDS: [&str; 16] = [
    "deathtouch",
    "defender",
    "doubleStrike",
    "firstStrike",
    "flying",
    "haste",
    "hexproof",
    "indestructible",
    "lifelink",
    "menace",
    "protection",
    "reach",
    "shroud",
    "trample",
    "vigilance",
    "ward",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FloatingMana {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spend_restriction: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnginePlayer {
    pub id: String,
    pub name: String,
    pub life: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_lost: bool,
    pub library: Vec<CardInstance>,
    pub hand: Vec<CardInstance>,
    pub battlefield: Vec<CardInstance>,
    pub graveyard: Vec<CardInstance>,
    pub exile: Vec<CardInstance>,
    pub sideboard: Vec<CardInstance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command_zone: Vec<CardInstance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commander_damage: Vec<CommanderDamage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_pool: Vec<FloatingMana>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counters: BTreeMap<String, i32>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub starting_deck_size: usize,
    pub land_plays_remaining: i32,
    #[serde(default = "default_max_hand_size")]
    pub max_hand_size: usize,
    /// CR 103.4: the life total the player began the game with.
    #[serde(
        default = "default_starting_life",
        skip_serializing_if = "is_default_starting_life"
    )]
    pub starting_life: i32,
}

fn is_zero_usize(value: &usize) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TargetRef {
    Player { player_id: String },
    Permanent { instance_id: String },
    Card { instance_id: String },
    StackObject { stack_id: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredAttacker {
    pub attacker_id: String,
    pub defender: TargetRef,
    pub defending_player_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredBlocker {
    pub attacker_id: String,
    pub blocker_id: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatState {
    #[serde(default)]
    pub attackers: Vec<DeclaredAttacker>,
    #[serde(default)]
    pub blockers: Vec<DeclaredBlocker>,
    /// The attacking bands of two or more creatures (CR 702.22c), each in
    /// the order its creatures joined it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackObject {
    pub id: String,
    pub controller: String,
    pub card: CardInstance,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cant_be_countered: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exile_on_leave_stack: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ability_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ability_rule: Option<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub decisions: BTreeMap<String, Value>,
    pub targets: BTreeMap<String, TargetRef>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEvent {
    pub sequence: usize,
    pub turn_number: u32,
    pub step: GameStep,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_instance_id: Option<String>,
    pub detail: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsupportedRule {
    pub card_id: String,
    pub card_name: String,
    pub rule_kind: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub schema_version: String,
    /// Shared serialized incarnation allocator. The historical field name is
    /// retained for wire compatibility; admissions and BF entries share it.
    /// Independent of physical copy/token IDs, stack IDs and training clocks.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub battlefield_incarnation_sequence: usize,
    pub game_mode: GameMode,
    pub status: GameStatus,
    pub turn_number: u32,
    pub active_player: usize,
    pub priority_player: Option<usize>,
    pub step: GameStep,
    pub players: Vec<EnginePlayer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_pieces: Vec<CardDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commanders: Vec<CommanderState>,
    /// Planar and scheme decks and their face-up cards (CR 901, 904).
    #[serde(default, skip_serializing_if = "crate::CommandZoneVariants::is_empty")]
    pub command_zone_variants: crate::CommandZoneVariants,
    pub stack: Vec<StackObject>,
    #[serde(default)]
    pub combat: CombatState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_modifiers: Vec<Value>,
    pub events: Vec<SharedGameEvent>,
    pub unsupported_rules: Vec<UnsupportedRule>,
    pub outcome: Option<GameOutcome>,
    /// For each battlefield permanent, by instance id: the current power and
    /// toughness of a creature after every continuous effect and counter
    /// (CR 613) and its effective keywords. A view projection fills it so
    /// every reader (tables, agents, replays) shows the engine's values
    /// instead of recomputing them; rules never read it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub calculated_stats: BTreeMap<String, CalculatedPermanentStats>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionKind {
    PassPriority,
    PlayLand,
    CastSpell,
    ActivateAbility,
    ChooseOpeningHandCard,
    KeepHand,
    TakeMulligan,
    BottomCard,
    Discard,
    DeclareAttacker,
    CancelAttacker,
    FinishAttackers,
    DeclareBlocker,
    FinishBlockers,
    AssignCombatDamage,
    PayLife,
    DeclinePayment,
    ChooseResolution,
    MoveCommanderToCommandZone,
    LeaveCommanderInZone,
    /// Propose a loop shortcut (CR 732.2a): offered in a priority decision
    /// once the same action sequence has repeated with identical effects.
    ProposeLoopShortcut,
}

impl ActionKind {
    pub fn is_agent_selectable(&self) -> bool {
        !matches!(self, Self::CancelAttacker)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalAction {
    pub id: String,
    pub kind: ActionKind,
    pub player_id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub payment_sources: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub decisions: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, TargetRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_order: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attacker_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocker_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DecisionKind {
    OpeningHandSelection,
    Mulligan,
    MulliganBottom,
    Priority,
    Discard,
    Attackers,
    Blockers,
    CombatDamage,
    ReplacementChoice,
    ResolutionChoice,
    Sideboarding,
    /// A hidden random outcome the client imposes (exploration copies only).
    Chance,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DecisionChoice {
    CardSelection {
        decision_id: String,
        candidate_card_instance_ids: Vec<String>,
        minimum: usize,
        maximum: usize,
        prompt: String,
        /// What the selected cards must satisfy as a set.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        set_constraints: Vec<crate::SelectionConstraint>,
    },
    CardOrder {
        decision_id: String,
        card_instance_ids: Vec<String>,
        prompt: String,
    },
    OptionSelection {
        decision_id: String,
        options: Vec<String>,
        prompt: String,
    },
    CardNameSelection {
        decision_id: String,
        suggestions: Vec<String>,
        prompt: String,
    },
    NumberSelection {
        decision_id: String,
        minimum: i32,
        maximum: i32,
        prompt: String,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDecisionRequest {
    pub id: String,
    pub kind: DecisionKind,
    /// The player the decision is made for.
    pub player_id: String,
    /// The player who makes it, when another player controls `player_id`
    /// (CR 724.5); absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by_player_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_card: Option<CardInstance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_card_instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<DecisionChoice>,
    pub options: Vec<LegalAction>,
}

impl EngineDecisionRequest {
    /// The player who answers: the controller of a controlled player (CR
    /// 724.5), else the player the decision is made for.
    pub fn deciding_player_id(&self) -> &str {
        self.decided_by_player_id
            .as_deref()
            .unwrap_or(&self.player_id)
    }

    pub fn agent_facing(&self) -> Self {
        let mut request = self.clone();
        request
            .options
            .retain(|action| action.kind.is_agent_selectable());
        request
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

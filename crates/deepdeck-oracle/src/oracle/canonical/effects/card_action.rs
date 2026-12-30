//! Lexical card-collection bindings shared by ordinary action sequences.
use super::super::*;

/// The libraries later instructions shuffle, read by a search of an earlier
/// step (CR 701.23a): any library, and the controller's own library. A
/// search of the controller's library is shuffled only by a shuffle of that
/// library, never by another player's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct LaterLibraryShuffles {
    pub any: bool,
    pub controller: bool,
    /// A later action of the searcher moves `the rest` of its search out of
    /// the library (`Search your library and graveyard for five cards and
    /// exile the rest.`): no unfound card is left in the searched library,
    /// so nothing remains to shuffle (CR 701.23a).
    pub rest_leaves_library: bool,
}

impl LaterLibraryShuffles {
    pub(in crate::oracle::canonical) fn or(self, other: Self) -> Self {
        Self {
            any: self.any || other.any,
            controller: self.controller || other.controller,
            rest_leaves_library: self.rest_leaves_library || other.rest_leaves_library,
        }
    }

    /// The libraries the actions `effects[start..]` of a sequence whose
    /// performers were unwrapped (`performers[index]`, empty when none)
    /// shuffle; `controller` is the library of `searcher`, the performer of
    /// the search (`None`: the controller). A shuffle performed by that same
    /// performer (`Target player searches ..., then shuffles`) or by every
    /// player (`Each player shuffles`) shuffles the searched library; another
    /// performer's does not.
    pub(in crate::oracle::canonical) fn of_performed_effects(
        effects: &[LocalEffectNode],
        performers: &[Option<PerformerNode>],
        start: usize,
        searcher: Option<&PerformerNode>,
    ) -> Self {
        effects
            .iter()
            .enumerate()
            .skip(start)
            .map(|(index, effect)| {
                let performer = performers.get(index).and_then(Option::as_ref);
                Self {
                    any: super::library_search_move::effect_shuffles_a_library(effect),
                    controller: (performer == searcher
                        || performer
                            .is_some_and(super::library_search_move::performer_is_every_player)
                        || performer.is_some_and(
                            super::library_search_move::performer_is_every_performing_player,
                        ))
                        && super::library_search_move::effect_shuffles_controller_library(effect),
                    rest_leaves_library: performer == searcher
                        && super::library_search_move::effect_moves_rest_out_of_library(effect),
                }
            })
            .fold(Self::default(), Self::or)
    }

    /// The libraries the written actions shuffle.
    pub(in crate::oracle::canonical) fn of_effects(effects: &[LocalEffectNode]) -> Self {
        Self {
            any: effects
                .iter()
                .any(super::library_search_move::effect_shuffles_a_library),
            controller: effects
                .iter()
                .any(super::library_search_move::effect_shuffles_controller_library),
            // Only an action of the search's own sentence empties its
            // library (`of_performed_effects`).
            rest_leaves_library: false,
        }
    }
}

#[derive(Clone, Default)]
pub(in crate::oracle::canonical) struct CardCollectionMemory {
    view: Option<Value>,
    view_maximum: Option<i64>,
    /// The verb that produced `view` when a later `VERBed this way` restates it.
    view_verb: Option<CardCollectionVerb>,
    /// The zone holding the observed cards when the producing action proves
    /// it (drawn cards are in hand). Readers needing a zone require it.
    view_zone: Option<CardZoneName>,
    /// The view is a whole zone named by a singular noun (`their hand`), so
    /// `from it` may name the collection, not one card.
    view_zone_noun: bool,
    /// The view is library cards whose identities this program bound when
    /// its look or reveal began (CR 608.2c): a later reference to them names
    /// exactly those cards, wherever an action moves them (CR 400.7).
    view_from_library_top: bool,
    /// Those library cards are in the controller's own library, from which
    /// a resolution-time cast of this program may cast them (CR 608.2g).
    view_library_of_controller: bool,
    /// The zone a move of this program put the whole observed collection
    /// into (CR 400.7: the objects it became). A location fact, not an
    /// antecedent: a shuffle of a library keeps an observation moved out of
    /// it (`search ..., exile it, then shuffle`).
    view_relocated: Option<CardZoneName>,
    /// The chosen cards a shuffle of their library kept as the view (`search
    /// ... and reveal it. Shuffle and put that card on top.`): still in that
    /// library, so a later move back to it is proven (CR 400.7, 701.24a).
    shuffled_choice: Option<Value>,
    /// The cards the most recent reveal of this scope revealed (`the
    /// revealed cards`).
    last_revealed: Option<(Value, Option<i64>)>,
    /// The cards the most recent exile of this scope moved (`the exiled
    /// card`), when that exile is an action of this program.
    last_exiled: Option<(Value, Option<i64>)>,
    /// The cards a resolution-time cast of this scope cast (`that weren't
    /// cast`), bound by the cast primitive.
    last_cast: Option<Value>,
    /// The card copies the latest copy action created (CR 707.12), until
    /// the cast frame that follows it consumes them.
    last_copies: Option<(Value, Option<i64>)>,
    selected: Vec<Value>,
    complement_basis: Option<(Value, Option<i64>)>,
    /// The complement is the unfound cards of a search's zones
    /// (`observe_searched_cards_in_pool`): `the rest` moved there is never
    /// the antecedent of a later `them` / `the chosen cards`, which keep
    /// naming the found cards (CR 608.2c).
    searched_pool_complement: bool,
    complement_exclusions: Vec<Value>,
    /// The choice whose zone complement `the rest` names (`choose two
    /// cards in your hand and discard the rest`), until another
    /// observation replaces that complement.
    chosen_zone_complement: Option<Value>,
    singular_focus: Option<(Value, Option<i64>)>,
    plural_focus: Option<(Value, Option<i64>)>,
    allocated_ids: std::collections::BTreeSet<String>,
    /// The instruction IDs the current program step claimed from its own
    /// action positions (`claim_instruction_ids`); released when the next
    /// step begins (`begin_program_step`).
    step_instruction_ids: std::collections::BTreeSet<String>,
    // A lower bound on how many members were removed, bounded by view size.
    removed_up_to_size: i64,
    next_view: usize,
    next_selection: usize,
    next_order: usize,
    next_export: usize,
    next_zone_target: usize,
    next_card_target: usize,
    next_cast: usize,
    next_permission: usize,
    next_copy: usize,
    /// The declared target slots of the enclosing program, by binding: a
    /// card pronoun whose antecedent is a declared target reads its slot.
    object_bindings: Vec<(TargetBinding, String)>,
    /// The declared target slots of the sequences enclosing a nested
    /// sequence (`Put target creature on top of its owner's library. If
    /// that creature is red, you may put it on the bottom ... instead.`):
    /// the `you may` sentence is lowered as its own sequence, and a card
    /// pronoun in it still names the enclosing declaration (CR 608.2c). A
    /// slot the nested sequence declares itself is the nearer antecedent.
    inherited_object_bindings: Vec<(TargetBinding, String)>,
    /// The branch of a two-way conditional being lowered is exclusive with
    /// the branch before it (`If ..., A. Otherwise, B.`, `A. If ..., B
    /// instead.`): exactly one of them runs, so a battlefield entry of this
    /// branch may bind the same moved-onto-battlefield result the other
    /// branch bound (CR 608.2c). Cleared once claimed or the conditional ends.
    exclusive_branch_moved_onto_battlefield: bool,
    /// The outcome body that follows this sequence in the same scope (`If
    /// you do, return that card ...`) reads a card collection reference, so
    /// the sequence's last action observes what it moved as if a later
    /// action of the sequence read it (CR 608.2c).
    continuation_reads_cards: bool,
    /// The trailing actions of the sequence lowered next that observe no
    /// cards (a payment): the continuation reads the observation before them.
    continuation_transparent_tail: usize,
    /// The outcome body that follows the sequence lowered next returns the
    /// ability's source from exile (`you may exile NAME. If you do, return
    /// him to the battlefield transformed`): an exile of the source in that
    /// sequence binds the card it became (CR 400.7).
    continuation_returns_source: bool,
    /// A type the enclosing sequence chose before the `you may` sentence
    /// being lowered (CR 608.2d), which that sentence may read.
    enclosing_type_chosen: bool,
    /// The collections this program exiled from the top of one library until
    /// a card matched: `that library` still names where they came from.
    exiled_until_match: Vec<String>,
    /// The player targets the enclosing scope declared, keyed by the
    /// inherited binding a sequence of this scope names them with
    /// (`player_antecedent::inherited_player_binding`): an `If you do` body
    /// reads its producer's, a `you may` sentence its sequence's.
    inherited_player_targets: Vec<(PlayerTargetBinding, String)>,
    /// The permanent targets the enclosing sequence declared, under the
    /// bindings its own actions are keyed by: a `you may` sentence that
    /// declares no target of its own reads them (`Tap target creature. You
    /// may put a stun counter on it.`, CR 601.2c, 608.2c).
    inherited_permanent_targets: Vec<(TargetBinding, String)>,
    /// The singular permanent targets the sequence lowered last declared
    /// itself, under its own bindings: a `you may` sentence's declarations
    /// are made with the enclosing ability (CR 601.2c), so a later sentence
    /// of the enclosing sequence names them (`you may untap target creature.
    /// That creature gains haste`).
    exported_permanent_targets: Vec<(TargetBinding, String)>,
    /// A later step of the same program shuffles a library (`... put it
    /// into your hand. If ..., put that card onto the battlefield instead.
    /// Then shuffle.`): a search of this step that ends at its selection is
    /// followed by its written shuffle (CR 701.23a) in program order.
    later_step_shuffles_library: LaterLibraryShuffles,
    /// The binding of the object an exile of the ability's own source
    /// became in exile (CR 400.7), when a later instruction of the program
    /// returns that source (`exile NAME, then return her to the battlefield
    /// transformed`). Only that binding still finds the card.
    exiled_source: Option<String>,
    /// The objects a pronoun or demonstrative named that this program
    /// exiled (`exile it. ... you may cast that card`), with the binding of
    /// the card each became in exile (CR 400.7): a later reference to the
    /// same object reads that card.
    exiled_antecedents: Vec<(PermanentEffectReference, String)>,
    /// The restated-producer registry (CR 608.2c): the latest collection
    /// each producing verb of this scope observed. `the milled cards`,
    /// `cards revealed this way` and `exiled this way` name the restated
    /// producer's collection, even after a later action observed another
    /// one (`Mill three cards, then each creature card in your graveyard
    /// ... . You may put a land card from among the milled cards ...`).
    /// Unlike the antecedent, an entry survives a new observation; it never
    /// escapes a block that produced it on one path only.
    restated: Vec<RestatedCollection>,
    /// The verbs a later step of the program restates (`VERBed this way`,
    /// `the VERBed cards`): a producer of such a verb records what it
    /// observed for that reader (`lower_program_steps`).
    later_restated: Vec<CardCollectionVerb>,
    /// Whether a later reader of the program reads what the card action
    /// lowered next observes: set by the sequence lowering before each card
    /// action, so a producer records its observation only when read.
    observation_demanded: bool,
    /// The battlefield-move binding an earlier step of the program produced
    /// after its allocation was released for the next sentence: a delayed
    /// action of a later step still reads it (`You may put ... onto the
    /// battlefield. Sacrifice it at the beginning of the next end step.`).
    earlier_step_results: std::collections::BTreeSet<String>,
    /// The runtime bindings whose cards were fixed when they were bound
    /// (CR 608.2c): a look or reveal of library cards (`lookedCards`,
    /// `topCards`) and the export of a resolution choice out of an optional
    /// sentence (`optionalCards`, empty where the option was declined).
    /// Whatever later happens to their cards, a reader names exactly them,
    /// so a battlefield entry may move them (`fixed_identity_cards`).
    fixed_bindings: std::collections::BTreeSet<String>,
    /// The step being lowered repeats its instruction as many times as a
    /// player chooses (`set_repeated_observations`).
    repeated_observations: bool,
    /// A battlefield entry of this program was lowered without the one
    /// moved-onto-battlefield binding, which an earlier entry already holds
    /// (`Put all creature cards ... onto the battlefield ... . Exile this
    /// Saga, then return it to the battlefield transformed`): a later reader
    /// of that binding would name the earlier entry's permanents, so the
    /// program refuses one (`refuse_shadowed_battlefield_reader`).
    shadowed_battlefield_entry: bool,
    /// The typed target slots of the enclosing program, with the selector
    /// that declared each (`bind_numeric_targets`): a card-action count
    /// reading a declared object's property (`a number of cards equal to
    /// its power`) resolves against them through the shared target-numeric
    /// lowering, never through a re-declared target (CR 608.2c, 608.2h).
    numeric_targets: Vec<NumericTargetSlot>,
    /// The card action being lowered belongs to a created trigger whose
    /// event is the departure of an object the program followed (`When that
    /// creature dies this turn, return it ...`, CR 603.7c). Without a nearer
    /// observation, a singular card pronoun names the card that departed
    /// object became in its public zone (CR 400.7, 603.10a), the trigger's
    /// own event card.
    departed_event_card: bool,
}

/// One entry of the restated-producer registry: the collection a verb
/// produced, with the location facts its producer proved.
#[derive(Clone, Debug, PartialEq)]
struct RestatedCollection {
    verb: CardCollectionVerb,
    view: Value,
    maximum: Option<i64>,
    zone: Option<CardZoneName>,
    zone_noun: bool,
    from_library_top: bool,
    library_of_controller: bool,
}

impl CardCollectionMemory {
    /// The runtime bindings this scope already allocated: results of the
    /// instructions lowered before the current sequence in the same
    /// resolution (an `If you do` body reads its producer's).
    pub(in crate::oracle::canonical) fn allocated_binding_ids(
        &self,
    ) -> std::collections::BTreeSet<String> {
        self.allocated_ids
            .union(&self.earlier_step_results)
            .cloned()
            .collect()
    }

    /// Whether a copy action of this scope created card copies that no cast
    /// frame consumed yet (CR 707.12: a card copy exists only to be cast).
    pub(in crate::oracle::canonical) fn holds_uncast_card_copies(&self) -> bool {
        self.last_copies.is_some()
    }

    /// The player targets a sequence of this scope starts with, under their
    /// inherited bindings (CR 608.2c).
    pub(in crate::oracle::canonical) fn inherited_player_targets(
        &self,
    ) -> Vec<(PlayerTargetBinding, String)> {
        self.inherited_player_targets.clone()
    }

    /// The permanent targets the enclosing sequence declared for the
    /// `you may` sentence lowered next.
    pub(in crate::oracle::canonical) fn inherited_permanent_targets(
        &self,
    ) -> Vec<(TargetBinding, String)> {
        self.inherited_permanent_targets.clone()
    }

    /// Publishes the permanent targets of the enclosing sequence for the
    /// optional sentence lowered next (empty restores the default).
    /// Records the permanent targets the sequence just lowered declared
    /// itself (`exported_permanent_targets`).
    pub(in crate::oracle::canonical) fn set_exported_permanent_targets(
        &mut self,
        targets: Vec<(TargetBinding, String)>,
    ) {
        self.exported_permanent_targets = targets;
    }

    /// The permanent targets the sequence lowered last declared itself.
    pub(in crate::oracle::canonical) fn take_exported_permanent_targets(
        &mut self,
    ) -> Vec<(TargetBinding, String)> {
        std::mem::take(&mut self.exported_permanent_targets)
    }

    pub(in crate::oracle::canonical) fn set_inherited_permanent_targets(
        &mut self,
        targets: Vec<(TargetBinding, String)>,
    ) {
        self.inherited_permanent_targets = targets;
    }

    /// Publishes the player targets the enclosing scope declared for the
    /// sequences of this scope lowered next, already keyed by their
    /// inherited bindings.
    pub(in crate::oracle::canonical) fn set_inherited_player_targets(
        &mut self,
        targets: Vec<(PlayerTargetBinding, String)>,
    ) {
        self.inherited_player_targets = targets;
    }

    /// Records whether a later step of the program, after the step lowered
    /// next, shuffles a library (`lower_program_steps`).
    pub(in crate::oracle::canonical) fn set_later_step_shuffles_library(
        &mut self,
        shuffles: LaterLibraryShuffles,
    ) {
        self.later_step_shuffles_library = shuffles;
    }

    /// Which libraries a later step of the program shuffles.
    pub(in crate::oracle::canonical) fn later_step_shuffles_library(&self) -> LaterLibraryShuffles {
        self.later_step_shuffles_library
    }

    /// Marks that the outcome body sharing this scope reads a card
    /// collection reference after the sequence lowered next.
    pub(in crate::oracle::canonical) fn set_continuation_reads_cards(&mut self, reads: bool) {
        self.continuation_reads_cards = reads;
        if !reads {
            self.continuation_transparent_tail = 0;
        }
    }

    /// Marks that the outcome body sharing this scope returns the source
    /// from exile after the sequence lowered next.
    pub(in crate::oracle::canonical) fn set_continuation_returns_source(&mut self, returns: bool) {
        self.continuation_returns_source = returns;
    }

    /// Records whether the sequence enclosing the `you may` sentence lowered
    /// next chose a type before it; returns the previous record.
    pub(in crate::oracle::canonical) fn replace_enclosing_type_chosen(
        &mut self,
        chosen: bool,
    ) -> bool {
        std::mem::replace(&mut self.enclosing_type_chosen, chosen)
    }

    /// Whether an enclosing sequence already chose the program's type.
    pub(in crate::oracle::canonical) fn enclosing_type_chosen(&self) -> bool {
        self.enclosing_type_chosen
    }

    /// Whether the outcome body continuing the sequence being lowered
    /// returns the source from exile.
    pub(in crate::oracle::canonical) fn continuation_returns_source(&self) -> bool {
        self.continuation_returns_source
    }

    /// The continuation set by `set_continuation_reads_cards` reads past the
    /// `tail` last actions of the sequence lowered next, which observe no
    /// cards (`exile target creature. You may pay {2}. If you don't, return
    /// that card ...` read as one producer).
    pub(in crate::oracle::canonical) fn set_continuation_transparent_tail(&mut self, tail: usize) {
        self.continuation_transparent_tail = tail;
    }

    /// Whether a card collection reference follows the action at `index`
    /// of a sequence of `length` actions: within the sequence, or in the
    /// outcome body that continues it.
    pub(in crate::oracle::canonical) fn continuation_reads_cards_after(
        &self,
        index: usize,
        length: usize,
    ) -> bool {
        self.continuation_reads_cards && index + 1 + self.continuation_transparent_tail == length
    }

    /// An instruction of this resolution created tokens: a later step's
    /// reader of the created tokens names that creation, which the program
    /// lowering binds (`bind_created_token_readers`, CR 608.2c).
    pub(in crate::oracle::canonical) fn note_created_tokens(&mut self) {
        self.earlier_step_results
            .insert(super::CREATED_TOKENS_BINDING.to_string());
    }

    /// Starts the next top-level step of a program over this same lexical
    /// scope: the antecedents and every observation binding stay readable
    /// (CR 608.2c), while the per-sentence allocations (the decisions a
    /// sentence derived from its own action positions, and the one
    /// battlefield-move binding a sentence claims) are released, as each
    /// sentence's lowering numbers them from its own first action.
    pub(in crate::oracle::canonical) fn begin_program_step(&mut self) {
        for id in std::mem::take(&mut self.step_instruction_ids) {
            self.allocated_ids.remove(&id);
        }
        self.exclusive_branch_moved_onto_battlefield = false;
        if self.allocated_ids.remove(MOVED_ONTO_BATTLEFIELD_BINDING) {
            self.earlier_step_results
                .insert(MOVED_ONTO_BATTLEFIELD_BINDING.to_string());
        }
        self.continuation_reads_cards = false;
        self.continuation_transparent_tail = 0;
        self.continuation_returns_source = false;
    }

    /// The antecedent scope after a block whose `paths` are its alternative
    /// executions from `before` (an optional instruction and its outcomes, a
    /// resolution cost and its complement): a later sentence reads only the
    /// antecedents every path left as they were (CR 608.2c). An
    /// observation made or narrowed on one path only is no antecedent
    /// afterwards; the allocator keeps every identifier it handed out.
    pub(in crate::oracle::canonical) fn continue_after_paths(
        &mut self,
        before: &Self,
        paths: &[&Self],
    ) {
        if paths.iter().all(|path| path.same_scope(before)) {
            self.restore_scope(before);
            self.keep_common_location_facts(paths);
        } else {
            self.clear_antecedent();
        }
        self.restore_restated(before);
    }

    /// A conditional instruction of one branch whose branch made a new card
    /// observation (`Then if this is the second time this ability has
    /// resolved this turn, reveal cards ... until you reveal an Elf card.
    /// Put that card into your hand ...`, `If you control an outlaw, exile
    /// the top card of your library. Until the end of your next turn, you
    /// may play that card.`): a later sentence reading that observation
    /// reads no card on the path where the condition was false, and does
    /// nothing there (CR 608.2c). The observation stays the antecedent when
    /// every runtime name it reads is a binding the branch allocated: each
    /// is bound to the typed empty card collection before the conditional,
    /// and the branch's own producer binds it again. Returns those
    /// initializers. `None` (the caller ends the antecedent) when nothing
    /// new was observed, or when the observation reads a resolution
    /// decision or card copies of the branch, which no empty binding
    /// stands for on the other path.
    pub(in crate::oracle::canonical) fn conditional_observation_initializers(
        &self,
        before: &Self,
    ) -> Option<Vec<Value>> {
        let view = self.view.as_ref()?;
        if before.view.as_ref() == Some(view) || self.last_copies != before.last_copies {
            return None;
        }
        fn walk(
            value: &Value,
            outer: &std::collections::BTreeSet<String>,
            bindings: &mut std::collections::BTreeSet<String>,
            foreign_decision: &mut bool,
        ) {
            match value {
                Value::Object(map) => {
                    match map.get("kind").and_then(Value::as_str) {
                        Some("boundObjects") => {
                            if let Some(binding) = map.get("binding").and_then(Value::as_str)
                                && !outer.contains(binding)
                            {
                                bindings.insert(binding.to_owned());
                            }
                        }
                        Some("decisionResult") => {
                            if map
                                .get("decisionId")
                                .and_then(Value::as_str)
                                .is_none_or(|decision| !outer.contains(decision))
                            {
                                *foreign_decision = true;
                            }
                        }
                        _ => {}
                    }
                    map.values()
                        .for_each(|child| walk(child, outer, bindings, foreign_decision));
                }
                Value::Array(items) => items
                    .iter()
                    .for_each(|child| walk(child, outer, bindings, foreign_decision)),
                _ => {}
            }
        }
        let outer = before.allocated_binding_ids();
        let mut bindings = std::collections::BTreeSet::new();
        let mut foreign_decision = false;
        let observed = std::iter::once(view)
            .chain(self.selected.iter())
            .chain(self.complement_exclusions.iter())
            .chain(
                [
                    &self.complement_basis,
                    &self.singular_focus,
                    &self.plural_focus,
                    &self.last_revealed,
                    &self.last_exiled,
                ]
                .into_iter()
                .flatten()
                .map(|(value, _)| value),
            )
            .chain(self.last_cast.iter());
        for value in observed {
            walk(value, &outer, &mut bindings, &mut foreign_decision);
        }
        if foreign_decision {
            return None;
        }
        // The typed empty card collection: a zone's cards minus themselves.
        let zone = json!({"kind":"cardsInZone", "zone":{"kind":"exile", "player":controller()}});
        Some(
            bindings
                .into_iter()
                .map(|id| {
                    json!({"kind":"bind", "id":id,
                        "value":difference(zone.clone(), zone.clone())})
                })
                .collect(),
        )
    }

    /// Publishes the verbs a later step of the program restates.
    pub(in crate::oracle::canonical) fn set_later_restated(
        &mut self,
        verbs: Vec<CardCollectionVerb>,
    ) {
        self.later_restated = verbs;
    }

    /// Whether a later step of the program restates `verb`.
    pub(in crate::oracle::canonical) fn later_step_restates(
        &self,
        verb: CardCollectionVerb,
    ) -> bool {
        self.later_restated.contains(&verb)
    }

    /// Whether a later reader reads what the next card action observes.
    pub(in crate::oracle::canonical) fn set_observation_demanded(&mut self, demanded: bool) {
        self.observation_demanded = demanded;
    }

    /// Keeps the restated-producer registry as it was in `before`: a
    /// producer that ran on one path of a block (a conditional branch, an
    /// optional instruction) is no restated antecedent after the block (CR
    /// 608.2c); its binding would not exist on the other path.
    pub(in crate::oracle::canonical) fn restore_restated(&mut self, before: &Self) {
        self.restated = before.restated.clone();
    }

    /// Records the current observation in the restated-producer registry
    /// under the verb that produced it.
    fn record_restated(&mut self) {
        let (Some(verb), Some(view)) = (self.view_verb, self.view.clone()) else {
            return;
        };
        self.restated.retain(|entry| entry.verb != verb);
        self.restated.push(RestatedCollection {
            verb,
            view,
            maximum: self.view_maximum,
            zone: self.view_relocated.or(self.view_zone),
            zone_noun: self.view_zone_noun,
            from_library_top: self.view_from_library_top,
            library_of_controller: self.view_library_of_controller,
        });
    }

    /// `the milled cards`, `cards exiled this way` after another action
    /// observed something else: the restated producer's collection becomes
    /// the antecedent again (CR 608.2c), with the location facts its
    /// producer proved. Nothing changes when the current observation is
    /// already that producer's or the registry has none.
    fn reinstate_restated(&mut self, verb: CardCollectionVerb) {
        if self.view.is_some() && self.view_verb == Some(verb) {
            return;
        }
        let Some(entry) = self
            .restated
            .iter()
            .find(|entry| entry.verb == verb)
            .cloned()
        else {
            return;
        };
        self.clear_antecedent();
        self.view = Some(entry.view.clone());
        self.view_maximum = entry.maximum;
        self.view_verb = Some(verb);
        self.view_zone = entry.zone;
        self.view_zone_noun = entry.zone_noun;
        self.view_from_library_top = entry.from_library_top;
        self.view_library_of_controller = entry.library_of_controller;
        self.complement_basis = Some((entry.view.clone(), entry.maximum));
        self.mention((entry.view.clone(), entry.maximum));
        self.plural_focus = Some((entry.view, entry.maximum));
    }

    /// The cards each member of a player population milled or revealed
    /// (`each player mills four cards`, `each opponent reveals their hand`):
    /// every member's loop records its own cards under the returned binding,
    /// which the loop republishes as their union (CR 101.4, 608.2c). They
    /// are the observed collection a later `the milled cards` or `cards
    /// revealed this way` names; no fixed size is known.
    pub(in crate::oracle::canonical) fn observe_population_cards(
        &mut self,
        verb: CardCollectionVerb,
    ) -> String {
        let (base, zone) = match verb {
            CardCollectionVerb::Milled => ("milledCards", CardZoneName::Graveyard),
            CardCollectionVerb::Revealed => ("revealedHand", CardZoneName::Hand),
            CardCollectionVerb::Exiled => ("exiledObject", CardZoneName::Exile),
        };
        let id = fresh(base, &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        self.observe(&id, None);
        self.view_verb = Some(verb);
        self.view_zone = Some(zone);
        self.record_restated();
        id
    }
}

/// Every verb a restated reader can name (`VERBed this way`).
const RESTATED_VERBS: [CardCollectionVerb; 3] = [
    CardCollectionVerb::Revealed,
    CardCollectionVerb::Exiled,
    CardCollectionVerb::Milled,
];

/// Whether a card action restates the collection `verb` produced: a
/// selection `from among the VERBed cards`, `VERBed this way` (CR 608.2c).
fn card_action_restates(action: &CardActionNode, verb: CardCollectionVerb) -> bool {
    let operand_restates = |operand: &CardOperandNode| matches!(operand, CardOperandNode::Selection(selection) if selection.via == Some(verb));
    match action {
        CardActionNode::LookAt(operand)
        | CardActionNode::Reveal(operand)
        | CardActionNode::Move { cards: operand, .. }
        | CardActionNode::Copy { cards: operand, .. }
        | CardActionNode::Permit(CardPermissionNode { cards: operand, .. }) => {
            operand_restates(operand)
        }
        CardActionNode::GrantKeyword(grant) => operand_restates(&grant.cards),
        CardActionNode::PerpetualChange(change) => operand_restates(&change.cards),
        CardActionNode::Choose(selection) => selection.via == Some(verb),
        CardActionNode::PayOrPlaceEach(_)
        | CardActionNode::Look { .. }
        | CardActionNode::RevealUntil { .. }
        | CardActionNode::ChooseFromZone(_)
        | CardActionNode::ChooseTargetCards(_)
        | CardActionNode::ChooseHidden(_)
        | CardActionNode::SuspendEventSpell { .. }
        | CardActionNode::Shuffle { .. } => false,
    }
}

/// Whether one of `effects` (or an optional or performed action among
/// them) restates the collection `verb` produced.
pub(in crate::oracle::canonical) fn effects_restate(
    effects: &[LocalEffectNode],
    verb: CardCollectionVerb,
) -> bool {
    effects.iter().any(|effect| match effect {
        LocalEffectNode::CardAction(action) => card_action_restates(action, verb),
        LocalEffectNode::OptionalSequence(inner) => effects_restate(&inner.effects, verb),
        LocalEffectNode::Performed(performed) => {
            effects_restate(std::slice::from_ref(performed.effect.as_ref()), verb)
        }
        _ => false,
    })
}

/// Whether a program step restates the collection `verb` produced, in any
/// sentence the program's lexical scope lowers (an outcome's producer, body
/// or complement, an optional block). An offer or a coordinated choice keeps
/// its own isolated scope and reads nothing of the program.
fn program_restates(step: &EffectProgramNode, verb: CardCollectionVerb) -> bool {
    match step {
        EffectProgramNode::Sequence(sequence)
        | EffectProgramNode::TurnOrder {
            sentence: sequence, ..
        } => effects_restate(&sequence.effects, verb),
        EffectProgramNode::Optional { body, .. }
        | EffectProgramNode::OncePerTurn { body }
        | EffectProgramNode::ChosenRepetition { body } => program_restates(body, verb),
        EffectProgramNode::Outcome {
            producer,
            body,
            otherwise,
            ..
        } => {
            matches!(producer, OutcomeProducer::Action(action) if program_restates(action, verb))
                || program_restates(body, verb)
                || otherwise
                    .as_ref()
                    .is_some_and(|otherwise| program_restates(otherwise, verb))
        }
        EffectProgramNode::Steps(steps) => steps.iter().any(|step| program_restates(step, verb)),
        EffectProgramNode::Alternatives { .. }
        | EffectProgramNode::Offer { .. }
        | EffectProgramNode::ChoiceProcedure(_)
        | EffectProgramNode::CreatedReplacement { .. }
        | EffectProgramNode::Modal { .. } => false,
    }
}

/// The verbs one of `steps` restates: the producers of those verbs record
/// their observations for the later reader.
pub(in crate::oracle::canonical) fn restated_verbs(
    steps: &[EffectProgramNode],
) -> Vec<CardCollectionVerb> {
    RESTATED_VERBS
        .into_iter()
        .filter(|verb| steps.iter().any(|step| program_restates(step, *verb)))
        .collect()
}

/// The card collection this program put onto the battlefield; `it` after
/// that move reads this binding. One battlefield move per program.
pub(in crate::oracle::canonical) const MOVED_ONTO_BATTLEFIELD_BINDING: &str =
    "movedOntoBattlefield";

/// The binding-id namespace of an offered resolution-time cast of one card
/// (`you may cast it without paying its mana cost`, CR 608.2g). The id is
/// the typed producer marker an outcome (`If you do`, `If you don't cast
/// it`) reads, so no consumer infers the offer from the lowered JSON shape.
const OFFERED_CAST_BINDING_PREFIX: &str = "offeredCast";

/// True for the binding id of an offered cast built by the card-action
/// lowering (`offeredCast`, `offeredCast2`, ...).
pub(in crate::oracle::canonical) fn is_offered_cast_binding(id: &str) -> bool {
    id.strip_prefix(OFFERED_CAST_BINDING_PREFIX)
        .is_some_and(|rest| rest.is_empty() || rest.bytes().all(|byte| byte.is_ascii_digit()))
}

fn fresh(base: &str, next: &mut usize) -> String {
    *next += 1;
    if *next == 1 {
        base.to_owned()
    } else {
        format!("{base}{next}")
    }
}

/// The largest literal number of card copies one copy action creates.
const MAXIMUM_CARD_COPIES: i64 = 10;

/// The runtime decision and binding names (`id`, `bind`) lowered `effects`
/// define, with how many times each is defined. A declared-target reference
/// (`chosenTarget`, `chosenTargets`) names its declaration and defines none.
pub(in crate::oracle::canonical) fn defined_binding_names(
    effects: &[Value],
) -> std::collections::BTreeMap<String, usize> {
    fn walk(value: &Value, names: &mut std::collections::BTreeMap<String, usize>) {
        match value {
            Value::Object(map) => {
                let reference = matches!(
                    map.get("kind").and_then(Value::as_str),
                    Some("chosenTarget" | "chosenTargets")
                );
                for (key, child) in map {
                    if let ("bind" | "id", Value::String(name)) = (key.as_str(), child)
                        && !reference
                    {
                        *names.entry(name.clone()).or_insert(0) += 1;
                    }
                    walk(child, names);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, names)),
            _ => {}
        }
    }
    let mut names = std::collections::BTreeMap::new();
    effects.iter().for_each(|effect| walk(effect, &mut names));
    names
}

fn value_kind_name(value: &Value) -> Option<&str> {
    value.get("kind").and_then(Value::as_str)
}

/// The binding of the observed collection every card of `cards` belongs to,
/// through the filters and complements of it.
fn observed_collection(cards: &Value) -> Option<&str> {
    match cards["kind"].as_str()? {
        "boundObjects" => cards["binding"].as_str(),
        "setDifference" => observed_collection(&cards["left"]),
        "filterObjects" => observed_collection(&cards["objects"]),
        _ => None,
    }
}

fn bound(name: &str) -> Value {
    json!({"kind":"boundObjects", "binding":name})
}
fn count(objects: Value) -> Value {
    json!({"kind":"countObjects", "objects":objects})
}
fn difference(left: Value, right: Value) -> Value {
    json!({"kind":"setDifference", "left":left, "right":right})
}

impl CardCollectionMemory {
    /// Marks the observations of the program step being lowered as made
    /// by an instruction a player chooses to perform any number of times
    /// (`As many times as you choose, you may exile the top card of your
    /// library`, CR 608.2d): `them` / `those cards` restate every
    /// performance's cards, so the one card a single performance observed
    /// is a plural antecedent there.
    pub(in crate::oracle::canonical) fn set_repeated_observations(&mut self, repeated: bool) {
        self.repeated_observations = repeated;
    }

    /// Claims the one moved-onto-battlefield binding of this program (the
    /// same single allocation a battlefield-entry card move takes). `false`
    /// when another producer already holds it.
    pub(in crate::oracle::canonical) fn allocate_moved_onto_battlefield(&mut self) -> bool {
        if std::mem::take(&mut self.exclusive_branch_moved_onto_battlefield) {
            return true;
        }
        self.allocated_ids
            .insert(MOVED_ONTO_BATTLEFIELD_BINDING.to_string())
    }

    /// Whether a battlefield entry may claim the moved-onto-battlefield
    /// binding now (`allocate_moved_onto_battlefield` would succeed).
    fn moved_onto_battlefield_available(&self) -> bool {
        self.exclusive_branch_moved_onto_battlefield
            || !self.allocated_ids.contains(MOVED_ONTO_BATTLEFIELD_BINDING)
    }

    /// Starts the branch of a two-way conditional that excludes the branch
    /// lowered since `before` (an `Otherwise` branch, or the replacing
    /// branch of `... instead`): the antecedents are the ones before the
    /// conditional, and a battlefield entry the excluded branch bound may be
    /// bound again by this one, since only one of them runs (CR 608.2c).
    pub(in crate::oracle::canonical) fn begin_exclusive_branch(&mut self, before: &Self) {
        let claimed_by_other_branch = !before
            .allocated_ids
            .contains(MOVED_ONTO_BATTLEFIELD_BINDING)
            && self.allocated_ids.contains(MOVED_ONTO_BATTLEFIELD_BINDING);
        self.restore_scope(before);
        self.exclusive_branch_moved_onto_battlefield = claimed_by_other_branch;
    }

    /// Ends a conditional: a later battlefield entry of the sentence never
    /// reuses a branch's binding.
    pub(in crate::oracle::canonical) fn end_exclusive_branches(&mut self) {
        self.exclusive_branch_moved_onto_battlefield = false;
    }

    /// Records the decision IDs a library search lowered from its parse-time
    /// collection binding (`searchedCards`, `searchedCards:N`, and their
    /// `/slotN` choices). The parse-time allocator already made them unique in
    /// the program, so a nested optional scope may carry them.
    pub(in crate::oracle::canonical) fn register_collection_binding_ids(
        &mut self,
        effects: &[Value],
        binding: &str,
    ) {
        fn visit(value: &Value, binding: &str, allocated: &mut std::collections::BTreeSet<String>) {
            match value {
                Value::Array(items) => {
                    for item in items {
                        visit(item, binding, allocated);
                    }
                }
                Value::Object(object) => {
                    if let Some(id) = object.get("id").and_then(Value::as_str)
                        && (id == binding
                            || id
                                .strip_prefix(binding)
                                .is_some_and(|rest| rest.starts_with('/')))
                    {
                        allocated.insert(id.to_string());
                    }
                    for item in object.values() {
                        visit(item, binding, allocated);
                    }
                }
                _ => {}
            }
        }
        for effect in effects {
            visit(effect, binding, &mut self.allocated_ids);
        }
    }

    /// Installs the declared target slots the enclosing program lowered so
    /// far; a card pronoun naming a declared target reads its slot.
    pub(in crate::oracle::canonical) fn bind_object_references(
        &mut self,
        bindings: &[(TargetBinding, String)],
    ) {
        let mut object_bindings = bindings.to_vec();
        for (binding, id) in &self.inherited_object_bindings {
            if !object_bindings.iter().any(|(local, _)| local == binding) {
                object_bindings.push((*binding, id.clone()));
            }
        }
        self.object_bindings = object_bindings;
    }

    /// Installs the typed target slots the enclosing program declared so
    /// far, for the numeric reads of its card actions (`exile a number of
    /// cards ... equal to its power`). The same binding environment the card
    /// pronouns read: one declaration, one slot.
    pub(in crate::oracle::canonical) fn bind_numeric_targets(
        &mut self,
        slots: Vec<NumericTargetSlot>,
    ) {
        self.numeric_targets = slots;
    }

    /// Marks whether the next card action is an action of a created
    /// departure trigger (`departed_event_card`).
    pub(in crate::oracle::canonical) fn set_departed_event_card(&mut self, departed: bool) {
        self.departed_event_card = departed;
    }

    /// A numeric amount of a card action, over the enclosing binding
    /// environment. An amount without a declared-object read lowers
    /// targetless; a read of a declared object's property (`its power`,
    /// `that spell's mana value`) lowers against the typed slot that declared
    /// it, with the slot's own characteristic-domain and zone-change proofs.
    /// Without such a slot the targetless diagnostic stands: a card action
    /// never declares a target for its count.
    fn lower_amount(
        &self,
        cursor: &OracleTokenCursor<'_>,
        amount: &NumericExpression,
        declarations: TargetlessDeclarationSupport,
    ) -> MachineResult<Value> {
        let error = match lower_targetless_numeric_expression(amount, declarations) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if error != TargetlessLoweringError::RequiresTarget
            || !amount.requires_target_binding()
            || self.numeric_targets.is_empty()
        {
            return Err(cursor.fail(error.expectation()));
        }
        if amount.uses_x() && declarations == TargetlessDeclarationSupport::None {
            return Err(cursor.fail(TargetlessLoweringError::RequiresDeclaration.expectation()));
        }
        lower_numeric_expression_for_targets(amount, &self.numeric_targets).map_err(|failure| {
            cursor.fail(match failure {
                TargetNumericLoweringError::MissingBinding => error.expectation(),
                TargetNumericLoweringError::NominalMismatch => {
                    "a required nominal implied by every branch of the original target slot"
                }
                TargetNumericLoweringError::UnprovedCharacteristicDomain => {
                    "an original target slot guaranteed to be Creature for a proved power or toughness read"
                }
                TargetNumericLoweringError::PostZoneChangeLki => {
                    "proved post-operation live-or-LKI properties of the original target incarnation"
                }
                TargetNumericLoweringError::UnsupportedExpression => {
                    "a supported contextual numeric expression"
                }
            })
        })
    }

    /// Enters a nested sequence of the current one (a `you may` sentence):
    /// the declared slots `enclosing` lowered so far stay nameable by its
    /// card pronouns, after the nested sequence's own declarations. Returns
    /// the previous inheritance, which `leave_nested_object_scope` restores
    /// once the nested sequence is lowered.
    pub(in crate::oracle::canonical) fn enter_nested_object_scope(
        &mut self,
        enclosing: &[(TargetBinding, String)],
    ) -> Vec<(TargetBinding, String)> {
        let mut inherited = enclosing.to_vec();
        for (binding, id) in &self.inherited_object_bindings {
            if !inherited.iter().any(|(nearer, _)| nearer == binding) {
                inherited.push((*binding, id.clone()));
            }
        }
        std::mem::replace(&mut self.inherited_object_bindings, inherited)
    }

    /// Leaves the nested sequence `enter_nested_object_scope` entered.
    pub(in crate::oracle::canonical) fn leave_nested_object_scope(
        &mut self,
        previous: Vec<(TargetBinding, String)>,
    ) {
        self.inherited_object_bindings = previous;
    }

    /// A card pronoun with a typed object antecedent names the program's
    /// observed card collection when the program has one: that collection is
    /// the nearer antecedent of a card pronoun. Every other reading keeps
    /// the typed object. Returns the action with each such operand restored
    /// to its collection reference, or `None` when nothing changes.
    fn observed_collection_reading(&self, action: &CardActionNode) -> Option<CardActionNode> {
        self.view.as_ref()?;
        let restore = |operand: &mut CardOperandNode| {
            if let CardOperandNode::ObjectAntecedent { reference, .. } = operand {
                *operand = CardOperandNode::Reference(*reference);
                true
            } else {
                false
            }
        };
        let mut action = action.clone();
        let changed = match &mut action {
            CardActionNode::LookAt(operand)
            | CardActionNode::Reveal(operand)
            | CardActionNode::Move { cards: operand, .. }
            | CardActionNode::Copy { cards: operand, .. }
            | CardActionNode::Permit(CardPermissionNode { cards: operand, .. }) => restore(operand),
            CardActionNode::GrantKeyword(grant) => restore(&mut grant.cards),
            CardActionNode::PerpetualChange(change) => restore(&mut change.cards),
            CardActionNode::Look { .. }
            | CardActionNode::ChooseFromZone(_)
            | CardActionNode::ChooseHidden(_)
            | CardActionNode::ChooseTargetCards(_)
            | CardActionNode::RevealUntil { .. }
            | CardActionNode::Choose(_)
            | CardActionNode::PayOrPlaceEach(_)
            | CardActionNode::SuspendEventSpell { .. }
            | CardActionNode::Shuffle { .. } => false,
        };
        changed.then_some(action)
    }

    /// The cards a typed object antecedent names for a card action (CR
    /// 400.7): the object itself while it is one, the card it became once a
    /// zone change the ability can follow moved it. One object is read
    /// through the shared single-object adapter, which finds nothing once
    /// the object became a new object; a declared target set or the created
    /// tokens are read as their collection.
    fn object_antecedent_cards(
        &self,
        cursor: &OracleTokenCursor<'_>,
        reference: CardCollectionReferenceNode,
        object: PermanentEffectReference,
    ) -> MachineResult<(Value, Option<i64>)> {
        // `enchanted creature card`: the one card the source is attached to
        // in its zone (CR 303.4a), not a battlefield permanent.
        if let PermanentEffectReference::Attached(_) = object {
            cursor.require(
                reference == CardCollectionReferenceNode::Selected,
                "one attached card",
            )?;
            return Ok((
                json!({"kind":"attachedObject","attachment":self_ref()}),
                Some(1),
            ));
        }
        let value = super::permanent_subject::bound_permanent_reference_value(
            object,
            &self.object_bindings,
        )
        .ok_or_else(|| cursor.fail("the declared object the card pronoun names"))?;
        match reference {
            CardCollectionReferenceNode::Selected => {
                let single =
                    super::permanent_subject::single_object_reference(value).ok_or_else(|| {
                        cursor.fail("one object as the antecedent of a singular card pronoun")
                    })?;
                Ok((
                    super::permanent_subject::referenced_object_collection(single),
                    Some(1),
                ))
            }
            CardCollectionReferenceNode::Antecedent => {
                cursor.require(
                    matches!(value_kind_name(&value), Some("chosenTargets" | "boundObjects")),
                    "a declared target set or created tokens as the antecedent of a plural card pronoun",
                )?;
                Ok((value, None))
            }
            _ => Err(cursor.fail("`it`, `that card`, `them` or `those cards` naming an object")),
        }
    }

    /// Selection bindings share one allocator across nested program scopes.
    /// Claims the instruction IDs (`id` and `bind` of each top-level instruction) a
    /// lowering derived from its program position, so a nested optional
    /// scope may carry them. `false`, claiming nothing, when one is already
    /// allocated in this program: two producers would alias one decision.
    pub(in crate::oracle::canonical) fn claim_instruction_ids(
        &mut self,
        effects: &[Value],
    ) -> bool {
        // The decision `id` and the `bind` an instruction records its result
        // in are both program-unique names a later reference reads.
        let ids = effects
            .iter()
            .flat_map(|effect| {
                ["id", "bind"]
                    .into_iter()
                    .filter_map(|field| effect.get(field).and_then(Value::as_str))
            })
            .collect::<Vec<_>>();
        let unique = ids.iter().collect::<std::collections::BTreeSet<_>>().len() == ids.len();
        if !unique || ids.iter().any(|id| self.allocated_ids.contains(*id)) {
            return false;
        }
        self.step_instruction_ids
            .extend(ids.iter().map(|id| (*id).to_owned()));
        self.allocated_ids
            .extend(ids.into_iter().map(ToOwned::to_owned));
        true
    }

    pub(in crate::oracle::canonical) fn allocate_selection_id(&mut self, prefix: &str) -> String {
        let id = fresh(prefix, &mut self.next_selection);
        self.allocated_ids.insert(id.clone());
        id
    }
    /// The singular card result of the current scope, if one is proven: the
    /// single looked-at card or the result of a one-card choice.
    pub(in crate::oracle::canonical) fn singular_focus_object(&self) -> Option<Value> {
        self.view.as_ref()?;
        self.singular_focus
            .as_ref()
            .filter(|(_, maximum)| maximum.is_some_and(|maximum| maximum <= 1))
            .map(|(value, _)| value.clone())
    }

    /// Restores the antecedent scope of `snapshot` (a conditional's other
    /// branch reads the antecedents before the first branch) while keeping
    /// this allocator's identifiers, so the branches never share an ID.
    pub(in crate::oracle::canonical) fn restore_scope(&mut self, snapshot: &Self) {
        self.view = snapshot.view.clone();
        self.view_maximum = snapshot.view_maximum;
        self.view_verb = snapshot.view_verb;
        self.view_zone = snapshot.view_zone;
        self.view_zone_noun = snapshot.view_zone_noun;
        self.view_from_library_top = snapshot.view_from_library_top;
        self.view_library_of_controller = snapshot.view_library_of_controller;
        self.view_relocated = snapshot.view_relocated;
        self.last_revealed = snapshot.last_revealed.clone();
        self.last_exiled = snapshot.last_exiled.clone();
        self.last_cast = snapshot.last_cast.clone();
        self.last_copies = snapshot.last_copies.clone();
        self.selected = snapshot.selected.clone();
        self.complement_basis = snapshot.complement_basis.clone();
        self.complement_exclusions = snapshot.complement_exclusions.clone();
        self.searched_pool_complement = snapshot.searched_pool_complement;
        self.singular_focus = snapshot.singular_focus.clone();
        self.plural_focus = snapshot.plural_focus.clone();
        self.removed_up_to_size = snapshot.removed_up_to_size;
        self.restated = snapshot.restated.clone();
    }

    /// Whether the scope observes a card collection.
    pub(in crate::oracle::canonical) fn observes_cards(&self) -> bool {
        self.view.is_some()
    }

    /// Whether two memories expose the same antecedent scope.
    pub(in crate::oracle::canonical) fn same_scope(&self, other: &Self) -> bool {
        self.view == other.view
            && self.view_maximum == other.view_maximum
            && self.view_verb == other.view_verb
            && self.view_zone == other.view_zone
            && self.view_zone_noun == other.view_zone_noun
            && self.view_from_library_top == other.view_from_library_top
            && self.last_revealed == other.last_revealed
            && self.last_exiled == other.last_exiled
            && self.last_cast == other.last_cast
            && self.last_copies == other.last_copies
            && self.selected == other.selected
            && self.complement_basis == other.complement_basis
            && self.complement_exclusions == other.complement_exclusions
            && self.singular_focus == other.singular_focus
            && self.plural_focus == other.plural_focus
            && self.removed_up_to_size == other.removed_up_to_size
    }

    /// The observed card collection of this scope, as the value its readers
    /// read.
    pub(in crate::oracle::canonical) fn observed_view(&self) -> Option<&Value> {
        self.view.as_ref()
    }

    /// The scope a replacing branch starts from when it replaces only the
    /// final move of the observation its replaced sentence made (`Search
    /// ..., reveal it, and put it into your hand. If ..., put that card onto
    /// the battlefield instead.`): the same observation, before that move
    /// relocated it.
    pub(in crate::oracle::canonical) fn before_final_move(&self) -> Self {
        let mut scope = self.clone();
        scope.view_relocated = None;
        scope
    }

    /// The antecedent values of this scope with each runtime name renamed.
    fn renamed(&self, renames: &[(String, String)]) -> Self {
        let rename = |value: &Value| {
            let mut value = value.clone();
            rename_runtime_names(&mut value, renames);
            value
        };
        let pair = |entry: &Option<(Value, Option<i64>)>| {
            entry
                .as_ref()
                .map(|(value, maximum)| (rename(value), *maximum))
        };
        let mut scope = self.clone();
        scope.view = self.view.as_ref().map(rename);
        scope.last_revealed = pair(&self.last_revealed);
        scope.last_exiled = pair(&self.last_exiled);
        scope.last_cast = self.last_cast.as_ref().map(rename);
        scope.selected = self.selected.iter().map(rename).collect();
        scope.complement_basis = pair(&self.complement_basis);
        scope.complement_exclusions = self.complement_exclusions.iter().map(rename).collect();
        scope.singular_focus = pair(&self.singular_focus);
        scope.plural_focus = pair(&self.plural_focus);
        for entry in &mut scope.restated {
            rename_runtime_names(&mut entry.view, renames);
        }
        scope
    }

    /// Whether two scopes expose the same antecedents except for their
    /// proven sizes.
    fn same_scope_but_sizes(&self, other: &Self) -> bool {
        let value =
            |entry: &Option<(Value, Option<i64>)>| entry.as_ref().map(|(value, _)| value.clone());
        self.view == other.view
            && self.view_verb == other.view_verb
            && self.view_zone == other.view_zone
            && self.view_zone_noun == other.view_zone_noun
            && self.view_from_library_top == other.view_from_library_top
            && value(&self.last_revealed) == value(&other.last_revealed)
            && value(&self.last_exiled) == value(&other.last_exiled)
            && self.last_cast == other.last_cast
            && self.last_copies.is_none()
            && other.last_copies.is_none()
            && self.selected == other.selected
            && value(&self.complement_basis) == value(&other.complement_basis)
            && self.complement_exclusions == other.complement_exclusions
            && value(&self.singular_focus) == value(&other.singular_focus)
            && value(&self.plural_focus) == value(&other.plural_focus)
            && self.removed_up_to_size == other.removed_up_to_size
    }

    /// Two exclusive branches of one conditional (`Look at the top four
    /// cards. If this spell was bargained, look at the top eight cards
    /// instead.`, `Search ... for up to two basic Forest cards. If ...,
    /// instead search ... for up to three land cards.`) that each made the
    /// same kind of new observation: exactly one of them runs, so a later
    /// reader names whichever collection was observed (CR 608.2c). This
    /// scope ends the branch written second and `first` the branch written
    /// first, both from `before`. Returns the renaming of the second
    /// branch's runtime names onto the first's, which makes the two
    /// observations one binding, and the merged scope; a size proven on
    /// one path only is no longer proven. `None` when either path made no
    /// new observation or the two observations differ in anything but
    /// their runtime names and sizes.
    pub(in crate::oracle::canonical) fn merge_exclusive_observations(
        &self,
        first: &Self,
        before: &Self,
    ) -> Option<(Vec<(String, String)>, Self)> {
        let (Some(second_view), Some(first_view)) = (self.view.as_ref(), first.view.as_ref())
        else {
            return None;
        };
        if before.view.as_ref() == Some(second_view) || before.view.as_ref() == Some(first_view) {
            return None;
        }
        let outer = before.allocated_binding_ids();
        let mut renames = Vec::new();
        if !pair_runtime_names(second_view, first_view, &outer, &mut renames) {
            return None;
        }
        let renamed = self.renamed(&renames);
        if !renamed.same_scope_but_sizes(first) {
            return None;
        }
        let common = |left: &Option<(Value, Option<i64>)>, right: &Option<(Value, Option<i64>)>| {
            left.as_ref().map(|(value, maximum)| {
                let other = right.as_ref().and_then(|(_, maximum)| *maximum);
                (
                    value.clone(),
                    maximum.filter(|maximum| Some(*maximum) == other),
                )
            })
        };
        let mut merged = first.clone();
        merged.view_maximum = first
            .view_maximum
            .filter(|maximum| Some(*maximum) == self.view_maximum);
        merged.last_revealed = common(&first.last_revealed, &renamed.last_revealed);
        merged.last_exiled = common(&first.last_exiled, &renamed.last_exiled);
        merged.complement_basis = common(&first.complement_basis, &renamed.complement_basis);
        merged.searched_pool_complement =
            first.searched_pool_complement && renamed.searched_pool_complement;
        merged.singular_focus = common(&first.singular_focus, &renamed.singular_focus);
        merged.plural_focus = common(&first.plural_focus, &renamed.plural_focus);
        if renamed.restated != first.restated {
            // A restated producer of one path only never escapes the block.
            merged.restated = before.restated.clone();
        }
        merged.keep_common_location_facts(&[&renamed]);
        Some((renames, merged))
    }

    /// Where the observed cards are is a fact, not an antecedent: after a
    /// conditional branch that may have moved them out of the library, only
    /// what every branch keeps is still proved (`same_scope` ignores it, so a
    /// branch-local move keeps the card antecedent).
    pub(in crate::oracle::canonical) fn keep_common_location_facts(&mut self, others: &[&Self]) {
        self.view_library_of_controller &=
            others.iter().all(|other| other.view_library_of_controller);
        if others
            .iter()
            .any(|other| other.view_relocated != self.view_relocated)
        {
            self.view_relocated = None;
        }
    }

    /// After a block whose paths all kept the same observation (`Look at
    /// the top card of your library. If it's a creature card, you may reveal
    /// it and put it into your hand. If you don't put the card into your
    /// hand, put it on the bottom of your library.`): the observed cards,
    /// their selections and their pronoun antecedents are common to every
    /// path, so a later sentence still names them (CR 608.2c). What a path
    /// recorded about its own performance (its latest reveal or resolution
    /// cast) and where it moved the cards are facts of that path only: each
    /// stays proved only when every path agrees on it, and is otherwise
    /// unknown, so `the revealed card` or `that weren't cast` fails
    /// explicitly afterwards instead of reading one path's action. Returns
    /// `false`, changing nothing, when there is no observation or any path
    /// changed it, its selections, its foci, its exile or its card copies.
    pub(in crate::oracle::canonical) fn keep_common_observation(
        &mut self,
        others: &[&Self],
    ) -> bool {
        if self.view.is_none() {
            return false;
        }
        let common = |other: &Self| {
            self.view == other.view
                && self.view_maximum == other.view_maximum
                && self.view_verb == other.view_verb
                && self.view_zone == other.view_zone
                && self.view_zone_noun == other.view_zone_noun
                && self.view_from_library_top == other.view_from_library_top
                && self.last_exiled == other.last_exiled
                && self.last_copies == other.last_copies
                && self.selected == other.selected
                && self.complement_basis == other.complement_basis
                && self.complement_exclusions == other.complement_exclusions
                && self.singular_focus == other.singular_focus
                && self.plural_focus == other.plural_focus
                && self.removed_up_to_size == other.removed_up_to_size
        };
        if !others.iter().all(|other| common(*other)) {
            return false;
        }
        if others
            .iter()
            .any(|other| other.last_revealed != self.last_revealed)
        {
            self.last_revealed = None;
        }
        if others.iter().any(|other| other.last_cast != self.last_cast) {
            self.last_cast = None;
        }
        self.keep_common_location_facts(others);
        true
    }

    /// Refuses a reader of the moved-onto-battlefield binding in `effects`
    /// once a battlefield entry of this program was lowered without that
    /// binding (CR 608.2c): `it` or `that creature` after the later entry
    /// would read the permanents of the earlier one. A program without a
    /// shadowed entry reads it as before.
    pub(in crate::oracle::canonical) fn refuse_shadowed_battlefield_reader(
        &self,
        cursor: &mut OracleTokenCursor<'_>,
        effects: &[Value],
    ) -> MachineResult<()> {
        fn reads(value: &Value) -> bool {
            match value {
                Value::Array(items) => items.iter().any(reads),
                Value::Object(map) => {
                    map.get("binding").and_then(Value::as_str)
                        == Some(MOVED_ONTO_BATTLEFIELD_BINDING)
                        || map.values().any(reads)
                }
                _ => false,
            }
        }
        if !self.shadowed_battlefield_entry || !effects.iter().any(reads) {
            return Ok(());
        }
        cursor.enter("lower.card-action.battlefield-entry.shadowed-reader");
        Err(cursor.fail(
            "a reader of the permanents one battlefield entry put onto the battlefield, not a later entry's",
        ))
    }

    /// Forgets the zone complement of a choice a performer population made
    /// (`each player chooses up to seven cards in their hand, then shuffles
    /// the rest`): each member's complement is its own, and the one choice
    /// binding records none of them (CR 101.4, 608.2c). A complement another
    /// observation recorded since is kept.
    pub(in crate::oracle::canonical) fn forget_population_choice_complement(&mut self) {
        if let Some(chosen) = self.chosen_zone_complement.take()
            && self.complement_exclusions == [chosen]
        {
            self.complement_basis = None;
            self.complement_exclusions.clear();
        }
    }

    pub(in crate::oracle::canonical) fn clear_antecedent(&mut self) {
        self.view = None;
        self.selected.clear();
        self.complement_basis = None;
        self.complement_exclusions.clear();
        self.searched_pool_complement = false;
        self.view_maximum = None;
        self.view_verb = None;
        self.view_zone = None;
        self.view_zone_noun = false;
        self.view_from_library_top = false;
        self.view_library_of_controller = false;
        self.view_relocated = None;
        self.last_revealed = None;
        self.last_exiled = None;
        self.last_cast = None;
        self.singular_focus = None;
        self.plural_focus = None;
        self.removed_up_to_size = 0;
    }

    /// The cards a search of the controller's own zones found, whose
    /// complement `the rest` is every other card of the searched zones
    /// (`pool`), read when the later action moves them (CR 701.23a).
    pub(in crate::oracle::canonical) fn observe_searched_cards_in_pool(
        &mut self,
        found: Value,
        maximum: Option<i64>,
        pool: Value,
    ) {
        self.observe_searched_cards(found.clone(), maximum);
        self.complement_basis = Some((pool, None));
        self.complement_exclusions = vec![found];
        self.searched_pool_complement = true;
    }

    /// Cards chosen on resolution from a named zone or a linked exile (CR
    /// 608.2d) become the observed collection: `that card`, `it` and `them`
    /// name exactly the chosen cards, which are in `zone` when one zone is
    /// proved. Nothing else of the choice (no complement) is observed.
    fn observe_chosen_cards(
        &mut self,
        chosen: Value,
        maximum: Option<i64>,
        zone: Option<CardZoneName>,
    ) {
        self.clear_antecedent();
        self.view = Some(chosen.clone());
        self.view_maximum = maximum;
        self.view_zone = zone;
        self.mention((chosen.clone(), maximum));
        self.plural_focus = Some((chosen, maximum));
    }

    /// A player's revealed hand (CR 701.20a) is the observed collection: its
    /// identities are fixed when revealed (CR 608.2c), and `from it` names
    /// the whole hand. Returns the binding that records those cards.
    pub(in crate::oracle::canonical) fn observe_revealed_hand(&mut self) -> String {
        let id = fresh("revealedHand", &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        self.observe(&id, None);
        self.view_verb = Some(CardCollectionVerb::Revealed);
        self.view_zone = Some(CardZoneName::Hand);
        self.view_zone_noun = true;
        self.record_restated();
        id
    }

    /// The cards a lexical reference (`that card`, `them`) names for an action
    /// performed by another lowering family, such as a player's discard.
    pub(in crate::oracle::canonical) fn referenced_cards(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        reference: CardCollectionReferenceNode,
    ) -> MachineResult<Value> {
        let value = self.reference(cursor, reference)?;
        self.mention(value.clone());
        Ok(value.0)
    }

    /// The cards a mill just put into a graveyard become the observed
    /// collection (`mill four cards, then put a creature card from among them
    /// into your hand`). Returns the binding the mill primitive records.
    pub(in crate::oracle::canonical) fn observe_milled_cards(
        &mut self,
        maximum: Option<i64>,
    ) -> String {
        let id = fresh("milledCards", &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        self.observe(&id, maximum);
        // `the milled cards`, `cards milled this way` restate this producer.
        self.view_verb = Some(CardCollectionVerb::Milled);
        self.view_zone = Some(CardZoneName::Graveyard);
        self.record_restated();
        id
    }

    /// The cards a surveil or scry of the controller's library looked at
    /// (`looked`, the binding its look recorded when it began, CR 608.2c)
    /// become the observed collection: `those cards`, `one of them` and
    /// `from among them` name exactly those cards, wherever the player put
    /// each of them. No single zone holds them all.
    pub(in crate::oracle::canonical) fn observe_library_partition(
        &mut self,
        looked: &str,
        maximum: Option<i64>,
    ) {
        self.allocated_ids.insert(looked.to_owned());
        self.observe(looked, maximum);
        self.view_from_library_top = true;
    }

    /// The objects a branch condition restates (`If one or more creature
    /// cards were put into that graveyard this way`, CR 608.2c) are the
    /// collection a plural anaphor of the branch names (`one of them`); a
    /// singular focus of the scope is kept.
    /// The action-result bindings the restated objects read were recorded
    /// by an earlier action of the program (`actionResult:N`), before the
    /// conditional that restates them: a branch observation reading them
    /// needs no empty initializer on the other path.
    pub(in crate::oracle::canonical) fn admit_restated_result_bindings(&mut self, objects: &Value) {
        fn walk(value: &Value, found: &mut std::collections::BTreeSet<String>) {
            match value {
                Value::Object(map) => {
                    if map.get("kind").and_then(Value::as_str) == Some("boundObjects")
                        && let Some(binding) = map.get("binding").and_then(Value::as_str)
                    {
                        found.insert(binding.to_owned());
                    }
                    map.values().for_each(|child| walk(child, found));
                }
                Value::Array(items) => items.iter().for_each(|child| walk(child, found)),
                _ => {}
            }
        }
        walk(objects, &mut self.earlier_step_results);
    }

    pub(in crate::oracle::canonical) fn observe_restated_result(&mut self, objects: Value) {
        self.view = Some(objects.clone());
        self.view_maximum = None;
        self.plural_focus = Some((objects, None));
    }

    /// The cards a controller draw just put into hand become the observed
    /// collection (`draw three cards and reveal them`). Returns the binding
    /// the draw primitive must record.
    pub(in crate::oracle::canonical) fn observe_drawn_cards(
        &mut self,
        maximum: Option<i64>,
    ) -> String {
        let id = fresh("drawnCards", &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        self.observe(&id, maximum);
        self.view_zone = Some(CardZoneName::Hand);
        id
    }

    /// The cards a library search found (`library_search_move.rs`): its
    /// choice result, fixed when chosen (CR 608.2c), is the observed
    /// collection the search's later ordinary actions read.
    pub(in crate::oracle::canonical) fn observe_searched_cards(
        &mut self,
        found: Value,
        maximum: Option<i64>,
    ) {
        self.clear_antecedent();
        self.view = Some(found.clone());
        self.view_maximum = maximum;
        self.complement_basis = Some((found.clone(), maximum));
        // The grammatical number of the selection decides whether `it` or
        // `them` names the found cards: one found card is never `them`.
        self.mention((found, maximum));
    }

    /// The cards a search found and moved itself to a hidden or public
    /// card zone (`search ..., exile that card, then shuffle`, `search ...
    /// and exile it. Then that player shuffles.`): its choice fixed their
    /// identities (CR 608.2c), and they are the observed collection of the
    /// following sentences, now in `zone` as the objects they became (CR
    /// 400.7). The same facts a bound search followed by its own move
    /// proves: the location and, for an exile, `the exiled card(s)`.
    pub(in crate::oracle::canonical) fn observe_relocated_searched_cards(
        &mut self,
        found: Value,
        maximum: Option<i64>,
        zone: CardZoneName,
    ) {
        self.observe_searched_cards(found.clone(), maximum);
        self.view_relocated = Some(zone);
        if zone == CardZoneName::Exile {
            self.last_exiled = Some((found, maximum));
        }
    }

    /// The permanent a scalar exile instruction just moved is the observed
    /// collection of its program: a later `that card` or `it` reads the
    /// object it became in exile (CR 400.7, 610.3). Returns the binding the
    /// exile primitive must record.
    /// Observes the exile of the ability's own source as the singular
    /// exiled object and remembers its binding for a later return of the
    /// source from exile (`exiled_source_binding`).
    pub(in crate::oracle::canonical) fn observe_exiled_source(&mut self) -> String {
        let id = self.observe_exiled_object();
        self.exiled_source = Some(id.clone());
        id
    }

    /// The binding of the source's exile earlier in this program, if any.
    pub(in crate::oracle::canonical) fn exiled_source_binding(&self) -> Option<&str> {
        self.exiled_source.as_deref()
    }

    pub(in crate::oracle::canonical) fn observe_exiled_object(&mut self) -> String {
        self.observe_exiled_objects(Some(1))
    }

    /// The cards an exile of declared targets produced (`exile any number
    /// of target ..., then return those cards`): the same observed exile
    /// view as one object, with the declaration's maximum when it is a
    /// literal and no fixed size otherwise.
    pub(in crate::oracle::canonical) fn observe_exiled_objects(
        &mut self,
        maximum: Option<i64>,
    ) -> String {
        let id = fresh("exiledObject", &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        self.observe(&id, maximum);
        self.view_verb = Some(CardCollectionVerb::Exiled);
        self.view_zone = Some(CardZoneName::Exile);
        self.record_restated();
        id
    }

    fn mention(&mut self, value: (Value, Option<i64>)) {
        if value.1.is_some_and(|maximum| maximum <= 1) {
            self.singular_focus = Some(value);
        } else {
            self.plural_focus = Some(value);
            self.singular_focus = None;
        }
    }

    /// The collection a selection chooses from. `VERBed this way` (CR
    /// 608.2c) is proved here for every selection parent: the scope's
    /// observed collection was produced by the restated verb.
    fn selection_source(
        &self,
        cursor: &OracleTokenCursor<'_>,
        selection: &CardSelectionOperandNode,
    ) -> MachineResult<(Value, Option<i64>)> {
        if let Some(via) = selection.via {
            cursor.require(
                self.view.is_some() && self.view_verb == Some(via),
                "a collection produced by the verb restated with `this way`",
            )?;
            // `all [QUERY] cards revealed|exiled this way` restates the whole
            // collection the producing action observed (CR 608.2c), never
            // the narrower focus a later selection or a reveal-until match
            // left (`reveal cards until you reveal two creature cards. Put
            // all creature cards revealed this way ... and the rest ...`).
            if matches!(selection.quantity, CardSelectionQuantityNode::All { .. })
                && selection.from == CardCollectionReferenceNode::Antecedent
            {
                let view = self.view.clone().ok_or_else(|| {
                    cursor.fail("an observed card collection in the current lexical scope")
                })?;
                return Ok((view, self.view_maximum));
            }
        }
        self.reference(cursor, selection.from)
    }

    fn reference(
        &self,
        cursor: &OracleTokenCursor<'_>,
        reference: CardCollectionReferenceNode,
    ) -> MachineResult<(Value, Option<i64>)> {
        // `the exiled card(s)` restates this program's exile; without one it
        // names the cards a linked ability exiled (CR 607.2a), proved by the
        // card-composition pass. `cards exiled with this` is always linked.
        // `exiled with this` reads every exile of the object (`face`); `the
        // exiled card(s)` names the one exile it is paired with (`pair`).
        match reference {
            // `the exiled card(s)` after an exile action of this program
            // names exactly the cards that action moved.
            CardCollectionReferenceNode::Exiled if self.last_exiled.is_some() => {
                return Ok(self.last_exiled.clone().expect("checked exile result"));
            }
            CardCollectionReferenceNode::Revealed => {
                return self
                    .last_revealed
                    .clone()
                    .ok_or_else(|| cursor.fail("a preceding reveal action of this program"));
            }
            CardCollectionReferenceNode::Linked => {
                return Ok((
                    json!({"kind":"cardsExiledWithSource", "link": "face"}),
                    None,
                ));
            }
            // `each other card exiled with SOURCE`: other than the cards this
            // program's own exile moved (CR 607.2a, 608.2c).
            CardCollectionReferenceNode::LinkedOther => {
                let own = self
                    .last_exiled
                    .as_ref()
                    .or_else(|| {
                        self.view
                            .as_ref()
                            .filter(|_| self.view_verb == Some(CardCollectionVerb::Exiled))
                            .and_then(|view| {
                                self.singular_focus
                                    .as_ref()
                                    .or(self.plural_focus.as_ref())
                                    // `If a creature is put into exile this
                                    // way, return each other card ...`: the
                                    // condition restated the exiled cards
                                    // through a filter of them.
                                    .filter(|(focus, _)| {
                                        focus == view
                                            || (value_kind_name(view) == Some("filterObjects")
                                                && view["objects"] == *focus)
                                    })
                            })
                    })
                    .map(|(cards, _)| cards.clone())
                    .ok_or_else(|| {
                        cursor.fail("cards this program exiled before `each other card`")
                    })?;
                return Ok((
                    difference(json!({"kind":"cardsExiledWithSource", "link": "face"}), own),
                    None,
                ));
            }
            CardCollectionReferenceNode::LinkedOwned => {
                return Ok((
                    json!({"kind":"cardsExiledWithSource", "link": "face", "owner": controller()}),
                    None,
                ));
            }
            CardCollectionReferenceNode::Exiled
                if self.view.is_none() || self.view_verb != Some(CardCollectionVerb::Exiled) =>
            {
                return Ok((
                    json!({"kind":"cardsExiledWithSource", "link": "pair"}),
                    None,
                ));
            }
            CardCollectionReferenceNode::Exiled => {
                return self
                    .singular_focus
                    .clone()
                    .or_else(|| self.plural_focus.clone())
                    .ok_or_else(|| cursor.fail("the cards this program exiled"));
            }
            _ => {}
        }
        // Without an observed collection, `it` / `that card` is the card the
        // triggering zone change put into a public zone (CR 400.7); `them`
        // after `one or more cards are put into a graveyard` is every card of
        // that event (CR 603.2c), whose number is not static.
        if self.view.is_none()
            && matches!(
                reference,
                CardCollectionReferenceNode::Selected | CardCollectionReferenceNode::Antecedent
            )
            && let Some(environment) = cursor
                .binding_environment()
                .filter(|environment| environment.frame.event_card.is_some())
        {
            let maximum = if reference == CardCollectionReferenceNode::Selected
                || environment.frame.event_object.is_some()
            {
                Some(1)
            } else {
                None
            };
            return Ok((json!({"kind":"triggeringCard"}), maximum));
        }
        // An action of a created departure trigger (`When that creature
        // dies this turn, return it to the battlefield`): without a nearer
        // observation, `it` / `that card` is the card the followed object
        // became, the trigger's own event card (CR 400.7, 603.7c, 603.10a).
        // The created trigger records it like a printed zone-change trigger.
        if self.view.is_none()
            && self.departed_event_card
            && reference == CardCollectionReferenceNode::Selected
        {
            return Ok((json!({"kind":"triggeringCard"}), Some(1)));
        }
        self.view.as_ref().ok_or_else(|| {
            cursor.fail("an observed card collection in the current lexical scope")
        })?;
        match reference {
            CardCollectionReferenceNode::Antecedent => {
                let focus = self.plural_focus.clone().ok_or_else(|| {
                    cursor.fail("a plural card-collection antecedent in the current scope")
                })?;
                // `them` / `those cards` agree in number with what they
                // restate: the one card a library-top observation read
                // (`the top card`) is never their antecedent, so another
                // collection the text means (`exile it. ... exile the top
                // card ... one of those cards`) is not silently narrowed to
                // it. Per-chooser or per-slot singular collections (`each
                // opponent chooses a card`, two single-card targets) are
                // plural sets and stay readable.
                cursor.require(
                    !(self.view_from_library_top
                        && focus.1 == Some(1)
                        && !self.repeated_observations),
                    "a plural card-collection antecedent; the observed library-top collection is one card",
                )?;
                Ok(focus)
            }
            CardCollectionReferenceNode::Selected => self
                .singular_focus
                .clone()
                .ok_or_else(|| cursor.fail("a singular card antecedent in the current scope")),
            CardCollectionReferenceNode::Exiled
            | CardCollectionReferenceNode::Linked
            | CardCollectionReferenceNode::LinkedOther
            | CardCollectionReferenceNode::LinkedOwned
            | CardCollectionReferenceNode::Revealed => {
                unreachable!("linked, exiled and revealed references are resolved above")
            }
            CardCollectionReferenceNode::Zone => {
                cursor.require(
                    self.view_zone_noun,
                    "an observed zone named by a singular noun (a revealed hand) for `from it`",
                )?;
                Ok((
                    self.view.clone().expect("checked observed collection"),
                    self.view_maximum,
                ))
            }
            CardCollectionReferenceNode::Remainder | CardCollectionReferenceNode::Other => {
                cursor.require(
                    !self.complement_exclusions.is_empty(),
                    "a preceding selection for the remainder reference",
                )?;
                let (basis, basis_maximum) = self
                    .complement_basis
                    .as_ref()
                    .ok_or_else(|| cursor.fail("the source scope of the preceding selection"))?;
                let maximum = basis_maximum
                    .map(|maximum| maximum.saturating_sub(self.removed_up_to_size).max(0));
                if reference == CardCollectionReferenceNode::Other {
                    cursor.require(
                        maximum.is_some_and(|maximum| maximum <= 1),
                        "a statically bounded singular complement for the other card",
                    )?;
                }
                Ok((
                    self.complement_exclusions
                        .iter()
                        .cloned()
                        .fold(basis.clone(), difference),
                    maximum,
                ))
            }
        }
    }

    /// Optional outputs are real typed empty collections on the declined path,
    /// never an absent decision interpreted as empty. The producing body stays
    /// inside permission. An optional new observation cannot escape this scope.
    pub(in crate::oracle::canonical) fn export_optional_outputs(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        before: &Self,
        body: &mut Vec<Value>,
        outer_names: &std::collections::BTreeSet<String>,
        nested_names: &mut std::collections::BTreeMap<String, usize>,
        later_reads_observation: bool,
    ) -> MachineResult<Vec<Value>> {
        // The decisions and bindings the nested body defines from its own
        // action positions (not allocated by this scope) share the
        // resolution's names with the enclosing sequence: each must be
        // distinct from every name the sequence defined before it. The
        // caller proves the ones defined after it (`nested_names`).
        let local = defined_binding_names(body)
            .into_iter()
            .filter(|(name, _)| !self.allocated_ids.contains(name))
            .collect::<std::collections::BTreeMap<_, _>>();
        cursor.require(
            local.keys().all(|name| !outer_names.contains(name)),
            "shared lexical ID allocation for every nested optional decision",
        )?;
        for (name, count) in local {
            *nested_names.entry(name).or_insert(0) += count;
        }
        // A new observation of the optional body that a later instruction
        // reads (`You may search your library for an artifact card, reveal
        // it, then shuffle. Put that card into your hand ...`): exported like
        // a selection, as typed collections empty on the declined path.
        if self.view != before.view
            && self.view.is_some()
            && later_reads_observation
            && self.last_copies == before.last_copies
            && let Some(initialize) = self.export_optional_observation(before, body)
        {
            // A producer of the optional body ran on one path only.
            self.restore_restated(before);
            return Ok(initialize);
        }
        if self.view != before.view {
            // What the optional body observed runs on one path only: it is
            // no antecedent afterwards (CR 608.2c), and nothing is exported.
            // A body that made no observation of its own and never read the
            // enclosing one (`Each player may put any number of creature
            // cards from their hand onto the battlefield`) leaves that
            // enclosing observation the nearest antecedent.
            fn mentions(value: &Value, needle: &Value) -> bool {
                value == needle
                    || match value {
                        Value::Array(items) => items.iter().any(|item| mentions(item, needle)),
                        Value::Object(map) => map.values().any(|item| mentions(item, needle)),
                        _ => false,
                    }
            }
            // Library cards may have been shuffled or drawn by the body: they
            // are never restored.
            let untouched = self.view.is_none()
                && !before.view_from_library_top
                && before
                    .view
                    .as_ref()
                    .is_some_and(|view| !body.iter().any(|effect| mentions(effect, view)));
            if untouched {
                self.restore_scope(before);
            } else {
                self.clear_antecedent();
            }
            // A producer of the optional body ran on one path only.
            self.restore_restated(before);
            return Ok(Vec::new());
        }
        let Some(view) = self.view.clone() else {
            return Ok(Vec::new());
        };
        let mut initialize = Vec::new();
        let mut exports = Vec::<(Value, Value)>::new();
        for index in before.selected.len()..self.selected.len() {
            let original = self.selected[index].clone();
            let id = fresh("optionalCards", &mut self.next_export);
            self.allocated_ids.insert(id.clone());
            // The export holds the choice's cards or nothing: fixed when
            // the choice is (CR 608.2c).
            if fixed_identity_cards(&original, &self.fixed_bindings) {
                self.fixed_bindings.insert(id.clone());
            }
            initialize.push(
                json!({"kind":"bind", "id":id, "value":difference(view.clone(),view.clone())}),
            );
            body.push(json!({"kind":"bind", "id":id, "value":original}));
            self.selected[index] = bound(&id);
            exports.push((original, self.selected[index].clone()));
        }
        for (current, prior) in [
            (&mut self.singular_focus, &before.singular_focus),
            (&mut self.plural_focus, &before.plural_focus),
        ] {
            if current == prior {
                continue;
            }
            let Some((value, maximum)) = current.as_mut() else {
                continue;
            };
            if let Some((_, replacement)) = exports.iter().find(|(original, _)| original == value) {
                *value = replacement.clone();
            } else {
                let id = fresh("optionalCards", &mut self.next_export);
                self.allocated_ids.insert(id.clone());
                if fixed_identity_cards(value, &self.fixed_bindings) {
                    self.fixed_bindings.insert(id.clone());
                }
                initialize.push(
                    json!({"kind":"bind", "id":id, "value":difference(view.clone(),view.clone())}),
                );
                body.push(json!({"kind":"bind", "id":id, "value":value}));
                *value = bound(&id);
            }
            let _ = maximum;
        }
        fn replace_export_references(value: &mut Value, exports: &[(Value, Value)]) {
            if let Some((_, replacement)) = exports.iter().find(|(original, _)| original == value) {
                *value = replacement.clone();
                return;
            }
            match value {
                Value::Array(items) => {
                    for item in items {
                        replace_export_references(item, exports);
                    }
                }
                Value::Object(object) => {
                    for item in object.values_mut() {
                        replace_export_references(item, exports);
                    }
                }
                _ => {}
            }
        }
        let same_basis = self.complement_basis == before.complement_basis;
        if let Some((basis, _)) = &mut self.complement_basis {
            replace_export_references(basis, &exports);
        }
        for exclusion in &mut self.complement_exclusions {
            replace_export_references(exclusion, &exports);
        }
        for (result, _) in [&mut self.last_revealed, &mut self.last_exiled]
            .into_iter()
            .flatten()
        {
            replace_export_references(result, &exports);
        }
        self.removed_up_to_size = if same_basis {
            before.removed_up_to_size
        } else {
            0
        };
        Ok(initialize)
    }

    /// Every card-collection value this scope's antecedents read.
    fn observation_values(&self) -> Vec<&Value> {
        let pairs = [
            &self.complement_basis,
            &self.singular_focus,
            &self.plural_focus,
            &self.last_revealed,
            &self.last_exiled,
        ];
        self.view
            .iter()
            .chain(self.selected.iter())
            .chain(self.complement_exclusions.iter())
            .chain(pairs.into_iter().flatten().map(|(value, _)| value))
            .chain(self.last_cast.iter())
            .chain(self.shuffled_choice.iter())
            .collect()
    }

    /// The new observation an optional body made, exported for the readers
    /// after it (CR 608.2c): each collection value the scope reads that the
    /// enclosing scope did not is bound to the typed empty card collection
    /// before the optional block and rebound to its value as the body ends,
    /// so a reader names exactly the observed cards when the option was
    /// taken and no card when it was declined. A value whose cards were
    /// fixed when bound (a choice, a search) keeps that fact. Returns the
    /// initializers; the rebindings are appended to `body`. `None`, changing
    /// nothing, when a value names no fixed cards (a library position or a
    /// zone query would read other cards once rebound afterwards).
    fn export_optional_observation(
        &mut self,
        before: &Self,
        body: &mut Vec<Value>,
    ) -> Option<Vec<Value>> {
        let outer = before.observation_values();
        let mut originals = Vec::<Value>::new();
        for value in self.observation_values() {
            if !outer.contains(&value) && !originals.contains(value) {
                originals.push(value.clone());
            }
        }
        if originals.is_empty()
            || !originals
                .iter()
                .all(|value| fixed_identity_cards(value, &self.fixed_bindings))
        {
            return None;
        }
        // The typed empty card collection: a zone's cards minus themselves.
        let zone = json!({"kind":"cardsInZone", "zone":{"kind":"exile", "player":controller()}});
        let mut initialize = Vec::new();
        let mut exports = Vec::new();
        for original in originals {
            let id = fresh("optionalCards", &mut self.next_export);
            self.allocated_ids.insert(id.clone());
            self.fixed_bindings.insert(id.clone());
            initialize.push(
                json!({"kind":"bind", "id":id, "value":difference(zone.clone(), zone.clone())}),
            );
            body.push(json!({"kind":"bind", "id":id, "value":original.clone()}));
            exports.push((original, bound(&id)));
        }
        let replace = |value: &mut Value| replace_exported_values(value, &exports);
        self.view.iter_mut().for_each(replace);
        self.selected.iter_mut().for_each(replace);
        self.complement_exclusions.iter_mut().for_each(replace);
        for (value, _) in [
            &mut self.complement_basis,
            &mut self.singular_focus,
            &mut self.plural_focus,
            &mut self.last_revealed,
            &mut self.last_exiled,
        ]
        .into_iter()
        .flatten()
        {
            replace(value);
        }
        self.last_cast.iter_mut().for_each(replace);
        self.shuffled_choice.iter_mut().for_each(replace);
        // Where the cards are is proved on the performed path only.
        self.view_library_of_controller = false;
        self.view_from_library_top = false;
        self.view_relocated = None;
        Some(initialize)
    }

    /// A collection a choice produced (`a card at random from your hand`, a
    /// card chosen from outside the game) is the sole antecedent scope of a
    /// later `it` / `them`, like an observation (CR 608.2c).
    fn observe_value(&mut self, value: Value, maximum: Option<i64>, zone: Option<CardZoneName>) {
        self.clear_antecedent();
        self.view = Some(value.clone());
        self.view_maximum = maximum;
        self.view_zone = zone;
        self.complement_basis = Some((value.clone(), maximum));
        self.mention((value.clone(), maximum));
        self.plural_focus = Some((value, maximum));
    }

    /// A freshly produced collection becomes the sole antecedent scope: its
    /// remainder, singular and plural references all read this one binding.
    fn observe(&mut self, id: &str, maximum: Option<i64>) {
        self.clear_antecedent();
        self.view = Some(bound(id));
        self.view_maximum = maximum;
        self.complement_basis = Some((bound(id), maximum));
        self.mention((bound(id), maximum));
        // A one-card observation can still be referenced as a collection.
        self.plural_focus = Some((bound(id), maximum));
    }

    fn operand(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        operand: &CardOperandNode,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<(Value, Option<i64>)> {
        if let CardOperandNode::CardCopies { .. } = operand {
            // Card copies exist only to be cast (CR 707.10a, 707.12); the
            // cast frame reads them directly, every other verb refuses them.
            return Err(
                cursor.fail("card copies only as the object of the cast that follows the copy")
            );
        }
        if let CardOperandNode::HiddenChoice(choice) = operand {
            return self.hidden_choice(cursor, choice, declarations, effects, target_decisions);
        }
        if let CardOperandNode::PermanentTargets(targets) = operand {
            // Declared permanents moved as cards (`shuffle target nontoken
            // permanent you control into its owner's library`, CR 701.24b):
            // the controller declares each slot (CR 601.2c) through the
            // shared permanent-target declaration, and the move reads the
            // chosen objects. A look at a face-down permanent reads its own
            // branch before this operand.
            let value = super::declare_duplicated_permanents(
                cursor,
                targets,
                &mut || self.allocate_selection_id("targetMovedPermanent"),
                target_decisions,
            )?;
            self.mention(value.clone());
            return Ok(value);
        }
        if let CardOperandNode::CommandZone { predicate } = operand {
            // `your commander` in the command zone (CR 903.3): one of the
            // commanders its owner has there, chosen as the effect resolves
            // when they have two (CR 903.3c, 608.2d).
            let from = json!({
                "kind": "cardsInZone",
                "zone": {"kind": "commandZone", "player": controller()},
                "where": your_commander_filter(cursor, predicate)?,
            });
            let id = self.allocate_selection_id("chosenCommander");
            effects.push(json!({"kind":"chooseCards", "id":id, "player":controller(),
                "from":from, "minimum":integer(1), "maximum":integer(1)}));
            let value = (decision_result(&id), Some(1));
            self.mention(value.clone());
            return Ok(value);
        }
        if let CardOperandNode::ObjectAntecedent { reference, object } = operand {
            // The object this program already exiled is the card it became
            // in exile (CR 400.7): only that binding still finds it.
            if let Some((_, id)) = self
                .exiled_antecedents
                .iter()
                .rev()
                .find(|(exiled, _)| exiled == object)
            {
                let value = (bound(id), Some(1));
                self.mention(value.clone());
                return Ok(value);
            }
            let value = self.object_antecedent_cards(cursor, *reference, *object)?;
            self.mention(value.clone());
            return Ok(value);
        }
        if let CardOperandNode::RestatedAntecedent { predicate } = operand {
            // `those land cards`: the plural antecedent itself, whose
            // producing filter is exactly the restated query. Any other
            // antecedent (an unfiltered look, another query) fails here
            // rather than being filtered or widened silently.
            let (value, maximum) =
                self.reference(cursor, CardCollectionReferenceNode::Antecedent)?;
            cursor.require(
                value_kind_name(&value) == Some("filterObjects")
                    && value.get("where") == Some(&lower_card_object_predicate(predicate)),
                "a restated card query naming exactly the filter of the plural antecedent",
            )?;
            self.mention((value.clone(), maximum));
            return Ok((value, maximum));
        }
        if let CardOperandNode::Targets(target) = operand {
            validate_object_predicate_numeric_expressions(&target.predicate, declarations)
                .map_err(|error| cursor.fail(error.expectation()))?;
            let id = fresh("targetCardOperand", &mut self.next_card_target);
            self.allocated_ids.insert(id.clone());
            let decision = card_target_declaration(cursor, target, &id)?;
            target_decisions.push(decision);
            self.clear_antecedent();
            let maximum = match target.cardinality.maximum {
                NumericAtom::Integer(value) if !target.unbounded => Some(value),
                _ => None,
            };
            return Ok((json!({"kind":"chosenTargets","id":id}), maximum));
        }
        // `up to one target creature card and up to one target land card
        // from your graveyard`: every slot is its own declaration with its
        // own count (CR 601.2c); the action affects the declared cards of
        // every slot together, a member that became illegal sparing the
        // others (CR 608.2b).
        if let CardOperandNode::TargetList(slots) = operand {
            cursor.require(slots.len() > 1, "several coordinated card target slots")?;
            let mut sets = Vec::with_capacity(slots.len());
            let mut total = Some(0_i64);
            for slot in slots {
                let (set, maximum) = self.operand(
                    cursor,
                    &CardOperandNode::Targets(slot.clone()),
                    declarations,
                    effects,
                    target_decisions,
                )?;
                sets.push(set);
                total = total.zip(maximum).map(|(total, maximum)| total + maximum);
            }
            self.clear_antecedent();
            return Ok((json!({"kind":"union","sets":sets}), total));
        }
        if let CardOperandNode::LibraryTop(top) = operand {
            // `the top card of each player's library`: every library of the
            // population, read on resolution; the number of libraries is
            // not static, so the collection has no fixed size.
            if let CardLibraryOwnerNode::Players(players) = &top.owner {
                let count_ir = self.lower_amount(cursor, &top.count, declarations)?;
                let id = fresh("topCards", &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                self.fixed_bindings.insert(id.clone());
                self.observe(&id, None);
                self.view_from_library_top = true;
                effects.push(json!({"kind":"bind", "id":id,
                    "value":{"kind":"libraryTopCards",
                        "zone":{"kind":"library",
                            "players":lower_player_set_reference(*players)},
                        "count":count_ir}}));
                return Ok((bound(&id), None));
            }
            let player = match &top.owner {
                CardLibraryOwnerNode::Player(LocalPlayerReference::Controller) => controller(),
                // `that player's library`: the player the event records.
                CardLibraryOwnerNode::Player(LocalPlayerReference::Bound(
                    BoundPlayerReference::EventPlayer,
                )) => json!({"kind":"triggeringPlayer"}),
                CardLibraryOwnerNode::Player(_) => {
                    return Err(cursor.fail("a supported explicit library owner"));
                }
                CardLibraryOwnerNode::Players(_) => {
                    unreachable!("a library population is lowered above")
                }
                // `the top N cards of target opponent's library`: the
                // declared player owns the library the cards are read from.
                CardLibraryOwnerNode::TargetPlayer(targets) => {
                    let [slot] = targets.slots.as_slice() else {
                        return Err(cursor.fail("one library-owner target slot"));
                    };
                    let (_, candidates) = lower_target_selector_candidates(&slot.selector)
                        .ok_or_else(|| {
                            cursor.fail("a player target selector for the library owner")
                        })?;
                    cursor.require(
                        matches!(slot.selector, TargetSelector::Player(_))
                            && slot.cardinality == TargetCardinality::EXACTLY_ONE,
                        "a singular targeted player as library owner",
                    )?;
                    let id = fresh("targetZonePlayer", &mut self.next_zone_target);
                    self.allocated_ids.insert(id.clone());
                    target_decisions.push(target_decision(&id, candidates, 1, 1));
                    chosen_target(&id)
                }
            };
            let count_ir = self.lower_amount(cursor, &top.count, declarations)?;
            let maximum = match &top.count {
                NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
                _ => None,
            };
            let id = fresh("topCards", &mut self.next_view);
            self.allocated_ids.insert(id.clone());
            self.fixed_bindings.insert(id.clone());
            let controller_library = player == controller();
            self.observe(&id, maximum);
            self.view_from_library_top = true;
            self.view_library_of_controller = controller_library;
            // The set is fixed when the action starts (CR 608.2c): later verbs
            // read these identities, not whatever is on top afterwards.
            effects.push(json!({"kind":"bind", "id":id,
                "value":{"kind":"libraryTopCards",
                    "zone":{"kind":"library", "player":player}, "count":count_ir}}));
            return Ok((bound(&id), maximum));
        }
        if let CardOperandNode::GraveyardPosition(position) = operand {
            return self.graveyard_position_cards(
                cursor,
                position,
                declarations,
                effects,
                target_decisions,
            );
        }
        if let CardOperandNode::ZoneCollection(query) = operand {
            let objects =
                self.zone_collection_objects(cursor, query, declarations, target_decisions)?;
            if let Some(quantity) = &query.quantity {
                // The acting player chooses on resolution (no target): as many
                // matching cards as stated, or all of them if fewer exist; up
                // to a count, or any number of them.
                let available = count(objects.clone());
                let id = fresh("chosenZoneCards", &mut self.next_selection);
                self.allocated_ids.insert(id.clone());
                let mut choose = json!({"kind":"chooseCards", "id":id, "player":controller(),
                    "from":objects.clone()});
                let fixed = match quantity {
                    CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                        NumericAtom::Integer(fixed),
                    )) => {
                        cursor.require(*fixed > 0, "a positive number of chosen cards")?;
                        choose["count"] =
                            json!({"kind":"minimum", "operands":[integer(*fixed), available]});
                        Some(*fixed)
                    }
                    // `reveal X cards from your hand` (CR 107.3): the same
                    // choice of exactly that many cards, or all of them if
                    // fewer exist; the amount is the shared expression the
                    // program binds, never a guessed literal.
                    CardSelectionQuantityNode::Exactly(amount) => {
                        let value = self.lower_amount(cursor, amount, declarations)?;
                        choose["count"] = json!({"kind":"minimum", "operands":[value, available]});
                        None
                    }
                    CardSelectionQuantityNode::UpTo(amount) => {
                        let value = self.lower_amount(cursor, amount, declarations)?;
                        choose["minimum"] = integer(0);
                        choose["maximum"] =
                            json!({"kind":"minimum", "operands":[value, available]});
                        match amount {
                            NumericExpression::Atom(NumericAtom::Integer(fixed)) => Some(*fixed),
                            _ => None,
                        }
                    }
                    CardSelectionQuantityNode::AnyNumber => {
                        choose["minimum"] = integer(0);
                        choose["maximum"] = available;
                        None
                    }
                    CardSelectionQuantityNode::All { .. } => {
                        return Err(cursor.fail("a chosen quantity of zone cards"));
                    }
                };
                effects.push(choose);
                self.clear_antecedent();
                let result = decision_result(&id);
                self.mention((result.clone(), fixed));
                return Ok((result, fixed));
            }
            // A named zone is not an observation or selection result. Never
            // inherit an unrelated earlier look as its later complement.
            self.clear_antecedent();
            return Ok((objects, None));
        }
        let CardOperandNode::Selection(selection) = operand else {
            let CardOperandNode::Reference(reference) = operand else {
                unreachable!()
            };
            let value = self.reference(cursor, *reference)?;
            if *reference == CardCollectionReferenceNode::Remainder && self.searched_pool_complement
            {
                // The unfound cards of a search leave the focus on the found
                // cards (`exile the rest. Put the chosen cards on top`).
            } else if *reference == CardCollectionReferenceNode::Remainder
                && !value.1.is_some_and(|maximum| maximum <= 1)
            {
                // `exile one of them, then put the rest into their graveyard.
                // You may cast that card`: the plural remainder is a
                // complement, never the antecedent of a singular pronoun, so
                // the chosen card keeps its singular focus (CR 608.2c).
                self.plural_focus = Some(value.clone());
            } else {
                self.mention(value.clone());
            }
            return Ok(value);
        };
        if let Some(via) = selection.via {
            self.reinstate_restated(via);
        }
        let (from, source_maximum) = self.selection_source(cursor, selection)?;
        if self.complement_basis.as_ref().map(|(basis, _)| basis) != Some(&from) {
            self.complement_basis = Some((from.clone(), source_maximum));
            self.complement_exclusions.clear();
            self.removed_up_to_size = 0;
        }
        if let Some(slots) = &selection.slots {
            return self.lower_selection_slots(cursor, selection, slots, from, effects);
        }
        // A bare `card` noun is the domain itself and filters nothing; any
        // other predicate keeps its lowering, never silently dropped.
        let predicate = selection
            .predicate
            .as_ref()
            .filter(|predicate| **predicate != ObjectPredicate::ObjectKind(ObjectKind::Card))
            .map(lower_card_object_predicate);
        if let CardSelectionQuantityNode::All { except_cast } = &selection.quantity {
            // No player choice: the selected set is the filtered view itself,
            // and `the rest` is whatever this set leaves in the view.
            let result = predicate.as_ref().map_or_else(
                || from.clone(),
                |predicate| json!({"kind":"filterObjects", "objects":from, "where":predicate}),
            );
            // `that weren't cast`: the members the preceding resolution cast
            // of this scope did not cast (CR 608.2c).
            let result = if *except_cast {
                let cast = self.last_cast.clone().ok_or_else(|| {
                    cursor.fail("a preceding resolution-time cast of the restated cards")
                })?;
                difference(result, cast)
            } else {
                result
            };
            self.selected.push(result.clone());
            self.complement_exclusions.push(result.clone());
            // A filter or a subtraction leaves no static size.
            let maximum = if predicate.is_none() && !*except_cast {
                source_maximum
            } else {
                None
            };
            self.mention((result.clone(), maximum));
            return Ok((result, maximum));
        }
        let filtered = predicate.as_ref().map_or_else(
            || from.clone(),
            |predicate| json!({"kind":"filterObjects", "objects":from, "where":predicate}),
        );
        let available = count(filtered);
        let (minimum, maximum, exact, fixed) = match &selection.quantity {
            CardSelectionQuantityNode::Exactly(amount)
            | CardSelectionQuantityNode::UpTo(amount) => {
                let value = self.lower_amount(cursor, amount, declarations)?;
                let fixed = match amount {
                    NumericExpression::Atom(NumericAtom::Integer(value)) => {
                        cursor.require(*value >= 0, "a nonnegative selection quantity")?;
                        Some(*value)
                    }
                    _ => None,
                };
                let bounded = json!({"kind":"minimum", "operands":[value,available]});
                let exact = matches!(selection.quantity, CardSelectionQuantityNode::Exactly(_));
                (
                    if exact { bounded.clone() } else { integer(0) },
                    bounded,
                    exact,
                    fixed,
                )
            }
            CardSelectionQuantityNode::AnyNumber => (integer(0), available, false, None),
            CardSelectionQuantityNode::All { .. } => {
                unreachable!("an unconditional selection returns before any player choice")
            }
        };
        let id = fresh("cardsForHand", &mut self.next_selection);
        self.allocated_ids.insert(id.clone());
        let mut choose = json!({"kind":"chooseCards", "id":id, "player":controller(), "from":from});
        if exact {
            choose["count"] = maximum;
        } else {
            choose["minimum"] = minimum;
            choose["maximum"] = maximum;
        }
        if let Some(predicate) = predicate {
            choose["where"] = predicate;
        }
        // `a random creature card from among them` (CR 608.2d): the same
        // candidates and count, picked with the engine's replayable random
        // source instead of by the acting player.
        if selection.random {
            cursor.require(
                exact,
                "an exact number of cards picked at random from the collection",
            )?;
            choose["selection"] = json!({"kind":"random"});
        }
        effects.push(choose);
        let result = decision_result(&id);
        self.selected.push(result.clone());
        self.complement_exclusions.push(result.clone());
        self.mention((result.clone(), fixed));
        if exact
            && selection.predicate.is_none()
            && self.complement_basis.as_ref().map(|(basis, _)| basis) == Some(&from)
        {
            // Only the first unfiltered choice proves a lower bound. Later
            // independent choices may overlap; do not sum them as disjoint.
            self.removed_up_to_size = self.removed_up_to_size.max(fixed.unwrap_or(0));
        }
        Ok((result, fixed))
    }

    /// `a creature card and/or a land card from among them` (CR 608.2d):
    /// one choice of at most one card per phrase, in written order, each
    /// among the collection's cards of its phrase that no earlier phrase
    /// chose, so one card never fills two phrases. `and` chooses one card
    /// of every phrase that has one; `and/or` chooses at least one card in
    /// all when any phrase has one: a phrase must be chosen when no earlier
    /// phrase was and no later phrase has a candidate left. The selected
    /// cards are the union of the choices.
    fn lower_selection_slots(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        selection: &CardSelectionOperandNode,
        slots: &CardSelectionSlots,
        from: Value,
        effects: &mut Vec<Value>,
    ) -> MachineResult<(Value, Option<i64>)> {
        let mut cursor = cursor.clone();
        cursor.enter("lower.card-action.selection.slots");
        cursor.require(
            !selection.random
                && matches!(
                    selection.quantity,
                    CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                        NumericAtom::Integer(1)
                    ))
                ),
            "one card chosen by the player for each separately headed phrase",
        )?;
        let filters = slots
            .predicates
            .iter()
            .map(lower_card_object_predicate)
            .collect::<Vec<_>>();
        let mut chosen: Vec<Value> = Vec::with_capacity(filters.len());
        for (index, filter) in filters.iter().enumerate() {
            let earlier = json!({"kind":"union", "sets":chosen.clone()});
            let candidates = if chosen.is_empty() {
                from.clone()
            } else {
                difference(from.clone(), earlier.clone())
            };
            let available = count(json!({"kind":"filterObjects",
                "objects":candidates.clone(), "where":filter.clone()}));
            let one = json!({"kind":"minimum", "operands":[integer(1), available.clone()]});
            let minimum = match slots.join {
                CardSelectionSlotJoin::Each => one.clone(),
                CardSelectionSlotJoin::AnyOrAll => {
                    let mut owed = integer(1);
                    if !chosen.is_empty() {
                        owed = json!({"kind":"subtract", "left":owed, "right":count(earlier)});
                    }
                    let later = &filters[index + 1..];
                    if !later.is_empty() {
                        let later_filter = match later {
                            [only] => only.clone(),
                            several => json!({"kind":"or", "operands":several}),
                        };
                        let later_available = count(json!({"kind":"filterObjects",
                            "objects":candidates.clone(),
                            "where":later_filter}));
                        owed = json!({"kind":"subtract", "left":owed, "right":later_available});
                    }
                    json!({"kind":"maximum", "operands":[integer(0),
                        {"kind":"minimum", "operands":[owed, available]}]})
                }
            };
            let id = fresh("cardsForHand", &mut self.next_selection);
            self.allocated_ids.insert(id.clone());
            effects.push(json!({"kind":"chooseCards", "id":id, "player":controller(),
                "from":candidates, "where":filter, "minimum":minimum, "maximum":one}));
            chosen.push(decision_result(&id));
        }
        let result = json!({"kind":"union", "sets":chosen});
        self.selected.push(result.clone());
        self.complement_exclusions.push(result.clone());
        let maximum = i64::try_from(filters.len()).ok();
        self.mention((result.clone(), maximum));
        Ok((result, maximum))
    }

    /// `the top|bottom [N] [QUERY] card(s) of OWNER graveyard`: the
    /// positioned cards, bound when the action begins (CR 608.2c) so every
    /// later verb reads exactly them, in the graveyard.
    fn graveyard_position_cards(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        position: &CardGraveyardPositionNode,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<(Value, Option<i64>)> {
        let mut cursor = cursor.clone();
        cursor.enter("lower.card-action.graveyard-position");
        let player = self.zone_owner_player(&cursor, &position.owner, target_decisions)?;
        let count_ir = self.lower_amount(&cursor, &position.count, declarations)?;
        let maximum = match &position.count {
            NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
            _ => None,
        };
        let mut value = json!({"kind":"graveyardEndCards",
            "zone":{"kind":"graveyard", "player":player},
            "end":position.end.ir_name(), "count":count_ir});
        if let Some(predicate) = &position.predicate {
            validate_object_predicate_numeric_expressions(predicate, declarations)
                .map_err(|error| cursor.fail(error.expectation()))?;
            require_lowerable_card_predicate(&cursor, predicate)?;
            value["where"] = lower_card_object_predicate(predicate);
        }
        let id = fresh("graveyardPositionCards", &mut self.next_view);
        self.allocated_ids.insert(id.clone());
        effects.push(json!({"kind":"bind", "id":id, "value":value}));
        self.observe(&id, maximum);
        self.view_zone = Some(CardZoneName::Graveyard);
        Ok((bound(&id), maximum))
    }

    /// The player-owned zone a zone collection names, with its filter. A
    /// declared zone owner becomes this scope's player target decision.
    fn zone_collection_objects(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        query: &CardZoneCollectionNode,
        declarations: TargetlessDeclarationSupport,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<Value> {
        // `all cards from your library` (CR 401.1): every card of the zone,
        // read on resolution; no member is chosen, so its hidden order and
        // contents need no player view. A chosen or coordinated library
        // collection keeps no runtime reader.
        let whole_library = query.zone == CardZoneName::Library
            && query.quantity.is_none()
            && query.additional_zones.is_empty();
        cursor.require(
            whole_library
                || matches!(
                    query.zone,
                    CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile
                ),
            "an executable hand, graveyard or exile collection, or a whole library",
        )?;
        // `all graveyards`, `an opponent's graveyard`: the zone of every
        // player of the population, read on resolution.
        let zone = match &query.owner {
            CardZoneOwnerNode::Players(players) => json!({"kind":query.zone.ir_name(),
                "players":lower_player_set_reference(*players)}),
            owner => json!({"kind":query.zone.ir_name(),
                "player":self.zone_owner_player(cursor, owner, target_decisions)?}),
        };
        // `all but the bottom six cards of their library`: the complement
        // of the library's end position, read on resolution (CR 401.2).
        if let Some(exception) = &query.except_end {
            cursor.require(
                query.zone == CardZoneName::Library
                    && query.predicate.is_none()
                    && query.quantity.is_none()
                    && query.additional_zones.is_empty(),
                "every card of one library but those at one end",
            )?;
            let count = self.lower_amount(cursor, &exception.count, declarations)?;
            return Ok(json!({"kind":"libraryCardsExceptEnd", "zone":zone,
                "end":exception.end.ir_name(), "count":count}));
        }
        // `cards in your hand drawn this turn`: the hand's cards among the
        // turn's draws of that player, in draw order.
        if query.drawn_this_turn {
            let mut cursor = cursor.clone();
            cursor.enter("lower.card-action.zone.drawn-this-turn");
            cursor.require(
                query.zone == CardZoneName::Hand
                    && query.additional_zones.is_empty()
                    && query.predicate.as_ref().is_none_or(|predicate| {
                        *predicate == ObjectPredicate::ObjectKind(ObjectKind::Card)
                    }),
                "every card of one hand drawn this turn, without another filter",
            )?;
            let player = zone["player"].clone();
            return Ok(json!({"kind":"cardsDrawnThisTurn", "player":player, "zone":zone}));
        }
        let mut objects = json!({"kind":"cardsInZone","zone":zone});
        if let Some(predicate) = &query.predicate {
            validate_object_predicate_numeric_expressions(predicate, declarations)
                .map_err(|error| cursor.fail(error.expectation()))?;
            objects["where"] = lower_card_object_predicate(predicate)
        }
        // `from your hand or graveyard`: one union of the same owner's
        // zones, each with the same filter.
        if !query.additional_zones.is_empty() {
            cursor.require(
                query.additional_zones.iter().all(|zone| {
                    matches!(
                        zone,
                        CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Exile
                    )
                }) && !matches!(query.owner, CardZoneOwnerNode::Players(_)),
                "a coordinated hand, graveyard or exile zone of one owner",
            )?;
            let mut sets = vec![objects.clone()];
            for other in &query.additional_zones {
                let mut set = objects.clone();
                set["zone"]["kind"] = json!(other.ir_name());
                sets.push(set);
            }
            objects = json!({"kind":"union", "sets":sets});
        }
        Ok(objects)
    }

    /// A choice among cards of a hidden source: the shared card-selection
    /// primitive over a zone or the controller's cards outside the game
    /// (CR 400.11a), by the controller or at random with the engine's
    /// replayable random source. The chosen cards become the observed
    /// collection a later `it` names.
    fn hidden_choice(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        choice: &HiddenCardChoiceNode,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<(Value, Option<i64>)> {
        let mut cursor = cursor.clone();
        cursor.enter("lower.card-action.hidden-choice");
        // New cards created outside the game (`digital_card_lowering.rs`):
        // the creation binds them, and the move that follows brings them in.
        if let HiddenCardSourceNode::Created(created) = &choice.source {
            let duplicated = match created {
                CreatedCardSourceNode::Duplicate(operand) => Some(match operand.as_ref() {
                    CardOperandNode::PermanentTargets(targets) => {
                        super::declare_duplicated_permanents(
                            &cursor,
                            targets,
                            &mut || self.allocate_selection_id("targetDuplicatedPermanent"),
                            target_decisions,
                        )?
                    }
                    operand => {
                        self.operand(&cursor, operand, declarations, effects, target_decisions)?
                    }
                }),
                CreatedCardSourceNode::Named(_) | CreatedCardSourceNode::Spellbook { .. } => None,
            };
            let id = self.allocate_selection_id("conjuredCards");
            let (creation, fixed) = super::lower_created_cards(
                &cursor,
                choice,
                created,
                duplicated,
                &id,
                declarations,
            )?;
            effects.push(creation);
            let result = decision_result(&id);
            self.observe_value(result.clone(), fixed, None);
            return Ok((result, fixed));
        }
        validate_object_predicate_numeric_expressions(&choice.predicate, declarations)
            .map_err(|error| cursor.fail(error.expectation()))?;
        let (zone, view_zone) = match &choice.source {
            HiddenCardSourceNode::OutsideGame => {
                (json!({"kind":"outsideGame", "player":controller()}), None)
            }
            // Lowered above, before any zone is read.
            HiddenCardSourceNode::Created(_) => {
                return Err(cursor.fail("created cards lowered by their own creation"));
            }
            // `an exiled card an opponent owns` (CR 406.1): the same public
            // zone of every player of the population, read as one bound
            // collection the choice is made from.
            HiddenCardSourceNode::Zone {
                zone,
                owner: CardZoneOwnerNode::Players(players),
            } => {
                cursor.require(
                    matches!(zone, CardZoneName::Graveyard | CardZoneName::Exile),
                    "a public zone of several players to choose from",
                )?;
                (
                    json!({"kind":zone.ir_name(), "players":lower_player_set_reference(*players)}),
                    Some(*zone),
                )
            }
            HiddenCardSourceNode::Zone { zone, owner } => {
                let player = self.zone_owner_player(&cursor, owner, target_decisions)?;
                (json!({"kind":zone.ir_name(), "player":player}), Some(*zone))
            }
            HiddenCardSourceNode::LinkedExile => {
                // The source's linked exile (CR 607.2a) is a bound object
                // collection, not one player's zone: the random pick reads
                // it through the bound selection's `from`.
                return self.linked_exile_random_choice(&cursor, choice, declarations, effects);
            }
        };
        let literal = |amount: &NumericExpression| match amount {
            NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
            _ => None,
        };
        let (minimum, maximum, fixed) = match &choice.quantity {
            CardSelectionQuantityNode::Exactly(amount) => {
                let value = self.lower_amount(&cursor, amount, declarations)?;
                (value.clone(), value, literal(amount))
            }
            CardSelectionQuantityNode::UpTo(amount) => {
                let value = self.lower_amount(&cursor, amount, declarations)?;
                (integer(0), value, literal(amount))
            }
            CardSelectionQuantityNode::AnyNumber | CardSelectionQuantityNode::All { .. } => {
                return Err(cursor.fail("a bounded number of cards chosen from a hidden source"));
            }
        };
        if let Some(fixed) = fixed {
            cursor.require(fixed > 0, "a positive number of chosen cards")?;
        }
        let id = fresh("chosenHiddenCards", &mut self.next_selection);
        self.allocated_ids.insert(id.clone());
        let filter = lower_card_object_predicate(&choice.predicate);
        let mut choose = if zone.get("players").is_some() {
            // Several players' zones: the bound collection of the shared
            // runtime reader, which binds each card's instance status.
            let mut from = json!({"kind":"cardsInZone", "zone":zone});
            if !filter.is_null() {
                from["where"] = filter;
            }
            json!({"kind":"chooseCards", "id":id, "player":controller(),
                "from":from, "minimum":minimum, "maximum":maximum})
        } else {
            json!({"kind":"chooseCards", "id":id, "player":controller(),
                "candidates":{"kind":"cards", "zone":zone, "where":filter},
                "minimum":minimum, "maximum":maximum})
        };
        if choice.random {
            choose["selection"] = json!({"kind":"random"});
        }
        effects.push(choose);
        let result = decision_result(&id);
        self.observe_value(result.clone(), fixed, view_zone);
        Ok((result, fixed))
    }

    /// `choose a card at random exiled with SOURCE` (CR 607.2a, 608.2d): the
    /// game picks an exact number of the cards the source's linked abilities
    /// exiled, with the engine's replayable random source. The picked cards
    /// are the observed collection, in exile.
    fn linked_exile_random_choice(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        choice: &HiddenCardChoiceNode,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
    ) -> MachineResult<(Value, Option<i64>)> {
        let mut cursor = cursor.clone();
        cursor.enter("lower.card-action.hidden-choice.linked-exile");
        cursor.require(choice.random, "a random pick among the linked exile")?;
        let CardSelectionQuantityNode::Exactly(amount) = &choice.quantity else {
            return Err(cursor.fail("an exact number of cards picked at random"));
        };
        let count = self.lower_amount(&cursor, amount, declarations)?;
        let fixed = match amount {
            NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
            _ => None,
        };
        if let Some(fixed) = fixed {
            cursor.require(fixed > 0, "a positive number of chosen cards")?;
        }
        let id = fresh("chosenHiddenCards", &mut self.next_selection);
        self.allocated_ids.insert(id.clone());
        let mut choose = json!({"kind":"chooseCards", "id":id, "player":controller(),
            "from":{"kind":"cardsExiledWithSource", "link":"face"},
            "count":count, "selection":{"kind":"random"}});
        if choice.predicate != ObjectPredicate::ObjectKind(ObjectKind::Card) {
            validate_object_predicate_numeric_expressions(&choice.predicate, declarations)
                .map_err(|error| cursor.fail(error.expectation()))?;
            choose["where"] = lower_card_object_predicate(&choice.predicate);
        }
        effects.push(choose);
        let result = decision_result(&id);
        self.observe_value(result.clone(), fixed, Some(CardZoneName::Exile));
        Ok((result, fixed))
    }

    /// `copy CARD [N times]` (CR 707.12): each copy is created in exile, the
    /// zone the copied card is in, and bound for the cast frame that must
    /// follow. The copied cards are what the shared card operand names: one
    /// card or several this program observed in exile (an exile of this
    /// program, a choice among such cards, a selection of the cards a
    /// linked ability exiled). Every copied card is copied `count` times; a
    /// card copy outside exile has no writer (explicit failure).
    fn lower_card_copy(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        cards: &CardOperandNode,
        count: &NumericExpression,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<()> {
        cursor.enter("lower.card-action.copy");
        let NumericExpression::Atom(NumericAtom::Integer(count)) = count else {
            return Err(cursor.fail("a literal number of card copies"));
        };
        cursor.require(
            (1..=MAXIMUM_CARD_COPIES).contains(count),
            "a positive literal number of card copies within the copy bound",
        )?;
        // The zone the copied cards are in is proved before the operand is
        // read: a selection's choice becomes the scope's antecedent.
        let (copied, maximum) = match cards {
            CardOperandNode::Reference(reference) => {
                let (copied, maximum) = self.reference(cursor, *reference)?;
                if *reference == CardCollectionReferenceNode::Exiled
                    && copied == json!({"kind":"cardsExiledWithSource", "link": "pair"})
                {
                    // `copy the exiled card` without an exile of this
                    // program: the one card the paired linked ability
                    // exiled (CR 607.2a, Imprint CR 702.68a), read where it
                    // is in exile. The parser admitted only the singular.
                    (
                        json!({"kind":"cardExiledWithSource", "link": "pair"}),
                        Some(1),
                    )
                } else {
                    let zone = self.observed_cast_zone(cursor, *reference)?;
                    cursor.require(
                        zone == CardZoneName::Exile,
                        "cards this program observed in exile as the copied cards",
                    )?;
                    self.mention((copied.clone(), maximum));
                    (copied, maximum)
                }
            }
            CardOperandNode::Selection(selection) => {
                // `an instant card exiled this way`: the restated producer's
                // collection is the one whose zone is proved.
                if let Some(via) = selection.via {
                    self.reinstate_restated(via);
                }
                let zone = self.observed_cast_zone(cursor, selection.from)?;
                cursor.require(
                    zone == CardZoneName::Exile,
                    "a selection among cards in exile as the copied cards",
                )?;
                self.operand(cursor, cards, declarations, effects, target_decisions)?
            }
            // The typed object a pronoun names is copied only once this
            // program exiled it (CR 400.7): the card it became in exile.
            CardOperandNode::ObjectAntecedent { object, .. } => {
                cursor.require(
                    self.exiled_antecedents
                        .iter()
                        .any(|(exiled, _)| exiled == object),
                    "an object this program exiled as the copied card",
                )?;
                self.operand(cursor, cards, declarations, effects, target_decisions)?
            }
            _ => {
                return Err(cursor.fail(
                    "a card or a selection of cards this program observed in exile to copy",
                ));
            }
        };
        cursor.require(maximum != Some(0), "at least one copied card")?;
        // One bound card is read as that object; any other collection
        // (several cards, a choice result, a filter of a linked exile) is
        // read as the object set it evaluates to when the copy resolves.
        let copied_field = match value_kind_name(&copied) {
            Some("cardExiledWithSource") => ("card", copied.clone()),
            Some("boundObjects") if maximum == Some(1) => (
                "card",
                json!({"kind":"boundObject", "binding":copied["binding"]}),
            ),
            _ => ("cards", copied.clone()),
        };
        let mut copies = Vec::new();
        for _ in 0..*count {
            let id = fresh("cardCopy", &mut self.next_copy);
            self.allocated_ids.insert(id.clone());
            let mut copy = json!({"kind":"createCardCopy", "fromZone":"exile",
                "player":controller(), "to":"exile", "bind":id});
            copy[copied_field.0] = copied_field.1.clone();
            effects.push(copy);
            copies.push(bound(&id));
        }
        let copies = if copies.len() == 1 {
            copies.remove(0)
        } else {
            json!({"kind":"union", "sets":copies})
        };
        let created = maximum.and_then(|maximum| maximum.checked_mul(*count));
        self.last_copies = Some((copies, created));
        Ok(())
    }

    /// The player a zone owner names: the controller, or a declared player
    /// target this scope adds as a decision.
    fn zone_owner_player(
        &mut self,
        cursor: &OracleTokenCursor<'_>,
        owner: &CardZoneOwnerNode,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<Value> {
        match owner {
            CardZoneOwnerNode::Player(LocalPlayerReference::Controller) => Ok(controller()),
            // `its controller's hand` (CR 108.3, 109.4): the player of the
            // declared or bound object the pronoun names, read by last known
            // information once that object left its zone (CR 608.2h).
            CardZoneOwnerNode::Player(LocalPlayerReference::Bound(
                BoundPlayerReference::ObjectRelation { relation, object },
            )) => {
                let object = super::permanent_subject::bound_permanent_reference_value(
                    *object,
                    &self.object_bindings,
                )
                .ok_or_else(|| cursor.fail("the declared object whose player owns the zone"))?;
                Ok(object_player_value(*relation, object))
            }
            // `that player's graveyard` after an earlier declared player of
            // this program (`Target opponent mills three cards. Put a land
            // card from that player's graveyard ...`): the declared player,
            // resolved once the sequence's declarations are known.
            CardZoneOwnerNode::Player(LocalPlayerReference::Bound(
                BoundPlayerReference::Bound(binding),
            )) => Ok(bound_player_anchor(*binding)),
            // The player the triggering event records (`that player's hand`
            // after `deals combat damage to a player`, `defending player's`).
            CardZoneOwnerNode::Player(LocalPlayerReference::Bound(player)) => {
                lower_event_bound_player(player)
                    .ok_or_else(|| cursor.fail("a resolved collection owner reference"))
            }
            CardZoneOwnerNode::Player(_) => {
                Err(cursor.fail("a resolved collection owner reference"))
            }
            CardZoneOwnerNode::Players(_) => {
                Err(cursor.fail("one zone owner, not a population of players"))
            }
            CardZoneOwnerNode::TargetPlayer(targets) => {
                let [slot] = targets.slots.as_slice() else {
                    return Err(cursor.fail("one zone-owner target slot"));
                };
                let (_, candidates) = lower_target_selector_candidates(&slot.selector)
                    .ok_or_else(|| cursor.fail("a player target selector for the zone owner"))?;
                cursor.require(
                    matches!(slot.selector, TargetSelector::Player(_))
                        && slot.cardinality == TargetCardinality::EXACTLY_ONE,
                    "a singular targeted player as zone owner",
                )?;
                let id = fresh("targetZonePlayer", &mut self.next_zone_target);
                self.allocated_ids.insert(id.clone());
                target_decisions.push(target_decision(&id, candidates, 1, 1));
                Ok(chosen_target(&id))
            }
        }
    }

    /// The zone the observed cards a reference names are in, for a cast
    /// from among them. Linked exiles are in exile (CR 607.2a). A card in
    /// another player's hand is cast by its caster (CR 601.2a).
    fn observed_cast_zone(
        &self,
        cursor: &OracleTokenCursor<'_>,
        reference: CardCollectionReferenceNode,
    ) -> MachineResult<CardZoneName> {
        let linked_exile = reference == CardCollectionReferenceNode::Linked
            || reference == CardCollectionReferenceNode::LinkedOwned
            || (reference == CardCollectionReferenceNode::Exiled
                && (self.last_exiled.is_some()
                    || self.view.is_none()
                    || self.view_verb != Some(CardCollectionVerb::Exiled)));
        if linked_exile {
            return Ok(CardZoneName::Exile);
        }
        // The whole observation was moved by this program (`search ...,
        // exile that card, then shuffle. You may cast that card`): the cast
        // takes the cards from the zone they were put into (CR 400.7).
        if let Some(zone) = self.view_relocated {
            return Ok(zone);
        }
        // Library cards this program looked at or revealed in the
        // controller's own library, none of which an earlier action of the
        // scope moved elsewhere: the cast takes them from where they are,
        // whatever their position (CR 608.2g, 601.2a).
        if self.view_zone.is_none() && self.view_from_library_top && self.view_library_of_controller
        {
            return Ok(CardZoneName::Library);
        }
        let zone = self.view_zone.ok_or_else(|| {
            cursor.fail(
                "observed cards whose zone (hand, graveyard, exile or your library) is proved",
            )
        })?;
        Ok(zone)
    }

    /// Whether a cast frame casts while the effect resolves (CR 608.2g): a
    /// frame without a window does, except the optional printed-cost cast of
    /// cards this program exiled, which keeps the earlier permission
    /// contract (CR 611.2a, 400.7: while they remain exiled).
    fn casts_during_resolution(
        &self,
        cursor: &OracleTokenCursor<'_>,
        permit: &CardPermissionNode,
    ) -> bool {
        if permit.duration.is_some()
            || permit.window.is_some()
            || permit.verb == CardPermissionVerb::Look
        {
            return false;
        }
        if !permit.optional
            || permit.cost != CardCastCostNode::Printed
            || permit.graveyard_exile.is_some()
        {
            return true;
        }
        match &permit.cards {
            CardOperandNode::Reference(reference) => {
                !self.reference(cursor, *reference).is_ok_and(|(cards, _)| {
                    (self.view_verb == Some(CardCollectionVerb::Exiled)
                        && Some(&cards) == self.view.as_ref())
                        || value_kind_name(&cards) == Some("cardsExiledWithSource")
                })
            }
            _ => true,
        }
    }

    /// CR 608.2g: the cards are cast while this effect resolves, from the
    /// zone they are proved to be in, at their printed cost or without their
    /// mana cost, optionally (`you may cast`) or if able (an imperative
    /// `cast`). The cast cards are bound for a later `that weren't cast`;
    /// the spells carry the stated graveyard exile replacement (CR 614.1a).
    /// Card copies that are not cast cease to exist (CR 707.10a).
    fn lower_resolution_cast(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        permit: &CardPermissionNode,
        declarations: TargetlessDeclarationSupport,
        effects: &mut Vec<Value>,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<Vec<Value>> {
        cursor.enter("lower.card-action.resolution-cast");
        cursor.require(
            permit.grantee == CardPermissionGranteeNode::Controller
                && permit.verb != CardPermissionVerb::Look
                && !permit.look,
            "a cast while the effect resolves by the ability's controller",
        )?;
        cursor.require(
            permit.spending.is_none(),
            "a spending policy only on a later casting permission",
        )?;
        // `you may play the exiled card` (CR 305.2, 305.3): a land among the
        // cards is played while the effect resolves, as a land play of the
        // player's own turn; the other cards are cast.
        let play_lands = permit.verb == CardPermissionVerb::Play;
        cursor.require(
            !play_lands || permit.optional,
            "`you may play`: an imperative play has no writer",
        )?;
        let (without_paying, alternative_cost) = match &permit.cost {
            CardCastCostNode::WithoutManaCost => (true, None),
            CardCastCostNode::Printed => (false, None),
            CardCastCostNode::Alternative(_) => {
                return Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
                    "a resolution-time cast paying a substituted mana cost",
                ));
            }
            // CR 118.9: life or the player's counters equal to the mana value
            // of the spell actually cast, instead of its mana cost.
            CardCastCostNode::AlternativeNonMana(NonManaCastCostNode::LifeEqualToManaValue) => (
                false,
                Some(json!({"kind":"payLife", "amount":{"kind":"manaValueOfCastCard"}})),
            ),
            CardCastCostNode::AlternativeNonMana(
                NonManaCastCostNode::PlayerCountersEqualToManaValue(counter),
            ) => (
                false,
                Some(
                    json!({"kind":"payPlayerCounters", "counter":counter.as_str(),
                    "count":{"kind":"manaValueOfCastCard"}}),
                ),
            ),
            CardCastCostNode::AlternativeNonMana(NonManaCastCostNode::Discard(_)) => {
                return Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::ResolutionCostAction,
                    "a resolution-time cast discarding cards instead of its mana cost",
                ));
            }
        };
        cursor.require(
            alternative_cost.is_none() || !play_lands,
            "an alternative cost only for a cast, not for a land play",
        )?;
        fn cast_maximum(
            cursor: &OracleTokenCursor<'_>,
            quantity: &CardSelectionQuantityNode,
        ) -> MachineResult<Option<i64>> {
            match quantity {
                CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                    NumericAtom::Integer(value),
                ))
                | CardSelectionQuantityNode::UpTo(NumericExpression::Atom(NumericAtom::Integer(
                    value,
                ))) if *value > 0 => Ok(Some(*value)),
                CardSelectionQuantityNode::AnyNumber
                | CardSelectionQuantityNode::All { except_cast: false } => Ok(None),
                _ => Err(cursor
                    .fail("a positive literal, `any number` or every one of the cards to cast")),
            }
        }
        // An imperative cast of a stated number of cards is performed if
        // able; `any number`, `up to N` and `up to N` declared targets keep
        // their own zero lower bound.
        let mut mandatory = !permit.optional;
        let mut uncast_copies = None;
        // The cards to cast and every zone they may be cast from.
        let (cards, maximum, zones) = match &permit.cards {
            CardOperandNode::CardCopies { plural } => {
                cursor.enter("lower.card-action.resolution-cast.copies");
                let (copies, count) = self
                    .last_copies
                    .take()
                    .ok_or_else(|| cursor.fail("a preceding copy action of this program"))?;
                cursor.require(
                    *plural || count == Some(1),
                    "`the copy` for one copy, `the copies` for several",
                )?;
                uncast_copies = Some(copies.clone());
                (Some(copies), count, vec![CardZoneName::Exile.ir_name()])
            }
            CardOperandNode::Reference(reference) => {
                let (cards, maximum) = self.reference(cursor, *reference)?;
                let zone = match (permit.origin, self.observed_cast_zone(cursor, *reference)) {
                    (None, proved) => proved?,
                    // The stated zone must agree with what the program proved.
                    (Some(origin), Ok(proved)) => {
                        cursor.enter("lower.card-action.resolution-cast.origin");
                        cursor.require(
                            origin == proved,
                            "a stated origin that is where the bound card is",
                        )?;
                        proved
                    }
                    // `whenever you discard a card, you may cast it from your
                    // graveyard` (CR 601.2a): the cast reads only the named
                    // zone; the bound card is cast only if it is there.
                    (Some(origin), Err(_)) => origin,
                };
                (Some(cards), maximum, vec![zone.ir_name()])
            }
            CardOperandNode::Selection(selection) => {
                if let Some(via) = selection.via {
                    self.reinstate_restated(via);
                }
                let (from, _) = self.selection_source(cursor, selection)?;
                let maximum = cast_maximum(cursor, &selection.quantity)?;
                mandatory &= matches!(selection.quantity, CardSelectionQuantityNode::Exactly(_));
                let cards = match &selection.predicate {
                    Some(predicate) => {
                        validate_object_predicate_numeric_expressions(predicate, declarations)
                            .map_err(|error| cursor.fail(error.expectation()))?;
                        require_lowerable_card_predicate(cursor, predicate)?;
                        json!({"kind":"filterObjects", "objects":from,
                            "where":lower_card_object_predicate(predicate)})
                    }
                    None => from,
                };
                let zone = self.observed_cast_zone(cursor, selection.from)?;
                (Some(cards), maximum, vec![zone.ir_name()])
            }
            CardOperandNode::ZoneCollection(query) => {
                // A library is cast from only through cards this program
                // observed in it; a zone query never names library cards.
                cursor.require(
                    query.zone != CardZoneName::Library,
                    "a hand, graveyard or exile zone to cast from",
                )?;
                if let Some(predicate) = &query.predicate {
                    require_lowerable_card_predicate(cursor, predicate)?;
                }
                let cards =
                    self.zone_collection_objects(cursor, query, declarations, target_decisions)?;
                let maximum = match &query.quantity {
                    Some(quantity) => {
                        mandatory &= matches!(quantity, CardSelectionQuantityNode::Exactly(_));
                        cast_maximum(cursor, quantity)?
                    }
                    None => None,
                };
                // `from your hand or graveyard`: one cast among the cards
                // of every named zone (CR 601.2a: from the zone it is in).
                let zones = std::iter::once(query.zone)
                    .chain(query.additional_zones.iter().copied())
                    .map(CardZoneName::ir_name)
                    .collect::<Vec<_>>();
                (Some(cards), maximum, zones)
            }
            // `you may cast target instant card from your graveyard without
            // paying`: the declared cards, cast from their declared zone.
            CardOperandNode::Targets(target) => {
                mandatory &=
                    target.cardinality.minimum == target.cardinality.maximum && !target.unbounded;
                let (cards, maximum) = self.operand(
                    cursor,
                    &permit.cards,
                    declarations,
                    effects,
                    target_decisions,
                )?;
                (Some(cards), maximum, vec![target.zone.ir_name()])
            }
            // `cast your commander from the command zone without paying its
            // mana cost` (CR 903.8: the commander tax is still paid). The
            // runtime reads the caster's own command zone; the designation
            // and the caster's ownership are the cards' filter.
            CardOperandNode::CommandZone { predicate } => {
                cursor.enter("lower.card-action.resolution-cast.command-zone");
                your_commander_filter(cursor, predicate)?;
                mandatory = false;
                (None, Some(1), vec!["commandZone"])
            }
            // `you may cast this card from your graveyard` (CR 601.2a): the
            // source card, cast from the zone the text writes. The enclosing
            // ability must function there (CR 113.6k); its parent proves it.
            CardOperandNode::ObjectAntecedent {
                reference: CardCollectionReferenceNode::Selected,
                object: PermanentEffectReference::Source(_),
            } => {
                cursor.enter("lower.card-action.resolution-cast.source");
                let zone = permit
                    .origin
                    .ok_or_else(|| cursor.fail("the zone the source card is cast from"))?;
                (
                    Some(super::permanent_subject::referenced_object_collection(
                        self_ref(),
                    )),
                    Some(1),
                    vec![zone.ir_name()],
                )
            }
            _ => return Err(cursor.fail("an observed card collection to cast from")),
        };
        cursor.require(
            zones.iter().all(|zone| {
                matches!(
                    *zone,
                    "hand" | "graveyard" | "exile" | "commandZone" | "library"
                )
            }),
            "a hand, graveyard, exile, command-zone or observed-library source for the cast",
        )?;
        // An offered cast of one card (`you may cast it ...`, CR 608.2g) is
        // the instruction a later `If you do` measures; its binding id is the
        // typed marker that tells that outcome which cast it observes.
        let offered = !mandatory && maximum == Some(1) && !play_lands;
        let id = fresh(
            if offered {
                OFFERED_CAST_BINDING_PREFIX
            } else {
                "castCards"
            },
            &mut self.next_cast,
        );
        self.allocated_ids.insert(id.clone());
        let mut cast = json!({
            "kind": "castAnyNumber",
            "player": controller(),
            "where": {"kind": "canBeCastAsSpell"},
            "timing": {"kind": "duringResolution"},
            "withoutPayingManaCost": without_paying,
            "alternativeCostsAllowed": !without_paying && alternative_cost.is_none(),
            "additionalCostsApply": true,
            "variableManaValue": integer(0),
            "bind": id,
        });
        match cards {
            Some(cards) => cast["cards"] = cards,
            // The caster's commanders in their own command zone.
            None => cast["cardsWhere"] = json!({"kind":"isCommander"}),
        }
        match zones.as_slice() {
            [zone] => cast["sourceZone"] = json!(zone),
            zones => cast["sourceZones"] = json!(zones),
        }
        if let Some(cost) = alternative_cost {
            cast["alternativeCost"] = cost;
        }
        if play_lands {
            cast["playLands"] = json!(true);
        }
        if let Some(maximum) = maximum {
            cast["maximum"] = integer(maximum);
        }
        if mandatory {
            cast["mandatory"] = json!(true);
        }
        if let Some(replacement) = &permit.graveyard_exile {
            cursor.enter("lower.card-action.resolution-cast.graveyard-exile");
            cast["exileInsteadOfGraveyard"] =
                lower_cast_graveyard_exile(cursor, replacement, declarations)?;
        }
        if let Some(increase) = &permit.cost_increase {
            cast["castCostIncrease"] = lower_cast_cost_increase(cursor, increase)?;
        }
        if let Some(limit) = &permit.spell_limit {
            // `if that spell's mana value is 4 or less` (CR 601.2): only a
            // resulting spell the limit admits is offered; a land play is
            // no spell for it to limit.
            cursor.enter("lower.card-action.resolution-cast.spell-limit");
            cursor.require(!play_lands, "a limit on a cast spell, not a played land")?;
            cast["spellWhere"] = cursor.require_value(
                lower_spell_object_predicate(limit),
                "a resulting-spell limit the stack filters read",
            )?;
        }
        if matches!(
            permit.cards,
            CardOperandNode::ObjectAntecedent {
                object: PermanentEffectReference::Source(_),
                ..
            }
        ) {
            // The source's zone of function is a presupposition the parent
            // ability proves (a trigger functioning there) and strips.
            cast[super::ORIGIN_PRESUPPOSED_FIELD] = json!(true);
        }
        effects.push(cast);
        if matches!(permit.cards, CardOperandNode::Selection(_)) {
            // `Then put the rest ...`: the observed cards this cast did not
            // cast (CR 608.2c), like the remainder of any other selection.
            self.complement_exclusions.push(bound(&id));
        }
        if let Some(copies) = uncast_copies {
            // CR 707.10a: a copy of a card outside the stack and the
            // battlefield ceases to exist.
            effects.push(json!({"kind":"ceaseToExist", "objects":copies, "fromZone":"exile"}));
        }
        self.last_cast = Some(bound(&id));
        Ok(std::mem::take(effects))
    }

    /// The card reference a casting permission names: a bound collection or
    /// decision result directly, any other collection value through a new
    /// binding fixed while the effect resolves (CR 608.2c).
    fn permission_card_reference(
        &mut self,
        cards: Value,
        maximum: Option<i64>,
        effects: &mut Vec<Value>,
    ) -> Value {
        match value_kind_name(&cards) {
            Some("boundObjects") if maximum.is_some_and(|maximum| maximum <= 1) => {
                json!({"kind":"boundObject", "binding":cards["binding"]})
            }
            Some("boundObjects" | "decisionResult") => cards,
            _ => {
                let id = fresh("permittedCards", &mut self.next_permission);
                self.allocated_ids.insert(id.clone());
                effects.push(json!({"kind":"bind", "id":id, "value":cards}));
                bound(&id)
            }
        }
    }

    /// Lowers one card action over this scope. What it observed under a
    /// producing verb is recorded in the restated-producer registry, and
    /// the demand the sequence published for it is consumed.
    pub(in crate::oracle::canonical) fn lower_action(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        action: &CardActionNode,
        declarations: TargetlessDeclarationSupport,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<Vec<Value>> {
        let lowered = self.lower_action_observing(cursor, action, declarations, target_decisions);
        self.observation_demanded = false;
        // The created-trigger frame is published for one action only.
        self.departed_event_card = false;
        let lowered = lowered?;
        self.record_restated();
        Ok(lowered)
    }

    fn lower_action_observing(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        action: &CardActionNode,
        declarations: TargetlessDeclarationSupport,
        target_decisions: &mut Vec<Value>,
    ) -> MachineResult<Vec<Value>> {
        cursor.enter("lower.card-action.bindings");
        let observed_reading = self.observed_collection_reading(action);
        let action = observed_reading.as_ref().unwrap_or(action);
        let mut effects = Vec::new();
        match action {
            CardActionNode::Look {
                count: amount,
                owner,
            } => {
                cursor.require(
                    *owner == LocalPlayerReference::Controller,
                    "a supported explicit library owner",
                )?;
                let amount_ir = self.lower_amount(cursor, amount, declarations)?;
                let id = fresh("lookedCards", &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                self.fixed_bindings.insert(id.clone());
                let maximum = match amount {
                    NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
                    _ => None,
                };
                self.observe(&id, maximum);
                self.view_from_library_top = true;
                self.view_library_of_controller = true;
                effects.push(json!({"kind":"lookAtTopCards", "zone":{"kind":"library", "player":controller()}, "count":amount_ir, "bind":id}));
            }
            CardActionNode::LookAt(operand) => {
                cursor.enter("lower.card-action.look-at");
                match operand {
                    // `look at the top N cards of target player's library`:
                    // a private look by the controller (CR 401.2).
                    CardOperandNode::LibraryTop(top) => {
                        // A declared player's library, or the library of the
                        // player the binding environment names (`that
                        // player's library`), through one owner resolver.
                        let owner = match &top.owner {
                            CardLibraryOwnerNode::TargetPlayer(targets) => {
                                CardZoneOwnerNode::TargetPlayer(targets.clone())
                            }
                            CardLibraryOwnerNode::Player(player) => {
                                CardZoneOwnerNode::Player(player.clone())
                            }
                            // A private look at several libraries has no one
                            // looked-at collection of this frame.
                            CardLibraryOwnerNode::Players(_) => {
                                return Err(cursor.fail(
                                    "one library to look at; a look at each library of a population is not read",
                                ));
                            }
                        };
                        let player = self.zone_owner_player(cursor, &owner, target_decisions)?;
                        let amount_ir = self.lower_amount(cursor, &top.count, declarations)?;
                        let maximum = match &top.count {
                            NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
                            _ => None,
                        };
                        let id = fresh("lookedCards", &mut self.next_view);
                        self.allocated_ids.insert(id.clone());
                        self.observe(&id, maximum);
                        self.view_from_library_top = true;
                        effects.push(json!({"kind":"lookAtTopCards",
                            "zone":{"kind":"library", "player":player},
                            "count":amount_ir, "bind":id}));
                    }
                    // `look at target player's hand`: the controller sees the
                    // whole hand; `from it` names that hand afterwards.
                    CardOperandNode::ZoneCollection(query)
                        if query.zone == CardZoneName::Hand
                            && query.additional_zones.is_empty()
                            && query.predicate.is_none()
                            && query.quantity.is_none() =>
                    {
                        let player =
                            self.zone_owner_player(cursor, &query.owner, target_decisions)?;
                        let id = fresh("lookedHand", &mut self.next_view);
                        self.allocated_ids.insert(id.clone());
                        self.observe(&id, None);
                        self.view_zone = Some(CardZoneName::Hand);
                        self.view_zone_noun = true;
                        effects.push(json!({"kind":"lookAtHand",
                            "player":player.clone(), "viewer":controller()}));
                        effects.push(json!({"kind":"bind", "id":id,
                            "value":{"kind":"cardsInZone",
                                "zone":{"kind":"hand", "player":player}}}));
                    }
                    // `look at target face-down creature` (CR 708.5): the
                    // controller alone learns each declared permanent's
                    // front face; nothing is revealed and no card is
                    // observed for later card references.
                    CardOperandNode::PermanentTargets(targets) => {
                        cursor.enter("lower.card-action.look-at.face-down");
                        let mut objects = Vec::new();
                        for slot in &targets.slots {
                            cursor.require(
                                slot.count.is_none(),
                                "a literal number of face-down permanents to look at",
                            )?;
                            let (_, candidates) =
                                lower_target_slot_candidates(slot).ok_or_else(|| {
                                    cursor.fail("a permanent target selector to look at")
                                })?;
                            let id = fresh("targetLookedPermanent", &mut self.next_zone_target);
                            self.allocated_ids.insert(id.clone());
                            target_decisions.push(target_decision(
                                &id,
                                candidates,
                                i64::from(slot.cardinality.minimum),
                                i64::from(slot.cardinality.maximum),
                            ));
                            objects.push(json!({"kind":"chosenTargets", "id":id}));
                        }
                        let objects = if objects.len() == 1 {
                            objects.remove(0)
                        } else {
                            json!({"kind":"union", "sets":objects})
                        };
                        effects.push(json!({"kind":"lookAtFaceDownPermanents",
                            "objects":objects, "viewer":controller()}));
                    }
                    // `look at all creature cards in target player's hand`:
                    // the controller sees only the matching cards (CR
                    // 402.3); they are the observed collection a later
                    // `one of those cards` names, in that hand.
                    CardOperandNode::ZoneCollection(query)
                        if query.zone == CardZoneName::Hand
                            && query.additional_zones.is_empty()
                            && query.quantity.is_none() =>
                    {
                        cursor.enter("lower.card-action.look-at.filtered-hand");
                        if let Some(predicate) = &query.predicate {
                            require_lowerable_card_predicate(cursor, predicate)?;
                        }
                        let objects = self.zone_collection_objects(
                            cursor,
                            query,
                            declarations,
                            target_decisions,
                        )?;
                        let id = fresh("lookedHand", &mut self.next_view);
                        self.allocated_ids.insert(id.clone());
                        effects.push(json!({"kind":"bind", "id":id, "value":objects}));
                        effects.push(json!({"kind":"lookAtCards",
                            "cards":bound(&id), "viewer":controller()}));
                        self.observe(&id, None);
                        self.view_zone = Some(CardZoneName::Hand);
                    }
                    // `look at those cards`, `look at the exiled cards`,
                    // `look at it`: cards the program already bound; the
                    // controller learns the hidden ones (CR 401.2, 406.3).
                    // The collection stays the one its producer observed.
                    CardOperandNode::Reference(_)
                    | CardOperandNode::ObjectAntecedent { .. }
                    | CardOperandNode::Selection(_)
                    | CardOperandNode::RestatedAntecedent { .. }
                    | CardOperandNode::HiddenChoice(_) => {
                        cursor.enter("lower.card-action.look-at.bound-cards");
                        let (cards, _) = self.operand(
                            cursor,
                            operand,
                            declarations,
                            &mut effects,
                            target_decisions,
                        )?;
                        effects.push(json!({"kind":"lookAtCards",
                            "cards":cards, "viewer":controller()}));
                    }
                    _ => return Err(cursor.fail("a library top or a whole hand to look at")),
                }
            }
            // `reveal your hand and put all land cards from it onto the
            // battlefield`, `target opponent reveals each nonland card in
            // their hand. You choose one of those cards`: the revealed cards
            // of a named zone are fixed when revealed (CR 701.20a, 608.2c)
            // and are the observed collection a later reader names, in that
            // zone. Recorded only when read; an unread reveal keeps its
            // zone query.
            CardActionNode::Reveal(CardOperandNode::ZoneCollection(query))
                if self.observation_demanded
                    && query.quantity.is_none()
                    && query.additional_zones.is_empty()
                    && query.zone != CardZoneName::Library =>
            {
                cursor.enter("lower.card-action.reveal-zone");
                let objects =
                    self.zone_collection_objects(cursor, query, declarations, target_decisions)?;
                let base = if query.zone == CardZoneName::Hand {
                    "revealedHand"
                } else {
                    "revealedCards"
                };
                let id = fresh(base, &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                effects.push(json!({"kind":"bind", "id":id, "value":objects}));
                effects.push(json!({"kind":"revealCards", "cards":bound(&id)}));
                self.observe(&id, None);
                self.view_verb = Some(CardCollectionVerb::Revealed);
                self.view_zone = Some(query.zone);
                // `from it` names one whole revealed zone (`their hand`).
                self.view_zone_noun = query.predicate.is_none()
                    && !matches!(query.owner, CardZoneOwnerNode::Players(_));
                self.last_revealed = Some((bound(&id), None));
            }
            CardActionNode::Reveal(operand) => {
                let (cards, maximum) = self.operand(
                    cursor,
                    operand,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                effects.push(json!({"kind":"revealCards", "cards":cards.clone()}));
                if matches!(operand, CardOperandNode::LibraryTop(_)) {
                    self.view_verb = Some(CardCollectionVerb::Revealed);
                }
                // `reveal three cards from your hand`: the revealing player's
                // choice fixed the revealed cards (CR 608.2c, 701.20a); they
                // are the observed collection a later `one of them`, `those
                // cards` or `that card` names, in the chosen zone.
                if let CardOperandNode::ZoneCollection(query) = operand
                    && query.quantity.is_some()
                {
                    let single_zone = query.additional_zones.is_empty().then_some(query.zone);
                    self.observe_chosen_cards(cards.clone(), maximum, single_zone);
                    self.complement_basis = Some((cards.clone(), maximum));
                    self.view_verb = Some(CardCollectionVerb::Revealed);
                }
                self.last_revealed = Some((cards, maximum));
            }
            // `exile cards from the top of your library until you exile
            // cards with total mana value N or greater`: the same writer,
            // stopped by the total of the cards it exiled (CR 202.3). No
            // single card ends it, so nothing is `that card`.
            CardActionNode::RevealUntil {
                quantity: NumericExpression::Atom(NumericAtom::Integer(minimum)),
                owner: LocalPlayerReference::Controller,
                verb: CardCollectionVerb::Exiled,
                stop: LibraryUntilStop::TotalManaValue,
                ..
            } => {
                cursor.enter("lower.card-action.exile-until-total");
                let id = fresh("exiledUntil", &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                effects.push(json!({"kind":"exileFromTopUntil",
                    "zone":{"kind":"library", "player":controller()},
                    "bind":id, "faceDown":false,
                    "stopWhen":{"kind":"compare",
                        "left":{"kind":"sumManaValues", "objects":bound(&id),
                            "variableManaSymbolsEqual":0},
                        "operator":">=",
                        "right":{"kind":"integer", "value":minimum}},
                    "alsoStopsWhen":{"kind":"sourceZoneEmpty"}}));
                self.observe(&id, None);
                self.view_verb = Some(CardCollectionVerb::Exiled);
                self.view_zone = Some(CardZoneName::Exile);
                self.last_exiled = Some((bound(&id), None));
            }
            CardActionNode::RevealUntil {
                stop: LibraryUntilStop::TotalManaValue,
                ..
            } => {
                return Err(cursor.fail("an exile performed until a literal total mana value"));
            }
            // `exile cards from the top of your library until you exile a
            // PREDICATE card`: the shared exile-until writer. Every exiled
            // card is observed in exile; the matching card is `that card`,
            // the others `the rest`, all of them `the exiled cards`.
            CardActionNode::RevealUntil {
                predicate,
                owner,
                verb: CardCollectionVerb::Exiled,
                ..
            } => {
                cursor.enter("lower.card-action.exile-until");
                cursor.require(
                    *owner == LocalPlayerReference::Controller,
                    "a supported explicit library owner",
                )?;
                require_lowerable_stop_predicate(cursor, predicate, declarations)?;
                let id = fresh("exiledUntil", &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                let hit = fresh("exiledUntilMatch", &mut self.next_view);
                self.allocated_ids.insert(hit.clone());
                effects.push(json!({"kind":"exileFromTopUntil",
                    "zone":{"kind":"library", "player":controller()},
                    "bind":id, "stopCardBind":hit, "faceDown":false,
                    "stopWhere":lower_card_object_predicate(predicate),
                    "alsoStopsWhen":{"kind":"sourceZoneEmpty"}}));
                self.observe(&id, None);
                self.view_verb = Some(CardCollectionVerb::Exiled);
                self.view_zone = Some(CardZoneName::Exile);
                self.exiled_until_match.push(id.clone());
                self.last_exiled = Some((bound(&id), None));
                self.selected.push(bound(&hit));
                self.complement_exclusions.push(bound(&hit));
                self.mention((bound(&hit), Some(1)));
            }
            // A mill has a fixed count (CR 701.13a); the reveal-until reader
            // never produces one, and a stop condition on it has no writer.
            CardActionNode::RevealUntil {
                verb: CardCollectionVerb::Milled,
                ..
            } => {
                return Err(cursor.fail("a reveal or exile performed until a match"));
            }
            CardActionNode::RevealUntil {
                quantity,
                predicate,
                owner,
                verb: CardCollectionVerb::Revealed,
                stop: LibraryUntilStop::Matches,
            } => {
                cursor.enter("lower.card-action.reveal-until");
                cursor.require(
                    *owner == LocalPlayerReference::Controller,
                    "a supported explicit library owner",
                )?;
                require_lowerable_stop_predicate(cursor, predicate, declarations)?;
                let count_ir = self.lower_amount(cursor, quantity, declarations)?;
                let maximum = match quantity {
                    NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
                    _ => None,
                };
                let id = fresh("revealedCards", &mut self.next_view);
                self.allocated_ids.insert(id.clone());
                let matching = json!({"kind":"filterObjects", "objects":bound(&id),
                    "where":lower_card_object_predicate(predicate)});
                effects.push(json!({"kind":"revealFromTopUntilCount",
                    "zone":{"kind":"library", "player":controller()},
                    "count":count_ir, "where":lower_card_object_predicate(predicate), "bind":id}));
                // Every revealed card is observed; the matching cards are what a
                // later `that card` names and what `the rest` excludes. The
                // binding fixed the revealed library cards' identities when
                // the reveal happened (CR 608.2c, 701.20a).
                self.observe(&id, None);
                self.view_from_library_top = true;
                self.view_library_of_controller = true;
                self.view_verb = Some(CardCollectionVerb::Revealed);
                // `the revealed cards` / `all revealed cards` name every
                // card this reveal revealed, matching or not (CR 701.20a).
                self.last_revealed = Some((bound(&id), None));
                self.selected.push(matching.clone());
                self.complement_exclusions.push(matching.clone());
                self.mention((matching, maximum));
            }
            CardActionNode::Choose(selection) => {
                cursor.enter("lower.card-action.choose");
                // The choice itself is the action: the operand child emits
                // `chooseCards` and records its result as the antecedent.
                let (chosen, maximum) = self.operand(
                    cursor,
                    &CardOperandNode::Selection(selection.clone()),
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                // A choice among the source's linked exile observes nothing
                // before it: the chosen cards, in exile, are the collection
                // a later `that card` names (CR 607.2a).
                if selection.from == CardCollectionReferenceNode::Linked && self.view.is_none() {
                    self.observe_chosen_cards(chosen, maximum, Some(CardZoneName::Exile));
                }
            }
            CardActionNode::ChooseFromZone(zone) => {
                cursor.enter("lower.card-action.choose-zone");
                // The zone collection child emits `chooseCards` among the
                // zone's matching cards; the chosen cards become the observed
                // collection (the chosen-card binding), in that zone.
                let (chosen, maximum) = self.operand(
                    cursor,
                    &CardOperandNode::ZoneCollection(zone.clone()),
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                cursor.require(
                    value_kind_name(&chosen) == Some("decisionResult"),
                    "a resolution choice among the zone's cards",
                )?;
                let single_zone = zone.additional_zones.is_empty().then_some(zone.zone);
                // `choose two cards in your hand and discard the rest`: the
                // rest is every other card of the zone the choice read, at
                // the time it is read (CR 608.2c). Only an unfiltered single
                // zone has that complement.
                let unfiltered = !zone.drawn_this_turn
                    && zone.predicate.as_ref().is_none_or(|predicate| {
                        *predicate == ObjectPredicate::ObjectKind(ObjectKind::Card)
                    });
                let complement = if single_zone.is_some() && unfiltered {
                    let whole = CardZoneCollectionNode {
                        quantity: None,
                        ..zone.clone()
                    };
                    Some(self.zone_collection_objects(
                        cursor,
                        &whole,
                        declarations,
                        target_decisions,
                    )?)
                } else {
                    None
                };
                self.observe_chosen_cards(chosen.clone(), maximum, single_zone);
                if let Some(basis) = complement {
                    self.complement_basis = Some((basis, None));
                    self.complement_exclusions = vec![chosen.clone()];
                    self.chosen_zone_complement = Some(chosen);
                }
            }
            CardActionNode::ChooseHidden(choice) => {
                cursor.enter("lower.card-action.choose-hidden");
                // The pick is the action (CR 608.2d): the hidden-source child
                // emits `chooseCards` and observes the picked cards.
                self.hidden_choice(cursor, choice, declarations, &mut effects, target_decisions)?;
            }
            CardActionNode::ChooseTargetCards(targets) => {
                cursor.enter("lower.card-action.choose-target-cards");
                // The declaration is the action (CR 115.1): the card target
                // child registers the decision; the declared cards become
                // the observed collection, in their zone.
                let (chosen, maximum) = self.operand(
                    cursor,
                    &CardOperandNode::Targets(targets.clone()),
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                self.observe_chosen_cards(chosen, maximum, Some(targets.zone));
            }
            CardActionNode::PayOrPlaceEach(node) => {
                // One pass per card (CR 608.2c): the shared resolution
                // payment is offered, and a card whose cost was declined or
                // could not be paid (CR 119.4) is moved.
                cursor.enter("lower.card-action.pay-or-place-each");
                let (cards, _) = self.reference(cursor, node.cards)?;
                let amount = self.lower_amount(cursor, &node.payment.amount, declarations)?;
                let member = self.allocate_selection_id("decidedCard");
                let paid = format!("{member}/paid");
                let (position, _) = node.position.engine_position();
                effects.push(
                    json!({"kind":"forEachObject", "objects":cards, "bind":member,
                    "effects":[
                        {"kind":"tryPayCost", "id":paid, "player":controller(),
                            "cost":{"kind":"payLife", "amount":amount}},
                        {"kind":"conditional",
                            "condition":{"kind":"costWasPaid", "decisionId":paid,
                                "value":false, "required":true},
                            "then":[{"kind":"moveCards", "cards":bound(&member),
                                "to":{"kind":"library", "player":controller(),
                                    "position":position}}],
                            "else":[]},
                    ]}),
                );
            }
            CardActionNode::PerpetualChange(change) => {
                cursor.enter("lower.card-action.perpetual-change.cards");
                let (cards, maximum) = self.operand(
                    cursor,
                    &change.cards,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                let binding = self.allocate_selection_id("perpetuallyChanged");
                effects.extend(lower_perpetual_card_changes(
                    cursor,
                    change,
                    cards,
                    maximum,
                    declarations,
                    &binding,
                )?);
            }
            // CR 702.62b: the spell leaves the stack for exile with its time
            // counters and has suspend there.
            CardActionNode::SuspendEventSpell { time_counters } => {
                effects.push(json!({
                    "kind": "suspendStackItem",
                    "object": {"kind": "triggeringStackObject"},
                    "timeCounters": {"kind": "integer", "value": time_counters},
                }));
            }
            CardActionNode::GrantKeyword(grant) => {
                cursor.enter("lower.card-action.grant-keyword");
                let (cards, maximum) = self.operand(
                    cursor,
                    &grant.cards,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                // One declared card is the target reference the grant reads;
                // any other collection is resolved into its cards, each of
                // which gains the keyword (CR 611.2c).
                let object =
                    if value_kind_name(&cards) == Some("chosenTargets") && maximum == Some(1) {
                        json!({"kind":"chosenTarget", "id":cards["id"].clone()})
                    } else {
                        cards
                    };
                cursor.enter("lower.card-action.grant-keyword.cost");
                // A cost keyword is granted with the cost a later sentence
                // states; without one the grant has no complete ability.
                let cost = match grant.keyword.cost {
                    Some(GrantedKeywordCostNode::ManaCostOfCard) => {
                        // CR 702.34a: within the granted ability, `its mana
                        // cost` is the mana cost of the card that has it.
                        json!({"kind":"manaCostOf", "card":{"kind":"abilitySource"}})
                    }
                    None => {
                        return Err(cursor.fail(
                            "a sentence stating the cost of the granted keyword (`The flashback cost is equal to ...`)",
                        ));
                    }
                };
                cursor.enter("lower.card-action.grant-keyword.duration");
                // The card permission runtime expires at the end of the
                // turn it was granted; no other window is modelled.
                cursor.require(
                    grant.duration == EffectDurationNode::UntilEndOfCurrentTurn,
                    "a granted card keyword lasting until end of turn",
                )?;
                let ability = match grant.keyword.name {
                    KeywordAbilityName::Flashback => json!({"kind":"flashback", "cost":cost}),
                    KeywordAbilityName::Cycling
                    | KeywordAbilityName::Kicker
                    | KeywordAbilityName::Awaken
                    | KeywordAbilityName::Toxic
                    | KeywordAbilityName::Madness
                    | KeywordAbilityName::Suspend => {
                        return Err(cursor.fail("flashback granted to a card"));
                    }
                };
                effects.push(json!({"kind":"grantAbility", "object":object,
                    "duration":{"kind":"untilEndOfCurrentTurn"},
                    "ability":ability}));
            }
            CardActionNode::Shuffle { owner } => {
                cursor.enter("lower.card-action.shuffle");
                cursor.require(
                    *owner == LocalPlayerReference::Controller,
                    "the controller's library",
                )?;
                // Shuffled library cards are new unordered identities for
                // later text (CR 701.20a). An observation this program moved
                // wholly out of the library is not shuffled and stays the
                // antecedent (`search ..., exile it, then shuffle. You may
                // play that card`).
                let moved_out = self
                    .view_relocated
                    .or(self.view_zone)
                    .is_some_and(|zone| zone != CardZoneName::Library);
                // Cards a resolution choice found (`search ... and reveal
                // it. Shuffle and put that card on top.`) are the same
                // objects after their library is shuffled: a shuffle moves
                // no card to another zone (CR 400.7, 701.24a), and the
                // choice fixed their identities (CR 608.2c). Only their
                // position is lost, so no remainder of the library
                // collection stays an antecedent.
                let chosen = self.view.as_ref().is_some_and(is_choice_result);
                if chosen && !moved_out {
                    self.shuffled_choice = self.view.clone();
                    self.complement_basis = None;
                    self.complement_exclusions.clear();
                    self.removed_up_to_size = 0;
                    self.view_library_of_controller = false;
                } else if !moved_out {
                    self.clear_antecedent();
                }
                effects.push(json!({"kind":"shuffleZone",
                    "zone":{"kind":"library", "player":controller()}}));
            }
            CardActionNode::Copy { cards, count } => {
                self.lower_card_copy(
                    cursor,
                    cards,
                    count,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
            }
            CardActionNode::Permit(permit) if self.casts_during_resolution(cursor, permit) => {
                return self.lower_resolution_cast(
                    cursor,
                    permit,
                    declarations,
                    &mut effects,
                    target_decisions,
                );
            }
            CardActionNode::Permit(permit) => {
                cursor.enter("lower.card-action.permit.window");
                cursor.require(
                    permit.origin.is_none(),
                    "a stated origin only for a cast while the effect resolves",
                )?;
                // `Until your next turn, you may cast it if it's an instant
                // or sorcery spell` (CR 601.3e): the later cast is judged on
                // the characteristics it is cast with. Only properties
                // printed on the spell are read then; an amount of this
                // ability has no value any more.
                let spell_limit = match &permit.spell_limit {
                    Some(limit) => {
                        cursor.enter("lower.card-action.permit.spell-limit");
                        cursor.require(
                            permit.verb == CardPermissionVerb::Cast
                                && !matches!(permit.cards, CardOperandNode::HiddenChoice(_))
                                && !matches!(permit.cards, CardOperandNode::ZoneCollection(_))
                                && !limit.contains_numeric_comparison(),
                            "a cast of bound cards limited by the characteristics of its spell",
                        )?;
                        Some(cursor.require_value(
                            lower_spell_object_predicate(limit),
                            "a resulting-spell limit the permission reads",
                        )?)
                    }
                    None => None,
                };
                // A window permission is a player's later choice to cast;
                // a substituted cost has no runtime on it yet.
                if matches!(
                    permit.cost,
                    CardCastCostNode::Alternative(_) | CardCastCostNode::AlternativeNonMana(_)
                ) {
                    return Err(cursor.engine_gap(
                        crate::oracle::canonical::engine_gap::EngineGap::PermissionWindow,
                        "a later casting permission carrying a substituted cost",
                    ));
                }
                // `If that spell would be put into your graveyard, exile it
                // instead.` (CR 614.1a): the replacement each spell cast
                // through this permission carries, as a resolution-time cast
                // carries it.
                let graveyard_exile = match &permit.graveyard_exile {
                    Some(replacement) => {
                        cursor.enter("lower.card-action.permit.graveyard-exile");
                        cursor.require(
                            permit.verb == CardPermissionVerb::Cast,
                            "a cast permission for the graveyard exile of its spells",
                        )?;
                        Some(lower_cast_graveyard_exile(
                            cursor,
                            replacement,
                            declarations,
                        )?)
                    }
                    None => None,
                };
                cursor.require(
                    !matches!(
                        permit.cards,
                        CardOperandNode::ObjectAntecedent {
                            object: PermanentEffectReference::Source(_),
                            ..
                        }
                    ),
                    "the source card's own cast only while the ability resolves",
                )?;
                // CR 400.11a: a card the player owns outside the game is
                // chosen from their sideboard when it is played, not when
                // this effect resolves. The permission is one zone
                // permission over the controller's cards outside the game,
                // used up by the first card played through it.
                if let CardOperandNode::HiddenChoice(choice) = &permit.cards {
                    cursor.enter("lower.card-action.permit.hidden-choice");
                    cursor.require(
                        matches!(choice.source, HiddenCardSourceNode::OutsideGame),
                        "cards outside the game as the hidden source of a permission",
                    )?;
                    cursor.enter("lower.card-action.permit.outside-game");
                    let one_card = matches!(
                        &choice.quantity,
                        CardSelectionQuantityNode::Exactly(NumericExpression::Atom(
                            NumericAtom::Integer(1)
                        ))
                    );
                    cursor.require(
                        one_card
                            && !choice.random
                            && matches!(
                                permit.verb,
                                CardPermissionVerb::Play | CardPermissionVerb::Cast
                            )
                            && permit.grantee == CardPermissionGranteeNode::Controller
                            && permit.duration == Some(EffectDurationNode::UntilEndOfCurrentTurn)
                            && permit.window.is_none()
                            && !permit.look
                            && permit.cost == CardCastCostNode::Printed
                            && permit.spending.is_none()
                            && permit.graveyard_exile.is_none()
                            && permit.cost_increase.is_none(),
                        "one card you own from outside the game, played this turn at its usual cost",
                    )?;
                    validate_object_predicate_numeric_expressions(&choice.predicate, declarations)
                        .map_err(|error| cursor.fail(error.expectation()))?;
                    require_lowerable_card_predicate(cursor, &choice.predicate)?;
                    let action = if permit.verb == CardPermissionVerb::Play {
                        "play"
                    } else {
                        "cast"
                    };
                    effects.push(json!({"kind":"grantZonePlayPermission",
                        "player":controller(), "action":action, "sourceZone":"outsideGame",
                        "where":lower_card_object_predicate(&choice.predicate), "uses":1,
                        "duration":{"kind":"untilEndOfCurrentTurn"}}));
                    return Ok(effects);
                }
                cursor.require(
                    matches!(
                        permit.cards,
                        CardOperandNode::Reference(_)
                            | CardOperandNode::ObjectAntecedent { .. }
                            | CardOperandNode::Selection(_)
                            | CardOperandNode::ZoneCollection(_)
                            | CardOperandNode::Targets(_)
                    ),
                    "a bound card collection, declared card targets or a card query as the permitted cards",
                )?;
                // `you may cast creature spells from your graveyard this turn`:
                // a permission over a zone's matching cards, current and
                // future, not over cards fixed when the effect resolved.
                if let CardOperandNode::ZoneCollection(query) = &permit.cards {
                    cursor.enter("lower.card-action.permit.zone");
                    cursor.require(
                        permit.verb == CardPermissionVerb::Cast
                            && query.quantity.is_none()
                            && query.owner
                                == CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
                            && matches!(query.zone, CardZoneName::Graveyard | CardZoneName::Exile)
                            && query.additional_zones.is_empty()
                            && permit.duration == Some(EffectDurationNode::UntilEndOfCurrentTurn)
                            && permit.window.is_none()
                            && !permit.without_paying_mana_cost()
                            && permit.spending.is_none()
                            && permit.graveyard_exile.is_none()
                            && permit.cost_increase.is_none(),
                        "every matching spell of your graveyard or exile, cast this turn at its usual cost, without a graveyard replacement",
                    )?;
                    let mut filter = json!({"kind":"canBeCastAsSpell"});
                    if let Some(predicate) = &query.predicate {
                        validate_object_predicate_numeric_expressions(predicate, declarations)
                            .map_err(|error| cursor.fail(error.expectation()))?;
                        require_lowerable_card_predicate(cursor, predicate)?;
                        filter = lower_card_object_predicate(predicate);
                    }
                    effects.push(json!({"kind":"grantZoneCastingUntilEndOfTurn",
                        "player":controller(), "sourceZone":query.zone.ir_name(),
                        "where":filter}));
                    return Ok(effects);
                }
                let (cards, maximum) = self.operand(
                    cursor,
                    &permit.cards,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                cursor.enter("lower.card-action.permit");
                // Cards this program exiled, or cards exiled with the source
                // (CR 607.2a): both are in exile when the permission begins.
                let permits_exiled_view = (self.view_verb == Some(CardCollectionVerb::Exiled)
                    && Some(&cards) == self.view.as_ref())
                    || value_kind_name(&cards) == Some("cardsExiledWithSource");
                cursor.require(
                    matches!(
                        value_kind_name(&cards),
                        Some(
                            "boundObjects"
                                | "decisionResult"
                                | "chosenTargets"
                                | "filterObjects"
                                | "setDifference"
                                | "cardsExiledWithSource"
                        )
                    ),
                    "a bound card collection as the permission object",
                )?;
                let card = self.permission_card_reference(cards, maximum, &mut effects);
                // `its owner may play it` (CR 108.3): the owner of the one
                // permitted card, which is in exile when the permission
                // begins, so the grantee is fixed then.
                let grantee = match permit.grantee {
                    CardPermissionGranteeNode::Controller => controller(),
                    CardPermissionGranteeNode::CardOwner => {
                        cursor.enter("lower.card-action.permit.grantee.owner");
                        cursor.require(
                            maximum == Some(1) && value_kind_name(&card) == Some("boundObject"),
                            "one bound card whose owner receives the permission",
                        )?;
                        json!({"kind":"ownerOf", "object":card.clone()})
                    }
                };
                let mut replace_from_source = false;
                let duration = match (&permit.duration, permit.window) {
                    // CR 611.2a + 400.7: an unbounded permission over cards
                    // this program exiled lasts while they remain in exile.
                    (None, None) => {
                        cursor.enter("lower.card-action.permit.unbounded");
                        cursor.require(
                            permits_exiled_view,
                            "an unbounded permission over the cards this program exiled",
                        )?;
                        json!({"kind":"whileInExile"})
                    }
                    (None, Some(CardPermissionWindowNode::WhileInExile)) => {
                        json!({"kind":"whileInExile"})
                    }
                    (None, Some(CardPermissionWindowNode::UntilYourNextEndStep)) => {
                        json!({"kind":"untilNextEndStep"})
                    }
                    // The next card this source exiles replaces the window;
                    // until then the permission lasts while its card is in
                    // exile (CR 400.7).
                    (None, Some(CardPermissionWindowNode::UntilSourceExilesAnother)) => {
                        replace_from_source = true;
                        json!({"kind":"whileInExile"})
                    }
                    (Some(EffectDurationNode::UntilEndOfCurrentTurn), None) => {
                        json!({"kind":"untilEndOfCurrentTurn"})
                    }
                    (
                        Some(EffectDurationNode::UntilEndOfNextTurn {
                            player: LocalPlayerReference::Controller,
                        }),
                        None,
                    ) => json!({"kind":"untilEndOfNextTurn", "player":controller()}),
                    (Some(EffectDurationNode::WhileSourceControlled), None) => {
                        json!({"kind":"whileSourceControlled"})
                    }
                    // `until your next turn` (CR 500.1): it ends as the
                    // controller's next turn begins.
                    (
                        Some(EffectDurationNode::UntilNextTurn {
                            player: LocalPlayerReference::Controller,
                        }),
                        None,
                    ) => json!({"kind":"untilNextTurn", "player":controller()}),
                    // `until [the beginning of] your next upkeep`: no player
                    // has priority before that upkeep (CR 502.4, 503.1).
                    (None, Some(CardPermissionWindowNode::UntilYourNextUpkeep)) => {
                        json!({"kind":"untilNextUpkeep", "player":controller()})
                    }
                    // `During your next turn,`: only during that turn (CR 500.1).
                    (None, Some(CardPermissionWindowNode::DuringYourNextTurn)) => {
                        json!({"kind":"duringNextTurn", "player":controller()})
                    }
                    _ => {
                        return Err(cursor.engine_gap(
                            crate::oracle::canonical::engine_gap::EngineGap::PermissionWindow,
                            "a permission window the runtime can end: this turn, your next turn or upkeep, the end of your next turn, your next end step, exile, or source control",
                        ));
                    }
                };
                // `you may look at [and play] CARDS` (CR 406.3): the grantee
                // learns the hidden cards for the same window.
                if permit.look || permit.verb == CardPermissionVerb::Look {
                    effects.push(json!({"kind":"grantCardVisibility",
                        "cards":card.clone(), "viewer":grantee.clone(),
                        "duration":duration.clone()}));
                }
                let action_kind = match permit.verb {
                    CardPermissionVerb::Play => "play",
                    CardPermissionVerb::Cast => "cast",
                    CardPermissionVerb::Look => {
                        cursor.enter("lower.card-action.permit.look");
                        cursor.require(
                            !replace_from_source
                                && permit.graveyard_exile.is_none()
                                && permit.cost_increase.is_none()
                                && permit.spending.is_none(),
                            "a look permission without a play or cast",
                        )?;
                        return Ok(effects);
                    }
                };
                // `without paying its mana cost` (CR 118.9): the permitted
                // cast has no mana cost to pay.
                let normal_costs_apply = !permit.without_paying_mana_cost();
                let mut action = json!({"kind":action_kind,
                    "card":card, "normalTimingApplies":true,
                    "normalCostsApply":normal_costs_apply});
                // CR 609.4b: the allowance the permitted casts carry. `mana
                // of any type` keeps its historical flag.
                match permit.spending {
                    Some(ManaSpendAllowanceNode::ANY_TYPE) => {
                        action["spendManaAsAnyType"] = json!(true);
                    }
                    Some(allowance) => {
                        action["spendManaAsThough"] = lower_mana_spend_allowance(&allowance);
                    }
                    None => {}
                }
                if let Some(limit) = spell_limit {
                    action["where"] = limit;
                }
                if let Some(replacement) = graveyard_exile {
                    action["exileInsteadOfGraveyard"] = replacement;
                }
                if let Some(increase) = &permit.cost_increase {
                    action["castCostIncrease"] = lower_cast_cost_increase(cursor, increase)?;
                }
                let mut grant = json!({"kind":"grantPermission", "player":grantee,
                    "action":action, "duration":duration});
                if replace_from_source {
                    grant["replacePermissionsFromSource"] = json!(true);
                }
                effects.push(grant);
            }
            CardActionNode::Move {
                cards: operand,
                destination,
            } => {
                let (mut cards, maximum) = self.operand(
                    cursor,
                    operand,
                    declarations,
                    &mut effects,
                    target_decisions,
                )?;
                // The whole observed collection moves: its cards are then in
                // the destination zone, as the objects they became (CR 400.7).
                let moves_whole_view = self.view.as_ref() == Some(&cards);
                // Cards of the observed library collection moved out of the
                // library: a later cast can no longer prove where they are.
                if destination.zone != CardZoneName::Library
                    && matches!(
                        operand,
                        CardOperandNode::Reference(_)
                            | CardOperandNode::RestatedAntecedent { .. }
                            | CardOperandNode::Selection(_)
                    )
                {
                    self.view_library_of_controller = false;
                }
                if destination.origin_library {
                    // `put them back`, `on the bottom of that library`: the
                    // cards this program observed in a library return to it
                    // (CR 400.3: their owner's library).
                    cursor.enter("lower.card-action.move.origin-library");
                    // A card a resolution choice found in a library and that
                    // library's shuffle kept (`search ... and reveal it.
                    // Shuffle and put that card on top.`) is still in that
                    // library (CR 400.7, 701.24a). Before the shuffle, the
                    // search proves no library position to return to.
                    let chosen_in_library = self.view.is_some()
                        && self.shuffled_choice == self.view
                        && self
                            .view_relocated
                            .or(self.view_zone)
                            .is_none_or(|zone| zone == CardZoneName::Library);
                    // `put the exiled cards that weren't cast this way on the
                    // bottom of that library`: exiled from one library by
                    // this program, whose owner owns them all (CR 108.3).
                    let exiled_from_library = observed_collection(&cards)
                        .is_some_and(|id| self.exiled_until_match.iter().any(|known| known == id));
                    cursor.require(
                        (self.view_from_library_top || chosen_in_library || exiled_from_library)
                            && matches!(
                                operand,
                                CardOperandNode::Reference(_)
                                    | CardOperandNode::RestatedAntecedent { .. }
                                    | CardOperandNode::Selection(_)
                            ),
                        "cards this program observed in a library, moved back to that library",
                    )?;
                }
                let player = match &destination.owner {
                    CardMoveOwnerNode::Player(LocalPlayerReference::Controller) => controller(),
                    // Exile in each owner's exile zone, or the battlefield
                    // under each owner's control (CR 110.2a).
                    // A hand, library or graveyard is always its owner's
                    // (CR 400.3); exile and the battlefield name it.
                    CardMoveOwnerNode::EachCardOwner => {
                        json!({"kind":"ownerOf","object":{"kind":"candidate"}})
                    }
                    // `from its owner's graveyard ... under the control of
                    // that creature's owner`: a player owns every card of
                    // their own graveyard, hand and library (CR 400.3), so
                    // the named player is each moved card's owner.
                    CardMoveOwnerNode::Player(LocalPlayerReference::Bound(player))
                        if matches!(
                            operand,
                            CardOperandNode::ZoneCollection(origin)
                                if origin.owner
                                    == CardZoneOwnerNode::Player(LocalPlayerReference::Bound(
                                        *player,
                                    ))
                                    && matches!(
                                        origin.zone,
                                        CardZoneName::Graveyard
                                            | CardZoneName::Hand
                                            | CardZoneName::Library
                                    )
                                    && origin.additional_zones.is_empty()
                        ) =>
                    {
                        json!({"kind":"ownerOf","object":{"kind":"candidate"}})
                    }
                    _ => return Err(cursor.fail("a supported explicit destination owner")),
                };
                let mut to = json!({"kind":destination.zone.ir_name(), "player":player});
                if destination.zone == CardZoneName::Exile {
                    // `exile ... face down` (CR 406.3): hidden in exile.
                    to["faceDown"] = json!(destination.face_down)
                }
                if let Some(position) = destination.position {
                    let (word, above) = position.engine_position();
                    to["position"] = json!(word);
                    // `ORDINAL from the top`: the cards that stay above the
                    // placed card (CR 401.2).
                    if let Some(above) = above {
                        cursor.enter("lower.card-action.move.beneath-top");
                        cursor.require(
                            maximum.is_some_and(|maximum| maximum <= 1),
                            "one card placed beneath the top cards of a library",
                        )?;
                        to["cardsAbove"] = lower_numeric_atom(above);
                    }
                }
                // The card-movement runtime places a card into a library only
                // at a stated position (CR 401.4); `into your library` with no
                // position fails here instead of emitting a refused move.
                cursor.require(
                    destination.zone != CardZoneName::Library
                        || destination.position.is_some()
                        || destination.shuffle,
                    "a library placement on the top or bottom (no runtime places a card at an unstated library position)",
                )?;
                if matches!(
                    operand,
                    CardOperandNode::Targets(_) | CardOperandNode::TargetList(_)
                ) && destination.zone == CardZoneName::Library
                    && destination.position == Some(LibraryPosition::Top)
                    && destination.order == Some(CollectionOrder::Random)
                    && !maximum.is_some_and(|maximum| maximum <= 1)
                {
                    return Err(cursor.fail(
                        "a proved random-order library-top writer for multiple targeted cards",
                    ));
                }
                let mut order = None;
                // CR 401.4: cards put into one library position at the same
                // time are ordered by their owner. When every moved card
                // comes from the controller's own zone, that owner is the
                // controller, who orders them as a written `in any order`.
                let owner_orders = destination.order.is_none()
                    && destination.zone == CardZoneName::Library
                    && !maximum.is_some_and(|maximum| maximum <= 1)
                    && matches!(
                        destination.owner,
                        CardMoveOwnerNode::Player(LocalPlayerReference::Controller)
                    )
                    && moved_cards_owned_by_controller(operand);
                let order_policy = if owner_orders {
                    Some(CollectionOrder::Chosen)
                } else {
                    destination.order
                };
                match order_policy {
                    Some(CollectionOrder::Chosen) => {
                        let id = fresh("remainderOrder", &mut self.next_order);
                        self.allocated_ids.insert(id.clone());
                        effects.push(json!({"kind":"chooseOrder", "id":id, "player":controller(), "objects":cards}));
                        cards = decision_result(&id);
                        order = Some(json!({"kind":"decisionOrder", "decisionId":id}));
                    }
                    Some(CollectionOrder::Random) => order = Some(json!({"kind":"random"})),
                    None => cursor.require(
                        destination.zone != CardZoneName::Library
                            || maximum.is_some_and(|maximum| maximum <= 1),
                        "an explicit ordering policy for a multi-card library placement",
                    )?,
                }
                // Battlefield movement is admitted for cards whose identities
                // are proved: a choice from an observed collection, declared
                // targets, the object an exile just produced, or a zone query
                // evaluated on resolution. Other observed references (cards
                // revealed until a match) still lack a proved runtime writer.
                // The engine applies entry replacements (CR 614.12).
                if destination.zone == CardZoneName::Battlefield {
                    cursor.enter("lower.card-action.battlefield-entry");
                    cursor.require(
                        destination.origin.is_none() && destination.until.is_none(),
                        "a restated origin or an `until` duration only on an exile",
                    )?;
                    let proved_operand = match operand {
                        CardOperandNode::Selection(_)
                        | CardOperandNode::Targets(_)
                        | CardOperandNode::TargetList(_)
                        | CardOperandNode::ZoneCollection(_) => true,
                        // The card a zone change put into a public zone, or
                        // the cards an earlier sentence declared as targets
                        // (`Choose target creature card ... Put that card onto
                        // the battlefield`): identities fixed by the
                        // declaration (CR 115.1, 601.2c).
                        CardOperandNode::Reference(_)
                            if matches!(
                                value_kind_name(&cards),
                                Some("triggeringCard" | "cardsExiledWithSource" | "chosenTargets")
                            ) =>
                        {
                            true
                        }
                        // The cards a resolution choice chose (a search's
                        // found cards): identities fixed by the choice.
                        CardOperandNode::Reference(_) if is_choice_result(&cards) => true,
                        // The linked cards other than this program's own:
                        // the source's link fixed their identities.
                        CardOperandNode::Reference(CardCollectionReferenceNode::LinkedOther) => {
                            true
                        }
                        CardOperandNode::Reference(_)
                        | CardOperandNode::RestatedAntecedent { .. } => {
                            (self.view_verb == Some(CardCollectionVerb::Exiled)
                                && self.view_zone == Some(CardZoneName::Exile))
                                // The library cards this program looked at or
                                // revealed: the binding fixed their identities
                                // when the action began, so the writer moves
                                // exactly them (`Reveal the top card of your
                                // library. If it's a land card, put it onto
                                // the battlefield.`).
                                || (self.view_from_library_top
                                    && self.view.as_ref() == Some(&cards))
                                // The matching cards of that observation
                                // (`reveal cards until you reveal a creature
                                // card. Put that card onto the battlefield`):
                                // a filter over the same fixed identities.
                                || (self.view_from_library_top
                                    && value_kind_name(&cards) == Some("filterObjects")
                                    && self.view.as_ref() == Some(&cards["objects"]))
                                // Cards a choice or an earlier binding of
                                // the program fixed, their filter or their
                                // remainder (`An opponent chooses two of
                                // those cards. Put the chosen cards into your
                                // graveyard and the rest onto the
                                // battlefield`, `put the revealed cards onto
                                // the battlefield` after an optional reveal).
                                || fixed_identity_cards(&cards, &self.fixed_bindings)
                        }
                        // A card chosen (or chosen at random) from a hidden
                        // zone or from outside the game: the choice fixed
                        // its identity (CR 400.11, 608.2c).
                        CardOperandNode::HiddenChoice(_) => is_choice_result(&cards),
                        // The typed object a pronoun names: its reference
                        // fixes the identity it follows (CR 400.7).
                        CardOperandNode::ObjectAntecedent { .. } => true,
                        // Card copies are refused by `operand` before this
                        // point; they exist only to be cast (CR 707.12).
                        CardOperandNode::PermanentTargets(_) => false,
                        // The positioned graveyard cards: the binding fixed
                        // their identities when the action began (CR 608.2c).
                        CardOperandNode::GraveyardPosition(_) => true,
                        CardOperandNode::LibraryTop(_)
                        | CardOperandNode::CardCopies { .. }
                        | CardOperandNode::CommandZone { .. } => false,
                    };
                    cursor.require(
                        proved_operand,
                        "one battlefield entry of chosen, targeted, exiled or zone-queried cards",
                    )?;
                    // The program's one moved-onto-battlefield binding, when
                    // no earlier entry holds it. A later entry is lowered
                    // without it; only an attachment, which reads it, needs
                    // it here.
                    let binds = self.moved_onto_battlefield_available();
                    cursor.require(
                        binds || destination.attached_to.is_none(),
                        "one battlefield entry of chosen, targeted, exiled or zone-queried cards",
                    )?;
                    to["tapped"] = json!(destination.tapped);
                    // `tapped and attacking [DEFENDER]` (CR 508.4): the
                    // entered permanents join combat without being declared.
                    if let Some(attack) = &destination.attacking {
                        cursor.enter("lower.card-action.battlefield-entry.attacking");
                        cursor.require(
                            destination.tapped,
                            "an attacking entry that is also tapped",
                        )?;
                        to["attacking"] = cursor.require_value(
                            lower_entering_attack_policy(attack),
                            "an attacked player the triggering event records",
                        )?;
                    }
                    // The shared entry modifiers (CR 712.14a, 708.2).
                    if destination.transformed {
                        to["faceChange"] = json!({"kind":"transformFace"});
                    }
                    if destination.face_down {
                        to["faceDown"] = json!(true);
                    }
                    if let Some(counters) = &destination.entering_counters {
                        let count = self.lower_amount(cursor, &counters.count, declarations)?;
                        to["enterWithCounters"] =
                            json!([{"counter": counters.counter.as_str(), "count": count}]);
                    }
                    // `attached to OBJECT` (CR 303.4f): the recipient is
                    // declared or chosen before the entry; the entered object
                    // is attached to it afterwards.
                    let attachment = match &destination.attached_to {
                        Some(attachment) => {
                            let id = self.allocate_selection_id("attachRecipient");
                            Some(lower_entry_attachment_recipient(
                                cursor,
                                attachment,
                                &id,
                                declarations,
                                &mut effects,
                                target_decisions,
                            )?)
                        }
                        None => None,
                    };
                    let mut movement = json!({"kind":"moveCards", "cards":cards, "to":to});
                    if binds {
                        self.allocate_moved_onto_battlefield();
                        movement["bind"] = json!(MOVED_ONTO_BATTLEFIELD_BINDING);
                    } else {
                        self.shadowed_battlefield_entry = true;
                    }
                    // CR 607.2a: the card the source is attached to, put onto
                    // the battlefield by the source's own ability, stays
                    // linked to that source (`that creature`, `put onto the
                    // battlefield with this Aura`).
                    if matches!(
                        operand,
                        CardOperandNode::ObjectAntecedent {
                            object: PermanentEffectReference::Attached(_),
                            ..
                        }
                    ) {
                        movement["linkToSource"] = json!(true);
                    }
                    effects.push(movement);
                    if let Some(recipient) = attachment {
                        effects.push(json!({"kind":"attachPermanent",
                            "attachment":bound(MOVED_ONTO_BATTLEFIELD_BINDING),
                            "to":recipient}));
                    }
                    if moves_whole_view {
                        self.view_relocated = Some(destination.zone);
                    }
                    return Ok(effects);
                }
                cursor.require(
                    !destination.tapped
                        && destination.attacking.is_none()
                        && (destination.entering_counters.is_none()
                            || (destination.zone == CardZoneName::Exile
                                && !destination.face_down))
                        && !destination.transformed
                        && destination.attached_to.is_none()
                        && (!destination.face_down || destination.zone == CardZoneName::Exile),
                    "an untapped, untransformed nonbattlefield destination, face down or with counters only in exile",
                )?;
                // `exile it with N KIND counters on it` (CR 702.62a).
                if let Some(counters) = &destination.entering_counters {
                    let count = self.lower_amount(cursor, &counters.count, declarations)?;
                    to["enterWithCounters"] =
                        json!([{"counter": counters.counter.as_str(), "count": count}]);
                }
                // CR 610.3: an `until` exile returns the card to the zone it
                // left. A library has no return position the text names, so
                // cards exiled from a library are refused below.
                let library_origin = match operand {
                    CardOperandNode::LibraryTop(_) => true,
                    CardOperandNode::ZoneCollection(query) => {
                        query.zone == CardZoneName::Library
                            || query.additional_zones.contains(&CardZoneName::Library)
                    }
                    CardOperandNode::Reference(_)
                    | CardOperandNode::ObjectAntecedent { .. }
                    | CardOperandNode::Selection(_)
                    | CardOperandNode::RestatedAntecedent { .. } => {
                        self.view_zone == Some(CardZoneName::Library)
                    }
                    _ => false,
                };
                if matches!(operand, CardOperandNode::LibraryTop(_))
                    && destination.zone == CardZoneName::Exile
                {
                    // The exiled library cards are the observed collection,
                    // now in exile (CR 400.7: their new objects).
                    self.view_verb = Some(CardCollectionVerb::Exiled);
                    self.view_zone = Some(CardZoneName::Exile);
                }
                // `the exiled card(s)` later names these cards, when their
                // identities are fixed (never a zone query re-read after
                // the move empties it).
                if destination.zone == CardZoneName::Exile
                    && matches!(
                        value_kind_name(&cards),
                        Some(
                            "boundObjects"
                                | "decisionResult"
                                | "chosenTargets"
                                | "filterObjects"
                                | "setDifference"
                        )
                    )
                {
                    self.last_exiled = Some((cards.clone(), maximum));
                }
                let mut movement = json!({"kind":"moveCards", "cards":cards, "to":to});
                // `exile that card from your graveyard` (CR 400.7): the
                // bound card moves only while it is still in that zone; the
                // runtime's source constraint finds nothing otherwise.
                if let Some(origin) = destination.origin {
                    cursor.enter("lower.card-action.move.restated-origin");
                    cursor.require(
                        matches!(
                            operand,
                            CardOperandNode::Reference(_)
                                | CardOperandNode::ObjectAntecedent { .. }
                        ) && origin.owner == LocalPlayerReference::Controller,
                        "a bound card restated in the controller's zone",
                    )?;
                    movement["from"] =
                        json!({"kind": origin.zone.ir_name(), "player": controller()});
                }
                // `exile that card until SOURCE leaves the battlefield` (CR
                // 610.3): the card returns to the zone it was exiled from
                // when this source incarnation leaves.
                if let Some(until) = destination.until {
                    cursor.enter("lower.card-action.move.until");
                    cursor.require(
                        destination.zone == CardZoneName::Exile && !destination.face_down,
                        "an `until` duration only on a face-up exile",
                    )?;
                    cursor.require(
                        !library_origin,
                        "an `until` exile of cards that did not come from a library",
                    )?;
                    // The card mover returns cards only when the source
                    // leaves; another ending event is a permanent exile's.
                    cursor.require(
                        until == ZoneChangeUntilNode::SourceLeavesBattlefield,
                        "a card exile that ends when the source leaves the battlefield",
                    )?;
                    movement["until"] = lower_zone_change_until(until);
                }
                // `exile target card ... Copy it.`, `that player exiles a card
                // from their hand. You may play that card ...`, `exile all
                // creature cards from target player's graveyard. You may cast
                // spells from among those cards ...`: declared or zone-chosen
                // cards are fixed by the declaration or the choice (CR
                // 608.2c), and the exiled cards they became are the observed
                // collection of later card references.
                // A zone collection (`exile all creature cards from target
                // player's graveyard`, `exiles a card from their hand`) is
                // bound only when a later action reads it
                // (`effect_sequence.rs`): an unread binding would escape an
                // optional block for nothing.
                // The typed object a pronoun names (`exile it, then return
                // it to the battlefield transformed`): the source, a target
                // or the event's object becomes a new object in exile (CR
                // 400.7), which only this binding still finds.
                // The card a zone change put into a public zone (`Whenever
                // an Aura ... is put into your graveyard, exile it`) is one
                // such object too.
                let event_card = matches!(operand, CardOperandNode::Reference(_))
                    && value_kind_name(&cards) == Some("triggeringCard");
                if (matches!(
                    operand,
                    CardOperandNode::Targets(_)
                        | CardOperandNode::TargetList(_)
                        | CardOperandNode::ObjectAntecedent { .. }
                ) || event_card)
                    && destination.zone == CardZoneName::Exile
                {
                    // Bound to the objects they became (CR 400.7).
                    let id = match maximum {
                        Some(1) => self.observe_exiled_object(),
                        maximum => self.observe_exiled_objects(maximum),
                    };
                    if let CardOperandNode::ObjectAntecedent { object, .. } = operand
                        && maximum == Some(1)
                    {
                        self.exiled_antecedents.push((*object, id.clone()));
                    }
                    movement["bind"] = json!(id);
                }
                if let Some(order) = order {
                    movement["order"] = order;
                }
                if destination.shuffle {
                    // `shuffle X into a library` (CR 701.24b): the moved
                    // cards name each library to shuffle. Shuffled cards
                    // are no later antecedent.
                    cursor.require(
                        destination.zone == CardZoneName::Library,
                        "a shuffle only after a library placement",
                    )?;
                    let id = fresh("shuffledCards", &mut self.next_selection);
                    self.allocated_ids.insert(id.clone());
                    movement["bind"] = json!(id);
                    effects.push(movement);
                    effects.push(lower_shuffle_libraries_holding(bound(&id)));
                    // `An opponent chooses one of those cards. Shuffle that
                    // card into your library. You may cast the other cards`:
                    // shuffling a selection out of the observed collection
                    // leaves its complement (CR 608.2c); only the shuffled
                    // cards stop being an antecedent. Anything else shuffled
                    // ends the observation.
                    let selection_out_of_view = !moves_whole_view && self.selected.contains(&cards);
                    if selection_out_of_view {
                        self.singular_focus = None;
                        self.plural_focus = None;
                    } else {
                        self.clear_antecedent();
                    }
                } else {
                    effects.push(movement);
                    if moves_whole_view {
                        self.view_relocated = Some(destination.zone);
                    }
                }
            }
        }
        Ok(effects)
    }
}

/// The player a bound reference names when the triggering event records it
/// (`that player`, `defending player`, `that spell's controller`).
/// The IR of a spending allowance (CR 609.4b): the mana that may be spent
/// (`any` or a mana symbol letter) and what it may be spent as (`anyColor`,
/// `anyType` or a mana symbol letter). The runtime refuses an allowance it
/// cannot apply to a payment; nothing is approximated here.
pub(in crate::oracle::canonical) fn lower_mana_spend_allowance(
    allowance: &ManaSpendAllowanceNode,
) -> Value {
    let spent = match allowance.spent {
        SpentManaNode::Any => "any",
        SpentManaNode::OfType(mana_type) => mana_type.ir_symbol(),
    };
    let as_though = match allowance.as_though {
        SpendAsThoughNode::AnyColor => "anyColor",
        SpendAsThoughNode::AnyType => "anyType",
        SpendAsThoughNode::OfType(mana_type) => mana_type.ir_symbol(),
    };
    json!({"spent": spent, "asThough": as_though})
}

fn lower_event_bound_player(player: &BoundPlayerReference) -> Option<Value> {
    match player {
        BoundPlayerReference::EventPlayer => Some(json!({"kind":"triggeringPlayer"})),
        BoundPlayerReference::EventSpellController => {
            Some(json!({"kind":"controllerOf", "object":{"kind":"triggeringStackObject"}}))
        }
        // The member of an enclosing player iteration, bound by its loop.
        BoundPlayerReference::ActingPlayer => Some(json!({"kind": ACTING_PLAYER})),
        _ => None,
    }
}

/// The defenders an attacking entry admits (CR 508.4): any defender the
/// controller chooses, or the one player the triggering event records,
/// possibly with the planeswalkers that player controls. Shared by every
/// battlefield entry that reads `tapped and attacking`.
pub(in crate::oracle::canonical) fn lower_entering_attack_policy(
    attack: &EnteringAttackNode,
) -> Option<Value> {
    let (kind, player) = match attack {
        EnteringAttackNode::AnyDefender => return Some(json!({"kind":"anyDefender"})),
        EnteringAttackNode::Player(player) => ("player", player),
        EnteringAttackNode::PlayerOrPlaneswalkerTheyControl(player) => {
            ("playerOrPlaneswalkers", player)
        }
    };
    Some(json!({"kind":kind, "player":lower_event_bound_player(player)?}))
}

/// The graveyard exile replacement of the spells a cast frame casts (CR
/// 614.1a): whose graveyard it watches and, for `a PREDICATE spell cast this
/// way`, the cards it applies to. One lowering for a cast during resolution
/// and for a later casting permission.
fn lower_cast_graveyard_exile(
    cursor: &OracleTokenCursor<'_>,
    replacement: &CastGraveyardExileNode,
    declarations: TargetlessDeclarationSupport,
) -> MachineResult<Value> {
    let mut lowered = json!({"graveyard": match replacement.graveyard {
        CastGraveyardOwnerNode::Controller => "controller",
        CastGraveyardOwnerNode::Any => "any",
    }});
    if let Some(predicate) = &replacement.predicate {
        validate_object_predicate_numeric_expressions(predicate, declarations)
            .map_err(|error| cursor.fail(error.expectation()))?;
        lowered["where"] = lower_card_object_predicate(predicate);
    }
    Ok(lowered)
}

/// Every mana-value comparison of a card predicate has a runtime operand.
/// The shared predicate lowering omits a comparison it cannot represent,
/// which would widen the query; this proof makes that an explicit failure.
/// The stop query of a reveal- or exile-until (CR 701.20a) is evaluated on
/// each card the action reveals: every numeric operand it compares with
/// (`with lesser mana value`, `with mana value less than the number of
/// eyestalk counters on this creature`) must be a declared or bound runtime
/// value, never a comparison dropped from the stop query.
fn require_lowerable_stop_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: &ObjectPredicate,
    declarations: TargetlessDeclarationSupport,
) -> MachineResult<()> {
    cursor.enter("lower.card-action.reveal-until.stop-query");
    validate_object_predicate_numeric_expressions(predicate, declarations)
        .map_err(|error| cursor.fail(error.expectation()))?;
    require_lowerable_card_predicate(cursor, predicate)
}

fn require_lowerable_card_predicate(
    cursor: &OracleTokenCursor<'_>,
    predicate: &ObjectPredicate,
) -> MachineResult<()> {
    match predicate {
        ObjectPredicate::NumericComparison {
            left,
            operator,
            right,
        } => cursor.require(
            lower_selector_numeric_comparison(*left, *operator, right).is_some(),
            "a card comparison whose numeric operand has a runtime value",
        ),
        ObjectPredicate::Not(operand) => require_lowerable_card_predicate(cursor, operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => operands
            .iter()
            .try_for_each(|operand| require_lowerable_card_predicate(cursor, operand)),
        _ => Ok(()),
    }
}

/// Whether every card `cards` names was fixed when an action of the
/// program bound it (CR 608.2c): a resolution choice, a binding of
/// `fixed` (a look at library cards, an exported optional choice), or a
/// filter or remainder of such a set (`the rest`, `those land cards`). The
/// identities a battlefield entry moves are then exactly these cards.
fn fixed_identity_cards(cards: &Value, fixed: &std::collections::BTreeSet<String>) -> bool {
    match value_kind_name(cards) {
        Some("decisionResult") => true,
        Some("union") => cards["sets"].as_array().is_some_and(|sets| {
            !sets.is_empty() && sets.iter().all(|set| fixed_identity_cards(set, fixed))
        }),
        Some("setDifference") => fixed_identity_cards(&cards["left"], fixed),
        Some("filterObjects") => fixed_identity_cards(&cards["objects"], fixed),
        Some("boundObjects") => cards["binding"]
            .as_str()
            .is_some_and(|binding| fixed.contains(binding)),
        _ => false,
    }
}

/// A decision result, or a union of decision results: cards a resolution
/// choice fixed (CR 608.2c).
/// Replaces each exported collection value, as a whole, by the binding that
/// exports it; a value containing one is rewritten inside.
fn replace_exported_values(value: &mut Value, exports: &[(Value, Value)]) {
    if let Some((_, replacement)) = exports.iter().find(|(original, _)| original == value) {
        *value = replacement.clone();
        return;
    }
    match value {
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| replace_exported_values(item, exports)),
        Value::Object(object) => object
            .values_mut()
            .for_each(|item| replace_exported_values(item, exports)),
        _ => {}
    }
}

/// The filter of `your commander` in the command zone, which holds only the
/// cards its player owns (CR 408.1, 903.3).
fn your_commander_filter(
    cursor: &OracleTokenCursor<'_>,
    predicate: &ObjectPredicate,
) -> MachineResult<Value> {
    cursor.require(
        *predicate
            == ObjectPredicate::Intersection(vec![
                ObjectPredicate::IsCommander,
                ObjectPredicate::OwnedByAbilityController { negated: false },
            ]),
        "your commander as the card of your command zone",
    )?;
    Ok(json!({"kind":"isCommander"}))
}

fn is_choice_result(cards: &Value) -> bool {
    match value_kind_name(cards) {
        Some("decisionResult") => true,
        Some("union") => cards["sets"]
            .as_array()
            .is_some_and(|sets| !sets.is_empty() && sets.iter().all(is_choice_result)),
        _ => false,
    }
}

/// True when every card an operand names is owned by the ability's
/// controller: declared targets or a chosen collection in the controller's
/// own zone (CR 400.3: a card is only ever in its owner's hand, library or
/// graveyard).
fn moved_cards_owned_by_controller(operand: &CardOperandNode) -> bool {
    match operand {
        CardOperandNode::Targets(target) => {
            target.owner == CardTargetZoneOwner::Player(LocalPlayerReference::Controller)
                && matches!(
                    target.zone,
                    CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Library
                )
        }
        CardOperandNode::ZoneCollection(query) => {
            query.owner == CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
                && matches!(
                    query.zone,
                    CardZoneName::Hand | CardZoneName::Graveyard | CardZoneName::Library
                )
        }
        CardOperandNode::TargetList(slots) => slots
            .iter()
            .all(|slot| moved_cards_owned_by_controller(&CardOperandNode::Targets(slot.clone()))),
        CardOperandNode::PermanentTargets(_) => false,
        // A card is only ever in its owner's graveyard (CR 400.3).
        CardOperandNode::GraveyardPosition(position) => {
            position.owner == CardZoneOwnerNode::Player(LocalPlayerReference::Controller)
        }
        CardOperandNode::Reference(_)
        | CardOperandNode::ObjectAntecedent { .. }
        | CardOperandNode::RestatedAntecedent { .. }
        | CardOperandNode::Selection(_)
        | CardOperandNode::LibraryTop(_)
        | CardOperandNode::CardCopies { .. }
        | CardOperandNode::HiddenChoice(_)
        | CardOperandNode::CommandZone { .. } => false,
    }
}

/// The keys whose string values name a runtime binding or decision of the
/// lowered program, rather than a vocabulary value.
const RUNTIME_NAME_KEYS: [&str; 5] = ["id", "bind", "binding", "decisionId", "stopCardBind"];

/// The runtime name `name` becomes under `renames`: an exact name, or a
/// derived name (`searchedCards/slot1`) of a renamed one.
fn renamed_runtime_name(name: &str, renames: &[(String, String)]) -> Option<String> {
    renames.iter().find_map(|(from, to)| {
        if name == from {
            return Some(to.clone());
        }
        name.strip_prefix(from.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .map(|rest| format!("{to}/{rest}"))
    })
}

/// Renames every runtime name of `value` (CR 608.2c: two exclusive
/// branches that observe one collection bind it under one name).
pub(in crate::oracle::canonical) fn rename_runtime_names(
    value: &mut Value,
    renames: &[(String, String)],
) {
    match value {
        Value::Array(items) => {
            for item in items {
                rename_runtime_names(item, renames);
            }
        }
        Value::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                if RUNTIME_NAME_KEYS.contains(&key.as_str())
                    && let Value::String(name) = field
                {
                    if let Some(renamed) = renamed_runtime_name(name, renames) {
                        *name = renamed;
                    }
                } else {
                    rename_runtime_names(field, renames);
                }
            }
        }
        _ => {}
    }
}

/// Pairs two observation values that differ only in runtime names: each
/// name of `second` that is not one of the enclosing scope's `outer`
/// bindings maps onto the name at the same place of `first`, one name to
/// one name. Any other difference fails.
fn pair_runtime_names(
    second: &Value,
    first: &Value,
    outer: &std::collections::BTreeSet<String>,
    renames: &mut Vec<(String, String)>,
) -> bool {
    match (second, first) {
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| pair_runtime_names(left, right, outer, renames))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, left_field)| {
                    let Some(right_field) = right.get(key) else {
                        return false;
                    };
                    match (left_field, right_field) {
                        (Value::String(from), Value::String(to))
                            if RUNTIME_NAME_KEYS.contains(&key.as_str()) && from != to =>
                        {
                            pair_name(from, to, outer, renames)
                        }
                        _ => pair_runtime_names(left_field, right_field, outer, renames),
                    }
                })
        }
        _ => second == first,
    }
}

fn pair_name(
    from: &str,
    to: &str,
    outer: &std::collections::BTreeSet<String>,
    renames: &mut Vec<(String, String)>,
) -> bool {
    if outer.contains(from) || outer.contains(to) {
        return false;
    }
    match renames.iter().find(|(known, _)| known == from) {
        Some((_, known_to)) => known_to == to,
        None => {
            if renames.iter().any(|(_, known_to)| known_to == to) {
                return false;
            }
            renames.push((from.to_owned(), to.to_owned()));
            true
        }
    }
}

#[cfg(test)]
#[path = "library_top_operand_tests.rs"]
mod library_top_operand_tests;

/// The declaration of one card target slot (CR 115.1, 601.2c): its
/// candidates (the cards of the named graveyard matching the slot query),
/// count, chooser, owner and source exclusion. Card actions and copy readers
/// (`becomes a copy of target ... card in your graveyard`) declare it alike.
pub(in crate::oracle::canonical) fn card_target_declaration(
    cursor: &OracleTokenCursor<'_>,
    target: &CardTargetOperandNode,
    id: &str,
) -> MachineResult<Value> {
    cursor.require(
        target.zone == CardZoneName::Graveyard,
        "an admitted target-card source zone",
    )?;
    let zone = match target.owner {
        CardTargetZoneOwner::Player(LocalPlayerReference::Controller) => graveyard(controller()),
        // `from that player's graveyard`: the event's player owns
        // the zone the targets are declared in.
        CardTargetZoneOwner::Player(LocalPlayerReference::Bound(player)) => graveyard(
            lower_event_bound_player(&player)
                .ok_or_else(|| cursor.fail("a bound target-card zone owner"))?,
        ),
        CardTargetZoneOwner::AnyPlayer
        | CardTargetZoneOwner::OnePlayer
        | CardTargetZoneOwner::Opponent => json!({"kind":"anyGraveyard"}),
        // The declared player: the program's declaration pass replaces the
        // placeholder and orders the player before these cards
        // (`declare_embedded_player_targets`).
        CardTargetZoneOwner::TargetPlayer(player) => graveyard(super::lower_related_player(player)),
        _ => return Err(cursor.fail("a bound target-card zone owner")),
    };
    let mut decision = json!({"id":id,"kind":"chooseTargets",
        "minimum":lower_target_cardinality_bound(target.cardinality.minimum),
        "maximum":lower_target_cardinality_bound(target.cardinality.maximum),
        "candidates":{"kind":"cards","zone":zone,"where":lower_card_object_predicate(&target.predicate)}});
    // `another target ... card`: the source card is not a candidate.
    if target.exclude_source {
        decision["candidates"]["excludeSource"] = json!(true);
    }
    // `... chosen at random`, `... of an opponent's choice`: the
    // slot's chooser travels on its declaration (CR 115.1).
    if let Some(chooser) = super::target_chooser::lower_target_chooser(target.chooser) {
        decision[super::target_chooser::TARGET_CHOOSER_KEY] = chooser;
    }
    // `from an opponent's graveyard`: cards an opponent owns.
    if target.owner == CardTargetZoneOwner::Opponent {
        decision["candidates"]["owner"] = json!({"kind":"opponentsOf", "player":controller()});
    }
    // `any number of target ... cards` (CR 601.2c): the shared count.
    if target.unbounded {
        let applied = apply_target_count_to_decision(&mut decision, &target.count());
        cursor.require_value(applied, "an unbounded card-target count the IR represents")?;
    }
    if matches!(
        target.owner,
        CardTargetZoneOwner::OnePlayer | CardTargetZoneOwner::Opponent
    ) && (target.unbounded || target.cardinality != ExpressedTargetCardinality::EXACTLY_ONE)
    {
        decision["selectionConstraint"] =
            json!({"kind":"sameZoneOwner","zone":target.zone.ir_name()});
    }
    Ok(decision)
}

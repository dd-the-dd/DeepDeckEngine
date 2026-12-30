//! Played from real Oracle text: a player compared with each other player
//! (CR 102.2), a sacrifice of other permanents (CR 109.2, 701.21a), a
//! prohibition of additional spells (CR 101.2) and cards exiled from an
//! opponent's library that go back to it (CR 108.3).
use super::lot1c_play_support::*;
use super::*;

const ANGELS: &str = "Flying, myriad\nWhenever this creature deals combat damage to a player, draw a card if that player has more cards in hand than each other player. Then you create a Treasure token if that player controls more lands than each other player. Then you gain 3 life if that player has more life than each other player.";
const TALENT: &str = "(Gain the next level as a sorcery to add its ability.)\nWhenever one or more creatures you control die, create a Food token. This ability triggers only once each turn.\n{1}{B}: Level 2\nWhenever you sacrifice a permanent, target player mills two cards.\n{2}{B}: Level 3\nAt the beginning of your end step, you may sacrifice three other nonland permanents. If you do, return a creature card from your graveyard to the battlefield with a finality counter on it.";
const CONDUIT: &str = "You may play lands from your graveyard.\n{T}: Choose target nonland permanent card in your graveyard. If you haven't cast a spell this turn, you may cast that card. If you do, you can't cast additional spells this turn. Activate only as a sorcery.";
const WAND: &str = "{4}, {T}: Target opponent exiles cards from the top of their library until they exile an instant or sorcery card. You may cast that card without paying its mana cost. Then put the exiled cards that weren't cast this way on the bottom of that library in a random order.";

fn costing(id: &str, type_line: &str, mana_cost: &str, player: usize) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    card_of(definition, player)
}

#[test]
fn the_damaged_player_is_compared_with_each_other_player() {
    // The third player ties with the damaged one, or has less.
    for (third, exceeds) in [(1, false), (0, true)] {
        let mut engine = test_engine(3);
        for player in &mut engine.state.players {
            player.hand.clear();
            player.battlefield.clear();
            player.life = 10;
        }
        let angels = compiled(
            "angels",
            "Creature \u{2014} Angel Knight",
            "{2}{W}{W}",
            Some(("4", "4")),
            ANGELS,
        );
        engine.state.players[0].battlefield = vec![card_of(angels, 0)];
        engine.state.players[0].library = vanilla("mine", "Artifact", 0, 3);
        for (index, count) in [(1, 1), (2, third)] {
            let player = &mut engine.state.players[index];
            player.hand = vanilla(&format!("hand{index}"), "Artifact", index, count);
            player.battlefield = vanilla(&format!("land{index}"), "Land", index, count);
            player.life += i32::try_from(count).expect("a small count");
        }
        admit(&mut engine);
        engine.enqueue_combat_damage_to_player_triggers("angels", "player-1", 4);
        settle(&mut engine, &mut EmeritusDecisionProvider);
        let player = &engine.state.players[0];
        assert_eq!(player.hand.len(), usize::from(exceeds), "{third}");
        assert_eq!(player.battlefield.len(), 1 + usize::from(exceeds));
        assert_eq!(player.life, if exceeds { 13 } else { 10 });
    }
}

#[test]
fn three_other_nonland_permanents_are_sacrificed_or_nothing_returns() {
    for (others, returned) in [(3, true), (2, false)] {
        let mut engine = table(0);
        let talent = compiled("talent", "Enchantment \u{2014} Class", "{B}", None, TALENT);
        let mut talent = card_of(talent, 0);
        talent.counters.insert("classLevel".to_string(), 3);
        engine.state.players[0].battlefield = vec![talent];
        engine.state.players[0]
            .battlefield
            .extend(vanilla("relic", "Artifact", 0, others));
        engine.state.players[0]
            .battlefield
            .extend(vanilla("field", "Land", 0, 1));
        engine.state.players[0].graveyard = vanilla("dead", "Creature \u{2014} Bear", 0, 1);
        admit(&mut engine);
        engine.enqueue_step_triggers("endStep");
        settle(&mut engine, &mut Offers { accept: true });
        let player = &engine.state.players[0];
        let kept = ids(&player.battlefield);
        assert!(kept.contains(&"talent"), "the source is no candidate");
        assert!(kept.contains(&"field-0"), "a land is no candidate");
        assert_eq!(kept.contains(&"dead-0"), returned, "{others}");
        if returned {
            assert!(!kept.iter().any(|id| id.starts_with("relic")));
        }
    }
}

#[test]
fn no_additional_spell_is_cast_after_the_card_from_the_graveyard() {
    let mut engine = table(4);
    let conduit = compiled("conduit", "Artifact", "{2}{G}{G}", None, CONDUIT);
    engine.state.players[0].battlefield = vec![card_of(conduit, 0)];
    engine.state.players[0].graveyard = vec![costing("dead", "Artifact", "{1}", 0)];
    engine.state.players[0].hand = vec![costing("later", "Artifact", "{1}", 0)];
    admit(&mut engine);
    assert!(offers(&engine, 0, "later").iter().any(is_cast));
    let mut provider = Offers { accept: true };
    act(&mut engine, 0, "conduit", is_activation, &mut provider);
    settle(&mut engine, &mut provider);
    assert!(ids(&engine.state.players[0].battlefield).contains(&"dead"));
    engine.state.priority_player = Some(0);
    assert!(!offers(&engine, 0, "later").iter().any(is_cast));
}

#[test]
fn the_uncast_cards_return_to_the_library_they_were_exiled_from() {
    let mut engine = table(4);
    let wand = compiled("wand", "Artifact", "{3}", None, WAND);
    let bolt = compiled("bolt", "Sorcery", "{6}", None, "You gain 5 life.");
    engine.state.players[0].battlefield = vec![card_of(wand, 0)];
    engine.state.players[0].library = vanilla("mine", "Artifact", 0, 1);
    let mut library = vanilla("deep", "Artifact", 1, 1);
    library.push(card_of(bolt, 1));
    library.extend(vanilla("above", "Artifact", 1, 2));
    engine.state.players[1].library = library;
    let life = engine.state.players[0].life;
    let mut provider = Offers { accept: true };
    act(&mut engine, 0, "wand", is_activation, &mut provider);
    settle(&mut engine, &mut provider);
    assert_eq!(engine.state.players[0].life, life + 5, "cast for free");
    let library = &engine.state.players[1].library;
    assert_eq!(ids(library), vec!["above-0", "above-1", "deep-0"]);
    assert_eq!(library[2].instance_id, "deep-0", "the others are below");
    assert_eq!(ids(&engine.state.players[1].graveyard), vec!["bolt"]);
    assert!(engine.state.players[1].exile.is_empty());
}

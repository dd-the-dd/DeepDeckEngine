use serde_json::Value;

use super::*;
use crate::oracle::ability_catalog;

/// The cached official rules text the template rows quote (CR 702).
const CACHED_RULES_CATALOG: &str =
    include_str!("../../../../../../data/ability-catalog/ability-catalog-v1.json");

fn normalized(text: &str) -> String {
    text.replace(['\u{2019}', '\u{2018}'], "'")
        .replace(['\u{201c}', '\u{201d}'], "\"")
        .to_lowercase()
}

fn line(text: &str) -> Option<MachineResult<KeywordTemplateInvocation>> {
    let tokens = recognize_oracle_entities(text);
    recognize_keyword_template_line(&tokens, text, "Creature \u{2014} Human Warrior")
}

#[test]
fn every_row_quotes_its_cached_rules_clause_and_matches_the_catalog_version() {
    let catalog: Value = serde_json::from_str(CACHED_RULES_CATALOG).expect("cached catalog");
    let document = keyword_template_document();
    assert_eq!(document.catalog_version, ability_catalog::catalog_version());
    assert_eq!(document.catalog_version, catalog["catalogVersion"]);
    assert_eq!(
        document.rules_effective_date,
        ability_catalog::rules_effective_date()
    );
    assert!(!document.templates.is_empty());
    let mut identities = std::collections::BTreeSet::new();
    for template in &document.templates {
        // One cataloged ability may name two keywords, each defined by its
        // own clause (daybound and nightbound, CR 702.145b, 702.145e).
        assert!(
            identities.insert((&template.canonical_id, &template.lexeme)),
            "{}",
            template.canonical_id
        );
        let entry = catalog["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["canonicalId"] == template.canonical_id.as_str())
            .unwrap_or_else(|| panic!("{} is a cataloged ability", template.canonical_id));
        assert_eq!(
            entry["category"], "keywordAbility",
            "{}",
            template.canonical_id
        );
        let clause = entry["rulesText"]["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|clause| clause["clauseId"] == template.rules_clause.as_str())
            .unwrap_or_else(|| panic!("{} cites a cached clause", template.canonical_id));
        assert_eq!(clause["sourceSection"], template.rules_section.as_str());
        let rules_text = normalized(clause["text"].as_str().unwrap());
        // An intrinsic definition has no printed sentence of the shared
        // grammar: its typed expansion replaces the quoted abilities, and the
        // costs it quotes are still read from the cached clause.
        assert_eq!(
            template.abilities.is_empty(),
            template.intrinsic.is_some(),
            "{}",
            template.canonical_id
        );
        assert!(
            template.activation_costs.is_none()
                || template
                    .intrinsic
                    .is_some_and(|intrinsic| intrinsic.keyword_kind().is_none()),
            "{}: activation costs belong to an activated intrinsic",
            template.canonical_id
        );
        for costs in &template.activation_costs {
            let quoted = normalized(&render_rules_form(costs).expect("renderable costs"));
            assert!(
                rules_text.contains(&quoted),
                "{}: `{quoted}` is not quoted from CR {}: {rules_text}",
                template.canonical_id,
                template.rules_section
            );
        }
        for ability in &template.abilities {
            let quoted = render_rules_form(ability).expect("a renderable template");
            let quoted = normalized(quoted.trim_end_matches('.'));
            assert!(
                rules_text.contains(&quoted),
                "{}: `{quoted}` is not quoted from CR {}: {rules_text}",
                template.canonical_id,
                template.rules_section
            );
            // A definition is never itself a template keyword line, so an
            // expansion compiles its parts exactly one level deep.
            assert!(
                line(ability).is_none(),
                "{}: {ability}",
                template.canonical_id
            );
        }
    }
}

#[test]
fn every_reminder_and_definition_instantiates_with_each_parameter_shape() {
    for template in &keyword_template_document().templates {
        let arguments = KeywordTemplateArguments {
            count: matches!(
                template.parameter,
                KeywordTemplateParameter::Count | KeywordTemplateParameter::CountThenManaCost
            )
            .then_some(2),
            cost: matches!(
                template.parameter,
                KeywordTemplateParameter::ManaCost | KeywordTemplateParameter::CountThenManaCost
            )
            .then(|| "{1}{G}".to_string()),
            subtypes: vec!["Human".to_string(), "Warrior".to_string()],
            threshold: Some(6),
            phyrexian: Some("{G/U/P}".to_string()),
        };
        for text in template
            .abilities
            .iter()
            .chain(&template.reminders)
            .chain(&template.activation_costs)
        {
            let rendered = instantiate(text, &arguments)
                .unwrap_or_else(|error| panic!("{}: {error}", template.canonical_id));
            assert!(
                !rendered.contains('$'),
                "{}: {rendered}",
                template.canonical_id
            );
        }
    }
}

#[test]
fn placeholders_render_digits_number_words_agreement_and_the_printed_cost() {
    let one = KeywordTemplateArguments {
        count: Some(1),
        cost: Some("{2}{W}".to_string()),
        ..KeywordTemplateArguments::default()
    };
    let three = KeywordTemplateArguments {
        count: Some(3),
        ..KeywordTemplateArguments::default()
    };
    let template = "gets +$N/+$N, put $N{a +1/+1 counter|$Nw +1/+1 counters} on it";
    assert_eq!(
        instantiate(template, &one).unwrap(),
        "gets +1/+1, put a +1/+1 counter on it"
    );
    assert_eq!(
        instantiate(template, &three).unwrap(),
        "gets +3/+3, put three +1/+1 counters on it"
    );
    assert_eq!(
        instantiate("$cost, {T}: x", &one).unwrap(),
        "{2}{W}, {T}: x"
    );
    assert_eq!(
        render_rules_form(template).unwrap(),
        "gets +N/+N, put N +1/+1 counters on it"
    );
    // Missing arguments and unknown placeholders are errors, never blanks.
    assert!(instantiate("$cost", &three).is_err());
    assert!(instantiate("$X", &three).is_err());
    assert!(instantiate("$N{a counter}", &three).is_err());
    assert!(
        instantiate(
            "$Nw",
            &KeywordTemplateArguments {
                count: Some(21),
                ..KeywordTemplateArguments::default()
            }
        )
        .is_err()
    );
}

#[test]
fn a_keyword_line_reads_its_lexeme_parameter_and_validated_reminder() {
    let bare = line("Battle cry").expect("claimed").expect("read");
    assert_eq!(bare.template.canonical_id, "battle-cry");
    assert!(!bare.reminder);
    assert_eq!(
        bare.abilities,
        [
            "Whenever this creature attacks, each other attacking creature gets +1/+0 until end of turn."
        ]
    );
    let reminded = line(
        "Battle cry (Whenever this creature attacks, each other attacking creature gets +1/+0 until end of turn.)",
    )
    .expect("claimed")
    .expect("read");
    assert!(reminded.reminder);
}

#[test]
fn a_claimed_line_with_a_foreign_reminder_or_tail_fails_explicitly() {
    let wrong =
        line("Battle cry (Whenever this creature attacks, it gets +1/+0 until end of turn.)")
            .expect("claimed")
            .expect_err("a reminder that is not the keyword's");
    assert_eq!(wrong.state, "keyword.template.reminder.body");
    let unclosed = line("Battle cry (Whenever this creature attacks")
        .expect("claimed")
        .expect_err("an unclosed reminder");
    assert_eq!(unclosed.state, "keyword.template.reminder.open");
}

#[test]
fn only_the_lexeme_followed_by_its_parameter_start_is_claimed() {
    // A sentence about the keyword, a longer word and a keyword list are not
    // template keyword lines.
    assert!(line("Battle cry creatures get +1/+0.").is_none());
    assert!(line("Battlecry").is_none());
    assert!(line("Flying, battle cry").is_none());
}

#[test]
fn repetition_multiple_and_face_subtype_placeholders_render_their_forms() {
    let one = KeywordTemplateArguments {
        count: Some(1),
        ..KeywordTemplateArguments::default()
    };
    let two = KeywordTemplateArguments {
        count: Some(2),
        subtypes: vec!["Bird".to_string(), "Soldier".to_string()],
        ..KeywordTemplateArguments::default()
    };
    let three = KeywordTemplateArguments {
        count: Some(3),
        subtypes: vec![
            "Human".to_string(),
            "Cleric".to_string(),
            "Rogue".to_string(),
        ],
        ..KeywordTemplateArguments::default()
    };
    // Firebending's mana: N repeated symbols, quoted as `N {R}` in the CR.
    assert_eq!(
        instantiate("add $Nrepeat[{R}].", &two).unwrap(),
        "add {R}{R}."
    );
    assert_eq!(
        render_rules_form("add $Nrepeat[{R}].").unwrap(),
        "add N {R}."
    );
    // Devour's reminder multiple.
    let multiple = "with $Ntimes[that many] counters";
    assert_eq!(
        instantiate(multiple, &one).unwrap(),
        "with that many counters"
    );
    assert_eq!(
        instantiate(multiple, &two).unwrap(),
        "with twice that many counters"
    );
    assert_eq!(
        instantiate(multiple, &three).unwrap(),
        "with three times that many counters"
    );
    // Reminder-only subtype renderings (Embalm, Amplify).
    assert_eq!(
        instantiate("a white Zombie $subtypes", &three).unwrap(),
        "a white Zombie Human Cleric Rogue"
    );
    assert_eq!(
        instantiate("each $subtypeAlternatives card", &two).unwrap(),
        "each Bird and/or Soldier card"
    );
    assert_eq!(
        instantiate("each $subtypeAlternatives card", &three).unwrap(),
        "each Human, Cleric, and/or Rogue card"
    );
    // A definition never names a face's subtypes, a face without subtypes
    // renders no subtype reminder, and a repetition needs its brackets.
    assert!(render_rules_form("a white Zombie $subtypes").is_err());
    assert!(instantiate("$subtypes", &one).is_err());
    assert!(instantiate("$Nrepeat{R}", &two).is_err());
}

#[test]
fn a_reminder_restates_the_definition_with_the_face_subtypes() {
    let text = "Embalm {W} ({W}, Exile this card from your graveyard: Create a token that's a copy of it, except it's a white Zombie Cat with no mana cost. Embalm only as a sorcery.)";
    let tokens = recognize_oracle_entities(text);
    let read = recognize_keyword_template_line(&tokens, text, "Creature \u{2014} Cat")
        .expect("claimed")
        .expect("the reminder names the face's subtype");
    assert_eq!(read.arguments.subtypes, ["Cat"]);
    // Near miss: the same reminder on a face of another subtype.
    let wrong = recognize_keyword_template_line(&tokens, text, "Creature \u{2014} Dog")
        .expect("claimed")
        .expect_err("a reminder naming another subtype");
    assert_eq!(wrong.state, "keyword.template.reminder.body");
}

#[test]
fn an_intrinsic_row_instantiates_its_quoted_costs_and_checks_its_face() {
    let text = "Ninjutsu {1}{U}";
    let tokens = recognize_oracle_entities(text);
    let invocation =
        recognize_keyword_template_line(&tokens, text, "Creature \u{2014} Human Ninja")
            .expect("a claimed ninjutsu line")
            .expect("a readable ninjutsu line");
    assert_eq!(
        invocation.template.intrinsic,
        Some(KeywordIntrinsic::Ninjutsu)
    );
    assert!(invocation.abilities.is_empty());
    assert_eq!(
        invocation.activation_costs.as_deref(),
        Some(
            "{1}{U}, Reveal this card from your hand, Return an unblocked attacking creature you control to its owner's hand"
        )
    );
    // Without its cost the line is not a ninjutsu line at all.
    assert!(line("Ninjutsu").is_none());

    // CR 702.195a: storied is a static ability of a permanent.
    let text = "Storied";
    let tokens = recognize_oracle_entities(text);
    let failure = recognize_keyword_template_line(&tokens, text, "Sorcery")
        .expect("a claimed storied line")
        .expect_err("a sorcery face has no storied definition");
    assert_eq!(failure.state, "keyword.template.face-kind");
    let permanent = recognize_keyword_template_line(&tokens, text, "Legendary Creature")
        .expect("a claimed storied line")
        .expect("a permanent face reads storied");
    assert_eq!(
        permanent
            .template
            .intrinsic
            .and_then(KeywordIntrinsic::keyword_kind),
        Some("storied")
    );
}

#[test]
fn a_station_reminder_names_the_creature_band_of_an_artifact_face() {
    let read = |text: &str, type_line: &str| {
        let tokens = recognize_oracle_entities(text);
        recognize_keyword_template_line(&tokens, text, type_line).expect("a claimed station line")
    };
    let spacecraft = "Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 8+.)";
    let invocation =
        read(spacecraft, "Artifact \u{2014} Spacecraft").expect("a Spacecraft's station line");
    assert_eq!(invocation.template.canonical_id, "station");
    assert_eq!(invocation.arguments.threshold, Some(8));
    assert_eq!(
        invocation.template.threshold_band,
        Some(KeywordThresholdBand::StationCreature)
    );
    // A Planet's reminder names no power/toughness striation.
    let planet = "Station (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery.)";
    let invocation = read(planet, "Land \u{2014} Planet").expect("a Planet's station line");
    assert_eq!(invocation.arguments.threshold, None);
    // The artifact-creature band is refused on a face without the artifact
    // type, and an artifact face without the reminder leaves it unknown.
    let landed = "Station (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery. It's an artifact creature at 8+.)";
    let failure = read(landed, "Land \u{2014} Planet").expect_err("no artifact face");
    assert_eq!(failure.state, "keyword.template.threshold-band");
    let failure = read("Station", "Artifact \u{2014} Spacecraft").expect_err("no reminder");
    assert_eq!(failure.state, "keyword.template.threshold-band");
    // A rules definition never captures a printed threshold.
    assert!(render_rules_form("at $threshold+").is_err());
    assert!(instantiate("at $threshold+", &KeywordTemplateArguments::default()).is_err());
}

/// The typed cost slot of every row agrees with where its definition writes
/// `$cost`: a row declares `activationCosts` exactly when every `$cost` of
/// its abilities and quoted activation costs opens an activation cost
/// (followed by `:` or `,`). The parser reads only the typed field; this
/// check is the catalog's own consistency proof.
#[test]
fn every_cost_slot_matches_where_the_definition_pays_its_cost() {
    for template in &keyword_template_document().templates {
        let mut occurrences = 0;
        let every_activation = template
            .abilities
            .iter()
            .chain(&template.activation_costs)
            .all(|text| {
                text.match_indices("$cost").all(|(index, placeholder)| {
                    occurrences += 1;
                    matches!(
                        text[index + placeholder.len()..].chars().next(),
                        Some(':' | ',')
                    )
                })
            });
        let pays_activation = template.parameter == KeywordTemplateParameter::ManaCost
            && every_activation
            && occurrences > 0;
        assert_eq!(
            pays_cost_as_activation_costs(template),
            pays_activation,
            "{}: costSlot disagrees with its definition",
            template.canonical_id
        );
    }
    // `Recover—Sacrifice a creature.` pays inside a sentence: no cost slot.
    let text = "Recover\u{2014}Sacrifice a creature.";
    let tokens = recognize_oracle_entities(text);
    if let Some(read) = recognize_keyword_template_line(&tokens, text, "Sorcery") {
        assert!(read.is_err(), "a sentence-paid cost is a mana cost");
    }
}

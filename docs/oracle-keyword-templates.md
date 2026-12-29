# Mots-clés compilés depuis leur définition (C6a)

Ce document décrit le mécanisme qui compile un mot-clé (CR 702) en
instanciant sa définition des règles et en la passant par l'analyseur
ordinaire. Il complète `oracle-compositional-compiler.md` (workflow des
nouveaux mots-clés : définition faisant autorité, expansion typée, politique
d'événement, rejeu) et `oracle-clause-layer.md`.

## Principe

Un mot-clé « macro » (Modular, Fabricate, Battle cry, Outlast…) est défini par
la CR comme un texte de règles ordinaire : « *Modular N* means *This permanent
enters with N +1/+1 counters on it* and *When this permanent is put into a
graveyard from the battlefield, …* ». Au lieu d'écrire à la main le programme
JSON de chaque mot-clé, une ligne de données porte cette définition avec des
emplacements de paramètres. À la compilation :

1. la ligne de mot-clé est reconnue (lexème, paramètre imprimé lu par les
   enfants partagés de nombre et de coût de mana, rappel facultatif validé) ;
2. la définition est instanciée avec le paramètre imprimé ;
3. chaque capacité instanciée est compilée par le **même** analyseur par
   capacité que le texte imprimé, dans le contexte de la face (nom, ligne de
   type, résolution des noms) ;
4. le résultat est une règle `keywordExpansion` qui porte la provenance et les
   règles compilées ; l'adaptateur de cartes jouables l'aplatit.

Le mot-clé hérite ainsi de toutes les capacités de grammaire et d'exécution.
Un mot-clé dont la définition se compose de concepts déjà pris en charge ne
coûte qu'une ligne de données ; une correction de grammaire débloque
automatiquement les mots-clés dont la définition l'utilise.

## Données : `data/ability-catalog/keyword-templates-v1.json`

Schéma `deepdeck-keyword-templates/v1`, versionné avec le catalogue
(`catalogVersion`, `rulesEffectiveDate` identiques à l'index embarqué).

| Champ | Rôle |
|---|---|
| `canonicalId` | identité du catalogue (`ability-catalog-v1.json`, catégorie `keywordAbility`) |
| `templateVersion` | version de la ligne ; à incrémenter si la définition change |
| `lexeme` | nom imprimé, tokenisé par le tokenizer partagé (`For Mirrodin!`) |
| `parameter` | `none`, `count` (N), `manaCost` ([cost]), `countThenManaCost` (N—[cost], CR 702.77a) |
| `rulesClause`, `rulesSection` | clause CR en cache citée (ex. `modular.cr-702-43a`, `702.43a`) |
| `faceSubtype` | sous-type exigé quand la définition nomme la source par lui (`this Equipment`) |
| `abilities` | une capacité Oracle par capacité représentée par le mot-clé |
| `reminders` | rendus de rappel acceptés (sans parenthèses) |
| `intrinsic` | définition sans phrase de la grammaire partagée (`ascend`, `storied`, `readAhead`, `ninjutsu`, `tribute`, `enlist`) ; `abilities` est alors vide et l'expansion typée la réduit en IR ordinaire |
| `activationCosts` | coûts cités de la clause CR d'un intrinsèque activé (`$cost, Reveal this card from your hand, ...`), relus par la séquence de coûts d'activation partagée |
| `faceKind` | type de face exigé quand la CR scinde la définition par face (`permanent`) |
| `thresholdBand` | règle typée que désigne un seuil capturé dans le rappel par `$threshold` (`stationCreature`, CR 722.2b) |

Lignes intrinsèques (lot 6) :

| Mot-clé | CR | IR |
|---|---|---|
| Ascend | 702.131a-b | permanent : `keywordAbility {kind: ascend}` (vérification d'état du moteur) ; éphémère/rituel : `spellAbility` avec l'effet `ascend` (CR 702.131a), même désignation `cityBlessing` |
| Storied | 702.195a | `keywordAbility {kind: storied}` (face permanente) |
| Read ahead | 702.155a-b | `keywordAbility {kind: readAhead}` (face Saga) |
| Tribute | 702.104a-b | `keywordAbility {kind: tribute, count: N}` (face permanente) : l'adversaire choisi à l'entrée peut poser N marqueurs +1/+1 ; le permanent garde le drapeau `tributePaid`, que lit `if tribute was/wasn't paid` |
| Enlist | 702.154a-d | capacité statique `enlistAsAttacks {object, reflexive}` : coût d'attaque facultatif (engager une créature non attaquante), et capacité liée dont X est la force de la créature engagée |
| Ninjutsu | 702.49a, 702.49c | capacité activée depuis la main : coûts relus par la séquence partagée, effet `moveAbilitySourceToBattlefield {tapped, attacking: sameDefenderAs(créature renvoyée)}` |

Myriad (CR 702.116) n'est pas une ligne de modèle : c'est un mot-clé sans
paramètre de la liste partagée (`GrantedKeyword::Myriad`), donc aussi
accordable (`have myriad`, `gains myriad`). Son déclencheur est intrinsèque au
moteur (`crates/deepdeck-engine-runtime/src/engine/myriad.rs`) : un par instance à la déclaration d'attaque.
Sneak (CR 702.190a) est une ligne de `casting_keyword.rs` ; seule une face
d'éphémère a une exécution (coût alternatif conditionné à votre étape de
déclaration des bloqueurs) ; une face de permanent ou de rituel échoue
explicitement (moment de lancement et entrée attaquante absents du moteur).
Bestow (CR 702.103a) est aussi une ligne de `casting_keyword.rs` réduite au
mot-clé d'exécution `bestow` existant (face de créature seulement) ; les
cartes restent bloquées tant que le sujet statique `Enchanted creature` exige
une face d'Aura (`static_continuous.rs`).

Emplacements (définitions et rappels) :

| Emplacement | Rendu |
|---|---|
| `$N` | le nombre imprimé en chiffres (`+$N/+$N`, `loses $N life`) |
| `$Nw` | le nombre en toutes lettres (`two`), jusqu'à vingt |
| `$N{UN|PLUSIEURS}` | accord en nombre : `UN` si N = 1, sinon `PLUSIEURS` |
| `$cost` | le coût de mana tel qu'imprimé |
| `$Nrepeat[TEXTE]` | TEXTE écrit N fois (`{R}{R}` ; forme CR `N TEXTE`) |
| `$Ntimes[TEXTE]` | TEXTE, `twice TEXTE`, `three times TEXTE`… (multiple, rappel de Devour) |
| `$subtypes` | les sous-types de la face, dans l'ordre imprimé (rappels seulement) |
| `$subtypeAlternatives` | les sous-types joints par `and/or` (`Bird and/or Soldier`, rappels seulement) |
| `$threshold` | un seuil de bande imprimé, capturé dans le rappel (`at $threshold+`, rappels seulement) |

Un rappel peut reformuler la définition avec les sous-types de la carte
(Embalm : `a white Zombie Human Warrior`, Amplify : `each Beast card`) : ces
emplacements lisent la ligne de type de la face et sont refusés dans une
définition, qui cite la forme symbolique de la CR (`render_rules_form`
échoue).

L'accord est explicite dans les données parce que la grammaire vérifie le
nombre (`put a +1/+1 counter`, `put two +1/+1 counters`) ; aucune flexion
n'est déduite. Un emplacement inconnu ou sans argument est une erreur, jamais
un blanc.

### Preuve de provenance

`keyword_template_tests.rs` vérifie pour chaque ligne :

- l'identité existe dans le catalogue en cache, catégorie `keywordAbility` ;
- la clause citée existe et sa section correspond ;
- chaque capacité, rendue sous sa forme symbolique de la CR (`N`, `[cost]`,
  branche plurielle), est une **citation exacte** de la clause en cache
  (apostrophes et guillemets typographiques normalisés, casse ignorée,
  point final de citation ignoré) ;
- aucune définition n'est elle-même une ligne de mot-clé (expansion à un seul
  niveau, sans récursion) ;
- chaque définition et chaque rappel s'instancient pour chaque forme de
  paramètre.

## Reconnaissance (`automata/keyword_template.rs`)

```text
Ligne     := LEXÈME Paramètre [ "(" Rappel ")" ]
Paramètre := ε | N | COÛT-DE-MANA | N "—" COÛT-DE-MANA
```

- Revendication structurelle : le lexème en tête **immédiatement** suivi du
  début de son paramètre (fin de ligne ou `(` pour `none`, un nombre, un
  symbole de mana). `Battle cry creatures get…`, `Unleash Shell deals…`,
  `Scavenge the Dead —` ou une liste `Flying, battle cry` ne sont pas
  revendiqués.
- Après revendication, tout échec est explicite (`keyword.template.*`) : compte
  non littéral (`Reinforce X—…`), coût de mana non fixe, rappel étranger
  (`keyword.template.reminder.body`), texte après le rappel, sous-type de face
  manquant (`keyword.template.face-subtype`).
- Le rappel n'a pas de sens de règle (CR 207.2) mais n'est jamais ignoré : il
  doit égaler, token par token, un rendu déclaré instancié avec le paramètre.

## Expansion (`abilities/keyword_template_expansion.rs`, `pipeline.rs`)

Le pipeline prépare chaque capacité (`prepare_ability` : tokens, jetons
nommés, noms de marqueurs, résolution des noms), puis appelle
`expand_keyword_template_line` avec une fermeture qui compile un texte par ce
même chemin, dans la même face. Une partie qui échoue fait échouer le mot-clé :

- échec principal `keyword-template` / `keyword.template.expansion`, couvrant
  la ligne imprimée, nommant le mot-clé, la section CR, la partie instanciée et
  l'état où l'analyseur s'est arrêté ;
- l'échec de la partie est conservé comme preuve candidate
  (`oracle_candidate_machine_failure`).

IR avant aplatissement :

```json
{"kind": "keywordExpansion", "source": {"kind": "self"},
 "keyword": "modular", "parameters": {"N": 2},
 "definition": {"rulesSection": "702.43a", "rulesClause": "modular.cr-702-43a",
                "templateVersion": 1, "catalogVersion": "…", "rulesEffectiveDate": "…"},
 "rules": [RÈGLE, RÈGLE]}
```

`keyword_expansion_rules` (exporté par `deepdeck_oracle::oracle`) rend les
règles jouables : chaque règle compilée, avec les attributs de placement de
l'expansion (`minimumClassLevel`, `roomDoorIndex`…) et un champ
`keywordProvenance` `{keyword, parameters, rulesSection, templateVersion,
part}`. Toute autre règle est rendue inchangée. Le moteur ne connaît pas
`keywordExpansion` : une expansion non aplatie reste non exécutable (échec
fermé). `playable_rules_for_face` (`crates/deepdeck-card-compiler/src/lib.rs`) est le seul point
d'aplatissement.

Chaque instance d'un mot-clé produit ses propres règles : « chaque instance
fonctionne séparément » (CR 702.43b, 702.45b, …) est satisfait sans code.

## Politique d'événement

Un mot-clé qui définit un événement nommé (Exploit : « exploite une
créature », CR 702.110b ; Renown : « devient renommé » ; Evolve : « évolue »)
n'est ajouté que lorsque cet événement est publié par le moteur. Une
définition compilée ne publie pas d'événement du seul fait du mot-clé.

La ligne déclare cette politique (`namedAction`) : le lemme de l'action et
l'action moteur qui l'accomplit (`performedBy: sacrifice`). L'expansion la
recopie dans `keywordProvenance.namedAction`. Quand une règle qui la porte a
fini de se résoudre, `keyword_actions.rs` publie un enregistrement du lemme
pour chaque action de ce type accomplie par son contrôleur pendant la
résolution (sacrifices du journal entre le début et la fin) : sujet = la
source (même si elle s'est sacrifiée elle-même), objet = le permanent
sacrifié. Un déclencheur le lit par un motif générique :

```json
{"kind": "eventPattern", "lemma": "exploit",
 "subject": {"object": {"kind": "self"}},
 "counterpart": {"where": {"kind": "cardTypeContains", "value": "Creature"}}}
```

L'analyseur lit `SOURCE exploits QUERY` par le lemme `exploit` du lexique
des verbes (cadre `ObjectSelection`) et le lecteur de contrepartie partagé.
Restent explicites : un autre sujet que la source (`a creature you control
exploits`), une contrepartie avec contrôleur ou caractéristique numérique.

## Migration des programmes natifs

Une ligne remplace un programme natif seulement si la définition compilée
donne une IR exécutable équivalente, prouvée par test.

| Mot-clé | Décision | Preuve / raison |
|---|---|---|
| Bushido (702.45a) | migré | IR identique à l'ancien programme natif (`keyword_template_fsm.rs`), tests runtime de blocage existants |
| Living weapon (702.92a) | migré | IR identique ; `faceSubtype: Equipment` conserve le refus d'une face non-Équipement |
| Afterlife (702.135a) | migré, correction assumée | la CR dit « put into a graveyard from the battlefield » : `permanentLeftBattlefield` vers le cimetière au lieu de `permanentDied` (créature seulement). Même comportement pour une créature (preuve runtime : deux Esprits volants à la destruction) ; correct aussi pour un permanent non-créature |
| Soulshift (702.46a) | migré, même correction | même événement que la définition CR |
| Toxic (702.164) | natif | pas de définition « means » : capacité statique dont la règle est intrinsèque (CR 702.164c, 120.3) |
| Annihilator (702.86a) | natif | la définition compile en un déclencheur différent du mot-clé intrinsèque `annihilator` du moteur ; équivalence non prouvée |
| Afflict (702.130a) | natif | `defending player` après `becomes blocked` non lié (`player-subject.defending-player`) |
| Riot (702.136a) | natif | choix d'entrée « If you don't, it gains haste » (`ability-frame.entry-replacement.modification`) |
| Echo (702.30a) | natif | condition « came under your control since the beginning of your last upkeep » (`condition.sentence.object.verb`) |
| Cumulative upkeep (702.24a) | natif | paiement « for each age counter » (`selector.predicate.start`) |
| Buyback, Evoke, Offspring | natifs | cadres de coût additionnel/alternatif à la permission (`ability-frame.permission.action`, `effect.start`) |
| Affinity (702.41a) | natif | IR identique pour « artifacts », mais « for each [text] » exige le singulier de la qualité imprimée ; le nœud typé natif l'évite |
| Cascade (`keyword_programs.rs`) | natif | programme moteur paramétré par la valeur de mana capturée au lancement, pas un texte Oracle |
| Fuse (702.102a) | natif intrinsèque | pas de définition « means » ; mot-clé sans paramètre du registre partagé avec son rappel exact, IR `keywordAbility {fuse}` déjà exécutée par `fused_split_definition` (fixture `fuse-keyword.json`) |

## Lignes ajoutées

| Mot-clé | CR | Paramètre | Preuve runtime |
|---|---|---|---|
| Battle cry | 702.91a | — | `accorder_paladin_battle_cry_pumps_each_other_attacker_once` |
| Fabricate | 702.123a | N | `entry_keywords_create_and_attach_or_grow_from_their_definitions` |
| For Mirrodin! | 702.163a | — (`faceSubtype: Equipment`) | idem (jeton Rebel équipé) |
| Job select | 702.182a | — (`faceSubtype: Equipment`) | même IR que For Mirrodin! (jeton Hero) |
| Outlast | 702.107a | [cost] | `outlast_and_reinforce_activate_from_their_definitions_zones` |
| Reinforce | 702.77a | N—[cost] | idem (activation depuis la main seulement) |
| Frenzy | 702.68a | N | motif `becomeUnblocked` existant (famille d'attaque) |
| Exploit | 702.110a | — (`namedAction: exploit`) | `exploit_publishes_its_keyword_action_only_when_a_creature_is_sacrificed` |
| Vanishing | 702.63a | N | `vanishing_removes_a_time_counter_each_upkeep_and_sacrifices_at_the_last` |
| Bloodthirst | 702.54a | N | `bloodthirst_counters_depend_on_damage_dealt_to_an_opponent_this_turn` |
| Modular | 702.43a | N | `modular_moves_the_last_known_counters_of_its_dead_source` (dernière information connue, ci-dessous) |
| Crew | 702.122a | N | `crew_taps_creatures_with_enough_total_power_and_animates_the_vehicle`, `crew_rejects_a_declared_set_below_the_total_power` (coût par force totale, ci-dessous) |

## Coût de force totale (Crew, Saddle, coûts imprimés)

`Tap any number of [other] [untapped] QUERY with total power N or greater`
(CR 702.122a, 702.171a) est une action de coût ordinaire de la séquence de
coûts partagée (`cost.rs`, `recognize_total_power_tap_cost`) : la quantité
`any number of` n'est pas un compte mais une borne agrégée sur l'ensemble
choisi. La requête d'objets partagée est bornée par `with total power` et doit
nommer des permanents du payeur (`you control`) ; `or greater` et `or more`
sont la même borne inférieure ; `or less` échoue explicitement
(`cost.total-power-tap.comparison`). `other` exclut la source.

IR (projection d'activation, `activated_native.rs`) :

```json
{"kind": "tapPermanentsWithTotalPower", "decisionId": "activationCostTapPower0",
 "where": {"kind": "cardTypeContains", "value": "Creature"},
 "minimumPower": {"kind": "integer", "value": 3}, "excludeSource": true}
```

Moteur (`crates/deepdeck-engine-runtime/src/engine/creature_tap_cost.rs`, crochets d'une ligne dans
`mod.rs`) : la déclaration d'activation énumère les ensembles légaux (plus
petits d'abord, dans le budget partagé de déclarations) ; avant tout paiement
l'ensemble déclaré est revérifié (permanents dégagés du payeur, filtre
effectif, source exclue si `other` ou si un `{T}` la dégage, pas de doublon,
pas de source de mana du même paiement, somme des forces courantes ≥ N), puis
chaque permanent est engagé et ses déclencheurs « devient engagé » publiés.
Le mal d'invocation ne restreint pas ce coût (ce n'est pas `{T}`, CR 302.6).
Un coût de résolution ou `unless` n'a pas de schéma pour cette action : échec
explicite. Les coûts imprimés de même forme (`Tap any number of other
untapped creatures you control with total power 4 or greater: …`) composent
sans code (cas frère des fixtures `keyword-template-crew.json`).

Restent explicites : `crews Vehicles as though its power were N greater`
(lemme `crew` absent du lexique des verbes), `crews Vehicles using its
toughness`, `Whenever this Vehicle becomes crewed` (événement CR 702.122e non
publié), `Crew N. Activate only once each turn.`

## Retour de la carte source depuis le cimetière

L'enfant partagé de déplacement de la source (`source_zone_move.rs`) lit
`return this card from your graveyard to the battlefield [tapped]` (CR 110.2 :
sous le contrôle du joueur qui la met en jeu, le contrôleur de la capacité ;
CR 110.5 : engagée). L'IR est le `moveCards` existant (`from` cimetière,
`to.tapped`) ; l'origine cimetière fixe `activationZone: graveyard`. C'est la
première partie d'Unearth et une forme imprimée fréquente (Reassembling
Skeleton, Bloodghast, Drownyard Temple). `attached to …`, `with a finality
counter on it` et `tapped and attacking` restent non lus (échec de la séquence
englobante). Preuves : `graveyard-source-return.json`,
`a_graveyard_activation_returns_its_own_card_to_the_battlefield_tapped`,
`an_untapped_graveyard_return_enters_untapped`.

## Défauts trouvés par les preuves runtime

- `modifyPowerToughness` sur `eachPermanent` lisait son filtre sur la carte
  imprimée : `each other attacking creature` ne correspondait jamais. Le
  filtre est lu par `permanent_matches_effective_filter` (état et
  caractéristiques effectives, CR 608.2h), comme l'exil le faisait déjà. Sans
  changement d'IR : les cartes imprimées concernées étaient déjà « supportées »
  mais sans effet.
- `create … token, then attach this to it` référençait la liaison
  `createdTokens` sans que la création la déclare : l'attachement était sans
  effet (y compris pour l'ancien living weapon natif). Un `attach` dont
  l'objet ou le receveur est le jeton créé fait maintenant lier la création,
  comme les autres consommateurs (`created_tokens_are_next_antecedent`).
  Changement d'IR assumé : ajout de `"bind": "createdTokens"`.

## Dernière information connue des déclencheurs « regard en arrière »

Un déclencheur de la source elle-même publié après son départ du champ de
bataille (`dies`, `is put into a graveyard from the battlefield`, …) lit
l'information de dernier état de cette incarnation (CR 603.10a). La sortie
centrale `capture_pending_source_lki` enregistre déjà la capture de départ
authentifiée (force, endurance, traits de source de dégâts, objet avec ses
marqueurs) pour les capacités en attente ; elle la conserve désormais aussi
par incarnation (`SourceLkiContexts::departed`). `publish_triggered_ability`
la donne à un déclencheur dont la source n'est plus sur le champ de bataille
dans cette incarnation. Les lectures vérifiées de la source (marqueurs,
caractéristiques, source de dégâts) acceptent alors cette capture au lieu
d'échouer : le cas « exécutable à l'admission, refusé à l'exécution » relevé
avec Modular est fermé pour toute carte imprimée de même forme. Une sortie
hors des sorties centrales ne produit pas de capture et garde l'échec
explicite.

## Corrections de grammaire partagée

- **Condition d'entrée antéposée** (Bloodthirst, CR 702.54a) : le lecteur
  partagé `SOURCE enters with N COUNTER counters on it` acceptait déjà une
  condition `if CONDITION` après la modification ; il l'accepte aussi avant
  (`If CONDITION, SOURCE enters with …`), dans le même emplacement unique.
  Deux conditions (avant et après) échouent explicitement.
- **Historique de dégâts d'un adversaire** : `an opponent was dealt damage
  this turn` est un atome `EventHistory` du langage de condition unique
  (participe passé du lemme `deal` lu dans le lexique des verbes). IR :
  `countEventsThisTurn` sur `damageDealt`, relation de joueur `opponentsOf`,
  mesure `amount` (dégâts à un joueur adversaire ce tour, toute source,
  CR 120.3), évalué par le compteur d'historique générique du moteur.

## État des marqueurs (capacité partagée)

- **Possession** : un seul lecteur de quantité de marqueurs (`selector.rs`,
  `recognize_counter_qualifier`) sert les requêtes d'objets (`with three or
  more +1/+1 counters on it`, `with no counters on it`) et les conditions
  `has|had … counter(s) on it`. Le prédicat `HasCounter(CounterPresence)`
  porte le genre de marqueur et des bornes (`a` = au moins 1, `no` = 0, `N or
  more`, `fewer than N`, `N or fewer`). IR : l'atome `hasCounter` existant,
  avec `minimum`/`maximum` seulement quand ils diffèrent de « au moins un »
  (IR existante inchangée). Un compte exact (`three counters`) n'est pas
  revendiqué.
- **Condition intercalée à la publication** (CR 603.4) : le moteur évaluait
  `objectMatchesFilter` comme faux au moment de mettre un déclencheur sur la
  pile (bras manquant dans `condition_value_with_source`) ; tout déclencheur
  admis avec une telle condition ne se déclenchait jamais. Il est maintenant
  évalué par le même évaluateur qu'à la résolution, avec la source et ses
  décisions.
- **Retrait de marqueurs** (CR 122.8) : `remove N KIND counter(s) from
  OBJECT` est l'action de marqueurs de `put … on`, mêmes enfants (quantité,
  nom de marqueur, opérande de permanent), sens `Remove`
  (`CounterChangeDirection`). IR : `removeCounters` du moteur, qui ne retire
  que de l'objet de la capacité avec un compte littéral ; un autre objet
  échoue explicitement. Le coût `Remove … :` avait déjà son lecteur.
- **Dernier marqueur retiré** : `the last KIND counter is removed from
  SOURCE` (participe passif de `remove` du lexique) est l'événement
  `counterRemoved {last: true}` déjà exécuté pour Suspend.
- **Antécédent de la condition intercalée** : quand chaque atome du `if`
  intercalé porte sur la source (`if this permanent has a time counter on
  it`), le `it` du corps désigne la source si l'événement n'en a lié aucun.
- **Source partie** (CR 603.10a) : une condition sur la source d'un
  déclencheur « regard en arrière » lit la capture de départ (objet avec ses
  marqueurs), à la publication comme à la résolution, au lieu de la carte
  imprimée.

## Condition intercalée lue dans le cadre du déclencheur (Evolve)

La condition `if …` d'un déclencheur (CR 603.4) est lue avec
l'environnement de liaison C2 installé : son cadre est celui de l'événement
(`event_frame` : joueur, objet, carte, sort de l'événement), le même que
celui des effets du déclencheur. `that creature's power` y devient donc
`powerOf observedEventObject`, exactement comme dans un effet ; aucun
résolveur n'est dupliqué.

- Atome de phrase partagé `NumericRelation` : `EXPR is greater than |
  less than | equal to EXPR`, où les deux côtés sont des expressions
  numériques ordinaires (propriété d'un objet lié, propriété de la source,
  nombre). Les opérateurs stricts `<`/`>` rejoignent
  `NumericComparisonOperator` (`ir_operator` unique).
- `and/or` est le connecteur de disjonction de la liste contextuelle
  partagée (CR 702.100a : « greater power and/or … toughness »).
- Moteur : la condition est évaluée à la publication par l'évaluateur de
  résolution (`runtime_condition_value`) sur l'objet de pile en attente,
  avec la capture de départ de la source si elle a quitté le champ de
  bataille (CR 603.10a), au lieu de l'évaluateur statique qui ne connaît
  pas l'objet de l'événement.

Combinaisons sans code nouveau débloquées par le même cadre : la condition
d'un déclencheur de mort (`if it had a -1/-1 counter on it`, `if its
toughness was less than 1`) nomme maintenant l'objet de l'événement. Comme
il a quitté le champ de bataille, `objectMatchesFilter` le lit par
l'information de l'enregistrement de mort (CR 603.10a : marqueurs, état de
combat, force/endurance capturés), jamais par la carte dans sa nouvelle zone
(`object_condition.rs`, `LastKnown`). Preuve :
`death_trigger_guards_read_the_dead_creature_through_the_trigger_frame`.

Preuves : `evolve_guard_reads_the_event_object_through_the_trigger_frame`
(carte, condition sœur jamais vue `toughness … less than … power`, quasi
échec `bigger than`) et
`evolve_checks_the_entering_creature_against_its_source_when_it_triggers`
(puissance plus grande, égalité sans publication, endurance seule plus
grande, créature adverse ignorée).

## Comparaison stricte à une caractéristique de la source (Mentor)

La comparaison numérique du sélecteur (`with power …`) accepte les
opérateurs stricts `less than` / `greater than` (le même
`NumericComparisonOperator` que les conditions de phrase) et, comme
opérande droit, une caractéristique de la source (`this creature's power`,
`NumericExpression::ObjectProperty { SourceSelf }`).

- Moteur (`source_bound_operands.rs`) : un domaine de candidats de cible
  lie l'opérande de la source à sa valeur courante (sinon sa dernière
  information connue) quand les cibles sont choisies (déclencheur et
  capacité activée, CR 601.2c) et revérifiées à la résolution (CR 608.2b) ;
  chaque comparateur de candidats compare donc toujours à un entier.
- Ailleurs (statique, comptage), rien ne lie cette valeur : le contrôle de
  support refuse l'opérande (`contains_source_operand`) au lieu de comparer
  à une valeur absente ; la carte reste non exécutable, explicitement.

Preuves : `mentor_compares_the_candidate_with_a_source_characteristic`
(carte, sœur activée `toughness greater than this creature's toughness`,
quasi échec sans opérande) et
`mentor_targets_only_attackers_with_less_power_than_its_source` (seule la
créature attaquante de puissance inférieure est ciblable ; le filtre
statique équivalent n'est pas exécutable).

## Désignations (registre partagé : Renown, Unleash)

`automata/designation.rs` est le registre unique des désignations de
permanent (`monstrous` CR 701.37b, `renowned` CR 702.112b, `suspected`
CR 701.60b). Chaque consommateur le lit, aucun ne liste les mots :

- prédicat d'objet `ObjectPredicate::Designation` (`target renowned
  creature`, `if it isn't renowned`, `if it was renowned` après une mort) →
  `{"kind":"hasDesignation","designation":…}` ;
- condition d'état de la source (`as long as this creature is monstrous`)
  → `sourceFlagSet` ;
- action `OBJECT becomes DESIGNATION` (`it becomes renowned`) →
  `setPermanentFlag`, la moitié désignation de monstruosité (le programme de
  monstruosité lit maintenant le registre). `suspected` n'est donné que par
  l'action suspect, qui accorde aussi ses règles.
- Moteur : `hasDesignation` lit le drapeau du permanent ; l'enregistrement
  de mort capture les drapeaux (`triggeringPermanentFlags`) pour la vue
  « dernière information connue ».

Unleash (CR 702.98a) compose deux capacités partagées :

- `You may have SOURCE enter with …` est le remplacement d'entrée avec
  marqueurs déjà existant, appliqué au choix du contrôleur (décision de
  remplacement générique `chooseWhether`, condition `decisionWas`) ;
  `an additional` est le même placement (les marqueurs s'ajoutent).
- `as long as it has a +1/+1 counter on it` : condition statique de
  possession de marqueurs par la source, lue par le qualificatif de
  marqueurs partagé (`objectMatchesFilter` + `hasCounter`).

Preuves : `designations_come_from_one_registry_for_predicates_conditions_and_actions`,
`unleash_is_an_optional_entry_replacement_and_a_counter_condition` (carte,
sœurs sans code, quasi-échecs) et les preuves runtime
`designations_are_given_once_and_read_by_conditions_selectors_and_last_known_deaths`,
`unleash_lets_its_controller_choose_the_counter_that_stops_it_blocking` ;
la condition de possession compose sans code avec un effet continu sur
d'autres créatures et une restriction d'activation
(`source_counter_possession_gates_statics_and_activations_without_new_code` :
Beastmaster Ascension, Tablet of Compleation).

## Résultat d'une action et compte d'adversaires (Extort, Melee)

Extort (CR 702.101a) : `the [total] [amount of] life lost this way` est une
quantité produite par une action antérieure du même programme (CR 608.2c),
comme `OBJECTS destroyed this way` pour les objets. L'enfant numérique
(`action_result.rs`) note l'action qui la lit (l'index de l'environnement de
liaison) ; la descente du programme (`install_action_result_quantities`)
lie l'action antérieure la plus proche dont la descente est une seule
action `loseLife` de premier niveau (`bind`) et réécrit la lecture en
`boundValue`. Sans producteur, l'échec est explicite
(`lower.action-result.quantity`). Moteur : `loseLife` avec `bind` enregistre
la vie réellement perdue (la perte prévenue n'est pas perdue).

Melee (CR 702.121a) : `for each opponent you attacked [with a creature]
this combat` est un opérande compté (`OpponentCount`) →
`countOpponentsAttackedThisCombat` ; le moteur compte les adversaires
attaqués par les attaquants déclarés du joueur actif pendant ce combat
(attaquer un planeswalker ou une bataille n'est pas attaquer le joueur).
Le `for each` final multiplie désormais aussi le delta signé de
`gets +N/+M` (chaque composante ; zéro reste zéro ; un négatif est
`-1 × count`) : capacité générale, pas propre à Melee.

Preuves : `melee_scales_the_shared_stat_delta_by_an_opponent_count`
(carte, sœurs `-1/-0 … for each Swamp you control` et `draw a card for each
opponent you attacked this combat`, quasi-échec `for each opponent you
control`), `melee_counts_the_opponents_attacked_this_combat` (un, deux
adversaires, planeswalker seul) et
`the_life_lost_this_way_is_the_total_the_earlier_loss_recorded` (2 et
3 joueurs).

## Résultat d'un retrait : `If you can't` et déplacer des marqueurs (Fading, Graft)

`removeCounters` enregistre déjà, par `bind`, l'objet dont il a retiré les
marqueurs (vide s'il n'a pas pu). Deux capacités partagées lisent ce
résultat :

- `If you can't` (CR 609.3) est un atome de condition de phrase
  (`PreviousActionImpossible`). La descente du programme lie l'instruction
  juste avant la condition, qui doit être une seule action de premier
  niveau enregistrant son résultat (`removeCounters`), et produit
  `not(bindingNotEmpty)`. Sans telle action, échec explicite
  (`lower.sentence-condition.previous-action.producer`).
- `move COUNT KIND counter(s) from OBJECT onto OBJECT` (CR 122.5) : le
  verbe `move` du lexique lit exactement les enfants de `remove … from`,
  puis la destination de `put … on` ; il se compose en `removeCounters`
  (avec `bind`) puis `putCounters` conditionné par `bindingNotEmpty` : un
  marqueur non retiré n'est pas posé.
- `the permanent` (CR 702.32a) : une description définie `the NOUN` (domaine
  d'objet ou type de carte) désigne l'antécédent qu'un pronom désignerait,
  par le même résolveur (`recognize_source_reference_with_antecedent`) ;
  sans antécédent, échec explicite. **Changement minimal dans
  `reference.rs` (fichier C2), signalé.**

Preuves : `removal_results_drive_if_you_cant_and_counter_moves` (Fading,
Graft, sœur `remove a charge counter … If you can't, you lose 3 life`,
quasi-échecs `draw a card. If you can't` et `Sacrifice the creature.`),
`fading_sacrifices_when_it_cannot_remove_a_fade_counter`,
`graft_moves_a_counter_only_when_it_could_be_removed`.

## Mots-clés en attente (raison mesurée)

Ces lignes sont dans le catalogue : la ligne de mot-clé est lue et sa
définition compilée, et l'échec nomme la partie et l'état de la grammaire
partagée qui manque (`keyword.template.expansion`, preuve candidate). Une
correction de cette grammaire débloque le mot-clé sans code de plus.
Lignes du corpus (toutes cartes) par état d'arrêt de la définition :

| Mot-clé | Lignes | Arrêt de la définition |
|---|---|---|
| Training | 11 | `event.source.verb` (`this creature and at least one other … attack`) |
| Increment | 10 | `condition.sentence.atom-kind` (mana dépensée pour le sort) |
| Dethrone | 9 | `trigger.envelope.separator` (`attacks the player with the most life`) |
| Rampage | 9 | débloqué au lot 13 (`beyond the first`, ci-dessous) |
| Ingest | 9 | `effect.start` (`that player exiles the top card`) |
| Provoke | 8 | `choose.verb` |
| Decayed | 1 | `lower.delayed.object-references` (`sacrifice it at end of combat`) |
| Unearth | 57 | `effect.move-source.return.destination` résolu ; reste l'antécédent `It gains haste` après un retour de la source et `If it would leave the battlefield, exile it instead…` |
| Backup | 26 | débloqué (24/26) : `that's another creature` (identité `isAnchor` niée) et `the non-backup abilities of this creature printed below this one` (capacités imprimées en dessous, résolues à la composition de la carte) ; restent `Backup 1, backup 1, backup 1` (`keyword.template.complete`) et un rappel ancien (`enters the battlefield`) |
| Encore | 26 | `sequence.for-each-player.body` (copie par adversaire qui attaque ce joueur) |
| Saddle | 34 | effet `becomes saddled until end of turn` (désignation à durée) ; le coût est celui de Crew |
| Devour | 19 | `ability-frame.entry-replacement.modification` (`As this object enters, you may sacrifice …`) |
| Firebending | 18 | débloqué au lot 13 (rétention jusqu'à la fin du combat) ; `Firebending X, where X is …` reste refusé (`numeric.atom.complete`) |
| Squad | 14 | débloqué au lot 13 (coût additionnel répétable) ; `Squad—[coût non mana]` reste refusé |
| Transmute | 14 | `selector.search-card.basic-land-type` (`with the same mana value as the discarded card`) |
| Enlist | 15 | `ability-frame.static.subject` (`As this creature attacks, you may tap …`) |
| Ravenous | 12 | `binding.x-value.source` (X du sort d'un permanent, CR 107.3m) |
| Amplify | 9 | `ability-frame.entry-replacement.modification` (révélation à l'entrée) |

Cinq lignes échouent sur un rappel de libellé ancien ou rare (`one fade
counter`, `enters the battlefield`, enchantement/terrain) : échec explicite
`keyword.template.reminder.body`.

Les rappels de ces lignes sont déjà validés (texte imprimé du corpus :
Unearth 49/51, Encore 25/25, Devour 19/19, Backup 23/24, Saddle 24/24,
Embalm 14/14, Eternalize 10/11, Transmute 13/14, Firebending 16/16) : seule la
définition reste à compiler, et chaque correction de la grammaire partagée
nommée ci-dessus débloque le mot-clé sans code de plus.

Embalm, Eternalize et Scavenge sont débloqués (lot 7, ci-dessous). Non
ajoutés : Myriad
(programme moteur historique `resolveMyriad`), Champion (paramètre « an
[object] »), Double team (`conjure`).

Hors périmètre (mécanismes moteur nouveaux), cartes bloquées seulement par
eux : Madness 39, Partner 32 (règle de construction), Start your engines! 29,
Power-up 28, Visit 25, Exhaust 23, Spree 21, Ninjutsu 14, Sneak 14, Escape 12,
Banding 10, Blitz 9, Phasing 7.

## Lot 7 : liste d'exceptions de copie, objets payés en coût, Station

### Exceptions de copie (Embalm, Eternalize)

`copy_exception.rs` est le lecteur unique des exceptions de copie (jeton,
entrée comme copie, copie sur la pile). Il lit maintenant :

- la liste sérielle `A, B, and C` (CR 702.128a : `except it's white, it has
  no mana cost, and it's a Zombie in addition to its other types`). Les
  éléments après une virgule nue sont tentatifs : seul le `and` final les
  engage ; sans lui (ou si un élément tentatif est illisible), la liste
  s'arrête avant la virgule, qui reste le séparateur de la phrase englobante ;
- `has no mana cost` (CR 707.9b, 202.1b) → exception `removeManaCost` ; le
  moteur vide le coût de mana copiable (`token_creation.rs`), la valeur de
  mana devient 0 (CR 202.3a). L'entrée comme copie n'applique pas cette
  exception : échec explicite `replacement.entry-frame.copy-exception.runtime` ;
- `it's a 1/1` : l'article appartient à la force/endurance ; un article devant
  une couleur seule exige toujours ses noms de type ;
- `in addition to its other creature types` : forme additive admise seulement
  si chaque nom ajouté est un sous-type de créature
  (`token.copy.except.retention.creature-types`).

Un élément hors de la liste typée (`except it's legendary`) échoue
explicitement (`token.copy.except.complement`). Combinaison inédite sans
code de mot-clé : `except it's a 1/1 and it's a Spirit in addition to its
other types` sur une copie imprimée.

### Objets payés en coût (`cost_paid_object.rs`)

Une lecture numérique d'un objet payé en coût reste symbolique pendant
l'analyse et est liée après composition de la carte
(`contextual_binding.rs`), y compris dans les règles d'une expansion de
mot-clé (chaque partie ne lit que ses propres coûts) :

| Texte | Producteur | IR |
|---|---|---|
| `the sacrificed NOUN's power/toughness` | coût `sacrificePermanent` unique (ou coût additionnel du même sort) | `decisionResult sacrificedPermanent*` + `bindPowerAs`/`bindToughnessAs` |
| `the tapped NOUN's power` (CR 702.184a) | coût `tap` unique d'un permanent choisi | `decisionResult tappedPermanentPower` + `bindPowerAs` sur ce coût |
| `the power of the card you exiled` (CR 702.97a) | coût `exileSource` unique de la source | réécrit en `powerOf self` (la carte exilée garde ses caractéristiques) |

`the tapped NOUN's toughness` est refusé (`numeric.cost-object.tapped-property`) :
le coût d'engagement du moteur n'enregistre que la force. Sans producteur
unique : `binding.sacrificed-cost-object.source`,
`binding.exiled-source-card.source` ou `binding.cost-object.source`
(expansion). Transmute (`the same mana value as the discarded card`) reste
bloqué dans le sélecteur de recherche (`selector.search-card.basic-land-type`).

### Station (CR 702.184a, 722.2b)

Ligne `station` sans paramètre, `faceKind: permanent` : la définition
`Tap another untapped creature you control: Put a number of charge counters
on this permanent equal to the tapped creature's power. Activate only as a
sorcery.` compose le coût d'engagement d'une autre créature, la lecture
`the tapped creature's power` et le moment de rituel ; aucun code propre au
mot-clé. Le programme historique `stationCreaturePower`
(`resolveTriggeredInstruction`) n'est produit par aucun analyseur : seul le
test moteur `station_requires_an_untapped_creature_and_unlocks_adagias_copy_ability`
le cite encore ; la ligne le remplace pour toute carte.

Le texte Oracle omet la case de force/endurance d'une carte à station ; le
rappel `It's an artifact creature at N+.` est la seule preuve Oracle de la
strie qui la porte. `$threshold` capture N et `thresholdBand:
stationCreature` ajoute une capacité statique de la source, `addCardType
Creature`, sous la porte `counterRange {charge, minimum: N}` de
`band_gate.rs` (même lecteur moteur que les bandes de niveau). La force et
l'endurance de base sont celles imprimées de la carte (sa seule case P/T).
Une face d'artefact sans rappel laisse cette strie inconnue : échec explicite
`keyword.template.threshold-band` (U.S.S. Discovery, Monoist Gravliner…) ;
une phrase de créature-artefact sur une face non-artefact aussi. Une
Planète (terrain) sans case P/T n'a pas de bande de créature.

Preuves : fixtures `keyword-template-batch7.json` (Borg Scout Sphere, Lumen-
Class Frigate, Kavaron, Sacred Cat, Champion of Wits, Deadbridge Goliath,
sœurs imprimées et quasi-échecs), test d'analyse
`a_station_reminder_names_the_creature_band_of_an_artifact_face`, tests
moteur `keyword_template_batch7_runtime.rs` (station jusqu'à l'ouverture de
la bande de créature, jeton embaumé blanc sans coût de mana, jeton
éternalisé 4/4 noir, compteurs de scavenge égaux à la force de la carte
exilée).

Restent hors de ce lot (raison mesurée) : Devour et Amplify (le moteur n'a
pas de choix de permanents à sacrifier ni de révélation dans un remplacement
d'entrée), Squad et Multikicker (le moteur refuse un coût additionnel
`repeatable` hors Replicate), Encore (exigence d'attaque contre un joueur
désigné absente du moteur), Miracle (aucun producteur de
`miraclePermission` à la pioche), Rampage (`beyond the first` exige un
plancher à 0 que les évaluateurs numériques ne partagent pas), Gift
(condition `the gift was promised` non typée), Dethrone et Training
(prédicats d'événement d'attaque).

## Lot 10 : coûts alternatifs depuis une zone, Reconfigure, listes à points-virgules

Lignes de `casting_keyword.rs` (lecture partagée lexème / paramètre / rappel
validé) réduites par `alternative_cost_native.rs` au mot-clé d'exécution que
le moteur exécute (`crates/deepdeck-engine-runtime/src/engine/keyword_programs.rs`) :

| Mot-clé | CR | IR | Exécution |
|---|---|---|---|
| Madness | 702.35a-b | `madness {cost: payMana}` | toute défausse depuis une main passe par `prepare_discard_destination` : la carte est exilée (`graveyardDestinationReplaced {replacement: madness}`) ; le déclencheur lié compose `castOneCard {alternativeCost: madness}` puis `moveCards` exil → cimetière du propriétaire si la carte n'a pas été lancée |
| Aftermath | 702.127a | `aftermath` (sur la moitié qui le porte) | route `Aftermath` depuis le cimetière ; légalité partagée : cette moitié seulement depuis un cimetière, l'autre moitié seulement par une autre route ; `exileOnLeaveStack` sur un lancement depuis le cimetière |
| Disturb | 702.146a-b | `disturb {cost: payMana}` | source de lancement « face arrière » pour chaque carte du cimetière ; coût alternatif `disturb` ; la carte est sur la pile face arrière et se résout transformée ; valeur de mana de la face avant (CR 712.8e) |
| Casualty N | 702.153a-b | `casualty {minimumPower}` (éphémère/rituel) | déclaration `casualtySacrifice:i` par instance, sacrifice au paiement, une copie par instance payée (nouvelles cibles permises) |

Le coût alternatif d'un lancement pendant la résolution (`castOneCard.alternativeCost`,
CR 118.9) est une permission temporaire lue par le constructeur d'actions de
lancement ; elle ne sert qu'aux cartes offertes par cet effet.

Ligne de modèle `reconfigure` (paramètre `manaCost`, CR 702.151a) : les deux
capacités activées citées se compilent par l'analyseur partagé. La règle
CR 702.151b est intrinsèque au moteur : un Équipement attaché dont une règle
porte la provenance `reconfigure` n'est pas une créature.

La liste partagée de mots-clés accepte `;` comme séparateur quand un autre
atome de mot-clé suit (`Flying; fear`).

Limites mesurées : la défausse payée par retrace / jump-start garde le
cimetière (pas de déclencheur de madness à ce point du lancement) ; une
`Ward—[coût non mana]` (défausse, sacrifice) a une exécution mais son nœud
(`KeywordAtomNode::Ward`) traverse des fichiers d'autres thèmes ;
Champion, Miracle, Sneak hors éphémère et Morph à coût non mana
restent bloqués (voir le rapport du lot ; Hideaway : section dédiée).

## Lot 13 : enregistrement des paiements, rétention de combat, « beyond the first »

### Kicker, multikicker et l'enregistrement des coups de pied (CR 702.33)

La ligne de mot-clé Kicker partagée (`keyword.rs`, `keyword_native.rs`) lit
aussi `Kicker [coût 1] and/or [coût 2]` (CR 702.33f, IR `kicker {costs}`) et
`Multikicker [coût]` (CR 702.33c, IR `kicker {cost, repeatable: true}`), avec
leur rappel validé (`any number of times` exigé pour la seule forme
multikicker ; quasi-échec `keyword.kicker.reminder.repetition`).

Moteur (`casting_cost.rs`) : le booléen `MarkKicked` est remplacé par un
enregistrement `KickRecord {count, costs}` déduit de la déclaration
(`kicked`, `kickerPaid:COÛT`, `kickCount` pour les répétitions du
multikicker). Le permanent en garde la trace (`kicked`, seuils
`kickCount:N`, `kickerPaid:COÛT`). La déclaration du multikicker énumère
0..N répétitions selon le budget de mana ; chaque répétition ajoute le coût
au total (CR 601.2f). Les crochets de `mod.rs` sont d'une ligne.

Langage partagé (`automata/cast_payment_record.rs`) :

| Texte | IR |
|---|---|
| `for each time it was kicked`, `the number of times this spell was kicked` | `kickCount {spell: self}` |
| `if it was kicked twice`, `kicked N times` | `compare(kickCount, >=, 2)` |
| `if it was kicked with its {R} kicker` | `compare(kickCount {cost: "{R}"}, >=, 1)` |
| `for each time its squad cost was paid` | `additionalCostPaymentCount {spell: self}` |
| `if its squad cost was paid` | `compare(additionalCostPaymentCount, >=, 1)` |

Aucune nouvelle sorte de condition : chaque condition est la comparaison
partagée de la quantité. `it was kicked` sans complément reste le fait de
lancement existant. La composition de carte (`card_composition.rs`) refuse
un lecteur sans producteur sur la même face (CR 607.2, 702.33g) :
`composition.kick-record.producer`, `composition.kick-record.cost`,
`composition.additional-cost-record.producer` ; une quantité n'est jamais
lue comme zéro faute d'enregistrement.

### Coût additionnel répétable (Squad, CR 702.157a)

`As an additional cost to cast this spell, you may pay [cost] any number of
times.` est le cadre de coût additionnel partagé avec `any number of times`
(une seule branche facultative de mana ; sinon `additional-cost.repetition`).
IR : décision `chooseNumber additionalCostRepetitions` et coût
`repeat {times, costs}` ; le moteur répète les paiements de mana et le
permanent garde `additionalCostPaid:N`. La seconde partie de la définition
compose la condition et le `for each` ci-dessus avec la copie de jeton
existante.

### État d'entrée : mots-clés et `for each`

L'état d'entrée partagé (`entry_frame.rs`) lit `[and] with GRANT [and
GRANT]`, où GRANT est un mot-clé (lecteur partagé des mots-clés sans
paramètre) ou une capacité citée (compilateur partagé des citations) (CR
614.1c ; IR `grantEnteringKeywords` / `grantEnteringAbilities`,
`crates/deepdeck-engine-runtime/src/engine/entering_keywords.rs`), et un `for each COUNTABLE` après un seul
genre de marqueur. Débloque la famille `If this creature was kicked, it
enters with ... and with haste` (Kavu Titan, Voidpouncer, Cetavolver) et les
Volvers (`and with "Pay 3 life: Regenerate this creature."`). Un rappel
après le mot-clé (Duskwalker) reste explicite.

### Firebending (CR 702.189a)

Le cavalier de rétention de mana lit `Until end of combat` comme
`Until end of turn` ; IR `retainedUntilEndOfCombat`. Moteur
(`mana_retention.rs`) : l'unité survit à une fin d'étape tant que l'étape
suivante est une étape de combat (CR 506.1).

### Rampage (CR 702.23a)

`for each COUNTABLE beyond the first` (`for_each_count.rs`) compose
l'arithmétique partagée et le maximum partagé : `maximum(count - 1, 0)`.
Débloque aussi les textes imprimés (Johtull Wurm, Jungle Wurm). Une autre
borne (`beyond the second`) échoue explicitement
(`numeric.for-each.beyond-the-first`).

### Sort lancé « kicked » (CR 702.33d)

`Whenever you cast a kicked spell` : la désignation partagée `kicked`
(`designation.rs`) admet aussi le domaine des sorts ; le filtre d'un
événement de lancement (`cast_events.rs`, `cast_spell_filter_supported`)
lit l'enregistrement du sort lancé (`KickRecord`). Les autres désignations
restent des permanents (quasi-échec `a renowned spell`). `Spend this mana
only to cast kicked spells` et `the number of times that spell was kicked`
(sort observé) restent explicites.

Preuves : fixtures `keyword-template-batch13.json` (carte exacte, sœur,
quasi-échec par ligne), unités `cast_payment_record_tests.rs`, runtime
`keyword_template_batch13_runtime.rs` (calice payé trois fois : trois
marqueurs ; Squad payé deux fois : deux copies ; Battlemage : seule la
capacité du coût payé se déclenche ; Kavu Titan : marqueurs et piétinement ;
mana de firebending conservé jusqu'à la fin du combat ; rampage).

## Hideaway (CR 702.75a)

Ligne de modèle `hideaway` (paramètre `count`, `faceKind: permanent`) : la
définition reprend les deux premières phrases de CR 702.75a et se compile par
l'analyseur partagé, sans code de production propre au mot-clé :
`lookAtTopCards` (N), `chooseCards` (exactement un), `moveCards` vers l'exil
face cachée, puis `moveCards` du reste au fond de la bibliothèque dans un
ordre aléatoire. Les rappels acceptés nomment la face (`this land`,
`enchantment`, `artifact`, `creature`) avec N en toutes lettres.

`the exiled card` d'une autre capacité de la face est la lecture liée
existante (`cardsExiledWithSource {link: pair}`, CR 607.2a) : la composition
de carte marque l'exil de l'expansion (`linkToSource`). `You may play the
exiled card without paying its mana cost` est `castAnyNumber
{withoutPayingManaCost, playLands}` ; un terrain se joue comme jeu de terrain
du tour, seulement s'il en reste un (CR 305.2a-b).

La troisième phrase (« The exiled card gains 'The player who controls the
permanent that exiled this card may look at this card in the exile zone.' »)
n'est pas une phrase de la grammaire partagée. Le moteur applique la règle
générale CR 406.3 : une carte exilée face cachée depuis une bibliothèque
garde la connaissance de chaque joueur qui l'y avait regardée
(`knownLibraryCards` → `knownHiddenCard`, `hidden_visibility.rs`). La
projection de session (`src/http.rs`) masque toute carte exilée face cachée
à un joueur sans cette autorisation (`GameState::exiled_card_visible_to`).
Limite : un nouveau contrôleur du permanent (changement de contrôle) ne
reçoit pas l'autorisation.

Correctif partagé révélé par Fight Rigging : le prédicat d'état de permanent
(`permanent_state_matches`) comparait la force/endurance imprimée ; une
comparaison `powerOf|toughnessOf candidate` à un entier lit maintenant la
valeur courante (marqueurs et modifications, CR 208.1, 613.4) et refuse un
non-créature (CR 208.3). Tous les comptages `countPermanents` en profitent.

Preuves : fixtures `hideaway-keyword.json` (Spinerock Knoll, Mosswort Bridge,
Fight Rigging exacts ; Watcher for Tomorrow, Clive's Hideaway, Shelldock Isle
sœurs ; combinaison inédite Hideaway 3 + sacrifice + total de vie ;
quasi-échecs sans N, rappel face visible, rappel au mauvais N, lecteur sans
producteur, éphémère ; lacune connue Evercoat Ursine `Hideaway 3, hideaway 3`),
runtime `hideaway_runtime.rs` (exil face cachée et fond de bibliothèque,
ordre aléatoire, 7 dégâts à un adversaire atteints/non, force totale 10
atteinte/non, terrain caché joué selon le jeu de terrain restant, Fight
Rigging à force 7/6), projection `src/http_projection_tests.rs`.

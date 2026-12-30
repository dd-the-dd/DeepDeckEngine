//! Whether a mana cost can be paid, answered exactly instead of by trying
//! activations one after the other.
//!
//! A cost is a list of needs (`{W}`, `{G/U}`, `{2}`, ...) and each mana unit
//! serves one of them. The needs left are all that matters: two ways of
//! using the same sources that leave the same needs are one. Sources that
//! cost no mana can be activated first, so their order is nothing to look
//! at; one that costs mana (a filter) is read backwards in time, from the
//! cost to be paid: what it makes serves the needs of what comes later, and
//! its own cost becomes a need of what came before.
//!
//! The answer reads the outputs the sources have now. It proves that nothing
//! pays only where no activation can add a producer or enlarge an output
//! (`OrderedManaState::closed_production`). A payment it finds is played on
//! the real worlds before it is given (`GameEngine::played_payment`).
use super::mana_postcost_ordered::OrderedManaState;
use super::*;

/// Beyond this many partial answers the solver gives none. Their number grows
/// with the cost and with the kinds of filters, not with the sources or
/// their orders: no board of cards comes near it.
const MOST_PARTIAL_ANSWERS: usize = 200_000;
/// The same for the order that feeds the filters of a payment found.
const MOST_PARTIAL_ORDERS: usize = 20_000;

/// A mana unit: its symbol, and whether a snow source made it.
type Unit = (String, bool);
/// How many units each slot still needs.
type Needs = Vec<u32>;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Slot {
    Symbol(String),
    Snow,
    Hybrid(Vec<String>),
    /// Life pays what mana does not (CR 107.4f).
    Phyrexian(String),
    Any,
    /// A permanent tapped for the cost of a mana ability (`Crew`): the
    /// `usize` is the group it is chosen among.
    Seat(usize),
}

/// What a permanent tapped for a group gives: no mana, and nothing else
/// takes it.
fn seat(group: usize) -> Unit {
    (format!("seat:{group}"), false)
}

impl Slot {
    fn takes(&self, (symbol, snow): &Unit) -> bool {
        match self {
            Self::Symbol(needed) | Self::Phyrexian(needed) => needed == symbol,
            Self::Hybrid(options) => options.contains(symbol),
            Self::Snow => *snow,
            Self::Any => !symbol.starts_with("seat:"),
            Self::Seat(group) => *symbol == seat(*group).0,
        }
    }
}

/// The kinds of needs of some costs.
struct Slots(Vec<Slot>);

impl Slots {
    fn of<'a>(costs: impl Iterator<Item = &'a ManaRequirement>) -> Self {
        let mut slots = BTreeSet::new();
        for cost in costs {
            slots.extend(Self::counted(cost).into_iter().map(|(slot, _)| slot));
        }
        Self(slots.into_iter().collect())
    }

    fn counted(cost: &ManaRequirement) -> Vec<(Slot, u32)> {
        let some = |amount: i32| u32::try_from(amount).ok().filter(|amount| *amount > 0);
        let mut counted = Vec::new();
        for (symbol, amount) in &cost.colored {
            counted.extend(some(*amount).map(|amount| (Slot::Symbol(symbol.clone()), amount)));
        }
        for (symbol, amount) in &cost.phyrexian {
            counted.extend(some(*amount).map(|amount| (Slot::Phyrexian(symbol.clone()), amount)));
        }
        for options in &cost.hybrid {
            let mut options = options.clone();
            options.sort();
            counted.push((Slot::Hybrid(options), 1));
        }
        counted.extend(some(cost.snow).map(|amount| (Slot::Snow, amount)));
        counted.extend(some(cost.generic).map(|amount| (Slot::Any, amount)));
        counted
    }

    /// `needs`, and what activating `output` costs.
    fn with_cost(&self, needs: &Needs, output: &Output) -> Needs {
        let mut needs = needs
            .iter()
            .zip(self.needs(&output.choice.activation_requirement))
            .map(|(needs, cost)| needs + cost)
            .collect::<Needs>();
        if let Some((group, count)) = output.seats {
            let index = self.0.binary_search(&Slot::Seat(group));
            needs[index.expect("a slot of the groups")] += count;
        }
        needs
    }

    fn needs(&self, cost: &ManaRequirement) -> Needs {
        let mut needs = vec![0; self.0.len()];
        for (slot, amount) in Self::counted(cost) {
            let index = self.0.binary_search(&slot).expect("a slot of the costs");
            needs[index] += amount;
        }
        needs
    }

    /// The needs one unit can leave. It is wasted only when nothing takes it,
    /// and an ordinary unit serves the need of its own symbol first: only its
    /// equals can serve that one, and they can serve all it could.
    fn serve(&self, needs: &Needs, unit: &Unit) -> Vec<Needs> {
        let served = |index: usize| {
            let mut left = needs.clone();
            left[index] -= 1;
            left
        };
        let taking = (0..needs.len())
            .filter(|index| needs[*index] > 0 && self.0[*index].takes(unit))
            .collect::<Vec<_>>();
        if taking.is_empty() {
            return vec![needs.clone()];
        }
        if !unit.1
            && let Some(own) = taking
                .iter()
                .find(|index| matches!(self.0[**index], Slot::Symbol(_)))
        {
            return vec![served(*own)];
        }
        taking.into_iter().map(served).collect()
    }

    fn serve_all(&self, needs: &Needs, units: &[Unit]) -> BTreeSet<Needs> {
        let mut reached = BTreeSet::from([needs.clone()]);
        for unit in units {
            reached = reached
                .iter()
                .flat_map(|needs| self.serve(needs, unit))
                .collect();
        }
        reached
    }

    /// The life that pays what is left, `None` when life cannot.
    fn life(&self, needs: &Needs) -> Option<i32> {
        let mut life = 0_i32;
        for (slot, amount) in self.0.iter().zip(needs) {
            match slot {
                Slot::Phyrexian(_) => {
                    life = life.saturating_add(i32::try_from(*amount).ok()?.saturating_mul(2));
                }
                _ if *amount > 0 => return None,
                _ => {}
            }
        }
        Some(life)
    }
}

/// The least life that pays `cost` with these units, out of `life`; `None`
/// when they do not pay it.
pub(in crate::engine) fn least_life_payment(
    units: &[Unit],
    cost: &ManaRequirement,
    life: i32,
) -> Option<i32> {
    if life < 0 {
        return None;
    }
    let positive = |amount: i32| usize::try_from(amount).unwrap_or(0);
    let colored = cost
        .colored
        .values()
        .map(|amount| positive(*amount))
        .sum::<usize>();
    let mandatory = colored + positive(cost.generic) + positive(cost.snow) + cost.hybrid.len();
    if units.len() < mandatory
        || cost.colored.iter().any(|(needed, amount)| {
            units.iter().filter(|(symbol, _)| symbol == needed).count() < positive(*amount)
        })
    {
        return None;
    }
    if cost.snow <= 0
        && cost.hybrid.is_empty()
        && cost.phyrexian.values().all(|amount| *amount <= 0)
    {
        return Some(0);
    }
    let slots = Slots::of(std::iter::once(cost));
    slots
        .serve_all(&slots.needs(cost), units)
        .iter()
        .filter_map(|needs| slots.life(needs))
        .min()
        .filter(|paid| *paid <= life)
}

/// One output of a source.
#[derive(Clone, Debug, PartialEq)]
struct Output {
    choice: ManaChoice,
    units: Vec<Unit>,
    /// What activating it uses up (see `Label::price`).
    price: u64,
    /// The permanents its cost taps besides its source, and their group.
    seats: Option<(usize, u32)>,
    /// It makes no mana: its source is tapped for the cost of another.
    fills: Option<usize>,
}

/// One permanent tapped.
const ONE_TAP: u64 = 100;

impl Output {
    /// `tier`: see `mana_payment::mana_cost_tier`.
    fn of(choice: &ManaChoice, tier: u8) -> Self {
        Self {
            choice: choice.clone(),
            units: units_of(choice),
            price: match tier {
                0 => ONE_TAP,
                1 => 1_000 * ONE_TAP,
                _ => 1_000_000 * ONE_TAP,
            },
            seats: None,
            fills: None,
        }
    }
}

/// A source, activated at most once.
#[derive(Clone)]
struct Source {
    id: String,
    outputs: Vec<Output>,
}

/// One activation of a payment found.
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub(super) source_id: String,
    pub(super) choice: ManaChoice,
    /// The permanents tapped for its cost, its source aside.
    pub(super) taps: Vec<String>,
}

enum Solved {
    Unpayable,
    /// The activations in an order that feeds the filters, if each of them
    /// is paid with the units meant for it.
    Payable(Vec<Step>),
    TooMany,
}

/// One way to reach some needs.
#[derive(Clone, Copy)]
struct Label {
    life: i32,
    /// What it uses up: sources that sacrifice themselves or cost mana, then
    /// life and side effects, then activations.
    price: u64,
    /// Its last step in `Solver::steps`.
    step: usize,
}

type Reached = BTreeMap<Needs, Vec<Label>>;

/// Who makes a step: a source of its own, or one of a class of filters.
#[derive(Clone, Copy)]
enum Maker {
    Source(usize),
    Class(usize),
}

struct Solver {
    slots: Slots,
    life: i32,
    steps: Vec<Option<(usize, Maker, usize)>>,
}

impl Solver {
    /// Keeps `label` unless a known way to the same needs is as good.
    fn admit(labels: &mut Vec<Label>, label: Label) {
        if labels
            .iter()
            .any(|known| known.life <= label.life && known.price <= label.price)
        {
            return;
        }
        labels.retain(|known| known.life < label.life || known.price < label.price);
        labels.push(label);
    }

    fn step(
        &mut self,
        reached: &mut Reached,
        needs: Needs,
        from: Label,
        maker: Maker,
        index: usize,
        output: &Output,
    ) {
        let life = from.life.saturating_add(output.choice.life_cost.max(0));
        let price = from.price.saturating_add(output.price);
        let labels = reached.entry(needs).or_default();
        if life > self.life
            || labels
                .iter()
                .any(|known| known.life <= life && known.price <= price)
        {
            return;
        }
        self.steps.push(Some((from.step, maker, index)));
        Self::admit(
            labels,
            Label {
                life,
                price,
                step: self.steps.len() - 1,
            },
        );
    }

    /// `reached`, and all that one more source without a mana cost reaches.
    fn after_free<'o>(
        &mut self,
        reached: Reached,
        maker: Maker,
        outputs: impl Iterator<Item = (usize, &'o Output)>,
    ) -> Reached {
        let mut after = reached.clone();
        for (index, output) in outputs {
            for (needs, labels) in &reached {
                for left in self.slots.serve_all(needs, &output.units) {
                    if left == *needs {
                        continue;
                    }
                    for label in labels {
                        self.step(&mut after, left.clone(), *label, maker, index, output);
                    }
                }
            }
        }
        after.retain(|_, labels| !labels.is_empty());
        after
    }

    fn join(into: &mut Reached, reached: Reached) {
        for (needs, labels) in reached {
            let known = into.entry(needs).or_default();
            for label in labels {
                Self::admit(known, label);
            }
        }
    }

    fn too_many(&self) -> bool {
        self.steps.len() > MOST_PARTIAL_ANSWERS
    }
}

fn pays_mana(output: &Output) -> bool {
    !output.choice.activation_requirement.is_empty()
}

/// The cheapest way for `sources`, each used at most once, and the units of
/// the `pool` to pay `cost` out of `life`. With `free_filters` the filters
/// cost nothing: what cannot be paid then cannot be paid at all.
fn solve(
    cost: &ManaRequirement,
    pool: &[Unit],
    life: i32,
    sources: &[Source],
    free_filters: bool,
    begun: Option<&Output>,
) -> Solved {
    let filter = |output: &Output| !free_filters && (pays_mana(output) || output.seats.is_some());
    let mut slots = Slots::of(
        std::iter::once(cost).chain(
            sources
                .iter()
                .flat_map(|source| &source.outputs)
                .filter(|output| filter(output))
                .map(|output| &output.choice.activation_requirement),
        ),
    );
    let groups = sources
        .iter()
        .flat_map(|source| &source.outputs)
        .chain(begun)
        .filter_map(|output| output.seats)
        .map(|(group, _)| Slot::Seat(group))
        .collect::<BTreeSet<_>>();
    slots.0.extend(groups);
    slots.0.sort();
    let first = slots.needs(cost);
    // With an activation already chosen, what it leaves to pay.
    let first = match begun {
        None => BTreeSet::from([first]),
        Some(output) => slots
            .serve_all(&first, &output.units)
            .into_iter()
            .filter(|left| *left != first)
            .map(|left| slots.with_cost(&left, output))
            .collect(),
    };
    let mut solver = Solver {
        slots,
        life,
        steps: vec![None],
    };
    let nothing = Label {
        life: 0,
        price: 0,
        step: 0,
    };
    // Sources with a filter, those that do the same together.
    let mut classes = Vec::<Vec<usize>>::new();
    let mut free = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        if !source.outputs.iter().any(filter) {
            free.push(index);
        } else if let Some(class) = classes
            .iter_mut()
            .find(|class| sources[class[0]].outputs == source.outputs)
        {
            class.push(index);
        } else {
            classes.push(vec![index]);
        }
    }
    // Backwards in time: the last filter activated first. `used` counts the
    // filters of each class.
    let mut level = BTreeMap::from([(
        vec![0_usize; classes.len()],
        first
            .into_iter()
            .map(|first| (first, vec![nothing]))
            .collect::<Reached>(),
    )]);
    let mut joined = Reached::new();
    while !level.is_empty() {
        let mut next = BTreeMap::<Vec<usize>, Reached>::new();
        for (used, reached) in level {
            for (class, members) in classes.iter().enumerate() {
                if used[class] == members.len() {
                    continue;
                }
                let mut then = used.clone();
                then[class] += 1;
                for (index, output) in sources[members[0]].outputs.iter().enumerate() {
                    if !filter(output) {
                        continue;
                    }
                    let no_need = vec![0; solver.slots.0.len()];
                    let spent = solver.slots.with_cost(&no_need, output);
                    // (life can pay the Phyrexian ones: they are no unit less)
                    let units = spent
                        .iter()
                        .zip(&solver.slots.0)
                        .filter(|(_, slot)| !matches!(slot, Slot::Phyrexian(_) | Slot::Seat(_)))
                        .map(|(amount, _)| amount)
                        .sum::<u32>();
                    for (needs, labels) in &reached {
                        for left in solver.slots.serve_all(needs, &output.units) {
                            // Units of any kind for no fewer units: a filter
                            // that filters nothing.
                            let idle = needs.iter().zip(&left).zip(&solver.slots.0).all(
                                |((before, after), slot)| before == after || *slot == Slot::Any,
                            ) && needs.iter().sum::<u32>()
                                <= left.iter().sum::<u32>() + units;
                            if idle {
                                continue;
                            }
                            let left = left
                                .iter()
                                .zip(&spent)
                                .map(|(left, spent)| left + spent)
                                .collect::<Needs>();
                            for label in labels {
                                solver.step(
                                    next.entry(then.clone()).or_default(),
                                    left.clone(),
                                    *label,
                                    Maker::Class(class),
                                    index,
                                    output,
                                );
                            }
                        }
                    }
                }
                if solver.too_many() {
                    return Solved::TooMany;
                }
            }
            // The filters left can make their other outputs.
            let mut reached = reached;
            for (class, members) in classes.iter().enumerate() {
                let outputs = &sources[members[0]].outputs;
                if outputs.iter().all(filter) {
                    continue;
                }
                for _ in used[class]..members.len() {
                    let free = outputs.iter().enumerate().filter(|(_, o)| !filter(o));
                    reached = solver.after_free(reached, Maker::Class(class), free);
                }
            }
            Solver::join(&mut joined, reached);
        }
        level = next;
    }
    let mut reached = joined;
    for unit in pool {
        let mut after = Reached::new();
        for (needs, labels) in reached {
            for left in solver.slots.serve(&needs, unit) {
                let known = after.entry(left).or_default();
                for label in &labels {
                    Solver::admit(known, *label);
                }
            }
        }
        reached = after;
    }
    for index in free {
        let outputs = sources[index].outputs.iter().enumerate();
        reached = solver.after_free(reached, Maker::Source(index), outputs);
        if solver.too_many() {
            return Solved::TooMany;
        }
    }
    let best = reached
        .iter()
        .filter_map(|(needs, labels)| Some((solver.slots.life(needs)?, labels)))
        .flat_map(|(paid, labels)| labels.iter().map(move |label| (paid, label)))
        .filter(|(paid, label)| label.life.saturating_add(*paid) <= life)
        .min_by_key(|(paid, label)| (label.price, label.life.saturating_add(*paid)));
    let Some((_, label)) = best else {
        return Solved::Unpayable;
    };
    // The chain runs from the last step read, the earliest in time.
    let mut members = classes;
    let mut plan = Vec::new();
    let mut seated = BTreeMap::<usize, Vec<String>>::new();
    let mut costs = Vec::new();
    let mut at = label.step;
    while let Some((before, maker, output)) = solver.steps[at] {
        let index = match maker {
            Maker::Source(index) => index,
            Maker::Class(class) => members[class].pop().expect("a filter of the class is left"),
        };
        let output = &sources[index].outputs[output];
        let source_id = sources[index].id.clone();
        match output.fills {
            Some(group) => seated.entry(group).or_default().push(source_id),
            None => {
                costs.push(output.seats);
                plan.push(Step {
                    source_id,
                    choice: output.choice.clone(),
                    taps: Vec::new(),
                });
            }
        }
        at = before;
    }
    // Any permanent of a group pays for any activation of it.
    for (step, seats) in plan.iter_mut().zip(costs) {
        if let Some((group, count)) = seats {
            let seated = seated.entry(group).or_default();
            step.taps = seated.split_off(seated.len() - count as usize);
        }
    }
    Solved::Payable(plan)
}

/// The pool once a filter took its cost from it, as the payment of an
/// activation takes it: each color, then any unit, from the first ones.
fn after_cost(pool: &[Unit], cost: &ManaRequirement) -> Option<Vec<Unit>> {
    if cost.snow > 0 || !cost.hybrid.is_empty() || cost.phyrexian.values().any(|n| *n > 0) {
        return None;
    }
    let mut left = pool.to_vec();
    for (needed, amount) in &cost.colored {
        for _ in 0..*amount {
            let index = left.iter().position(|(symbol, _)| symbol == needed)?;
            left.remove(index);
        }
    }
    let generic = usize::try_from(cost.generic).unwrap_or(0);
    (generic <= left.len()).then(|| left.split_off(generic))
}

/// `plan` in an order in which every filter finds its cost in the pool and
/// leaves what the rest needs: a payment of an activation takes the first
/// units, so what feeds a filter comes just before it.
fn feeding_order(
    mut plan: Vec<Step>,
    pool: &[Unit],
    cost: &ManaRequirement,
    life: i32,
) -> Vec<Step> {
    struct Orders<'a> {
        plan: &'a [Step],
        cost: &'a ManaRequirement,
        life: i32,
        failed: BTreeSet<(Vec<bool>, Vec<Unit>)>,
    }
    impl Orders<'_> {
        fn visit(&mut self, used: &mut Vec<bool>, pool: &[Unit], order: &mut Vec<usize>) -> bool {
            if order.len() == self.plan.len() {
                return least_life_payment(pool, self.cost, self.life).is_some();
            }
            if self.failed.len() > MOST_PARTIAL_ORDERS
                || self.failed.contains(&(used.clone(), pool.to_vec()))
            {
                return false;
            }
            let costly =
                |index: &usize| !self.plan[*index].choice.activation_requirement.is_empty();
            let (filters, free) = (0..self.plan.len())
                .filter(|index| !used[*index])
                .partition::<Vec<_>, _>(costly);
            let mut tried = Vec::<&ManaChoice>::new();
            let plan = self.plan;
            for index in filters.into_iter().chain(free) {
                let choice = &plan[index].choice;
                if tried.contains(&choice) {
                    continue;
                }
                tried.push(choice);
                let Some(mut after) = after_cost(pool, &choice.activation_requirement) else {
                    continue;
                };
                after.extend(units_of(choice));
                used[index] = true;
                order.push(index);
                if self.visit(used, &after, order) {
                    return true;
                }
                order.pop();
                used[index] = false;
            }
            self.failed.insert((used.clone(), pool.to_vec()));
            false
        }
    }
    // What counts permanents makes its mana before any leaves.
    plan.sort_by_key(|step| step.choice.sacrifices_source);
    if plan
        .iter()
        .all(|step| step.choice.activation_requirement.is_empty())
    {
        return plan;
    }
    let spent = plan
        .iter()
        .map(|step| step.choice.life_cost.max(0))
        .sum::<i32>();
    let mut order = Vec::new();
    let found = Orders {
        plan: &plan,
        cost,
        life: life.saturating_sub(spent),
        failed: BTreeSet::new(),
    }
    .visit(&mut vec![false; plan.len()], pool, &mut order);
    if !found {
        return plan;
    }
    order.into_iter().map(|index| plan[index].clone()).collect()
}

fn units_of(choice: &ManaChoice) -> Vec<Unit> {
    let own = choice.own_symbols().len();
    choice
        .symbols
        .iter()
        .enumerate()
        .map(|(index, symbol)| (symbol.clone(), choice.snow && index < own))
        .collect()
}

/// The sources of the world `state`, with what each can make for this
/// payment, now or once mana pays for it.
fn sources_of(state: &OrderedManaState) -> Vec<Source> {
    let now = state
        .choices
        .iter()
        .filter(|option| option.spendable_symbols > 0)
        .map(|option| (&option.source_id, &option.choice, option.cost_tier));
    let later = state
        .dormant_outputs
        .iter()
        .map(|output| (&output.source_id, &output.choice, output.cost_tier));
    let mut sources = Vec::<Source>::new();
    for (id, choice, tier) in now.chain(later) {
        let output = Output::of(choice, tier);
        match sources.iter_mut().find(|source| source.id == *id) {
            Some(source) if source.outputs.contains(&output) => {}
            Some(source) => source.outputs.push(output),
            None => sources.push(Source {
                id: id.clone(),
                outputs: vec![output],
            }),
        }
    }
    sources
}

/// Whether no choice of one output per source, with the pool, pays `cost`
/// even if no activation cost any mana.
pub(super) fn sources_cannot_pay(
    cost: &ManaRequirement,
    pool: &[(usize, String, bool)],
    life: i32,
    sources: &[(String, Vec<ManaChoice>)],
) -> bool {
    let pool = pool
        .iter()
        .map(|(_, symbol, snow)| (symbol.clone(), *snow))
        .collect::<Vec<_>>();
    let sources = sources
        .iter()
        .map(|(id, choices)| Source {
            id: id.clone(),
            outputs: choices.iter().map(|choice| Output::of(choice, 0)).collect(),
        })
        .collect::<Vec<_>>();
    matches!(
        solve(cost, &pool, life, &sources, true, None),
        Solved::Unpayable
    )
}

/// What reading the needs of a cost in one world tells of it.
pub(super) enum ReadPayment {
    Unpayable,
    /// Activations that pay, to be played (`GameEngine::played_payment`).
    Payable(Vec<Step>),
    /// A producer's output can still grow: the ordered search decides.
    Undecided,
}

/// Whether `requirement` can be paid from the world `state`, and how.
pub(super) fn read_payment(requirement: &ManaRequirement, state: &OrderedManaState) -> ReadPayment {
    let sources = sources_of(state);
    let pool = state
        .available_mana
        .iter()
        .map(|(_, symbol, snow)| (symbol.clone(), *snow))
        .collect::<Vec<_>>();
    let life = state.available_life;
    match solve(requirement, &pool, life, &sources, false, None) {
        Solved::Payable(plan) => {
            ReadPayment::Payable(feeding_order(plan, &pool, requirement, life))
        }
        // Mana this payment cannot spend may still pay for a filter.
        Solved::Unpayable
            if state.closed_production
                && (state.every_unit_spendable
                    || matches!(
                        solve(requirement, &pool, life, &sources, true, None),
                        Solved::Unpayable
                    )) =>
        {
            ReadPayment::Unpayable
        }
        Solved::Unpayable | Solved::TooMany => ReadPayment::Undecided,
    }
}

/// A mana ability whose cost taps permanents its controller chooses:
/// `Tap three untapped Elves you control: Add {G}{G}{G}`.
#[derive(Clone, Debug)]
pub(super) struct Crew {
    pub(super) source_id: String,
    /// Its outputs this payment may spend, by their index in the ability's.
    pub(super) choices: Vec<(usize, ManaChoice)>,
    pub(super) count: usize,
    /// The untapped permanents it may tap.
    pub(super) among: BTreeSet<String>,
    /// Its cost taps the source too: it is activated once.
    pub(super) taps_source: bool,
}

/// See `crewed_sources`.
struct Crewed {
    /// Each permanent once, with all it can be used for.
    sources: Vec<Source>,
    /// The abilities that do not tap their source, as many times as there are
    /// permanents to tap.
    again: Vec<Source>,
    groups: Vec<BTreeSet<String>>,
}

/// The sources of a world whose permanents can also be tapped for the costs
/// of `crews`. Who is tapped is no choice to list: a permanent makes its own
/// mana or fills one place of a group, once.
fn crewed_sources(
    state: &OrderedManaState,
    crews: &[Crew],
    ready: &dyn Fn(&str) -> bool,
) -> Crewed {
    let mut sources = sources_of(state);
    let mut groups = Vec::<BTreeSet<String>>::new();
    let mut again = Vec::new();
    for crew in crews {
        let group = groups.iter().position(|group| *group == crew.among);
        let group = group.unwrap_or_else(|| {
            groups.push(crew.among.clone());
            groups.len() - 1
        });
        let outputs = crew
            .choices
            .iter()
            .map(|(_, choice)| crew_output(crew, group, choice))
            .collect::<Vec<_>>();
        if crew.taps_source {
            match sources
                .iter_mut()
                .find(|source| source.id == crew.source_id)
            {
                Some(source) => source.outputs.extend(outputs),
                None => sources.push(Source {
                    id: crew.source_id.clone(),
                    outputs,
                }),
            }
        } else {
            let source = Source {
                id: crew.source_id.clone(),
                outputs,
            };
            again.extend(vec![source; crew.among.len() / crew.count]);
        }
    }
    for (group, among) in groups.iter().enumerate() {
        for id in among {
            let known = sources.iter().position(|source| source.id == *id);
            let known = known.unwrap_or_else(|| {
                sources.push(Source {
                    id: id.clone(),
                    outputs: Vec::new(),
                });
                sources.len() - 1
            });
            let source = &mut sources[known];
            // As many permanents tapped cost the same: rather those that make
            // no mana, then those that could not attack.
            let makes_mana = source.outputs.iter().any(|output| output.fills.is_none());
            source.outputs.push(Output {
                choice: ManaChoice {
                    intrinsic_symbols: None,
                    origin: None,
                    symbols: Vec::new(),
                    snow: false,
                    life_cost: 0,
                    spend_restriction: None,
                    activation_requirement: ManaRequirement::default(),
                    sacrifices_source: false,
                    triggered: Vec::new(),
                },
                units: vec![seat(group)],
                price: ONE_TAP + 2 * u64::from(makes_mana) + u64::from(ready(id)),
                seats: None,
                fills: Some(group),
            });
        }
    }
    Crewed {
        sources,
        again,
        groups,
    }
}

fn crew_output(crew: &Crew, group: usize, choice: &ManaChoice) -> Output {
    Output {
        seats: Some((group, u32::try_from(crew.count).unwrap_or(u32::MAX))),
        // The permanents tapped are counted one by one.
        price: if crew.taps_source { ONE_TAP } else { 0 },
        ..Output::of(choice, 0)
    }
}

fn pool_units(state: &OrderedManaState) -> Vec<Unit> {
    state
        .available_mana
        .iter()
        .map(|(_, symbol, snow)| (symbol.clone(), *snow))
        .collect()
}

/// The payment of `requirement` that taps the fewest permanents, those tapped
/// for the costs of `crews` included. `None` when none was found.
pub(super) fn read_crewed_payment(
    requirement: &ManaRequirement,
    state: &OrderedManaState,
    crews: &[Crew],
    ready: &dyn Fn(&str) -> bool,
) -> Option<Vec<Step>> {
    let Crewed {
        mut sources, again, ..
    } = crewed_sources(state, crews, ready);
    sources.extend(again);
    let pool = pool_units(state);
    let life = state.available_life;
    match solve(requirement, &pool, life, &sources, false, None) {
        Solved::Payable(plan) => Some(feeding_order(plan, &pool, requirement, life)),
        Solved::Unpayable => None,
        Solved::TooMany => {
            eprintln!("[engine-slow] a payment that taps other permanents was not decided");
            None
        }
    }
}

/// The permanents of `crews[at]` that can be tapped to make `choice` as part
/// of a payment of `requirement`.
pub(super) fn useful_crew(
    requirement: &ManaRequirement,
    state: &OrderedManaState,
    crews: &[Crew],
    at: usize,
    choice: &ManaChoice,
) -> Vec<String> {
    let crew = &crews[at];
    let crewed = crewed_sources(state, crews, &|_| false);
    let group = crewed.groups.iter().position(|group| *group == crew.among);
    let mut begun = crew_output(crew, group.expect("the group of a crew"), choice);
    // One of its places is taken by the permanent asked about.
    begun.seats = begun.seats.map(|(group, count)| (group, count - 1));
    let pool = pool_units(state);
    let pays_with = |tapped: &str| {
        let used = |id: &str| id == tapped || crew.taps_source && id == crew.source_id.as_str();
        let left = crewed
            .sources
            .iter()
            .filter(|source| !used(&source.id))
            .chain(&crewed.again)
            .cloned()
            .collect::<Vec<_>>();
        matches!(
            solve(
                requirement,
                &pool,
                state.available_life,
                &left,
                false,
                Some(&begun)
            ),
            Solved::Payable(_)
        )
    };
    let among = crew.among.iter().filter(|id| pays_with(id));
    among.cloned().collect()
}

impl GameEngine {
    /// The payment `plan` makes when every activation of it is offered by the
    /// real world before it and the last one pays. `tapping` makes the
    /// activations whose cost taps chosen permanents.
    pub(super) fn played_payment<P>(
        requirement: &ManaRequirement,
        plan: Vec<Step>,
        tapping: &dyn Fn(&Step) -> Option<ManaActivation>,
        project: &mut P,
    ) -> Option<ManaPayment>
    where
        P: FnMut(&[ManaActivation]) -> Result<OrderedManaState, EngineError>,
    {
        let mut prefix = Vec::new();
        for step in plan {
            if !step.taps.is_empty() {
                prefix.push(tapping(&step)?);
                continue;
            }
            let offered = project(&prefix).ok()?.choices.into_iter().find(|option| {
                option.source_id == step.source_id
                    && option.choice.origin == step.choice.origin
                    && option.choice.symbols == step.choice.symbols
            })?;
            prefix.push(ManaActivation {
                source_id: offered.source_id,
                origin: offered.choice.origin,
                symbols: offered.choice.symbols,
                life_cost: offered.choice.life_cost,
                activation_requirement: offered.choice.activation_requirement,
                sacrifices_source: offered.choice.sacrifices_source,
                declaration: Some(Box::new(offered.declaration)),
            });
        }
        let state = project(&prefix).ok()?;
        mana_payment::payment_from_world(requirement, &prefix, &state)
    }
}

//! A race given as JSON, for the studies: `{"tables", "seats", "first", "begins", "turns", "opens"}`, two of each of the first
//! two, a card named by its rank.

use super::duel::{
    Begins, Body, Brake, Card, Cost, Duel, Grown, Growth, Line, Lock, Need, Race, Seat, Source,
    Sweep, Table, Throw, Unit, Way, When,
};
use super::routes::arrival;
use super::routes::chain::{Entry, KEPT, Row, row};
use deepdeck_net::{Ir, ir};

fn number(of: &Ir, key: &str) -> f64 {
    of.get(key).num().unwrap_or(0.0)
}
fn byte(of: &Ir, key: &str) -> u8 {
    number(of, key).clamp(0.0, 255.0) as u8
}
fn bytes(of: &Ir) -> Vec<u8> {
    let small = |x: &Ir| x.num().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
    of.items().iter().map(small).collect()
}
fn some<T>(of: &Ir, read: impl Fn(&Ir) -> T) -> Option<T> {
    (!of.is_null()).then(|| read(of))
}
fn each<T>(of: &Ir, read: impl Fn(&Ir) -> T) -> Vec<T> {
    of.items().iter().map(read).collect()
}

fn cost(of: &Ir) -> Cost {
    let pips = bytes(of.get("pips"));
    Cost {
        mana: byte(of, "mana"),
        pips: std::array::from_fn(|i| pips.get(i).copied().unwrap_or(0)),
        others: byte(of, "others"),
        life: byte(of, "life"),
        helpers: byte(of, "helpers"),
        creatures: byte(of, "creatures"),
        lands: byte(of, "lands"),
    }
}
fn source(of: &Ir) -> Source {
    Source {
        made: byte(of, "made"),
        colours: byte(of, "colours"),
        life: byte(of, "life"),
    }
}
fn body(of: &Ir) -> Body {
    let is = |key: &str| of.get(key).truthy();
    Body {
        power: number(of, "power"),
        toughness: number(of, "toughness"),
        flies: is("flies"),
        reaches: is("reaches"),
        haste: is("haste"),
        apart: is("apart"),
    }
}
fn brake(of: &Ir) -> Brake {
    match of.kind() {
        "counter" => Brake::Counter {
            unless: some(of.get("unless"), |_| byte(of, "unless")),
        },
        "kill" => Brake::Kill {
            upto: of.get("upto").num().unwrap_or(f64::INFINITY),
        },
        _ => Brake::Take,
    }
}
fn card(of: &Ir) -> Card {
    Card {
        cost: cost(of.get("cost")),
        land: of.get("land").truthy(),
        makes: some(of.get("makes"), source),
        slow: of.get("slow").truthy(),
        drops: byte(of, "drops"),
        body: some(of.get("body"), body),
        burn: number(of, "burn"),
        gain: number(of, "gain"),
        draws: byte(of, "draws"),
        sees: byte(of, "sees"),
        mills: byte(of, "mills"),
        brake: some(of.get("brake"), brake),
        stays: of.get("stays").truthy(),
        opens: of.get("opens").truthy(),
        face: some(of.get("face"), cost),
        sends: some(of.get("sends"), cost),
        returns: of.get("returns").truthy(),
        ability: some(of.get("ability"), |a| {
            (cost(a.get("cost")), number(a, "life"))
        }),
        wastes: of.get("wastes").truthy(),
        frail: of.get("frail").truthy(),
        ties: some(of.get("ties"), cost),
        bins: of.get("bins").truthy(),
        spent: of.get("spent").truthy(),
        types: number(of, "types") as u16,
        grows: some(of.get("grows"), |g| Growth {
            by: number(g, "by") as u64,
            each: number(g, "each"),
            to: number(g, "to"),
            yard: g.get("yard").truthy(),
        }),
        grown: some(of.get("grown"), |g| Grown {
            body: body(g.get("body")),
            when: if g.get("top").is_null() {
                When::Types(byte(g, "types"))
            } else {
                When::Top(number(g, "top") as u64)
            },
        }),
        misses: number(of, "misses") as u64,
        pins: some(of.get("pins"), |p| (cost(p), number(p, "misses") as u64)),
        rent: byte(of, "rent"),
        sweeps: each(of.get("sweeps"), |s| Sweep {
            mana: byte(s, "mana"),
            before: byte(s, "before"),
            level: byte(s, "level"),
            hits: number(s, "hits") as u64,
        }),
        throws: each(of.get("throws"), |t| Throw {
            card: byte(t, "card"),
            mana: byte(t, "mana"),
            from_play: t.get("play").truthy(),
            with: number(t, "with") as u64,
        }),
        fits: number(of, "fits") as u64,
        full: some(of.get("full"), cost),
    }
}
fn line(of: &Ir) -> Line {
    let way = |w: &Ir| Way {
        card: byte(w, "card"),
        cost: cost(w.get("cost")),
        delay: byte(w, "delay"),
        finds: some(w.get("finds"), |_| byte(w, "finds")),
        to_play: w.get("toPlay").truthy(),
    };
    Line {
        needs: each(of.get("needs"), |n| Need {
            ways: each(n.get("ways"), way),
            stays: n.get("stays").truthy(),
            binned: bytes(n.get("binned")),
            passing: bytes(n.get("passing")),
        }),
        wins: of.get("wins").truthy(),
        burn: number(of, "burn"),
        body: some(of.get("body"), body),
    }
}
fn seat(of: &Ir) -> Seat {
    let sources = each(of.get("sources"), source);
    Seat {
        life: number(of, "life"),
        hand: bytes(of.get("hand")),
        hidden: byte(of, "hidden").into(),
        pool: bytes(of.get("pool")),
        library: byte(of, "library").into(),
        graveyard: bytes(of.get("graveyard")),
        play: bytes(of.get("play")).into_iter().map(|c| (c, 0)).collect(),
        units: each(of.get("units"), |u| Unit {
            body: body(u),
            card: some(u.get("card"), |_| byte(u, "card")),
            tapped: u.get("tapped").truthy(),
            since: 0,
        }),
        ready: some(of.get("ready"), |r| each(r, source)).unwrap_or_else(|| sources.clone()),
        sources,
        top: bytes(of.get("top")),
        types: number(of, "types") as u16,
        locks: each(of.get("locks"), |l| Lock {
            graveyard: l.get("graveyard").truthy(),
            lines: number(l, "lines") as u64,
        }),
    }
}

/// `opens`: that many turns played, each draw at its own probability, until the interval is `until` wide. 0: every draw, up to a
/// million.
pub fn case(of: &Ir) -> Ir {
    let two = |key: &str, i: usize| of.get(key).items().get(i).cloned().unwrap_or(Ir::Null);
    let table = |i: usize| {
        let it = two("tables", i);
        Table {
            cards: each(it.get("cards"), card),
            lines: each(it.get("lines"), line),
        }
    };
    let (tables, seats) = ([table(0), table(1)], [0, 1].map(|i| seat(&two("seats", i))));
    let begins = of.get("begins");
    let duel = Duel {
        tables: [&tables[0], &tables[1]],
        seats: [&seats[0], &seats[1]],
        first: usize::from(number(of, "first") > 0.0),
        begins: begins
            .num()
            .map_or(Begins::Turn, |n| Begins::Main { drops: n as u8 }),
        turns: number(of, "turns").max(1.0) as usize,
    };
    let opens = number(of, "opens") as usize;
    let race = if opens > 0 {
        duel.opened(opens, number(of, "until"))
    } else {
        duel.exact(1_000_000).unwrap_or_default()
    };
    // (the estimate of a leaf beside it, and what it left unread)
    let found = arrival(duel.tables, duel.seats, duel.first, duel.begins, true);
    let estimate = found.value().map_or(Ir::Null, |v| Ir::from(2.0 * v - 1.0));
    // (and when each side arrives, which a chance near 0 or 1 does not show)
    let both = super::routes::told(duel.tables, duel.seats, duel.first, duel.begins, true);
    let by = |q: usize| Ir::list(both[q].by().into_iter().map(Ir::from).collect::<Vec<Ir>>());
    let kept = number(of, "kept") as usize;
    let kept = if kept > 0 { kept } else { KEPT };
    let counts = some(of.get("counts"), |c| {
        let at = |i: usize| c.items().get(i).and_then(Ir::num).unwrap_or(1.0) as usize;
        [at(0), at(1)]
    });
    let shown = !of.get("blind").truthy();
    let begins = (duel.first, duel.begins);
    let row = row(duel.tables, duel.seats, begins, shown, kept, counts);
    say(&race, duel.first)
        .with("row", said(&row))
        .with("arrives", Ir::list([by(0), by(1)]))
        .with("exact", race.value(0))
        .with("estimate", estimate)
        .with("left", found.unread)
}

/// A row as the record shows it: its value, each hand it is told by, and both arrivals by renewal.
pub fn said(row: &Row) -> Ir {
    let list = |of: &[f64]| Ir::list(of.iter().map(|x| Ir::from(*x)).collect::<Vec<Ir>>());
    let entry = |e: &Entry| {
        let held: Vec<f64> = e.held.iter().map(|n| f64::from(*n)).collect();
        ir!({"odds": e.odds, "held": list(&held), "feed": e.feed, "win": e.found.mine, "lose": e.found.theirs,
            "value": e.value(), "plan": e.plan.as_str()})
    };
    let groups: Vec<Ir> = row.groups.iter().map(|g| Ir::from(*g as i64)).collect();
    let parts: Vec<Ir> = row.parts.iter().map(|p| list(&[p.0, p.1 as f64])).collect();
    let work: Vec<Ir> = row.work.iter().map(|n| Ir::from(*n as i64)).collect();
    ir!({"value": row.value().map_or(Ir::Null, Ir::from), "plan": row.plan.as_str(), "groups": Ir::list(groups),
        "row": Ir::list(row.entries.iter().map(entry).collect::<Vec<Ir>>()),
        "arrives": Ir::list([list(&row.arrives[0]), list(&row.arrives[1])]), "work": Ir::list(work), "parts": Ir::list(parts)})
}

fn say(race: &Race, first: usize) -> Ir {
    let list = |of: &[f64]| Ir::list(of.iter().map(|x| Ir::from(*x)).collect::<Vec<Ir>>());
    let speeds = |s: usize| Ir::list(race.speed[s].iter().map(|q| list(q)).collect::<Vec<Ir>>());
    let given = race.given(first);
    ir!({
        "first": Ir::list([list(&race.first[0]), list(&race.first[1])]),
        "given": Ir::list([list(&given[0]), list(&given[1])]),
        "chance": list(&[race.chance(0), race.chance(1)]), "open": race.open,
        "speed": Ir::list([speeds(0), speeds(1)]), "slows": list(&race.slows),
        "plays": race.plays as i64, "unseen": race.unseen, "interval": list(&[race.interval(0).0, race.interval(0).1])
    })
}

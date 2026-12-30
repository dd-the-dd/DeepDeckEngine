//! What is no longer used but takes seconds to give back: a table of a turn holds gigabytes in as many small pieces. A caller that
//! waits between two questions gives it back then, a little at a time; without one it is given back at once.

use std::cell::{Cell, RefCell};

/// How many entries of a table are given back at a time: about a millisecond.
const PIECE: usize = 512;

/// Gives back a piece; whether something is left.
type Held = Box<dyn FnMut() -> bool>;

thread_local! {
    static WAITS: Cell<bool> = const { Cell::new(false) };
    static HELD: RefCell<Vec<Held>> = const { RefCell::new(vec![]) };
}

/// This thread will call `give` between two questions.
pub fn waits() {
    WAITS.set(true);
}

/// Gives a table back, now or between two questions.
pub fn drops<T: IntoIterator + 'static>(table: T)
where
    T::IntoIter: 'static,
{
    if !WAITS.get() {
        return;
    }
    let mut rest = table.into_iter();
    let held: Held = Box::new(move || rest.by_ref().take(PIECE).map(drop).count() == PIECE);
    HELD.with_borrow_mut(|all| all.push(held));
}

/// Gives a piece back; false when there was nothing left.
pub fn give() -> bool {
    // (not borrowed while it runs: what goes may hold more to give)
    let Some(mut held) = HELD.with_borrow_mut(Vec::pop) else {
        return false;
    };
    if held() {
        HELD.with_borrow_mut(|all| all.push(held));
    }
    true
}

/// Gives back all that was left.
pub fn give_all() {
    while give() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn a_table_goes_piece_by_piece_once_someone_waits() {
        let one = Rc::new(());
        let table = || vec![one.clone(); 2 * PIECE + 1];
        drops(table());
        assert_eq!(Rc::strong_count(&one), 1);
        assert!(!give());
        waits();
        drops(table());
        assert_eq!(Rc::strong_count(&one), 2 * PIECE + 2);
        assert!(give());
        assert_eq!(Rc::strong_count(&one), PIECE + 2);
        give_all();
        assert_eq!(Rc::strong_count(&one), 1);
    }
}

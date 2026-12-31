//! (measure, not kept)
use std::cell::RefCell;
use std::time::Instant;
thread_local! { static ALL: RefCell<Vec<(&'static str, f64, u64)>> = const { RefCell::new(vec![]) }; }
pub fn add(name: &'static str, seconds: f64) {
    ALL.with(|a| {
        let mut a = a.borrow_mut();
        match a
            .iter_mut()
            .find(|x| std::ptr::eq(x.0, name) || x.0 == name)
        {
            Some(x) => {
                x.1 += seconds;
                x.2 += 1;
            }
            None => a.push((name, seconds, 1)),
        }
    });
}
pub fn timed<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let out = f();
    add(name, began.elapsed().as_secs_f64());
    out
}
pub fn take() -> Vec<(&'static str, f64, u64)> {
    ALL.with(|a| std::mem::take(&mut *a.borrow_mut()))
}
pub struct Until(pub &'static str, pub Instant);
impl Drop for Until {
    fn drop(&mut self) {
        add(self.0, self.1.elapsed().as_secs_f64());
    }
}

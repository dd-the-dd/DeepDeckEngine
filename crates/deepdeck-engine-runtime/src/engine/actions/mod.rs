//! Priority actions: legal actions and applying a chosen action.

mod apply;
mod legal;

#[cfg(test)]
pub(in crate::engine) use legal::full_legal_priority_computations;

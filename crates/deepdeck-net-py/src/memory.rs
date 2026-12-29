//! This module's allocator (`Reserved`).

use deepdeck_agent_v5::native::memory::Reserved;
use std::alloc::System;

#[global_allocator]
static MEMORY: Reserved = Reserved::new(System);

/// Whether the reserve is held: nothing may begin without it.
pub fn reserve() -> bool {
    MEMORY.reserve()
}

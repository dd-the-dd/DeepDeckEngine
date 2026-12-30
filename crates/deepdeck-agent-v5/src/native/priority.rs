//! The place of a thread among those that wait for a core.

use std::thread::JoinHandle;

/// Below the other threads, or back among them. On Windows only: elsewhere a thread that stepped down may not step up again.
pub fn below<T>(thread: &JoinHandle<T>, on: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetThreadPriority(thread: RawHandle, priority: i32) -> i32;
        }
        const BELOW_NORMAL: i32 = -1;
        // SAFETY: the handle is the thread's own, held open by `thread`. A refusal changes nothing.
        unsafe { SetThreadPriority(thread.as_raw_handle(), if on { BELOW_NORMAL } else { 0 }) };
    }
    #[cfg(not(windows))]
    let _ = (thread, on);
}

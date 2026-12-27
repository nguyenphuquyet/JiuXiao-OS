//! Rust core for the generated Qt/QML application.
//!
//! The boundary is a small C ABI so the template stays usable without adding a
//! code generator. A larger application can replace this with a generated
//! binding layer while keeping the same ownership and threading discipline.

use std::ffi::c_char;

static GREETING: &[u8] = b"Hello from the Rust core\0";

#[no_mangle]
pub extern "C" fn harmony_greeting() -> *const c_char {
    GREETING.as_ptr().cast()
}


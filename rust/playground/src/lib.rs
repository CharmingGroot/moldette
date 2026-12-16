//! The WebAssembly module of the page that tries a configuration in the
//! browser (#253).
//!
//! A request and its result are JSON texts in buffers of the module, so the
//! page needs no generated bindings: it calls [`request_buffer`], writes the
//! request there, calls [`evaluate`] and reads [`result_buffer`].

mod evaluation;

use std::cell::RefCell;

thread_local! {
    static REQUEST: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Returns a buffer of `len` bytes for the request.
#[unsafe(no_mangle)]
pub extern "C" fn request_buffer(len: usize) -> *mut u8 {
    REQUEST.with_borrow_mut(|request| {
        request.clear();
        request.resize(len, 0);
        request.as_mut_ptr()
    })
}

/// Evaluates the request and returns the length of the result in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn evaluate() -> usize {
    let result = REQUEST.with_borrow(|request| evaluation::evaluate(request));
    RESULT.with_borrow_mut(|buffer| {
        *buffer = result.to_string().into_bytes();
        buffer.len()
    })
}

/// Returns the result, which the next [`evaluate`] replaces.
#[unsafe(no_mangle)]
pub extern "C" fn result_buffer() -> *const u8 {
    RESULT.with_borrow(|buffer| buffer.as_ptr())
}

//! What a call returns when it is asked for something impossible. It is a
//! plain message, so that it can be made and read without a browser.

/// A message for the game's author. In a browser it is thrown as an `Error`.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl std::fmt::Display) -> Self {
        Self(message.to_string())
    }

    pub fn message(&self) -> &str {
        &self.0
    }
}

// This is why `Error` must not implement `std::error::Error` itself.
impl<E: std::error::Error> From<E> for Error {
    fn from(error: E) -> Self {
        Self::new(error)
    }
}

impl From<Error> for wasm_bindgen::JsValue {
    fn from(error: Error) -> Self {
        wasm_bindgen::JsError::new(&error.0).into()
    }
}

use crate::Timestamp;

/// What a caller knows about the records it hands over, beyond their text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Context {
    reference: Option<Timestamp>,
}

impl Context {
    /// A context whose reference time, such as when the records were
    /// received, gives the year of a timestamp whose format reads none (#149).
    pub fn with_reference(reference: Timestamp) -> Self {
        Self {
            reference: Some(reference),
        }
    }

    pub fn reference(&self) -> Option<Timestamp> {
        self.reference
    }
}

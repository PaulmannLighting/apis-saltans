use core::str::from_utf8;

pub(crate) const MAX_NAME_CHARACTERS: usize = 16;

/// Validates encoded group and scene names using the peer's declared character set.
pub trait NameDecoder {
    /// Returns the decoded character count, or `None` for invalid octets.
    fn character_count(&self, octets: &[u8]) -> Option<usize>;
}

impl<F> NameDecoder for F
where
    F: Fn(&[u8]) -> Option<usize>,
{
    fn character_count(&self, octets: &[u8]) -> Option<usize> {
        self(octets)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum NameValidation<'a> {
    Utf8,

    Peer(&'a dyn NameDecoder),

    Encoded,
}

impl NameValidation<'_> {
    pub(crate) fn accepts(self, octets: &[u8]) -> bool {
        if octets.is_empty() {
            return true;
        }
        let count = match self {
            Self::Utf8 => from_utf8(octets).ok().map(|name| name.chars().count()),
            Self::Peer(decoder) => decoder.character_count(octets),
            Self::Encoded => return true,
        };
        count.is_some_and(|count| count <= MAX_NAME_CHARACTERS)
    }
}

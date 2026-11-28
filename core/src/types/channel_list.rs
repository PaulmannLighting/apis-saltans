use core::fmt::{self, Display, Formatter};

use heapless::Vec;
use le_stream::{FromLeStream, ToLeStream};

use crate::types::ChannelsField;

/// Channel List pages.
pub type Pages = Vec<ChannelsField, { u8::MAX as usize }, u8>;

/// Channel List structure.
#[derive(Clone, Debug, Eq, PartialEq, Hash, FromLeStream, ToLeStream)]
pub struct ChannelList {
    pages: Vec<ChannelsField, { u8::MAX as usize }, u8>,
}

impl ChannelList {
    /// Creates a new `ChannelList`.
    #[must_use]
    pub const fn new(pages: Pages) -> Self {
        Self { pages }
    }

    /// Check that each channel page occurs at most once.
    #[must_use]
    pub fn has_unique_pages(&self) -> bool {
        let mut seen = 0u32;
        for page in self.pages() {
            let bit = 1 << page.page();
            if seen & bit != 0 {
                return false;
            }
            seen |= bit;
        }
        true
    }

    /// Returns the pages.
    #[must_use]
    pub fn pages(&self) -> &[ChannelsField] {
        &self.pages
    }
}

impl Display for ChannelList {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "[")?;
        let mut channels = self.pages.iter();

        if let Some(channel) = channels.next() {
            write!(f, "{channel:#010X}")?;

            for channel in channels {
                write!(f, ", {channel:#010X}")?;
            }
        }

        write!(f, "]")
    }
}

impl From<Pages> for ChannelList {
    fn from(pages: Pages) -> Self {
        Self::new(pages)
    }
}

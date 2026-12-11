//! Validated Zigbee OTA upgrade image files.

use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use zb_core::IeeeAddress;
use zb_zcl::ota_upgrade::{ImageId, QueryNextImageRequest};

pub use self::error::ParseImageError;
pub use self::field_control::FieldControl;
pub use self::header::{BaseHeaderBytes, Header, HeaderString};
pub use self::parser::ParseImage;
use self::source::ImageSource;
pub(super) use self::transfer::ImageTransfer;

mod error;
mod field_control;
mod header;
mod parser;
mod source;
mod transfer;

#[cfg(test)]
mod tests;

type QueryPolicy = Arc<dyn Fn(&QueryNextImageRequest) -> bool + Send + Sync>;

/// A validated Zigbee OTA image backed by an owned asynchronous seekable reader.
pub struct Image {
    header: Header,
    source: Box<dyn ImageSource>,
    query_policy: Option<QueryPolicy>,
}

impl Debug for Image {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Image")
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

impl Image {
    const fn new(header: Header, source: Box<dyn ImageSource>) -> Self {
        Self {
            header,
            source,
            query_policy: None,
        }
    }

    /// Apply a per-offer eligibility rule at discovery, for each data packet, and at completion.
    ///
    /// The rule runs synchronously on the OTA exchange and should use current,
    /// readily available facts. The coordinator always evaluates identity, hardware,
    /// and strictly newer version requirements as well.
    #[must_use]
    pub fn with_query_policy<Policy>(mut self, policy: Policy) -> Self
    where
        Policy: Fn(&QueryNextImageRequest) -> bool + Send + Sync + 'static,
    {
        self.query_policy = Some(Arc::new(policy));
        self
    }

    /// Return the parsed OTA image header.
    #[must_use]
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// Return the manufacturer, image type, and file version from the image header.
    #[must_use]
    pub const fn id(&self) -> ImageId {
        self.header.id()
    }

    /// Return the complete image size, including the OTA header.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.header.image_length()
    }

    /// Return whether the image contains no bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// Return the OTA header length in bytes.
    #[must_use]
    pub const fn header_length(&self) -> u16 {
        self.header.header_length()
    }

    /// Return the Zigbee stack version from the OTA header.
    #[must_use]
    pub const fn zigbee_stack_version(&self) -> u16 {
        self.header.zigbee_stack_version()
    }

    /// Return the human-readable OTA header string before its null terminator.
    #[must_use]
    pub const fn header_string(&self) -> &HeaderString {
        self.header.header_string()
    }

    /// Return the optional security credential version.
    #[must_use]
    pub const fn security_credential_version(&self) -> Option<u8> {
        self.header.security_credential_version()
    }

    /// Return the optional IEEE address to which this file is restricted.
    #[must_use]
    pub const fn upgrade_file_destination(&self) -> Option<IeeeAddress> {
        self.header.upgrade_file_destination()
    }

    /// Return the optional inclusive hardware-version range.
    #[must_use]
    pub const fn hardware_versions(&self) -> Option<(u16, u16)> {
        self.header.hardware_versions()
    }

    pub(super) fn into_transfer(self) -> ImageTransfer {
        let Self {
            header,
            source,
            query_policy,
        } = self;
        ImageTransfer::spawn(header, source, query_policy)
    }
}

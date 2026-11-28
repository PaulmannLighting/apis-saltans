use zb_aps::apsde::NetworkAddress;
use zb_core::types::ChannelsField;
use zb_zdp::{MgmtNwkEnhancedUpdateReq, MgmtNwkUpdateReq, ScanDuration, Status};

/// How this backend provides basic ZDP Network Update service on 2.4 GHz.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BasicNetworkUpdateMode {
    /// Firmware implements basic Network Updates and normally retains their ownership.
    #[default]
    Firmware,

    /// The backend delegates basic Network Updates and implements the driver hook.
    Delegated,

    /// The 2.4 GHz backend provides neither firmware nor delegated processing.
    Unavailable,

    /// The backend only operates on Sub-GHz networks, where basic updates are not mandatory.
    SubGhzOnly,
}

/// Radio bands for which the NCP must provide Network Update service.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkUpdateBands {
    /// The NCP operates only on 2.4 GHz.
    Ghz2_4,

    /// The NCP operates only on Sub-GHz.
    SubGhz,

    /// The NCP operates on both bands.
    Both,
}

/// Ownership and availability of the Enhanced Network Update server.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EnhancedNetworkUpdateMode {
    /// Availability is unknown on a legacy backend.
    #[default]
    Unknown,

    /// The firmware serves Enhanced Network Updates.
    Firmware,

    /// The backend registers a delegated Network Update handler.
    Delegated,

    /// The Enhanced Network Update server is absent.
    Unavailable,
}

/// Network Update support captured when constructing an NCP actor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkUpdateCapabilities {
    /// The backend's declared radio bands, when provided.
    pub bands: Option<NetworkUpdateBands>,

    /// Ownership of basic Network Update processing.
    pub basic: BasicNetworkUpdateMode,

    /// Ownership and availability of enhanced processing.
    pub enhanced: EnhancedNetworkUpdateMode,

    /// Whether the driver registered a typed delegated handler.
    pub delegated_handler_registered: bool,
}

impl NetworkUpdateCapabilities {
    /// Return the required bands, inferring a band for legacy driver declarations.
    #[must_use]
    pub const fn operating_bands(self) -> NetworkUpdateBands {
        match self.bands {
            Some(bands) => bands,
            None if matches!(self.basic, BasicNetworkUpdateMode::SubGhzOnly) => {
                NetworkUpdateBands::SubGhz
            }
            None => NetworkUpdateBands::Ghz2_4,
        }
    }
}

/// One of the ZDP commands that can scan channels or change network settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NetworkUpdateCommand {
    /// A basic 2.4 GHz network update.
    Basic(Box<MgmtNwkUpdateReq>),

    /// An enhanced network update with channel pages.
    Enhanced(Box<MgmtNwkEnhancedUpdateReq>),
}

impl NetworkUpdateCommand {
    /// Validate the request's wire fields before using the local interface capabilities.
    ///
    /// # Errors
    ///
    /// Returns `INV_REQUESTTYPE` when the channel selection or scan duration is invalid.
    pub fn validate(&self) -> Result<(), Status> {
        match self {
            Self::Basic(request) => request.validate(),
            Self::Enhanced(request) => request.validate(),
        }
    }

    /// Return the operation selected by the sender.
    #[must_use]
    pub fn scan_duration(&self) -> ScanDuration {
        match self {
            Self::Basic(request) => request.scan_duration(),
            Self::Enhanced(request) => request.scan_duration(),
        }
    }
}

/// A validated Network Update delegated to the host by the NCP.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkUpdateRequest {
    /// Originator of the ZDO request.
    pub source: NetworkAddress,

    /// Whether the request arrived by broadcast.
    pub broadcast: bool,

    /// Operation and its parameters.
    pub command: NetworkUpdateCommand,
}

/// The result of processing a ZDP Network Update.
#[derive(Clone, Debug, Eq, PartialEq)]
#[expect(
    variant_size_differences,
    reason = "the scan report stores its small header inline and owns the energy bytes"
)]
pub enum NetworkUpdateOutcome {
    /// No notify is required, for example after a successful channel change.
    NoReply,

    /// The request was rejected before executing the operation.
    Rejected(NetworkUpdateRejection),

    /// The MAC energy scan completed and provides the measurements for a notify.
    Scan(NetworkUpdateScan),
}

/// Protocol reasons a Network Update can be rejected before its MAC operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkUpdateRejection {
    /// The requested channel is outside the interfaces' supported channels.
    UnsupportedChannel,

    /// The requested channel does not match the authorized channel change in the NIB.
    UnauthorizedChannelChange,
}

impl NetworkUpdateRejection {
    /// Return the status of the ZDP notify for this rejection.
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::UnsupportedChannel => Status::InvalidRequestType,
            Self::UnauthorizedChannelChange => Status::NotAuthorized,
        }
    }
}

/// Data reported by the NCP for one ZDP energy scan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkUpdateScan {
    status: u8,
    scanned_channels: ChannelsField,
    total_transmissions: u16,
    transmission_failures: u16,
    energy_values: Box<[u8]>,
}

impl NetworkUpdateScan {
    /// Construct a report with one energy value per reported channel in channel order.
    ///
    /// Returns `None` when the measurement count differs from the number of selected bits.
    #[must_use]
    pub fn new(
        status: u8,
        scanned_channels: ChannelsField,
        total_transmissions: u16,
        transmission_failures: u16,
        energy_values: Box<[u8]>,
    ) -> Option<Self> {
        let channel_count = u8::try_from(scanned_channels.channels().bits().count_ones()).ok()?;
        (energy_values.len() == usize::from(channel_count)).then_some(Self {
            status,
            scanned_channels,
            total_transmissions,
            transmission_failures,
            energy_values,
        })
    }

    /// Return the raw MLME-SCAN.confirm status.
    #[must_use]
    pub const fn status(&self) -> u8 {
        self.status
    }

    /// Return the channel page and channels represented in the report.
    #[must_use]
    pub const fn scanned_channels(&self) -> ChannelsField {
        self.scanned_channels
    }

    /// Return the transmission counts supplied by the NCP.
    #[must_use]
    pub const fn transmission_counts(&self) -> (u16, u16) {
        (self.total_transmissions, self.transmission_failures)
    }

    /// Return the reported energy values in channel order.
    #[must_use]
    pub fn energy_values(&self) -> &[u8] {
        &self.energy_values
    }
}

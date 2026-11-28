use core::fmt::Formatter;
use core::iter::Chain;

use le_stream::ToLeStream;
use zb_core::node::Descriptor;
use zb_core::types::tlv::{Global, Tlv};

use crate::Status;
use crate::tlv::CommandTlvs;

const SELECTED_KEY_NEGOTIATION_TAG: u8 = 0;

crate::zdp_command! {
    /// Node Descriptor Response structure.
    NodeDescRsp => Node_Desc_rsp;
    cluster_id: 0x8002;
    group: DeviceAndServiceDiscovery;
    fields {
        nwk_addr_of_interest: u16,
        node_descriptor: Result<Descriptor, Result<Status, u8>>,
        tlvs: CommandTlvs<0x8002>,
    }
    constructor {
        /// Create a Revision 23 response with the required TLVs.
        ///
        /// Returns `None` if either required TLV is absent or an error carries success.
        #[must_use]
        pub fn new(
            nwk_addr_of_interest: u16,
            node_descriptor: Result<Descriptor, Status>,
            tlvs: CommandTlvs<0x8002>,
        ) -> Option<Self> {
            if !has_required_tlvs(&tlvs) || node_descriptor == Err(Status::Success) {
                return None;
            }
            Some(Self {
                nwk_addr_of_interest,
                node_descriptor: match node_descriptor {
                    Ok(node_descriptor) => Ok(node_descriptor),
                    Err(status) => Err(Ok(status)),
                },
                tlvs,
            })
        }
    }
    getters {
        /// Returns the network address of interest.
        #[must_use]
        pub const fn nwk_addr_of_interest(&self) -> u16 {
            self.nwk_addr_of_interest
        }

        /// Returns the descriptor result and TLVs.
        pub fn into_parts(self) -> (Result<Descriptor, Result<Status, u8>>, CommandTlvs<0x8002>) {
            (self.node_descriptor, self.tlvs)
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(
                f,
                "{} {{ nwk_addr_of_interest: {:#06X}, ",
                Self::NAME,
                self.nwk_addr_of_interest,
            )?;

            match &self.node_descriptor {
                Ok(node_descriptor) => write!(
                    f,
                    "status: {}, node_descriptor: {:?}, ",
                    Status::Success,
                    node_descriptor
                )?,
                Err(Ok(status)) => write!(f, "status: {status:?}, ")?,
                Err(Err(status)) => write!(f, "status: {status:#04X}, ")?,
            }

            write!(f, "tlvs: [")?;

            let mut tlvs = self.tlvs.iter();

            if let Some(tlv) = tlvs.next() {
                write!(f, "{tlv:?}")?;

                for tlv in tlvs {
                    write!(f, ", {tlv:?}")?;
                }
            }

            write!(f, "] }}")
        }
    }
    le_stream {
        from {
            /// Parse a `NodeDescRsp` from the given byte stream.
            ///
            /// # Examples
            ///
            /// ```
            /// use le_stream::FromLeStream;
            ///
            /// use apis_saltans_zdp::{Frame, NodeDescRsp};
            ///
            /// let bytes: [u8; _] = [5, 0, 62, 199, 1, 64, 142, 24, 18, 66, 66, 0, 0, 42, 66, 0, 0];
            /// let node_desc_rsp = Frame::<NodeDescRsp>::from_le_stream(bytes.into_iter()).unwrap();
            /// ```
            fn from_le_stream<T>(mut bytes: T) -> Option<Self>
            where
                T: Iterator<Item = u8>,
            {
                let status = Status::try_from(u8::from_le_stream(&mut bytes)?);
                let nwk_addr_of_interest = u16::from_le_stream(&mut bytes)?;

                let node_descriptor = if status == Ok(Status::Success) {
                    Ok(Descriptor::from_le_stream(&mut bytes)?)
                } else {
                    Err(status)
                };

                let tlvs = CommandTlvs::from_le_stream(&mut bytes)?;
                // Legacy responses may carry only unrelated global extensions.
                let has_method = tlvs.has_local(SELECTED_KEY_NEGOTIATION_TAG);
                let has_fragmentation = has_fragmentation_parameters(&tlvs);
                if has_method != has_fragmentation {
                    return None;
                }

                Some(Self {
                    nwk_addr_of_interest,
                    node_descriptor,
                    tlvs,
                })
            }
        }
        to {
            type Iter = Chain<
                Chain<
                    Chain<<u8 as ToLeStream>::Iter, <u16 as ToLeStream>::Iter>,
                    <Option<Descriptor> as ToLeStream>::Iter,
                >,
                <CommandTlvs<0x8002> as ToLeStream>::Iter,
            >;

            fn to_le_stream(self) -> Self::Iter {
                let (status, descriptor) = match self.node_descriptor {
                    Ok(node_descriptor) => (u8::from(Status::Success), Some(node_descriptor)),
                    Err(Ok(status)) => (u8::from(status), None),
                    Err(Err(status)) => (status, None),
                };

                status
                    .to_le_stream()
                    .chain(self.nwk_addr_of_interest.to_le_stream())
                    .chain(descriptor.to_le_stream())
                    .chain(self.tlvs.to_le_stream())
            }
        }
    }

    try_from {
        impl TryFrom<NodeDescRsp> for Descriptor {
            type Error = Result<Status, u8>;

            fn try_from(value: NodeDescRsp) -> Result<Self, Self::Error> {
                value.node_descriptor
            }
        }
    }
}

fn has_required_tlvs(tlvs: &CommandTlvs<0x8002>) -> bool {
    tlvs.has_local(SELECTED_KEY_NEGOTIATION_TAG) && has_fragmentation_parameters(tlvs)
}

fn has_fragmentation_parameters(tlvs: &CommandTlvs<0x8002>) -> bool {
    tlvs.iter()
        .any(|tlv| matches!(tlv, Tlv::Global(Global::FragmentationParameters(_))))
}

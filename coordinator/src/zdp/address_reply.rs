//! Request context for decoding replies with optional associated-device fields.

use le_stream::FromLeStream;
use zb_aps::apsde::DataRequest;
use zb_zdp::{
    AssociatedDevicePage, Command, DeviceAndServiceDiscovery, IeeeAddrReq, IeeeAddrRsp, NwkAddrReq,
    NwkAddrRsp, RequestType,
};

/// The fields of an address request that control its response payload.
#[derive(Clone, Copy, Debug)]
pub(super) struct AddressReply {
    request_type: RequestType,
    start_index: u8,
}

impl AddressReply {
    pub(super) fn from_request(request: &DataRequest<bytes::Bytes>) -> Option<Self> {
        let bytes = request.asdu().iter().copied();
        let (request_type, start_index) = match request.cluster_id() {
            NwkAddrReq::ID => {
                let command = NwkAddrReq::from_le_stream(bytes)?;
                (command.request_type().ok()?, command.start_index())
            }
            IeeeAddrReq::ID => {
                let command = IeeeAddrReq::from_le_stream(bytes)?;
                (
                    RequestType::try_from(command.request_type()).ok()?,
                    command.start_index(),
                )
            }
            _ => return None,
        };
        Some(Self {
            request_type,
            start_index,
        })
    }

    pub(super) fn decode(self, cluster: u16, payload: &[u8]) -> Option<Command> {
        let bytes = payload.iter().copied();
        let (command, start_index) = match cluster {
            NwkAddrRsp::ID => {
                let reply = NwkAddrRsp::decode_for_request(self.request_type, bytes)?;
                let start_index = reply
                    .associated_devices()
                    .and_then(AssociatedDevicePage::start_index);
                (DeviceAndServiceDiscovery::from(reply), start_index)
            }
            IeeeAddrRsp::ID => {
                let reply = IeeeAddrRsp::decode_for_request(self.request_type, bytes)?;
                let start_index = reply
                    .associated_devices()
                    .and_then(AssociatedDevicePage::start_index);
                (DeviceAndServiceDiscovery::from(reply), start_index)
            }
            _ => return None,
        };
        if start_index.is_some_and(|index| index != self.start_index) {
            return None;
        }
        Some(command.into())
    }
}

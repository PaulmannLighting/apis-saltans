use crate::SecurityStartKeyNegotiationRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Start Key Negotiation Request.
    SecurityStartKeyNegotiationReq => Security_Start_Key_Negotiation_req;
    cluster_id: 0x0040;
    group: Security;
    response: SecurityStartKeyNegotiationRsp;
    fields {
        tlvs: CommandTlvs<0x0040>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0040> {
            &self.tlvs
        }

    }
}

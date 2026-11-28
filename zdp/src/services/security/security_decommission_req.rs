use crate::SecurityDecommissionRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Decommission Request.
    SecurityDecommissionReq => Security_Decommission_req;
    cluster_id: 0x0046;
    group: Security;
    response: SecurityDecommissionRsp;
    fields {
        tlvs: CommandTlvs<0x0046>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0046> {
            &self.tlvs
        }

    }
}

use crate::SecurityGetAuthenticationLevelRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Get Authentication Level Request.
    SecurityGetAuthenticationLevelReq => Security_Get_Authentication_Level_req;
    cluster_id: 0x0042;
    group: Security;
    response: SecurityGetAuthenticationLevelRsp;
    fields {
        tlvs: CommandTlvs<0x0042>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0042> {
            &self.tlvs
        }

    }
}

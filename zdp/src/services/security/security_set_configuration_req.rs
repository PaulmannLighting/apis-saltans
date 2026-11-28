use crate::SecuritySetConfigurationRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Set Configuration Request.
    SecuritySetConfigurationReq => Security_Set_Configuration_req;
    cluster_id: 0x0043;
    group: Security;
    response: SecuritySetConfigurationRsp;
    fields {
        tlvs: CommandTlvs<0x0043>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0043> {
            &self.tlvs
        }

    }
}

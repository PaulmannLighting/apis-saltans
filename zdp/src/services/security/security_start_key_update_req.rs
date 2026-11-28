use crate::SecurityStartKeyUpdateRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Start Key Update Request.
    SecurityStartKeyUpdateReq => Security_Start_Key_Update_req;
    cluster_id: 0x0045;
    group: Security;
    response: SecurityStartKeyUpdateRsp;
    fields {
        tlvs: CommandTlvs<0x0045>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0045> {
            &self.tlvs
        }

    }
}

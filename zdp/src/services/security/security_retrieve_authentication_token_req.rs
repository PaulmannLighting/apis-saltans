use crate::SecurityRetrieveAuthenticationTokenRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Retrieve Authentication Token Request.
    SecurityRetrieveAuthenticationTokenReq => Security_Retrieve_Authentication_Token_req;
    cluster_id: 0x0041;
    group: Security;
    response: SecurityRetrieveAuthenticationTokenRsp;
    fields {
        tlvs: CommandTlvs<0x0041>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0041> {
            &self.tlvs
        }

    }
}

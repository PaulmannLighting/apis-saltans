use crate::SecurityChallengeRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Challenge Request.
    SecurityChallengeReq => Security_Challenge_req;
    cluster_id: 0x0047;
    group: Security;
    response: SecurityChallengeRsp;
    fields {
        tlvs: CommandTlvs<0x0047>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0047> {
            &self.tlvs
        }

    }
}

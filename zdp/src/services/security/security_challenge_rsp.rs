use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Challenge Response.
    SecurityChallengeRsp => Security_Challenge_rsp;
    cluster_id: 0x8047;
    group: Security;
    fields {
        tlvs: CommandTlvs<0x8047>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x8047> {
            &self.tlvs
        }

    }
}

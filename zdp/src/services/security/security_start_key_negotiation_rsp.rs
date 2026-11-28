use crate::Status;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Start Key Negotiation Response.
    SecurityStartKeyNegotiationRsp => Security_Start_Key_Negotiation_rsp;
    cluster_id: 0x8040;
    group: Security;
    fields {
        status: u8,
        tlvs: CommandTlvs<0x8040>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x8040> {
            &self.tlvs
        }

        /// Return the status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn status(&self) -> Result<Status, u8> {
            self.status.try_into()
        }
    }
}

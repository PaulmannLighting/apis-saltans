use crate::Status;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Get Authentication Level Response.
    SecurityGetAuthenticationLevelRsp => Security_Get_Authentication_Level_rsp;
    cluster_id: 0x8042;
    group: Security;
    fields {
        status: u8,
        tlvs: CommandTlvs<0x8042>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x8042> {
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

use crate::Status;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Security Get Configuration Response.
    SecurityGetConfigurationRsp => Security_Get_Configuration_rsp;
    cluster_id: 0x8044;
    group: Security;
    fields {
        overall_status: u8,
        tlvs: CommandTlvs<0x8044>,
    }
    getters {
        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x8044> {
            &self.tlvs
        }

        /// Return the overall status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn overall_status(&self) -> Result<Status, u8> {
            self.overall_status.try_into()
        }
    }
}

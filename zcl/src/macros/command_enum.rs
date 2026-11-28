macro_rules! zcl_command_enum {
    (
        $(#[$attr:meta])*
        { $cluster_id:expr } => $cluster_name:ident;
        $(profile: $profile:expr;)?
        $($command:ident),+ $(,)?
    ) => {
        $crate::macros::zcl_command_enum! {
            @define
            [$(#[$attr])*]
            [$cluster_name]
            [cluster $cluster_id; $($profile)?]
            [$($command($command)),+]
        }
    };
    (
        $(#[$attr:meta])*
        $cluster_name:ident;
        $($command:ident),+ $(,)?
    ) => {
        $crate::macros::zcl_command_enum! {
            @define
            [$(#[$attr])*]
            [$cluster_name]
            [global]
            [$($command($command)),+]
        }
    };
    (
        $(#[$attr:meta])*
        { $cluster_id:expr } => $cluster_name:ident;
        $(profile: $profile:expr;)?
        $($variant:ident($command:ty $(, $decode:ident)?)),+ $(,)?
    ) => {
        $crate::macros::zcl_command_enum! {
            @define
            [$(#[$attr])*]
            [$cluster_name]
            [cluster $cluster_id; $($profile)?]
            [$($variant($command $(, $decode)?)),+]
        }
    };
    (
        $(#[$attr:meta])*
        $cluster_name:ident;
        $($variant:ident($command:ty $(, $decode:ident)?)),+ $(,)?
    ) => {
        $crate::macros::zcl_command_enum! {
            @define
            [$(#[$attr])*]
            [$cluster_name]
            [global]
            [$($variant($command $(, $decode)?)),+]
        }
    };
    (
        @define
        [$(#[$attr:meta])*]
        [$cluster_name:ident]
        $scope:tt
        [$($variant:ident($command:ty $(, $decode:ident)?)),+]
    ) => {
        $(#[$attr])*
        /// Available ZCL commands.
        #[derive(Clone, Debug, Eq, PartialEq, Hash)]
        pub enum Command {
            $(
                /// ZCL command variant.
                $variant($crate::storage::Owned<$command>),
            )+
        }

        impl Command {
            fn decode_payload<T, C, F>(bytes: T, into_variant: F) -> Result<Self, $crate::ParseFrameError>
            where
                T: ::core::iter::Iterator<Item = u8>,
                C: le_stream::FromLeStream,
                F: FnOnce(C) -> Self,
            {
                C::from_le_stream(bytes)
                    .map(into_variant)
                    .ok_or($crate::ParseFrameError::InsufficientPayload)
            }

            pub(crate) fn parse_zcl_frame<T>(
                header: $crate::Header,
                bytes: T,
                names: $crate::frame::NameValidation<'_>,
            ) -> ::core::result::Result<Self, $crate::ParseFrameError>
            where
                T: ::core::iter::Iterator<Item = u8>,
            {
                let _ = names;
                match (header.command_id(), header.control().direction()) {
                    $(
                        (command_id, direction)
                            if command_id == <$command as $crate::Command>::ID
                                && <$command as $crate::Command>::PARSE_DIRECTION
                                    .accepts(direction)
                                && (header.control().typ() != Ok($crate::Scope::ClusterSpecific)
                                    || header.manufacturer_code()
                                        == <$command as $crate::Command>::MANUFACTURER_CODE) =>
                        {
                            $crate::macros::zcl_command_enum! {
                                @decode [$( $decode )?] $command, $variant, bytes, names
                            }
                        }
                    )+
                    (command_id, _) => Err($crate::ParseFrameError::InvalidCommandId(command_id)),
                }
            }
        }

        $crate::macros::zcl_command_enum! {
            @cluster_impl
            $scope
        }

        impl From<Command> for $crate::Cluster {
            fn from(command: Command) -> Self {
                Self::$cluster_name(command)
            }
        }

        $(
            impl From<$command> for Command {
                fn from(command: $command) -> Self {
                    Self::$variant(command.into())
                }
            }
        )+
    };
    (@decode [] $command:ty, $variant:ident, $bytes:ident, $names:ident) => {
        Self::decode_payload($bytes, Self::$variant)
    };
    (@decode [$decode:ident] $command:ty, $variant:ident, $bytes:ident, $names:ident) => {
        <$command>::$decode($bytes, $names)
            .map(Self::from)
            .ok_or($crate::ParseFrameError::InsufficientPayload)
    };
    (@cluster_impl [global]) => {};
    (@cluster_impl [cluster $cluster_id:expr; $($profile:expr)?]) => {
        impl zb_core::ClusterSpecific<zb_core::Cluster> for Command {
            const ID: zb_core::Cluster = $cluster_id;
        }

        impl zb_core::Profiled for Command {
            const PROFILE: zb_core::Profile =
                $crate::macros::zcl_cluster_profile!([$($profile)?]);
        }
    };
}

pub(crate) use zcl_command_enum;

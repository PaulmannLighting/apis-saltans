/// Define a ZCL command payload and implement its common command traits.
///
/// Cluster-specific commands use the cluster ID to implement
/// [`zb_core::ClusterSpecific`]:
///
/// ```ignore
/// zcl_command! {
///     /// Switch a device on.
///     On {
///         { ClusterId::OnOff } => OnOff;
///         command_id: 0x01;
///         direction: Direction::ClientToServer;
///         fields;
///     }
/// }
/// ```
///
/// Global commands omit the cluster ID and implement [`crate::command::Scoped`]
/// with [`crate::Scope::Global`] instead. If the global command enum variant
/// differs from the generated type name, pass that variant explicitly. A
/// `direction` declaration implements [`crate::Directed`] and makes that
/// direction the default parsing direction. Commands accepted in both
/// directions can omit `direction` and specify `parse_direction` explicitly. A
/// `constructor` section can override the generated `new` constructor, and a
/// `getters` section can contain accessor methods. Optional `from_le_stream`
/// and `to_le_stream` sections replace the respective derive, and the final
/// `impl` section can contain custom inherent or trait implementations for the
/// type. The `response` type defines all accepted response forms: a concrete response,
/// [`crate::global::default_response::DefaultResponse`], or [`crate::MaybeDefault<T>`].
/// Global requests with a single required record list declare it with `non_empty_records`.
/// Acceptance is independent of the outgoing `disable_default_response` flag:
///
/// ```ignore
/// zcl_command! {
///     /// Read Attributes command.
///     Command {
///         Global;
///         command_id: 0x00;
///         direction: Direction::ClientToServer;
///         response: Response;
///         => crate::global::ReadAttributes;
///         fields {
///             attribute_ids: crate::storage::AttributeIds,
///         }
///
///         constructor {
///             pub const fn new(attribute_ids: crate::storage::AttributeIds) -> Self {
///                 Self { attribute_ids }
///             }
///         }
///
///         getters {
///             pub fn attribute_ids(&self) -> &[u16] {
///                 &self.attribute_ids
///             }
///         }
///
///         impl {
///             impl Command {
///                 // Custom inherent methods go here.
///             }
///         }
///     }
/// }
/// ```
macro_rules! zcl_command {
    (
        $(#[$attr:meta])*
        $command:ident {
            Global;
            command_id: $command_id:expr;
            direction: $direction:expr;
            parse_direction: $parse_direction:expr;
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            => $try_module:ident::$try_variant_or_module:ident $(::$try_variant:ident)?;
            non_empty_records {
                $field:ident: $list:ty $(,)?
            }
            $(getters { $($getter:item)* })?
        }
    ) => {
        $crate::macros::zcl_command! {
            $(#[$attr])*
            $command {
                Global;
                command_id: $command_id;
                direction: $direction;
                parse_direction: $parse_direction;
                $(disable_default_response: $disable_default_response;)?
                $(response: $response;)?
                => $try_module::$try_variant_or_module $(::$try_variant)?;
                fields {
                    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::storage::deserialize_non_empty_records"))]
                    $field: $list,
                }

                constructor {
                    /// Creates a request with at least one attribute record.
                    ///
                    /// # Panics
                    /// Panics if the list is empty. Use [`Self::try_new`] for untrusted input.
                    #[must_use]
                    pub const fn new($field: $list) -> Self {
                        assert!(!$field.is_empty(), "a ZCL attribute request needs records");
                        Self { $field }
                    }

                    /// Creates a request, returning `None` for an empty list.
                    #[must_use]
                    pub fn try_new($field: $list) -> Option<Self> {
                        (!$field.is_empty()).then_some(Self { $field })
                    }
                }

                $(getters { $($getter)* })?

                from_le_stream {
                    fn from_le_stream<I>(bytes: I) -> Option<Self>
                    where
                        I: Iterator<Item = u8>,
                    {
                        let records = <$list as ::le_stream::FromLeStream>::from_le_stream(bytes)?;
                        Self::try_new(records)
                    }
                }
            }
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            { $cluster_id:expr } => $cluster_variant:ident;
            $(profile: $profile:expr;)?
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            $(derive($($extra_derive:path),* $(,)?);)?
            fields;
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [unit]
            [$(#[$attr])*]
            [$command]
            [cluster $cluster_id; $($profile)?]
            [$cluster_variant]
            [super::$command]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            []
            $($rest)*
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            { $cluster_id:expr } => $cluster_variant:ident;
            $(profile: $profile:expr;)?
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            $(derive($($extra_derive:path),* $(,)?);)?
            fields {
                $(
                    $(#[$field_attr:meta])*
                    $field:ident: $field_ty:ty
                ),* $(,)?
            }
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [named]
            [$(#[$attr])*]
            [$command]
            [cluster $cluster_id; $($profile)?]
            [$cluster_variant]
            [super::$command]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            [$($(#[$field_attr])* $field: $field_ty,)*]
            $($rest)*
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            $cluster_variant:ident;
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            => $try_module:ident::$try_variant_or_module:ident $(::$try_variant:ident)?;
            $(derive($($extra_derive:path),* $(,)?);)?
            fields;
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [unit]
            [$(#[$attr])*]
            [$command]
            [global]
            [$cluster_variant]
            [$try_module::$try_variant_or_module $(::$try_variant)?]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            []
            $($rest)*
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            $cluster_variant:ident;
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            => $try_module:ident::$try_variant_or_module:ident $(::$try_variant:ident)?;
            $(derive($($extra_derive:path),* $(,)?);)?
            fields {
                $(
                    $(#[$field_attr:meta])*
                    $field:ident: $field_ty:ty
                ),* $(,)?
            }
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [named]
            [$(#[$attr])*]
            [$command]
            [global]
            [$cluster_variant]
            [$try_module::$try_variant_or_module $(::$try_variant)?]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            [$($(#[$field_attr])* $field: $field_ty,)*]
            $($rest)*
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            $cluster_variant:ident;
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            $(derive($($extra_derive:path),* $(,)?);)?
            fields;
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [unit]
            [$(#[$attr])*]
            [$command]
            [global]
            [$cluster_variant]
            [crate::global::$command]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            []
            $($rest)*
        }
    };
    (
        $(#[$attr:meta])*
        $command:ident {
            $cluster_variant:ident;
            command_id: $command_id:expr;
            $(direction: $direction:expr;)?
            $(parse_direction: $parse_direction:expr;)?
            $(disable_default_response: $disable_default_response:expr;)?
            $(response: $response:ty;)?
            $(derive($($extra_derive:path),* $(,)?);)?
            fields {
                $(
                    $(#[$field_attr:meta])*
                    $field:ident: $field_ty:ty
                ),* $(,)?
            }
            $($rest:tt)*
        }
    ) => {
        $crate::macros::zcl_command! {
            @parse_constructor
            [named]
            [$(#[$attr])*]
            [$command]
            [global]
            [$cluster_variant]
            [crate::global::$command]
            [$command_id]
            [$($direction)?]
            [$($parse_direction)?]
            [$(const DISABLE_DEFAULT_RESPONSE: bool = $disable_default_response;)?]
            [$($response)?]
            [$($($extra_derive),*)?]
            [$($(#[$field_attr])* $field: $field_ty,)*]
            $($rest)*
        }
    };
    (
        @parse_constructor
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        constructor { $($constructor:item)* }
        $($rest:tt)*
    ) => {
        $crate::macros::zcl_command! {
            @parse_getters
            $kind
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            [constructor { $($constructor)* }]
            $($rest)*
        }
    };
    (
        @parse_constructor
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $($rest:tt)*
    ) => {
        $crate::macros::zcl_command! {
            @parse_getters
            $kind
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            [default]
            $($rest)*
        }
    };
    (
        @parse_getters
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        getters { $($getter:item)* }
        $($rest:tt)*
    ) => {
        $crate::macros::zcl_command! {
            @parse_streams
            $kind
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            [getters { $($getter)* }]
            $($rest)*
        }
    };
    (
        @parse_getters
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        $($rest:tt)*
    ) => {
        $crate::macros::zcl_command! {
            @parse_streams
            $kind
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            []
            $($rest)*
        }
    };
    (
        @parse_streams
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        $getters:tt
        from_le_stream { $($from_le_stream:item)* }
        to_le_stream { $($to_le_stream:item)* }
        $(impl { $($custom:item)* })?
    ) => {
        $crate::macros::zcl_command! {
            @define
            $kind
            []
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            $getters
            [from_le_stream { $($from_le_stream)* }]
            [to_le_stream { $($to_le_stream)* }]
            [$($($custom)*)?]
        }
    };
    (
        @parse_streams
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        $getters:tt
        from_le_stream { $($from_le_stream:item)* }
        $(impl { $($custom:item)* })?
    ) => {
        $crate::macros::zcl_command! {
            @define
            $kind
            [le_stream::ToLeStream]
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            $getters
            [from_le_stream { $($from_le_stream)* }]
            []
            [$($($custom)*)?]
        }
    };
    (
        @parse_streams
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        $getters:tt
        to_le_stream { $($to_le_stream:item)* }
        $(impl { $($custom:item)* })?
    ) => {
        $crate::macros::zcl_command! {
            @define
            $kind
            [le_stream::FromLeStream]
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            $getters
            []
            [to_le_stream { $($to_le_stream)* }]
            [$($($custom)*)?]
        }
    };
    (
        @parse_streams
        $kind:tt
        $attrs:tt
        $command:tt
        $scope:tt
        $cluster_variant:tt
        $try_from:tt
        $command_id:tt
        $direction:tt
        $parse_direction:tt
        $disable_default_response:tt
        $response:tt
        $extra_derives:tt
        $fields:tt
        $constructor:tt
        $getters:tt
        $(impl { $($custom:item)* })?
    ) => {
        $crate::macros::zcl_command! {
            @define
            $kind
            [le_stream::FromLeStream, le_stream::ToLeStream]
            $attrs
            $command
            $scope
            $cluster_variant
            $try_from
            $command_id
            $direction
            $parse_direction
            $disable_default_response
            $response
            $extra_derives
            $fields
            $constructor
            $getters
            []
            []
            [$($($custom)*)?]
        }
    };
    (
        @define
        [unit]
        [$($stream_derive:path),*]
        [$(#[$attr:meta])*]
        [$command:ident]
        $scope:tt
        [$cluster_variant:ident]
        $try_from:tt
        [$command_id:expr]
        [$($direction:expr)?]
        $parse_direction:tt
        [$($disable_default_response:tt)*]
        [$($response:tt)*]
        [$($extra_derive:path),*]
        []
        $constructor:tt
        $getters:tt
        $from_le_stream:tt
        $to_le_stream:tt
        [$($custom:item)*]
    ) => {
        $(#[$attr])*
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[derive(
            Clone,
            Copy,
            Debug,
            Eq,
            Hash,
            Ord,
            PartialEq,
            PartialOrd
            $(, $stream_derive)*
            $(, $extra_derive)*
        )]
        pub struct $command;

        $crate::macros::zcl_command! {
            @constructor_impl
            $command
            $constructor
            []
        }

        $crate::macros::zcl_command! {
            @getters_impl
            $command
            $getters
        }

        $crate::macros::zcl_command! {
            @impls
            $command
            $scope
            [$cluster_variant]
            $try_from
            [$command_id]
            [$($direction)?]
            $parse_direction
            [$($disable_default_response)*]
            [$($response)*]
            $from_le_stream
            $to_le_stream
            [$($custom)*]
        }
    };
    (
        @define
        [named]
        [$($stream_derive:path),*]
        [$(#[$attr:meta])*]
        [$command:ident]
        $scope:tt
        [$cluster_variant:ident]
        $try_from:tt
        [$command_id:expr]
        [$($direction:expr)?]
        $parse_direction:tt
        [$($disable_default_response:tt)*]
        [$($response:tt)*]
        [$($extra_derive:path),*]
        [$($(#[$field_attr:meta])* $field:ident: $field_ty:ty,)*]
        $constructor:tt
        $getters:tt
        $from_le_stream:tt
        $to_le_stream:tt
        [$($custom:item)*]
    ) => {
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        $(#[$attr])*
        #[derive(
            Clone,
            Debug,
            Eq,
            Hash,
            Ord,
            PartialEq,
            PartialOrd
            $(, $stream_derive)*
            $(, $extra_derive)*
        )]
        pub struct $command {
            $(
                $(#[$field_attr])*
                $field: $field_ty,
            )*
        }

        $crate::macros::zcl_command! {
            @constructor_impl
            $command
            $constructor
            [$($(#[$field_attr])* $field: $field_ty,)*]
        }

        $crate::macros::zcl_command! {
            @getters_impl
            $command
            $getters
        }

        $crate::macros::zcl_command! {
            @impls
            $command
            $scope
            [$cluster_variant]
            $try_from
            [$command_id]
            [$($direction)?]
            $parse_direction
            [$($disable_default_response)*]
            [$($response)*]
            $from_le_stream
            $to_le_stream
            [$($custom)*]
        }
    };
    (
        @constructor_impl
        $command:ident
        [constructor { $($constructor:item)* }]
        $fields:tt
    ) => {
        impl $command {
            $($constructor)*
        }
    };
    (
        @constructor_impl
        $command:ident
        [default]
        []
    ) => {
        impl $command {
            /// Creates a new command payload.
            #[allow(clippy::new_without_default)]
            #[must_use]
            pub const fn new() -> Self {
                Self
            }
        }
    };
    (
        @constructor_impl
        $command:ident
        [default]
        [$($(#[$field_attr:meta])* $field:ident: $field_ty:ty,)*]
    ) => {
        impl $command {
            /// Creates a new command payload.
            #[must_use]
            pub const fn new($($field: $field_ty),*) -> Self {
                Self { $($field,)* }
            }
        }
    };
    (@getters_impl $command:ident []) => {};
    (
        @getters_impl
        $command:ident
        [getters { $($getter:item)* }]
    ) => {
        impl $command {
            $($getter)*
        }
    };
    (
        @impls
        $command:ident
        [cluster $cluster_id:expr; $($profile:expr)?]
        [$cluster_variant:ident]
        $try_from:tt
        [$command_id:expr]
        [$($direction:expr)?]
        $parse_direction:tt
        [$($disable_default_response:tt)*]
        [$($response:tt)*]
        $from_le_stream:tt
        $to_le_stream:tt
        [$($custom:item)*]
    ) => {
        impl zb_core::ClusterSpecific<zb_core::Cluster> for $command {
            const ID: zb_core::Cluster = $cluster_id;
        }

        impl zb_core::Profiled for $command {
            const PROFILE: zb_core::Profile =
                $crate::macros::zcl_cluster_profile!([$($profile)?]);
        }

        $crate::macros::zcl_command! {
            @command_impls
            $command
            [$cluster_variant]
            $try_from
            [$command_id]
            [$($direction)?]
            $parse_direction
            [$($disable_default_response)*]
            [$($response)*]
            $from_le_stream
            $to_le_stream
            [$($custom)*]
        }
    };
    (
        @impls
        $command:ident
        [global]
        [$cluster_variant:ident]
        $try_from:tt
        [$command_id:expr]
        [$($direction:expr)?]
        $parse_direction:tt
        [$($disable_default_response:tt)*]
        [$($response:tt)*]
        $from_le_stream:tt
        $to_le_stream:tt
        [$($custom:item)*]
    ) => {
        impl $crate::command::Scoped for $command {
            const SCOPE: $crate::Scope = $crate::Scope::Global;
        }

        $crate::macros::zcl_command! {
            @command_impls
            $command
            [$cluster_variant]
            $try_from
            [$command_id]
            [$($direction)?]
            $parse_direction
            [$($disable_default_response)*]
            [$($response)*]
            $from_le_stream
            $to_le_stream
            [$($custom)*]
        }
    };
    (
        @command_impls
        $command:ident
        [$cluster_variant:ident]
        $try_from:tt
        [$command_id:expr]
        [$($direction:expr)?]
        $parse_direction:tt
        [$($disable_default_response:tt)*]
        [$($response:tt)*]
        [$(from_le_stream { $($from_le_stream:item)* })?]
        [$(to_le_stream { $($to_le_stream:item)* })?]
        [$($custom:item)*]
    ) => {
        impl $crate::Command for $command {
            const ID: u8 = $command_id;
            $crate::macros::zcl_command! {
                @parse_direction_const
                [$($direction)?]
                $parse_direction
            }
            $($disable_default_response)*
        }

        $crate::macros::zcl_command! {
            @directed_impl
            $command
            [$($direction)?]
        }

        $crate::macros::zcl_command! {
            @response_impl
            $command
            [$($response)*]
        }

        $crate::macros::zcl_command! {
            @from_cluster
            $command
            [$cluster_variant]
            $try_from
        }

        $crate::macros::zcl_command! {
            @try_from_cluster
            $command
            [$cluster_variant]
            $try_from
        }

        $(
            impl le_stream::FromLeStream for $command {
                $($from_le_stream)*
            }
        )?

        $(
            impl le_stream::ToLeStream for $command {
                $($to_le_stream)*
            }
        )?

        $($custom)*
    };
    (@directed_impl $command:ident []) => {};
    (@directed_impl $command:ident [$direction:expr]) => {
        impl $crate::Directed for $command {
            const DIRECTION: $crate::Direction = $direction;
        }
    };
    (@parse_direction_const [] []) => {};
    (@parse_direction_const [$direction:expr] []) => {
        const PARSE_DIRECTION: $crate::ParseDirection =
            $crate::ParseDirection::Single($direction);
    };
    (@parse_direction_const [] [$parse_direction:expr]) => {
        const PARSE_DIRECTION: $crate::ParseDirection = $parse_direction;
    };
    (@parse_direction_const [$direction:expr] [$parse_direction:expr]) => {
        const PARSE_DIRECTION: $crate::ParseDirection = $parse_direction;
    };
    (@response_impl $command:ident []) => {};
    (@response_impl $command:ident [$response:ty]) => {
        impl zb_core::ExpectResponse<$crate::Cluster> for $command {
            type Response = $response;
        }
    };
    (
        @from_cluster
        $command:ident
        [$cluster_variant:ident]
        [$try_module:ident::$try_variant:ident]
    ) => {
        impl From<$command> for $crate::Cluster {
            fn from(command: $command) -> Self {
                Self::$cluster_variant($try_module::Command::$try_variant(command.into()))
            }
        }
    };
    (
        @from_cluster
        $command:ident
        [$cluster_variant:ident]
        [$try_module:ident::$try_submodule:ident::$try_variant:ident]
    ) => {
        impl From<$command> for $crate::Cluster {
            fn from(command: $command) -> Self {
                Self::$cluster_variant(
                    $try_module::$try_submodule::Command::$try_variant(command.into()),
                )
            }
        }
    };
    (
        @try_from_cluster
        $command:ident
        [$cluster_variant:ident]
        [$try_module:ident::$try_variant:ident]
    ) => {
        impl TryFrom<$crate::Cluster> for $command {
            type Error = $crate::Cluster;

            fn try_from(cluster: $crate::Cluster) -> Result<Self, Self::Error> {
                if let $crate::Cluster::$cluster_variant($try_module::Command::$try_variant(command)) =
                    cluster
                {
                    Ok($crate::storage::unpack(command))
                } else {
                    Err(cluster)
                }
            }
        }
    };
    (
        @try_from_cluster
        $command:ident
        [$cluster_variant:ident]
        [$try_module:ident::$try_submodule:ident::$try_variant:ident]
    ) => {
        impl TryFrom<$crate::Cluster> for $command {
            type Error = $crate::Cluster;

            fn try_from(cluster: $crate::Cluster) -> Result<Self, Self::Error> {
                if let $crate::Cluster::$cluster_variant(
                    $try_module::$try_submodule::Command::$try_variant(command),
                ) = cluster
                {
                    Ok($crate::storage::unpack(command))
                } else {
                    Err(cluster)
                }
            }
        }
    };
}

pub(crate) use zcl_command;

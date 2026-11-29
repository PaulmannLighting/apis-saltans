use le_stream::FromLeStream;
use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use crate::Status;
use crate::frame::NameValidation;
use crate::macros::zcl_command;
use crate::scenes::SceneData;

macro_rules! view_scene_response {
    ($(#[$doc:meta])* $name:ident, $command_id:literal, $serde_module:ident,
        $serde_type:literal, $allow_truncated_color:literal) => {
        zcl_command! {
            $(#[$doc])*
            #[cfg_attr(feature = "serde", serde(try_from = $serde_type))]
            $name {
                { Cluster::Scenes } => Scenes;
                command_id: $command_id;
                direction: Direction::ServerToClient;
                disable_default_response: true;
                fields {
                    status: u8,
                    group_id: Uint16,
                    scene_id: Uint8,
                    scene: Option<SceneData>,
                }

                constructor {
                    /// Creates a successful reply with the scene data.
                    #[must_use]
                    pub fn new(group_id: Uint16, scene_id: Uint8, scene: SceneData) -> Self {
                        Self { status: Status::Success.into(), group_id, scene_id, scene: Some(scene) }
                    }

                    /// Creates a failed reply from a raw status code.
                    #[must_use]
                    pub fn failure(status: u8, group_id: Uint16, scene_id: Uint8) -> Option<Self> {
                        (status != u8::from(Status::Success))
                            .then_some(Self { status, group_id, scene_id, scene: None })
                    }
                }

                getters {
                    /// Returns the command status.
                    /// # Errors
                    /// Returns the raw status code if it is unknown.
                    pub fn status(&self) -> Result<Status, u8> {
                        self.status.try_into()
                    }

                    /// Returns the reported group ID.
                    #[must_use]
                    pub const fn group_id(&self) -> Uint16 {
                        self.group_id
                    }

                    /// Returns the reported scene ID.
                    #[must_use]
                    pub const fn scene_id(&self) -> Uint8 {
                        self.scene_id
                    }

                    /// Returns the scene data on success.
                    #[must_use]
                    pub const fn scene(&self) -> Option<&SceneData> {
                        self.scene.as_ref()
                    }
                }

                from_le_stream {
                    fn from_le_stream<I>(bytes: I) -> Option<Self>
                    where
                        I: Iterator<Item = u8>,
                    {
                        Self::read_with_names(bytes, NameValidation::Utf8)
                    }
                }
            }
        }

        impl $name {
            pub(crate) fn read_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let status = u8::from_le_stream(&mut bytes)?;
                let group_id = Uint16::from_le_stream(&mut bytes)?;
                let scene_id = Uint8::from_le_stream(&mut bytes)?;
                if status == u8::from(Status::Success) {
                    let scene =
                        SceneData::read_with_extension_policy(bytes, names, $allow_truncated_color)?;
                    Some(Self::new(group_id, scene_id, scene))
                } else if bytes.next().is_none() {
                    Self::failure(status, group_id, scene_id)
                } else {
                    None
                }
            }
        }

        #[cfg(feature = "serde")]
        mod $serde_module {
            use super::{SceneData, Status, Uint8, Uint16};

            #[derive(serde::Deserialize)]
            pub(super) struct $name {
                status: u8,
                group_id: Uint16,
                scene_id: Uint8,
                scene: Option<SceneData>,
            }

            impl TryFrom<$name> for super::$name {
                type Error = &'static str;

                fn try_from(fields: $name) -> Result<Self, Self::Error> {
                    if (fields.status == u8::from(Status::Success)) != fields.scene.is_some() {
                        return Err("scene data must be present exactly when the status is success");
                    }
                    Ok(Self {
                        status: fields.status,
                        group_id: fields.group_id,
                        scene_id: fields.scene_id,
                        scene: fields.scene,
                    })
                }
            }
        }
    };
}

view_scene_response! {
    /// A View Scene reply. A successful reply reports transition time in seconds.
    ///
    /// The `relaxed-view-scene` feature repairs a terminal Color Control field set that
    /// declares 13 bytes but supplies the first 9. The two missing values are unknown.
    ViewSceneResponse, 0x01, view_scene_fields, "view_scene_fields::ViewSceneResponse", true
}

view_scene_response! {
    /// An Enhanced View Scene reply. A successful reply reports transition time in deciseconds.
    EnhancedViewSceneResponse, 0x41, enhanced_view_scene_fields,
    "enhanced_view_scene_fields::EnhancedViewSceneResponse", false
}

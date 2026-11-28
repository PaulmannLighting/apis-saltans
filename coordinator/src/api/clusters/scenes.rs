use zb_aps::apsde::{IndividualEndpoint, NetworkDestination, RequestDestination};
use zb_core::GroupId;
use zb_core::types::{Uint8, Uint16};
use zb_core::units::Deciseconds;
use zb_zcl::scenes::{
    AddScene, CopyScene, EnhancedAddScene, EnhancedViewScene, EnhancedViewSceneResponse,
    GetSceneMembership, GetSceneMembershipResponse, RecallScene, RemoveAllScenes, RemoveScene,
    SceneData, StoreScene, ViewScene, ViewSceneResponse,
};

use crate::api::zcl::request_without_response;
use crate::{Error, StatusExt, Zcl};

const NO_GROUP: Uint16 = Uint16::MIN;

/// Operations on a device’s Zigbee Scenes cluster.
///
/// Every operation requires the local APS source endpoint. A group ID of `None` selects scenes
/// without a group and is encoded as 0x0000. These scenes require unicast delivery.
/// Callers select scene IDs and arrange any required group membership on the devices.
pub trait Scenes {
    /// Adds or replaces a scene with a transition time in seconds.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn add_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        scene: SceneData,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Adds or replaces a scene with a transition time in deciseconds.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn enhanced_add_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        scene: SceneData,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Reads a scene, including its transition time in seconds, name, and stored attributes.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn view_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> impl Future<Output = Result<ViewSceneResponse, Error>> + Send;

    /// Reads a scene, including its transition time in deciseconds, name, and stored attributes.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn enhanced_view_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> impl Future<Output = Result<EnhancedViewSceneResponse, Error>> + Send;

    /// Removes one scene.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn remove_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Removes all scenes for the specified group, or all ungrouped scenes when `group_id` is `None`.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn remove_all_scenes(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Stores the endpoint’s current scene attributes under the given scene ID.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn store_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Copies a scene on the endpoint from one group and scene ID pair to another.
    /// With `copy_all` set, the device copies all scenes between the two groups and ignores the IDs.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn copy_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        from: (Option<GroupId>, u8),
        to: (Option<GroupId>, u8),
        copy_all: bool,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Reads the endpoint’s reported scene table capacity and scene IDs for the selected group.
    /// # Errors
    /// Returns an [`Error`] if the exchange fails or the device rejects the command.
    fn get_scene_membership(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
    ) -> impl Future<Output = Result<GetSceneMembershipResponse, Error>> + Send;

    /// Recalls a scene via unicast or group delivery.
    ///
    /// Pass `None` as the transition override to use the stored transition. ZCL Default
    /// Responses are disabled. Success reports transmission completion.
    /// # Errors
    /// Returns an [`Error`] if the destination is invalid or the command fails to queue or transmit.
    fn recall_scene(
        &self,
        destination: RequestDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        transition_override: Option<Deciseconds>,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

impl<T> Scenes for T
where
    T: Zcl + Sync,
{
    async fn add_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        scene: SceneData,
    ) -> Result<(), Error> {
        self.communicate_command(
            destination.into(),
            source_endpoint,
            AddScene::new(encode_group_id(group_id), Uint8::new(scene_id), scene),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn enhanced_add_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        scene: SceneData,
    ) -> Result<(), Error> {
        self.communicate_command(
            destination.into(),
            source_endpoint,
            EnhancedAddScene::new(encode_group_id(group_id), Uint8::new(scene_id), scene),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn view_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> Result<ViewSceneResponse, Error> {
        let response = self
            .communicate_command(
                destination.into(),
                source_endpoint,
                ViewScene::new(encode_group_id(group_id), Uint8::new(scene_id)),
            )
            .await?
            .await?;
        response.status().ensure_success()?;
        Ok(response)
    }

    async fn enhanced_view_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> Result<EnhancedViewSceneResponse, Error> {
        let response = self
            .communicate_command(
                destination.into(),
                source_endpoint,
                EnhancedViewScene::new(encode_group_id(group_id), Uint8::new(scene_id)),
            )
            .await?
            .await?;
        response.status().ensure_success()?;
        Ok(response)
    }

    async fn remove_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> Result<(), Error> {
        self.communicate_command(
            destination.into(),
            source_endpoint,
            RemoveScene::new(encode_group_id(group_id), Uint8::new(scene_id)),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn remove_all_scenes(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
    ) -> Result<(), Error> {
        self.communicate_command(
            destination.into(),
            source_endpoint,
            RemoveAllScenes::new(encode_group_id(group_id)),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn store_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
    ) -> Result<(), Error> {
        self.communicate_command(
            destination.into(),
            source_endpoint,
            StoreScene::new(encode_group_id(group_id), Uint8::new(scene_id)),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn copy_scene(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        from: (Option<GroupId>, u8),
        to: (Option<GroupId>, u8),
        copy_all: bool,
    ) -> Result<(), Error> {
        let (from_group, from_scene) = from;
        let (to_group, to_scene) = to;
        self.communicate_command(
            destination.into(),
            source_endpoint,
            CopyScene::new(
                u8::from(copy_all),
                encode_group_id(from_group),
                Uint8::new(from_scene),
                encode_group_id(to_group),
                Uint8::new(to_scene),
            ),
        )
        .await?
        .await?
        .status()
        .ensure_success()
    }

    async fn get_scene_membership(
        &self,
        destination: NetworkDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
    ) -> Result<GetSceneMembershipResponse, Error> {
        let response = self
            .communicate_command(
                destination.into(),
                source_endpoint,
                GetSceneMembership::new(encode_group_id(group_id)),
            )
            .await?
            .await?;
        response.status().ensure_success()?;
        Ok(response)
    }

    async fn recall_scene(
        &self,
        destination: RequestDestination,
        source_endpoint: IndividualEndpoint,
        group_id: Option<GroupId>,
        scene_id: u8,
        transition_override: Option<Deciseconds>,
    ) -> Result<(), Error> {
        let valid_destination = match destination {
            RequestDestination::Network { endpoint, .. }
            | RequestDestination::Extended { endpoint, .. } => {
                IndividualEndpoint::new(endpoint).is_some()
            }
            RequestDestination::Group { .. } => group_id.is_some(),
            RequestDestination::Bound | RequestDestination::Broadcast { .. } => false,
        };
        if !valid_destination {
            return Err(Error::InvalidSceneRecallDestination(destination));
        }

        self.transmit(request_without_response(
            destination,
            source_endpoint,
            RecallScene::new(
                encode_group_id(group_id),
                Uint8::new(scene_id),
                transition_override.map(Uint16::from),
            ),
        ))
        .await
    }
}

fn encode_group_id(group_id: Option<GroupId>) -> Uint16 {
    group_id.map_or(NO_GROUP, |id| Uint16::new(id.as_u16()))
}

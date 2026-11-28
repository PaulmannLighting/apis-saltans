//! Scenes cluster.

pub use self::attributes::{
    CurrentGroup, Id, LastConfiguredBy, Readable, Reportable, SendReport, Writable,
};
pub use self::commands::{
    AddScene, AddSceneResponse, Command, CopyScene, CopySceneResponse, EnhancedAddScene,
    EnhancedAddSceneResponse, EnhancedViewScene, EnhancedViewSceneResponse, GetSceneMembership,
    GetSceneMembershipResponse, RecallScene, RemoveAllScenes, RemoveAllScenesResponse, RemoveScene,
    RemoveSceneResponse, StoreScene, StoreSceneResponse, ViewScene, ViewSceneResponse,
};
pub use self::scene_table::{
    ExtensionFieldSets, ExtensionFieldSetsError, SceneTable, SceneTableExtension,
    SceneTransitionFraction,
};
pub use self::types::{InvalidSceneName, SceneData, SceneList, SceneName};

mod attributes;
mod commands;
mod scene_table;
#[cfg(test)]
mod tests;
mod types;

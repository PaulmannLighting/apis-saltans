use zb_core::Cluster;

pub use self::color_loop_set::ColorLoopSet;
pub use self::enhanced_move_hue::EnhancedMoveHue;
pub use self::enhanced_move_to_hue::EnhancedMoveToHue;
pub use self::enhanced_move_to_hue_and_saturation::EnhancedMoveToHueAndSaturation;
pub use self::enhanced_step_hue::EnhancedStepHue;
pub use self::move_color::MoveColor;
pub use self::move_color_temperature::MoveColorTemperature;
pub use self::move_hue::MoveHue;
pub use self::move_saturation::MoveSaturation;
pub use self::move_to_color::MoveToColor;
pub use self::move_to_color_temperature::MoveToColorTemperature;
pub use self::move_to_hue::MoveToHue;
pub use self::move_to_hue_and_saturation::MoveToHueAndSaturation;
pub use self::move_to_saturation::MoveToSaturation;
pub use self::step_color::StepColor;
pub use self::step_color_temperature::StepColorTemperature;
pub use self::step_hue::StepHue;
pub use self::step_saturation::StepSaturation;
pub use self::stop_move_step::StopMoveStep;
use crate::macros::zcl_command_enum;

pub mod color_loop_set;
mod enhanced_move_hue;
mod enhanced_move_to_hue;
mod enhanced_move_to_hue_and_saturation;
mod enhanced_step_hue;
mod move_color;
mod move_color_temperature;
pub mod move_hue;
pub mod move_saturation;
mod move_to_color;
mod move_to_color_temperature;
pub mod move_to_hue;
mod move_to_hue_and_saturation;
mod move_to_saturation;
mod step_color;
mod step_color_temperature;
pub mod step_hue;
pub mod step_saturation;
mod stop_move_step;

// Enumeration of all commands in the `Color Control` cluster.
zcl_command_enum! {
    { Cluster::ColorControl } => ColorControl;
    MoveToHue(MoveToHue),
    MoveHue(MoveHue),
    StepHue(StepHue),
    MoveToSaturation(MoveToSaturation),
    MoveSaturation(MoveSaturation),
    StepSaturation(StepSaturation),
    MoveToHueAndSaturation(MoveToHueAndSaturation),
    MoveToColor(MoveToColor),
    MoveColor(MoveColor),
    StepColor(StepColor),
    MoveToColorTemperature(MoveToColorTemperature),
    EnhancedMoveToHue(EnhancedMoveToHue),
    EnhancedMoveHue(EnhancedMoveHue),
    EnhancedStepHue(EnhancedStepHue),
    EnhancedMoveToHueAndSaturation(EnhancedMoveToHueAndSaturation),
    ColorLoopSet(ColorLoopSet),
    StopMoveStep(StopMoveStep),
    MoveColorTemperature(MoveColorTemperature),
    StepColorTemperature(StepColorTemperature),
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::ToLeStream;

    use super::Command;
    use crate::{Cluster, Frame};

    #[test]
    fn dispatches_and_encodes_color_control_command_ids() {
        const CLUSTER: u16 = 0x0300;
        const MOVE: &[u8] = &[0x01, 0x42, 0x04, 1, 2, 0, 0];
        const STEP: &[u8] = &[0x01, 0x42, 0x05, 1, 2, 3, 0, 0];
        const STOP: &[u8] = &[0x01, 0x42, 0x47, 0, 0];

        for wire in [MOVE, STEP, STOP] {
            let frame = Frame::parse(CLUSTER, wire.iter().copied()).unwrap();
            let (expected, payload) = match frame.into_payload() {
                Cluster::ColorControl(Command::MoveSaturation(command)) => {
                    (MOVE, command.to_le_stream().collect::<Vec<_>>())
                }
                Cluster::ColorControl(Command::StepSaturation(command)) => {
                    (STEP, command.to_le_stream().collect())
                }
                Cluster::ColorControl(Command::StopMoveStep(command)) => {
                    (STOP, command.to_le_stream().collect())
                }
                _ => panic!("unexpected Color Control command"),
            };
            assert_eq!(wire, expected);
            assert_eq!(payload, &wire[3..]);
        }
    }
}

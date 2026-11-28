//! Composite data types.

pub use self::collection::{Array, Bag, Set, Structure};
pub use self::long::{LongOctStr, LongString};
pub use self::oct_str::OctStr;
pub use self::string::String;

mod collection;
mod long;
mod oct_str;
mod storage;
mod string;

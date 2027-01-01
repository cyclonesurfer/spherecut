//! The tools' operations (a1-plan section 6): one request type and one
//! response type each, the same for `spherecut mcp` and `spherecut call`.

pub mod analyze;
pub mod check;
pub mod clips;
pub mod compare;
pub mod doctor;
pub mod edit;
pub mod exposure;
pub mod job;
pub mod look;
pub mod probe;
pub mod project;
pub mod render;
pub mod sequence;
pub mod timeline;

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{ToolError, codes};
use crate::roots::Roots;
use crate::rpc::CallCx;

/// What an op runs with: the roots its paths open under, its call's
/// deadline, stop and progress, and how much base64 an image inline may
/// take.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<'a> {
    pub roots: &'a Roots,
    pub call: &'a CallCx,
    pub image_budget: usize,
}

/// `args` as the tool's request type. The schema has already passed
/// them, so this fails only where the schema can't say (a bug, which the
/// schema tests look for).
pub(crate) fn request<T: DeserializeOwned>(args: Value) -> Result<T, ToolError> {
    serde_json::from_value(args)
        .map_err(|e| ToolError::new(codes::BAD_ARGUMENT, format!("the arguments don't fit: {e}")))
}

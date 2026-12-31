//! The map of a realm: what a system and its bodies are called, and which systems are in reach
//! (`docs/adr/0019-generated-systems.md`, D6).

use crate::path_id::PathId;

/// The catalogue designation of a generated system or body, from its ID alone: `gen:/prime/s3-4`
/// is `PRIME 3-4`, and a body of it adds its slot.
pub(crate) fn designation(id: &PathId) -> String {
    let mut steps = id.path().split('/');
    let mut name = steps.next().unwrap_or_default().to_ascii_uppercase();
    if let Some(cell) = steps.next() {
        name = format!("{name} {}", cell.strip_prefix('s').unwrap_or(cell));
    }
    if let Some(slot) = steps.next() {
        name = format!("{name} {slot}");
    }
    name
}

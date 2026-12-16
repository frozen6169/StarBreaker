//! Export-free listing of a ship's paint variants. [`list_ship_paints`] returns
//! one [`ShipPaint`] per variant the decomposed exporter would write to
//! `paints.json`, using the same collection and display-name lookup but
//! without loading materials or geometry.

use std::collections::HashMap;

use starbreaker_datacore::database::Database;
use starbreaker_datacore::types::Record;
use starbreaker_p4k::MappedP4k;

use super::palette::{
    build_paint_display_name_map, collect_paint_variants_for_entity, load_localization_map,
};

/// Metadata of one paint variant of a ship.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipPaint {
    /// SubGeometry tag that selects the variant.
    pub tag: String,
    /// Palette ID as written to `paints.json`.
    pub palette_id: Option<String>,
    /// Localized name; `None` when the game data provides none.
    pub display_name: Option<String>,
    /// P4k-relative material path; `None` for palette-only paints.
    pub material_path: Option<String>,
}

/// List the paint variants of `record`, a ship `EntityClassDefinition`.
pub fn list_ship_paints(db: &Database, p4k: &MappedP4k, record: &Record) -> Vec<ShipPaint> {
    let display_names = build_paint_display_name_map(db, &load_localization_map(p4k));
    paints_with_names(db, record, &display_names)
}

/// [`list_ship_paints`] with an already built display-name map.
pub(super) fn paints_with_names(
    db: &Database,
    record: &Record,
    display_names: &HashMap<String, String>,
) -> Vec<ShipPaint> {
    collect_paint_variants_for_entity(db, record, display_names)
        .into_iter()
        .map(|variant| ShipPaint {
            tag: variant.subgeometry_tag,
            palette_id: variant.palette_id,
            display_name: variant.display_name,
            material_path: variant.material_path,
        })
        .collect()
}

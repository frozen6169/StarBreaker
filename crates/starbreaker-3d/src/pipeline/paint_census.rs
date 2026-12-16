//! Paint listings for every ship at once. [`ship_paint_census`] groups ship
//! records by their `VehicleComponentParams.vehicleName` localization key (AI
//! and mission variants share their ship's key; named models have their own)
//! and lists the paints of each group's base record.

use std::collections::BTreeMap;

use starbreaker_datacore::QueryResultExt;
use starbreaker_datacore::database::Database;
use starbreaker_datacore::query::value::Value;
use starbreaker_p4k::MappedP4k;

use super::paint_catalogue::{ShipPaint, paints_with_names};
use super::palette::{
    build_paint_display_name_map, load_localization_map, localization_key_from_value,
};

/// The paints of one ship.
#[derive(Debug, Clone)]
pub struct ShipPaintSummary {
    /// Localized ship name, or the localization key when it has no text.
    pub name: String,
    /// Base record the paints were listed for.
    pub record: String,
    /// Number of records sharing the ship's name key, the base included.
    pub records: usize,
    pub paints: Vec<ShipPaint>,
}

/// Paints of every ship under `entities/spaceships/`.
#[derive(Debug, Clone)]
pub struct ShipPaintCensus {
    pub ships: Vec<ShipPaintSummary>,
    /// Ship records that carry no vehicle name key and so belong to no ship.
    pub ungrouped_records: usize,
}

/// List the paints of every ship, one entry per vehicle name key.
pub fn ship_paint_census(db: &Database, p4k: &MappedP4k) -> Result<ShipPaintCensus, String> {
    let compiled = db
        .compile_rooted::<Value>(
            "EntityClassDefinition.Components[VehicleComponentParams].vehicleName",
        )
        .optional()
        .map_err(|e| format!("cannot query vehicle names: {e}"))?
        .ok_or_else(|| "DataCore has no VehicleComponentParams.vehicleName".to_string())?;

    let mut found = Vec::new();
    for record in db.records_by_type_name("EntityClassDefinition") {
        let path = db.resolve_string(record.file_name_offset).to_lowercase();
        if !db.is_main_record(record) || !path.contains("entities/spaceships/") {
            continue;
        }
        let full = db.resolve_string2(record.name_offset);
        let key = db
            .query_single::<Value>(&compiled, record)
            .ok()
            .flatten()
            .and_then(|value| localization_key_from_value(&value));
        found.push((full.rsplit('.').next().unwrap_or(full), key, record));
    }

    let keyed: Vec<_> = found.iter().map(|(name, key, _)| (*name, key.as_deref())).collect();
    let by_name: BTreeMap<_, _> = found.iter().map(|(name, _, record)| (*name, *record)).collect();
    let localization = load_localization_map(p4k);
    let display_names = build_paint_display_name_map(db, &localization);
    let ships = group_by_key(&keyed)
        .into_iter()
        .map(|group| ShipPaintSummary {
            name: localization.get(group.key).cloned().unwrap_or_else(|| group.key.to_string()),
            record: group.base.to_string(),
            records: group.records,
            paints: paints_with_names(db, by_name[group.base], &display_names),
        })
        .collect();

    Ok(ShipPaintCensus {
        ships,
        ungrouped_records: keyed.iter().filter(|(_, key)| key.is_none()).count(),
    })
}

/// One ship: its base record name and how many records share its name key.
#[derive(Debug, PartialEq)]
struct Group<'a> {
    key: &'a str,
    base: &'a str,
    records: usize,
}

/// Group `(record name, name key)` pairs by key. The base is the shortest
/// record name, ties broken alphabetically. Records without a key are skipped.
fn group_by_key<'a>(records: &[(&'a str, Option<&'a str>)]) -> Vec<Group<'a>> {
    let mut groups: BTreeMap<&str, Group<'a>> = BTreeMap::new();
    for &(name, key) in records {
        let Some(key) = key else { continue };
        let group = groups.entry(key).or_insert(Group { key, base: name, records: 0 });
        group.records += 1;
        if (name.len(), name) < (group.base.len(), group.base) {
            group.base = name;
        }
    }
    groups.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::{group_by_key, Group};

    #[test]
    fn variants_sharing_a_key_are_one_ship_with_the_shortest_base() {
        let records = [
            ("MAKE_Kite_AI_CIV", Some("name_kite")),
            ("MAKE_Kite", Some("name_kite")),
            ("MAKE_Kite_Template", Some("name_kite")),
        ];
        assert_eq!(
            group_by_key(&records),
            vec![Group { key: "name_kite", base: "MAKE_Kite", records: 3 }]
        );
    }

    #[test]
    fn a_model_with_its_own_key_is_not_folded_into_its_name_prefix() {
        let records = [
            ("MAKE_Kite", Some("name_kite")),
            ("MAKE_Kite_MAX", Some("name_kite_max")),
        ];
        assert_eq!(group_by_key(&records).len(), 2);
    }

    #[test]
    fn base_does_not_depend_on_record_order() {
        let a = [("MAKE_Kite_B", Some("k")), ("MAKE_Kite_A", Some("k"))];
        let b = [a[1], a[0]];
        assert_eq!(group_by_key(&a), group_by_key(&b));
        assert_eq!(group_by_key(&a)[0].base, "MAKE_Kite_A");
    }

    #[test]
    fn records_without_a_key_are_skipped() {
        assert!(group_by_key(&[("MAKE_Loose", None)]).is_empty());
    }
}

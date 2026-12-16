//! Tab-separated rendering of `system_locations` results: one row per
//! biome + sector with the count and names of its locations. [`render_table`]
//! takes the location and summary JSON that `system_locations` already builds,
//! and appends a warning line for any summary check that failed.

use std::collections::BTreeMap;

use serde_json::Value;

/// Cell text for a value the data does not provide.
const MISSING: &str = "-";

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub(crate) fn render_table(locations: &[Value], summary: &Value) -> String {
    // (biome, sector name, sector id): the id keeps same-named sectors apart.
    let mut rows: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for location in locations {
        let text = |pointer: &str| location.pointer(pointer).and_then(Value::as_str);
        let key = (
            text("/biome").map_or_else(|| MISSING.to_string(), capitalise),
            text("/sector/name").or_else(|| text("/sector/entity_id")).unwrap_or(MISSING).to_string(),
            text("/sector/entity_id").unwrap_or(MISSING).to_string(),
        );
        let name = text("/name").or_else(|| text("/entity_id")).unwrap_or(MISSING);
        rows.entry(key).or_default().push(name.to_string());
    }

    let mut lines = vec!["Biome\tSector\tCount\tLocations".to_string()];
    for ((biome, sector, _), mut names) in rows {
        names.sort_by_cached_key(|name| name.to_lowercase());
        lines.push(format!("{biome}\t{sector}\t{}\t{}", names.len(), names.join(", ")));
    }

    let mut warnings = Vec::new();
    for check in ["orphan_nav_point_files", "marker_undetermined"] {
        match summary.get(check).and_then(Value::as_u64) {
            Some(0) => {}
            Some(n) => warnings.push(format!("WARNING: {check} = {n}")),
            None => warnings.push(format!("WARNING: {check} is missing from the summary")),
        }
    }
    let unresolved: Vec<&str> = summary
        .get("unresolved_record_guids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !unresolved.is_empty() {
        warnings.push(format!("WARNING: unresolved_record_guids = {}", unresolved.join(", ")));
    }
    if !warnings.is_empty() {
        lines.push(String::new());
        lines.append(&mut warnings);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::render_table;
    use serde_json::{json, Value};

    fn loc(name: &str, biome: &str, sector_id: &str, sector: &str) -> Value {
        json!({
            "name": name,
            "entity_id": "synthetic_location",
            "biome": biome,
            "sector": { "entity_id": sector_id, "name": sector },
        })
    }

    fn healthy() -> Value {
        json!({
            "orphan_nav_point_files": 0,
            "marker_undetermined": 0,
            "unresolved_record_guids": [],
        })
    }

    #[test]
    fn groups_by_biome_and_sector_sorted_with_counts() {
        let locations = [
            loc("Zed Site", "synthb", "s_b_001", "Second Sector"),
            loc("beta Post", "syntha", "s_a_001", "First Sector"),
            loc("Alpha Post", "syntha", "s_a_001", "First Sector"),
        ];
        assert_eq!(
            render_table(&locations, &healthy()),
            "Biome\tSector\tCount\tLocations\n\
             Syntha\tFirst Sector\t2\tAlpha Post, beta Post\n\
             Synthb\tSecond Sector\t1\tZed Site"
        );
    }

    #[test]
    fn keeps_sectors_that_share_a_biome_on_separate_rows() {
        let locations = [
            loc("Two", "syntha", "s_a_002", "Sector Two"),
            loc("One", "syntha", "s_a_001", "Sector One"),
        ];
        assert_eq!(
            render_table(&locations, &healthy()),
            "Biome\tSector\tCount\tLocations\n\
             Syntha\tSector One\t1\tOne\n\
             Syntha\tSector Two\t1\tTwo"
        );
    }

    #[test]
    fn missing_fields_are_shown_not_dropped() {
        let locations = [json!({ "name": null, "entity_id": "loose_001", "biome": null, "sector": null })];
        assert_eq!(
            render_table(&locations, &healthy()),
            "Biome\tSector\tCount\tLocations\n-\t-\t1\tloose_001"
        );
    }

    #[test]
    fn failed_summary_checks_are_appended_as_warnings() {
        let summary = json!({
            "orphan_nav_point_files": 3,
            "marker_undetermined": 2,
            "unresolved_record_guids": ["synthetic-guid"],
        });
        assert_eq!(
            render_table(&[], &summary),
            "Biome\tSector\tCount\tLocations\n\n\
             WARNING: orphan_nav_point_files = 3\n\
             WARNING: marker_undetermined = 2\n\
             WARNING: unresolved_record_guids = synthetic-guid"
        );
    }
}

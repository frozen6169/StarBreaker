//! `system_locations` MCP tool — named locations of a system container, linked
//! to their StarMap record and judged for a usable quantum marker.
//!
//! Chain (see `docs/system-locations-starmap.md`): a `<Child guid>` of the
//! container XML → CRC-32C of the guid string (decimal) →
//! `<stem>\metadata\<crc>\entitycomponentnavpointmetadata.xml` →
//! `NavPoint@StarMapRecordGUID` → DataCore record (`StarMapPreset` or
//! `StarMapObject`) → its `StarMapObjectType.validQuantumTravelDestination`
//! plus `hideInStarmap` / `blockTravel`.
//!
//! Everything is derived from the archive and DataCore at run time: no preset,
//! type, name or count is hard-coded. A field the record does not carry yields
//! an undetermined verdict (`usable: null`), never a defaulted one.
//!
//! Pure pieces (unit-tested without game data): [`crc32c`],
//! [`split_entity_name`], [`parse_locations`], [`parse_nav_point`],
//! [`evaluate_marker`]. [`system_locations_impl`] wires them to the P4k.
//! Registration is a thin `#[tool]` shim in `tools.rs`.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::tools::StarBreakerMcp;

/// Shape of the tool response.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct SystemLocationsRequest {
    #[schemars(description = "'table' (default): tab-separated Biome, Sector, Count, Locations over all matching locations. 'json': full per-location detail and summary.")]
    pub format: Option<OutputFormat>,
    #[serde(alias = "socpak_path")]
    #[schemars(description = "Path to a system container .socpak in P4k (case-insensitive, Data\\ prefix optional), e.g. 'ObjectContainers\\PU\\system\\<system>\\<container>.socpak'. Its main '<container>.xml' entry is the location tree.")]
    pub path: String,
    #[schemars(description = "Only locations with a display name, i.e. an entityName of the form 'id (Display Name)'. Default true.")]
    pub named_only: Option<bool>,
    #[schemars(description = "Only locations whose marker verdict is usable=true. Default true for format=table, false for format=json.")]
    pub usable_only: Option<bool>,
    #[schemars(description = "format=json only: maximum number of locations to return. Default 200. The summary always covers every location.")]
    pub limit: Option<u32>,
}

/// One `<Child>` of the container XML.
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub guid: String,
    pub entity_name: String,
    pub entity_id: String,
    pub display_name: Option<String>,
    pub class: Option<String>,
    pub location_type: Option<String>,
    pub pos: Option<String>,
    /// Index (into the parsed list) of the nearest enclosing `<Child>` that is
    /// itself a location, i.e. carries a guid.
    pub parent: Option<usize>,
}

/// The link read from `entitycomponentnavpointmetadata.xml`.
#[derive(Debug, Clone, PartialEq)]
pub struct NavPoint {
    pub star_map_record_guid: String,
}

/// Verdict on whether a resolved StarMap record is a usable quantum marker.
///
/// `usable` is `Some(true)` only when the record is a valid quantum-travel
/// destination that is neither hidden in the starmap nor travel-blocked,
/// `Some(false)` when any of those is known to fail, and `None` when a needed
/// field is absent and nothing known fails.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerVerdict {
    pub usable: Option<bool>,
    pub hide_in_starmap: Option<bool>,
    pub block_travel: Option<bool>,
    pub valid_qt_destination: Option<bool>,
    pub type_name: Option<String>,
    pub arrival_radius: Option<f64>,
    pub reason: String,
}

/// CRC-32C (Castagnoli, reflected polynomial `0x82F63B78`).
pub fn crc32c(data: &[u8]) -> u32 {
    const POLY: u32 = 0x82F6_3B78;
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ POLY } else { crc >> 1 };
        }
    }
    !crc
}

/// Split `id (Display Name)` into the id and the display name.
///
/// The id is everything before the first ` (`; the display name is the rest
/// minus the final `)`, so parentheses inside the display name survive. An
/// entity name that does not end in `)` is unnamed.
pub fn split_entity_name(entity_name: &str) -> (String, Option<String>) {
    if let Some(open) = entity_name.find(" (") {
        if let Some(display) = entity_name[open + 2..].strip_suffix(')') {
            return (entity_name[..open].to_string(), Some(display.to_string()));
        }
    }
    (entity_name.to_string(), None)
}

fn attr_of(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|attr| attr.key.as_ref() == key)
        .and_then(|attr| attr.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok())
        .map(|v| v.into_owned())
}

/// Every `<Child>` that carries a `guid`, in document order, each linked to its
/// nearest enclosing `<Child>` that is itself a location.
pub fn parse_locations(xml: &str) -> Result<Vec<Location>, String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out: Vec<Location> = Vec::new();
    // One entry per open `<Child>`: its index in `out`, or None when it has no guid.
    let mut open: Vec<Option<usize>> = Vec::new();
    loop {
        let event = reader.read_event_into(&mut buf);
        match &event {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "Child" => {
                let mut index = None;
                if let Some(guid) = attr_of(e, "guid") {
                    let entity_name = attr_of(e, "entityName").unwrap_or_default();
                    let (entity_id, display_name) = split_entity_name(&entity_name);
                    index = Some(out.len());
                    out.push(Location {
                        guid,
                        entity_name,
                        entity_id,
                        display_name,
                        class: attr_of(e, "class"),
                        location_type: attr_of(e, "locationType"),
                        pos: attr_of(e, "pos"),
                        parent: open.iter().rev().find_map(|o| *o),
                    });
                }
                if matches!(event, Ok(Event::Start(_))) {
                    open.push(index);
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == "Child" => {
                open.pop();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML error at byte {}: {e}", reader.error_position())),
        }
        buf.clear();
    }
    Ok(out)
}

/// The biome token of a sector entity id: the token before its trailing numeric
/// index (`sector_<variant>_<biome>_001` gives `<biome>`).
///
/// This is a naming-convention parse, not data: the container carries no
/// structured biome field. It returns `None` when the id has no trailing numeric
/// index, and nothing is matched against a list of known biomes.
pub fn biome_from_sector_id(entity_id: &str) -> Option<String> {
    let mut tokens = entity_id.rsplit('_');
    let last = tokens.next()?;
    if last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    tokens.next().filter(|t| !t.is_empty()).map(str::to_string)
}

/// The nearest enclosing sector (`locationType == "1"`), starting at `index`.
pub fn enclosing_sector(locations: &[Location], index: usize) -> Option<usize> {
    let mut at = Some(index);
    while let Some(i) = at {
        let loc = locations.get(i)?;
        if loc.location_type.as_deref() == Some("1") {
            return Some(i);
        }
        at = loc.parent;
    }
    None
}

/// The `<NavPoint>` of an `EntityComponentNavPointMetadata` document.
pub fn parse_nav_point(xml: &str) -> Result<Option<NavPoint>, String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "NavPoint" => {
                return Ok(attr_of(&e, "StarMapRecordGUID")
                    .map(|star_map_record_guid| NavPoint { star_map_record_guid }));
            }
            Ok(Event::Eof) => return Ok(None),
            Ok(_) => {}
            Err(e) => return Err(format!("XML error at byte {}: {e}", reader.error_position())),
        }
        buf.clear();
    }
}

/// The record id inside a DataCore JSON reference (`{"_RecordId_": ..}`).
pub fn reference_id(value: &Value) -> Option<String> {
    value.get("_RecordId_")?.as_str().map(str::to_string)
}

/// The field object of a DataCore record JSON (`_RecordValue_`, else the value).
fn record_fields(record: &Value) -> &Value {
    record.get("_RecordValue_").unwrap_or(record)
}

/// `hideInStarmap` / `blockTravel` live under `visibilitySettings` on a
/// `StarMapPreset` and at the top level on a `StarMapObject`.
fn visibility_flag(fields: &Value, key: &str) -> Option<bool> {
    fields
        .get("visibilitySettings")
        .and_then(|v| v.get(key))
        .or_else(|| fields.get(key))
        .and_then(Value::as_bool)
}

/// Judge a resolved record (and its resolved `type` record, when known).
pub fn evaluate_marker(record: &Value, type_record: Option<&Value>) -> MarkerVerdict {
    let fields = record_fields(record);
    let type_fields = type_record.map(record_fields);
    let hide_in_starmap = visibility_flag(fields, "hideInStarmap");
    let block_travel = visibility_flag(fields, "blockTravel");
    let valid_qt_destination = type_fields
        .and_then(|t| t.get("validQuantumTravelDestination"))
        .and_then(Value::as_bool);
    let type_name = type_fields
        .and_then(|t| t.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let arrival_radius = fields
        .get("quantumTravelData")
        .and_then(|q| q.get("arrivalRadius"))
        .and_then(Value::as_f64);

    let mut failing = Vec::new();
    if hide_in_starmap == Some(true) {
        failing.push("hideInStarmap is true");
    }
    if block_travel == Some(true) {
        failing.push("blockTravel is true");
    }
    if valid_qt_destination == Some(false) {
        failing.push("type.validQuantumTravelDestination is false");
    }
    let mut unknown = Vec::new();
    if hide_in_starmap.is_none() {
        unknown.push("hideInStarmap");
    }
    if block_travel.is_none() {
        unknown.push("blockTravel");
    }
    if valid_qt_destination.is_none() {
        unknown.push(if type_record.is_none() {
            "type (unresolved)"
        } else {
            "type.validQuantumTravelDestination"
        });
    }

    let (usable, reason) = if !failing.is_empty() {
        (Some(false), failing.join("; "))
    } else if unknown.is_empty() {
        (Some(true), "visible, travelable, valid quantum-travel destination".to_string())
    } else {
        (None, format!("undetermined: missing {}", unknown.join(", ")))
    };
    MarkerVerdict { usable, hide_in_starmap, block_travel, valid_qt_destination, type_name, arrival_radius, reason }
}

fn verdict_json(v: &MarkerVerdict) -> Value {
    json!({
        "usable": v.usable,
        "reason": v.reason,
        "hideInStarmap": v.hide_in_starmap,
        "blockTravel": v.block_travel,
        "validQuantumTravelDestination": v.valid_qt_destination,
        "type": v.type_name,
        "arrivalRadius": v.arrival_radius,
    })
}

/// A DataCore record as JSON, by guid string.
fn record_json(server: &StarBreakerMcp, guid: &str) -> Option<Value> {
    let data = server.data();
    let record = server.find_record(&data.db, guid)?;
    let bytes = starbreaker_datacore::export::to_json(&data.db, record).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// `<stem>\metadata\<crc>\entitycomponentnavpointmetadata.xml` → `<crc>`.
fn nav_key_of(entry_name: &str, stem: &str) -> Option<u32> {
    let normalized = entry_name.replace('/', "\\").to_ascii_lowercase();
    let mut parts = normalized.split('\\');
    if parts.next()? != stem || parts.next()? != "metadata" {
        return None;
    }
    let key = parts.next()?.parse().ok()?;
    (parts.next()? == "entitycomponentnavpointmetadata.xml" && parts.next().is_none()).then_some(key)
}

fn error_json(code: &str, message: String) -> String {
    serde_json::to_string_pretty(&json!({ "error_code": code, "message": message }))
        .unwrap_or_else(|_| format!("{{\"error_code\":\"{code}\"}}"))
}

pub(crate) fn system_locations_impl(server: &StarBreakerMcp, req: SystemLocationsRequest) -> String {
    let named_only = req.named_only.unwrap_or(true);
    let format = req.format.unwrap_or_default();
    let usable_only = req.usable_only.unwrap_or(format == OutputFormat::Table);
    let limit = req.limit.unwrap_or(200) as usize;

    let bytes = match server.read_p4k_file(&req.path) {
        Ok(b) => b,
        Err(e) => return error_json("socpak_unreadable", e),
    };
    let archive = match starbreaker_p4k::P4kArchive::from_bytes(&bytes) {
        Ok(a) => a,
        Err(e) => return error_json("not_a_socpak", format!("Failed to parse socpak ZIP '{}': {e}", req.path)),
    };
    let Some(stem) = req
        .path
        .rsplit(['\\', '/'])
        .next()
        .and_then(|f| f.rsplit_once('.').map(|(s, _)| s.to_ascii_lowercase()))
    else {
        return error_json("bad_path", format!("'{}' has no file stem", req.path));
    };

    let by_name: HashMap<String, &starbreaker_p4k::P4kEntry> = archive
        .entries()
        .iter()
        .map(|e| (e.name.replace('/', "\\").to_ascii_lowercase(), e))
        .collect();
    let container_entry = format!("{stem}.xml");
    let Some(container) = by_name.get(&container_entry) else {
        return error_json(
            "no_container_xml",
            format!("'{}' has no '{container_entry}' entry; is it a system container?", req.path),
        );
    };
    let container_bytes = match archive.read(container) {
        Ok(b) => b,
        Err(e) => return error_json("read_failed", format!("Failed to read '{container_entry}': {e}")),
    };
    let container_xml = StarBreakerMcp::decode_archive_entry_bytes(&container.name, &container_bytes);
    let children = match parse_locations(&container_xml) {
        Ok(c) => c,
        Err(e) => return error_json("container_parse_failed", e),
    };

    let nav_entries: HashMap<u32, &starbreaker_p4k::P4kEntry> = archive
        .entries()
        .iter()
        .filter_map(|e| nav_key_of(&e.name, &stem).map(|k| (k, e)))
        .collect();

    let mut matched_keys = std::collections::HashSet::new();
    let mut record_cache: HashMap<String, (Option<Value>, Option<Value>, MarkerVerdict)> = HashMap::new();
    let mut locations = Vec::new();
    let (mut named, mut with_nav, mut usable, mut unusable, mut undetermined) = (0, 0, 0, 0, 0);
    let mut unresolved_records = std::collections::BTreeSet::new();
    let mut locations_per_record: HashMap<String, usize> = HashMap::new();

    for (child_index, child) in children.iter().enumerate() {
        let key = crc32c(child.guid.as_bytes());
        let is_named = child.display_name.is_some();
        named += usize::from(is_named);
        let Some(entry) = nav_entries.get(&key) else { continue };
        matched_keys.insert(key);
        with_nav += 1;

        let nav = archive
            .read(entry)
            .map_err(|e| e.to_string())
            .and_then(|b| parse_nav_point(&StarBreakerMcp::decode_archive_entry_bytes(&entry.name, &b)));
        let record_guid = match &nav {
            Ok(Some(n)) => Some(n.star_map_record_guid.clone()),
            _ => None,
        };
        let verdict = match &record_guid {
            None => MarkerVerdict {
                usable: None,
                hide_in_starmap: None,
                block_travel: None,
                valid_qt_destination: None,
                type_name: None,
                arrival_radius: None,
                reason: match &nav {
                    Err(e) => format!("nav point unreadable: {e}"),
                    _ => "nav point has no StarMapRecordGUID".to_string(),
                },
            },
            Some(g) => {
                if !record_cache.contains_key(g) {
                    let record = record_json(server, g);
                    let type_record = record
                        .as_ref()
                        .and_then(|r| record_fields(r).get("type"))
                        .and_then(reference_id)
                        .and_then(|id| record_json(server, &id));
                    let verdict = match &record {
                        Some(r) => evaluate_marker(r, type_record.as_ref()),
                        None => {
                            unresolved_records.insert(g.clone());
                            MarkerVerdict {
                                usable: None,
                                hide_in_starmap: None,
                                block_travel: None,
                                valid_qt_destination: None,
                                type_name: None,
                                arrival_radius: None,
                                reason: "StarMapRecordGUID does not resolve in DataCore".to_string(),
                            }
                        }
                    };
                    record_cache.insert(g.clone(), (record, type_record, verdict));
                }
                record_cache[g].2.clone()
            }
        };
        if let Some(g) = &record_guid {
            *locations_per_record.entry(g.clone()).or_default() += 1;
        }
        match verdict.usable {
            Some(true) => usable += 1,
            Some(false) => unusable += 1,
            None => undetermined += 1,
        }

        if (named_only && !is_named) || (usable_only && verdict.usable != Some(true)) {
            continue;
        }
        let record_summary = record_guid.as_ref().map(|g| {
            let (record, _, _) = &record_cache[g];
            json!({
                "guid": g,
                "name": record.as_ref().and_then(|r| r.get("_RecordName_")).cloned(),
                "struct": record.as_ref().and_then(|r| record_fields(r).get("_Type_")).cloned(),
            })
        });
        let sector = enclosing_sector(&children, child_index).map(|i| &children[i]);
        locations.push(json!({
            "name": child.display_name,
            "sector": sector.map(|sec| json!({
                "name": sec.display_name,
                "entity_id": sec.entity_id,
            })),
            "biome": sector.and_then(|sec| biome_from_sector_id(&sec.entity_id)),
            "entity_id": child.entity_id,
            "class": child.class,
            "location_type": child.location_type,
            "guid": child.guid,
            "crc32c": key,
            "pos": child.pos,
            "star_map_record": record_summary,
            "marker": verdict_json(&verdict),
        }));
    }

    let orphan_nav_files = nav_entries.keys().filter(|k| !matched_keys.contains(k)).count();
    let mut record_guids: Vec<&String> = record_cache.keys().collect();
    record_guids.sort();
    let records: Vec<Value> = record_guids
        .into_iter()
        .map(|guid| {
            let (record, _, verdict) = &record_cache[guid];
            json!({
                "guid": guid,
                "name": record.as_ref().and_then(|r| r.get("_RecordName_")).cloned(),
                "struct": record.as_ref().and_then(|r| record_fields(r).get("_Type_")).cloned(),
                "usable": verdict.usable,
                "locations": locations_per_record.get(guid).copied().unwrap_or(0),
            })
        })
        .collect();
    let summary = json!({
        "children": children.len(),
        "named": named,
        "with_nav_point": with_nav,
        "nav_point_files": nav_entries.len(),
        "orphan_nav_point_files": orphan_nav_files,
        "marker_usable": usable,
        "marker_not_usable": unusable,
        "marker_undetermined": undetermined,
        "unresolved_record_guids": unresolved_records,
        "distinct_star_map_records": records,
    });
    if format == OutputFormat::Table {
        return crate::system_locations_table::render_table(&locations, &summary);
    }
    let total_matches = locations.len();
    locations.truncate(limit);

    serde_json::to_string_pretty(&json!({
        "container": req.path,
        "container_entry": container.name,
        "data_source": server.data().p4k_path.display().to_string(),
        "summary": summary,
        "filters": { "named_only": named_only, "usable_only": usable_only },
        "returned": locations.len(),
        "matching": total_matches,
        "truncated": total_matches > locations.len(),
        "locations": locations,
    }))
    .unwrap_or_else(|e| error_json("serialize_failed", e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_matches_the_standard_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(b""), 0);
    }

    #[test]
    fn crc32c_of_a_guid_string_is_the_metadata_key() {
        // Worked example from the container-metadata convention: the key is the
        // CRC-32C of the guid text, as an unsigned decimal.
        assert_eq!(crc32c(b"4efcc4e7-8e51-df53-4238-b4c2926d369d"), 3_331_429_721);
    }

    #[test]
    fn split_entity_name_separates_id_and_display_name() {
        assert_eq!(
            split_entity_name("location_x_001 (Some Place)"),
            ("location_x_001".to_string(), Some("Some Place".to_string()))
        );
    }

    #[test]
    fn split_entity_name_keeps_parentheses_inside_the_display_name() {
        assert_eq!(
            split_entity_name("loc_a (Depot (North))"),
            ("loc_a".to_string(), Some("Depot (North)".to_string()))
        );
    }

    #[test]
    fn split_entity_name_leaves_unnamed_entities_whole() {
        assert_eq!(split_entity_name("tile_a_001-048"), ("tile_a_001-048".to_string(), None));
        assert_eq!(split_entity_name("trailing (open"), ("trailing (open".to_string(), None));
    }

    const CONTAINER: &str = r#"<ObjectContainer name="sys">
 <ChildObjectContainers>
  <Child name="a.socpak" entityName="tile_a-001" class="ObjectContainer" guid="11111111-0000-0000-0000-000000000001" pos="1,2,3"/>
  <Child entityName="sector_s (Sector &amp; Co)" class="BaseLocationTemplate" locationType="1" guid="11111111-0000-0000-0000-000000000002">
   <ChildObjectContainers>
    <Child entityName="location_l (Place &apos;One&apos;)" class="MissionLocationTemplate" locationType="3" guid="11111111-0000-0000-0000-000000000003" pos="4,5,6"/>
    <Child entityName="no_guid_here"/>
   </ChildObjectContainers>
  </Child>
 </ChildObjectContainers>
</ObjectContainer>"#;

    #[test]
    fn parse_locations_walks_nested_children_in_order() {
        let locs = parse_locations(CONTAINER).unwrap();
        let guids: Vec<_> = locs.iter().map(|l| l.guid.as_str()).collect();
        assert_eq!(
            guids,
            [
                "11111111-0000-0000-0000-000000000001",
                "11111111-0000-0000-0000-000000000002",
                "11111111-0000-0000-0000-000000000003",
            ],
            "a Child without a guid is not a location"
        );
    }

    #[test]
    fn parse_locations_reads_names_class_type_and_position() {
        let locs = parse_locations(CONTAINER).unwrap();
        assert_eq!(locs[0].display_name, None);
        assert_eq!(locs[0].pos.as_deref(), Some("1,2,3"));
        assert_eq!(locs[1].display_name.as_deref(), Some("Sector & Co"));
        assert_eq!(locs[1].location_type.as_deref(), Some("1"));
        assert_eq!(locs[2].entity_id, "location_l");
        assert_eq!(locs[2].display_name.as_deref(), Some("Place 'One'"));
        assert_eq!(locs[2].class.as_deref(), Some("MissionLocationTemplate"));
    }

    #[test]
    fn parse_locations_links_each_location_to_its_nearest_enclosing_location() {
        let locs = parse_locations(CONTAINER).unwrap();
        assert_eq!(locs[0].parent, None);
        assert_eq!(locs[1].parent, None);
        assert_eq!(locs[2].parent, Some(1), "nested inside the sector");
    }

    #[test]
    fn parse_locations_parent_skips_enclosing_children_without_a_guid() {
        let xml = r#"<R><Child guid="g1" entityName="a"><Child entityName="no_guid"><Child guid="g3" entityName="c"/></Child></Child></R>"#;
        let locs = parse_locations(xml).unwrap();
        assert_eq!(locs[1].parent, Some(0));
    }

    #[test]
    fn enclosing_sector_walks_up_to_the_location_type_one_ancestor() {
        let loc = |t: &str, parent: Option<usize>| Location {
            guid: String::new(), entity_name: String::new(), entity_id: String::new(),
            display_name: None, class: None, location_type: Some(t.to_string()), pos: None, parent,
        };
        let locs = vec![loc("1", None), loc("2", Some(0)), loc("3", Some(1))];
        assert_eq!(enclosing_sector(&locs, 2), Some(0));
        assert_eq!(enclosing_sector(&locs, 0), Some(0), "a sector is its own sector");
        let orphan = vec![loc("3", None)];
        assert_eq!(enclosing_sector(&orphan, 0), None);
    }

    #[test]
    fn biome_is_the_token_before_the_trailing_index() {
        assert_eq!(biome_from_sector_id("sector_x_a_synthbiome_001").as_deref(), Some("synthbiome"));
        assert_eq!(biome_from_sector_id("sector_other_12").as_deref(), Some("other"));
    }

    #[test]
    fn biome_is_none_without_a_trailing_numeric_index() {
        assert_eq!(biome_from_sector_id("sector_x_a_synthbiome"), None);
        assert_eq!(biome_from_sector_id("001"), None);
        assert_eq!(biome_from_sector_id(""), None);
    }

    #[test]
    fn parse_locations_reports_malformed_xml() {
        assert!(parse_locations("<ObjectContainer><Child guid=\"x\"").is_err());
    }

    #[test]
    fn parse_nav_point_reads_the_star_map_record_guid() {
        let xml = r#"<EntityComponentNavPointMetadata>
  <Entity CryGUID="aaaaaaaa-0000-0000-0000-000000000001">
    <NavPoint StarMapRecordGUID="bbbbbbbb-0000-0000-0000-000000000002" ActionAreaId="x" Permanent="1">
      <LocationName><name hash="1" /></LocationName>
    </NavPoint>
  </Entity>
</EntityComponentNavPointMetadata>"#;
        assert_eq!(
            parse_nav_point(xml).unwrap(),
            Some(NavPoint { star_map_record_guid: "bbbbbbbb-0000-0000-0000-000000000002".to_string() })
        );
    }

    #[test]
    fn parse_nav_point_is_none_without_a_record_guid() {
        let xml = r#"<EntityComponentNavPointMetadata><Entity CryGUID="a"><NavPoint ActionAreaId="x"/></Entity></EntityComponentNavPointMetadata>"#;
        assert_eq!(parse_nav_point(xml).unwrap(), None);
    }

    #[test]
    fn reference_id_reads_a_record_reference_object() {
        let v = json!({"_RecordPath_": "file://x", "_RecordName_": "T.t", "_RecordId_": "cccccccc-0000-0000-0000-000000000003"});
        assert_eq!(reference_id(&v).as_deref(), Some("cccccccc-0000-0000-0000-000000000003"));
        assert_eq!(reference_id(&json!("file://./../x.json")), None);
        assert_eq!(reference_id(&Value::Null), None);
    }

    fn type_record(valid: Value) -> Value {
        json!({"_RecordName_": "StarMapObjectType.synthetic", "_RecordValue_": {"name": "SyntheticType", "validQuantumTravelDestination": valid}})
    }

    fn preset(hide: Value, block: Value) -> Value {
        json!({"_RecordValue_": {
            "_Type_": "StarMapPreset",
            "type": {"_RecordId_": "cccccccc-0000-0000-0000-000000000003"},
            "visibilitySettings": {"hideInStarmap": hide, "blockTravel": block},
            "quantumTravelData": {"arrivalRadius": 1234.5}
        }})
    }

    #[test]
    fn evaluate_marker_is_usable_when_visible_travelable_and_valid() {
        let v = evaluate_marker(&preset(json!(false), json!(false)), Some(&type_record(json!(true))));
        assert_eq!(v.usable, Some(true), "{v:?}");
        assert_eq!(v.type_name.as_deref(), Some("SyntheticType"));
        assert_eq!(v.arrival_radius, Some(1234.5));
    }

    #[test]
    fn evaluate_marker_rejects_hidden_blocked_or_invalid_destinations() {
        let ok_type = type_record(json!(true));
        let hidden = evaluate_marker(&preset(json!(true), json!(false)), Some(&ok_type));
        assert_eq!(hidden.usable, Some(false));
        assert!(hidden.reason.contains("hideInStarmap"), "{}", hidden.reason);

        let blocked = evaluate_marker(&preset(json!(false), json!(true)), Some(&ok_type));
        assert_eq!(blocked.usable, Some(false));
        assert!(blocked.reason.contains("blockTravel"), "{}", blocked.reason);

        let invalid = evaluate_marker(&preset(json!(false), json!(false)), Some(&type_record(json!(false))));
        assert_eq!(invalid.usable, Some(false));
        assert!(invalid.reason.contains("validQuantumTravelDestination"), "{}", invalid.reason);
    }

    #[test]
    fn evaluate_marker_reads_top_level_fields_of_a_star_map_object() {
        let object = json!({"_RecordValue_": {
            "_Type_": "StarMapObject",
            "type": {"_RecordId_": "cccccccc-0000-0000-0000-000000000003"},
            "hideInStarmap": false, "blockTravel": false,
            "quantumTravelData": {"arrivalRadius": 20.0}
        }});
        let v = evaluate_marker(&object, Some(&type_record(json!(true))));
        assert_eq!(v.usable, Some(true), "{v:?}");
        assert_eq!(v.arrival_radius, Some(20.0));
    }

    #[test]
    fn evaluate_marker_is_undetermined_not_defaulted_when_fields_are_missing() {
        let no_vis = json!({"_RecordValue_": {"_Type_": "StarMapPreset"}});
        let v = evaluate_marker(&no_vis, Some(&type_record(json!(true))));
        assert_eq!(v.usable, None, "{v:?}");
        assert!(v.reason.contains("hideInStarmap"), "{}", v.reason);

        let v = evaluate_marker(&preset(json!(false), json!(false)), None);
        assert_eq!(v.usable, None, "an unresolved type cannot be judged: {v:?}");
        assert!(v.reason.contains("type"), "{}", v.reason);
    }

    #[test]
    fn evaluate_marker_a_known_failure_wins_over_a_missing_field() {
        let v = evaluate_marker(&preset(json!(true), Value::Null), None);
        assert_eq!(v.usable, Some(false), "{v:?}");
    }
}

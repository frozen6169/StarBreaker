//! `ship_paints` MCP tool: the paint variants of one ship, with display names,
//! without running an export. [`resolve_ship`] maps a loose ship name to a
//! record under `entities/spaceships/`; [`ship_paints_impl`] lists its paints
//! through `starbreaker_3d::list_ship_paints`.

use crate::tools::StarBreakerMcp;

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ShipPaintsRequest {
    #[serde(alias = "name", alias = "query")]
    #[schemars(description = "Ship to list: a record name ('CRUS_Spirit_C1') or words from it ('Spirit C1'), case-insensitive.")]
    pub ship: String,
}

#[derive(Debug, PartialEq)]
enum Resolution<'a> {
    Found(&'a str),
    Ambiguous(Vec<&'a str>),
    NotFound,
}

/// An exact record name wins. Otherwise every word of `query` must equal an
/// underscore-separated token of the name, and the match is unique only if
/// one matching record is the name-prefix of all the others (a base ship and
/// its AI or mission variants).
fn resolve_ship<'a>(query: &str, names: &[&'a str]) -> Resolution<'a> {
    let query = query.trim().to_lowercase();
    if let Some(name) = names.iter().find(|name| name.to_lowercase() == query) {
        return Resolution::Found(name);
    }
    let words: Vec<&str> = query
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return Resolution::NotFound;
    }
    let mut matches: Vec<&'a str> = names
        .iter()
        .copied()
        .filter(|name| {
            let name = name.to_lowercase();
            words.iter().all(|word| name.split('_').any(|token| token == *word))
        })
        .collect();
    matches.sort_unstable();
    let Some(shortest) = matches.iter().copied().min_by_key(|name| name.len()) else {
        return Resolution::NotFound;
    };
    let variant_prefix = format!("{}_", shortest.to_lowercase());
    if matches
        .iter()
        .all(|name| *name == shortest || name.to_lowercase().starts_with(&variant_prefix))
    {
        Resolution::Found(shortest)
    } else {
        Resolution::Ambiguous(matches)
    }
}

/// One header block plus a tab-separated row per paint, named paints first.
fn render(record: &str, source: &str, mut paints: Vec<starbreaker_3d::ShipPaint>) -> String {
    paints.sort_by_cached_key(|paint| {
        (paint.display_name.is_none(), paint.display_name.clone(), paint.tag.clone())
    });
    let named = paints.iter().filter(|paint| paint.display_name.is_some()).count();
    let mut lines = vec![
        format!("Ship: {record}"),
        format!("Data: {source}"),
        format!("Paints: {} ({named} named, {} unnamed)", paints.len(), paints.len() - named),
        "Note: paints are matched per ship family; equip restrictions are not checked.".to_string(),
        String::new(),
        "Name\tTag\tPalette\tOwn materials".to_string(),
    ];
    for paint in paints {
        lines.push(format!(
            "{}\t{}\t{}\t{}",
            paint.display_name.as_deref().unwrap_or("-"),
            paint.tag,
            paint.palette_id.as_deref().unwrap_or("-"),
            if paint.material_path.is_some() { "yes" } else { "no" },
        ));
    }
    lines.join("\n")
}

pub(crate) fn ship_paints_impl(server: &StarBreakerMcp, req: ShipPaintsRequest) -> String {
    let data = server.data();
    let db = &data.db;
    let ships: Vec<_> = db
        .records_by_type_name("EntityClassDefinition")
        .filter(|record| db.is_main_record(record))
        .filter(|record| {
            db.resolve_string(record.file_name_offset)
                .to_lowercase()
                .contains("entities/spaceships/")
        })
        .map(|record| {
            let name = db.resolve_string2(record.name_offset);
            (name.rsplit('.').next().unwrap_or(name), record)
        })
        .collect();
    let names: Vec<&str> = ships.iter().map(|(name, _)| *name).collect();
    match resolve_ship(&req.ship, &names) {
        Resolution::Found(name) => {
            let Some((_, record)) = ships.iter().find(|(candidate, _)| *candidate == name) else {
                return format!("Resolved '{name}' but could not find its record");
            };
            let paints = starbreaker_3d::list_ship_paints(db, &data.p4k, record);
            render(name, &data.p4k_path.display().to_string(), paints)
        }
        Resolution::Ambiguous(candidates) => format!(
            "'{}' matches several ships. Call again with one record name:\n{}",
            req.ship,
            candidates.join("\n")
        ),
        Resolution::NotFound => format!("No ship record matches '{}'", req.ship),
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve_ship, Resolution::*};

    const NAMES: &[&str] = &[
        "MAKE_Kite_A1",
        "MAKE_Kite_C1",
        "MAKE_Kite_C1_AI_CIV",
        "MAKE_Kite_C10",
        "MAKE_Dawn_GS_MR",
        "MAKE_Dawn_GS_MR_PU_AI",
    ];

    #[test]
    fn exact_record_name_wins_ignoring_case() {
        assert_eq!(resolve_ship("make_kite_c1_ai_civ", NAMES), Found("MAKE_Kite_C1_AI_CIV"));
    }

    #[test]
    fn words_resolve_to_the_base_record_of_its_variants() {
        assert_eq!(resolve_ship("Kite C1", NAMES), Found("MAKE_Kite_C1"));
    }

    #[test]
    fn words_need_not_be_adjacent() {
        assert_eq!(resolve_ship("Dawn MR", NAMES), Found("MAKE_Dawn_GS_MR"));
    }

    #[test]
    fn words_match_whole_tokens() {
        assert_eq!(resolve_ship("C10", NAMES), Found("MAKE_Kite_C10"));
    }

    #[test]
    fn several_ships_are_reported_not_guessed() {
        assert_eq!(
            resolve_ship("Kite", NAMES),
            Ambiguous(vec!["MAKE_Kite_A1", "MAKE_Kite_C1", "MAKE_Kite_C10", "MAKE_Kite_C1_AI_CIV"])
        );
    }

    #[test]
    fn unknown_or_empty_is_not_found() {
        assert_eq!(resolve_ship("Heron", NAMES), NotFound);
        assert_eq!(resolve_ship("  ", NAMES), NotFound);
    }
}

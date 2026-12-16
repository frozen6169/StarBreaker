//! `ship_paint_counts` MCP tool: how many paints each ship has, as a
//! tab-separated table sorted by count. Grouping and paint lookup live in
//! `starbreaker_3d::ship_paint_census`; this file filters and renders.

use starbreaker_3d::ShipPaintCensus;

use crate::tools::StarBreakerMcp;

const DEFAULT_LIMIT: u32 = 25;

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ShipPaintCountsRequest {
    #[schemars(description = "Only ships whose in-game name or record name contains this text, case-insensitive (e.g. 'Constellation', 'DRAK_'). Omit for all ships.")]
    pub filter: Option<String>,
    #[schemars(description = "Maximum rows, most paints first. Default 25; 0 returns every ship.")]
    pub limit: Option<u32>,
}

fn render(census: &ShipPaintCensus, source: &str, filter: Option<&str>, limit: u32) -> String {
    let needle = filter.unwrap_or_default().trim().to_lowercase();
    let mut ships: Vec<_> = census
        .ships
        .iter()
        .filter(|ship| {
            ship.name.to_lowercase().contains(&needle) || ship.record.to_lowercase().contains(&needle)
        })
        .collect();
    ships.sort_by(|a, b| {
        b.paints.len().cmp(&a.paints.len()).then_with(|| (&a.name, &a.record).cmp(&(&b.name, &b.record)))
    });
    let shown = if limit == 0 { ships.len() } else { ships.len().min(limit as usize) };
    let without = ships.iter().filter(|ship| ship.paints.is_empty()).count();
    let mut lines = vec![
        format!("Data: {source}"),
        format!("Ships: {} matching ({without} with no paints), showing {shown}", ships.len()),
        format!("Ship records without a vehicle name, not counted: {}", census.ungrouped_records),
        "Note: counted on each ship's base record and matched per ship family, so ships can share paints and counts should not be summed.".to_string(),
        String::new(),
        "Ship\tRecord\tPaints\tNamed\tUnnamed".to_string(),
    ];
    for ship in &ships[..shown] {
        let named = ship.paints.iter().filter(|paint| paint.display_name.is_some()).count();
        lines.push(format!(
            "{}\t{}\t{}\t{named}\t{}",
            ship.name,
            ship.record,
            ship.paints.len(),
            ship.paints.len() - named
        ));
    }
    lines.join("\n")
}

pub(crate) fn ship_paint_counts_impl(server: &StarBreakerMcp, req: ShipPaintCountsRequest) -> String {
    let data = server.data();
    match starbreaker_3d::ship_paint_census(&data.db, &data.p4k) {
        Ok(census) => render(
            &census,
            &data.p4k_path.display().to_string(),
            req.filter.as_deref(),
            req.limit.unwrap_or(DEFAULT_LIMIT),
        ),
        Err(message) => format!("ship_paint_counts failed: {message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::render;
    use starbreaker_3d::{ShipPaint, ShipPaintCensus, ShipPaintSummary};

    fn ship(name: &str, named: usize, unnamed: usize) -> ShipPaintSummary {
        let paint = |display_name: Option<String>| ShipPaint {
            tag: "synthetic".into(),
            palette_id: None,
            display_name,
            material_path: None,
        };
        let mut paints = vec![paint(Some("Synthetic".into())); named];
        paints.extend(vec![paint(None); unnamed]);
        ShipPaintSummary { name: name.into(), record: format!("MAKE_{name}"), records: 1, paints }
    }

    fn rows(filter: Option<&str>, limit: u32) -> Vec<String> {
        let census = ShipPaintCensus {
            ships: vec![ship("Wren", 0, 0), ship("Kite", 2, 1), ship("Heron", 5, 0)],
            ungrouped_records: 0,
        };
        let text = render(&census, "synthetic.p4k", filter, limit);
        text.lines().skip_while(|line| !line.starts_with("Ship\t")).skip(1).map(String::from).collect()
    }

    /// The census must agree with the single-ship listing on live data.
    /// Skips when no Data.p4k can be discovered.
    #[test]
    fn census_agrees_with_single_ship_listing_on_live_data() {
        let Ok(p4k) = starbreaker_p4k::open_p4k() else {
            eprintln!("skipping: no Data.p4k");
            return;
        };
        let dcb = p4k
            .read_file("Data\\Game2.dcb")
            .or_else(|_| p4k.read_file("Data\\Game.dcb"))
            .expect("DataCore");
        let db = starbreaker_datacore::database::Database::from_bytes(&dcb).expect("parse DataCore");
        let census = starbreaker_3d::ship_paint_census(&db, &p4k).expect("census");
        let ship = census
            .ships
            .iter()
            .find(|ship| !ship.paints.is_empty())
            .expect("at least one ship with paints");
        let record = db
            .records_by_type_name("EntityClassDefinition")
            .filter(|record| db.is_main_record(record))
            .find(|record| {
                let name = db.resolve_string2(record.name_offset);
                name.rsplit('.').next() == Some(ship.record.as_str())
            })
            .expect("base record");
        assert_eq!(ship.paints, starbreaker_3d::list_ship_paints(&db, &p4k, record));
    }

    #[test]
    fn rows_are_sorted_by_count_with_named_and_unnamed_split() {
        assert_eq!(
            rows(None, 0),
            ["Heron\tMAKE_Heron\t5\t5\t0", "Kite\tMAKE_Kite\t3\t2\t1", "Wren\tMAKE_Wren\t0\t0\t0"]
        );
    }

    #[test]
    fn limit_truncates_after_sorting() {
        assert_eq!(rows(None, 1), ["Heron\tMAKE_Heron\t5\t5\t0"]);
    }

    #[test]
    fn filter_matches_name_or_record_ignoring_case() {
        assert_eq!(rows(Some("kite"), 0).len(), 1);
        assert_eq!(rows(Some("make_"), 0).len(), 3);
        assert!(rows(Some("absent"), 0).is_empty());
    }
}

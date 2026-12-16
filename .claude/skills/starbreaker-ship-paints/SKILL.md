---
name: starbreaker-ship-paints
description: Use when asked which paints or liveries a ship has, what they are called, or how many paints ships have — e.g. "list the paints for the Spirit C1", "which ships have the most paints", "how many liveries does the Gladius have". Triggers: ship paints, paint names, livery names, paint count, liveries per ship. Not for fixing colours that render wrong (use starbreaker-tint-palette).
---

# Ship Paints

Answer from the MCP tools. No export, script or temporary test is needed.

## Which tool

| Question | Call |
|---|---|
| Paints or paint names of one ship | `ship_paints` with `ship` (`"Spirit C1"` or `"CRUS_Spirit_C1"`) |
| Which ships have the most paints | `ship_paint_counts` (default: top 25) |
| Counts for a manufacturer or model line | `ship_paint_counts` with `filter` (`"Constellation"`, `"DRAK_"`) |
| Every ship | `ship_paint_counts` with `limit: 0` |

Load schemas first: `ToolSearch "select:mcp__starbreaker__ship_paints,mcp__starbreaker__ship_paint_counts"`.

## Rules

- If `ship_paints` returns several candidates, pick the one the user clearly
  meant or ask. Don't merge their results.
- Report the build (the `Data:` line). PTU and LIVE differ; switch with
  `p4k_set_data_path`. Never reuse counts or names from an earlier session.
- Paints are matched per ship family. Don't claim a paint is equippable on a
  given model, and don't sum counts across ships.
- A `-` name means the game data has no name for that paint. Show its tag;
  don't invent a name from the tag.
- `liveries.json` in an export is not the list of paints; `paints.json` is.

## Code

`crates/starbreaker-3d/src/pipeline/paint_catalogue.rs` (one ship),
`paint_census.rs` (all ships), tool shims in `mcp/src/paints.rs` and
`mcp/src/paint_counts.rs`. Changes need an MCP redeploy per `AGENTS.md` §MCP Server.

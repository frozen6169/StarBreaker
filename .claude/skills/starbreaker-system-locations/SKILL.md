---
name: starbreaker-system-locations
description: Use when listing the named locations in a star-system object container (e.g. nyx1.socpak) and deciding which have quantum-travel markers, or linking a location to its StarMap record. Triggers: quantum marker, QT marker, named locations in a system, nav point, StarMapRecordGUID, StarMapPreset, entitycomponentnavpointmetadata, CRC-32C of a Child guid, metadata/<number> folder, points of interest.
---

# System Locations → StarMap Records

## Overview

Find which named locations in a system container have a usable quantum marker,
**by parsing the data for the build you are on** — never from remembered lists.
The procedure, pitfalls and verification steps are in
`docs/system-locations-starmap.md`. Follow it exactly; this skill only sets the
posture.

**Core principle:** game updates add, rename and remove locations and re-point
them at different StarMap records. So every name, count, preset, type and GUID
is **derived at run time** from the socpak + DataCore. Nothing is copied into
code, tests or answers as a constant (`AGENTS.md` §Coding Practices —
hard-coded data values and asset-name gates are banned).

## The chain, in one line

`<Child guid>` → CRC-32C (decimal) → `<container>\metadata\<crc>\entitycomponentnavpointmetadata.xml`
→ `StarMapRecordGUID` → DataCore record (`StarMapPreset` or `StarMapObject`) →
`type.validQuantumTravelDestination` ∧ ¬`hideInStarmap` ∧ ¬`blockTravel`.

## Operating posture

- **Inputs → ASK** (`AskUserQuestion`): which system container, and which build
  (`p4k_data_status` shows the active `Data.p4k`; `p4k_set_data_path` switches
  it). Never assume the container or channel from earlier in the session.
- **Technical judgments → PARSE.** "Has a marker" is the resolved record's
  fields, not the inline `<EntityComponentNavPointMetadata />` flag (present on
  every location template, proves nothing) and not the entity id, size or class.
- **Counts are measurements.** Report them with the build they came from; do not
  carry numbers from a previous build or from the doc.
- **Hard-to-reverse / outward actions → GATE** (commit, publishing results).

## Steps

0. Load the tool schemas before the first call; don't guess parameter names:
   `ToolSearch "select:mcp__starbreaker__p4k_data_status,mcp__starbreaker__p4k_search,mcp__starbreaker__system_locations,mcp__starbreaker__socpak_read_entry,mcp__starbreaker__datacore_record"`

   | Tool | Required parameters |
   |---|---|
   | `p4k_search` | `query` |
   | `system_locations` | `path` |
   | `socpak_read_entry` | `path`, `entry` |
   | `datacore_record` | `id` |

   Don't call `socpak_inspect` on a system container, or read its main XML
   into context: both return millions of characters. Read individual
   metadata entries, or parse the saved XML with a script.

1. Confirm the build and container (above). Find the container with
   `p4k_search` (e.g. `system\` + `.socpak`); location containers are the large
   ones.
2. Call the **`system_locations`** MCP tool with just `path`. It does the whole
   chain and returns the marked locations as a tab-separated table: `Biome`,
   `Sector`, `Count`, `Locations`. Give that table to the user as returned: same
   columns, rows and order, no regrouping. State the build it came from.
3. A healthy result has no `WARNING:` lines. If there are any
   (`orphan_nav_point_files`, `marker_undetermined`, unresolved records), report
   and explain them before trusting the table. Use `format: "json"` for the full
   summary, GUIDs, positions, sector ids or unmarked locations.
4. Spot-check one positive and one negative by hand (doc §Verifying): CRC the
   guid, `socpak_read_entry` the metadata file, `datacore_record` the GUID.
5. If the tool is missing from the client, redeploy per `AGENTS.md` §MCP Server
   and restart the client. If it errors on a new build, fall back to the manual
   chain in the doc and fix the tool (TDD) rather than patching the output.

## Biome

Each location also reports `sector` and `biome`. The biome is parsed from the
sector's entity id (the token before its numeric index) because the data holds
no structured biome field; the doc's §Biome explains the limits. Never use a
list of biome names, and say it is a naming-convention parse when you report
it. The table shows the sector's display name; the sector id is in
`format: "json"`.

## Red flags — stop and re-derive

- Filtering on `location_*` prefixes, `hub`, `_xl_`, or a remembered name list.
- Naming a preset ("General"/"Hub") or a preset GUID in code.
- Quoting counts or names from the doc or an earlier session as current.
- Treating the inline nav-point flag as the marker.
- Deriving a biome from a location or cluster id, or from a remembered table.
- Orphan nav-point files (key derivation is wrong for this build).

## Not covered

World positions of bodies (not in `StarMapObject`), player-placed trace points
(`SQuantumTracePointParams`), and the starmap UI. Code lives in
`mcp/src/system_locations.rs` (tool shim in `mcp/src/tools.rs`); changes need
a failing test first and an MCP redeploy per `AGENTS.md` §MCP Server.

# System locations → StarMap records (quantum markers)

How to find the named locations inside a star-system object container and
decide which of them have a usable quantum-travel marker. Everything here is
**derived from the game data at run time**: the set of locations, their names,
the StarMap records they point at and the preset/type fields that decide
"marker or not" all change between game builds. Nothing below may be copied
into code as a constant.

Numbers quoted as "example" were measured on one PTU build of the Nyx system
container (`nyx1.socpak`). They illustrate the shape of the data and must not
be asserted by code or tests.

## Where the data lives

A system container is a `.socpak` in `Data.p4k`, for example
`Data\ObjectContainers\PU\system\<system>\<system>N.socpak`. Two parts matter:

| Part | Role |
|---|---|
| `<name>.soc` / the container XML (the `nyx1.xml` form) | Tree of `<Child>` elements. Each has a `guid`, an `entityName`, a `class` and a `locationType`. |
| `<name>\metadata\<key>\*.xml` (inside the socpak) | Per-instance component data. `entitycomponentnavpointmetadata.xml` is the nav-point link. |

`<name>\entdata\*.entxml` and the other metadata components
(`entitycomponentmissionlocationmetadata.xml` and so on) are not needed for
this link.

## The linking algorithm

1. **Enumerate children.** Walk every `<Child>` and keep `guid` and
   `entityName`. A *named* location has the form
   `<entity id> (<Display Name>)`; children without the parenthesised suffix
   are unnamed. Do not filter on the entity-id text (see "Do not hard-code").
2. **Compute the metadata key.** Key = CRC-32C of the `guid` string as written
   (lowercase, dashes), UTF-8 bytes, as an unsigned decimal.
   - CRC-32C is the Castagnoli polynomial (reflected `0x82F63B78`, init and
     final XOR `0xFFFFFFFF`). Self-check: `crc32c(b"123456789") == 0xE3069283`.
   - Example: `4efcc4e7-8e51-df53-4238-b4c2926d369d` → `3331429721`.
3. **Look up `<name>\metadata\<key>\entitycomponentnavpointmetadata.xml`.**
   Absent → the location has no nav point. Present → decode the binary CryXML.
4. **Read the link.**
   ```xml
   <EntityComponentNavPointMetadata>
     <Entity CryGUID="…">
       <NavPoint StarMapRecordGUID="…" ActionAreaId="…" Permanent="1">
   ```
   `StarMapRecordGUID` is a DataCore record id.
5. **Resolve it in DataCore** and branch on the record's `_Type_`
   (`datacore_record`). Do not assume one type:
   - `StarMapPreset` (seen for procedural locations): has `type`,
     `visibilitySettings` and `quantumTravelData` directly.
   - `StarMapObject` (hand-placed bodies and landing zones): the same fields
     live on the record, with `type` a `StarMapObjectType`.
6. **Decide whether the marker is usable.** All of:
   - the record resolves;
   - its `type` resolves to a `StarMapObjectType` with
     `validQuantumTravelDestination == true`;
   - `visibilitySettings.hideInStarmap == false` and `blockTravel == false`
     (for a `StarMapObject`, the same-named top-level fields).

   Report `quantumTravelData.arrivalRadius` alongside it.

Output per location: display name, entity id, class, guid, CRC key, position
(`pos`), the resolved record's name and `_Type_`, and the verdict with the
field values that decided it.

## What the example showed

In the measured Nyx build every nav-point file resolved to one of only two
shared presets: one hidden and travel-blocked, one visible and travelable. The
vast majority of locations used the hidden one; a small number of hub-type
locations used the visible one. The split is a property of *which preset a
location points at*, not of the location's size or class. Expect the number of
presets, their names and the counts to change with the game build.

## Pitfalls

- **The inline `<EntityComponentNavPointMetadata />` flag proves nothing.** It
  sits on the location template class, has no fields, and appeared on every
  location that has a nav-point file regardless of marker status. Only the
  resolved record's visibility/type fields decide.
- **Zip name mismatch.** The socpak's local headers use `\` while the central
  directory uses `/`, so Python's `zipfile` raises `BadZipFile` on read. Set
  `ZipInfo.orig_filename` to the backslash form before `read`, or use the
  `socpak_read_entry` MCP tool, which handles it.
- **Metadata is binary CryXML.** Decode with `starbreaker cryxml convert-all`
  or let `socpak_read_entry` decode it.
- **Shell glob quirk.** `starbreaker p4k list/extract --filter` is a glob over
  the full path; use `**/` prefixes (`**/system/nyx/nyx1.socpak`).
- **Wrong GUID source.** The key is the `<Child guid>` of the *location*
  instance, not the `ActionAreaId` or any class GUID.

## Do not hard-code (repo rule)

Per `AGENTS.md`, the following are banned in code, tests and docs-as-spec:

- preset names (`General`, `Hub`), preset GUIDs, type names or type GUIDs;
- entity-id prefixes or substrings (`location_ht_a_…`, `hub`, `_xl_`);
- location names, counts, or "the 25 hubs" style lists;
- arrival-radius or other `quantumTravelData` values.

Derive all of them from the container and DataCore each run. If a tool needs a
test fixture, check in an extracted fixture with a provenance note, and add a
validator that re-checks it against live data when `Data.p4k` is present.

## Verifying a result

1. Pick two locations from the output: one with a usable marker, one without.
2. Re-resolve each by hand: CRC the guid, read the metadata entry through
   `socpak_read_entry`, `datacore_record` the GUID, and confirm the verdict
   from the three fields in step 6.
3. Confirm every nav-point file in the socpak maps to exactly one `<Child>`
   (zero orphans). An orphan means the key derivation is wrong for that
   build.
4. Report counts as measured on the named build, never as constants.

## Biome (naming-convention parse)

The container carries no structured biome field. Tags on sectors, clusters and
locations only name the hierarchy tier or component (`Sector`, `Cluster`,
`Location`, ...), and neither `entdata` nor the metadata components hold one.
The only biome signal is the sector's entity id, e.g.
`sector_<variant>_<biome>_001` for a sector whose display name is a region name.

The tool therefore derives it, by owner request, from the entity name:

1. Find the location's sector structurally: the nearest enclosing `<Child>`
   whose `locationType` is `1` (the location itself if it is one).
2. Take the sector's entity id, require a trailing numeric token, and return the
   token before it.

Rules that keep this honest:

- No list of known biomes is consulted; whatever token is there is returned.
- An id with no trailing index yields `null`, not a guess.
- It reads the sector, not the location or cluster id, so a settlement named
  after terrain cannot change its biome.
- It is a convention, not data. If a build renames sectors, adds a suffix or
  stops encoding the biome, the value is wrong or null with no other warning.
  Check the sector id next to the biome (`format = "json"` has it) and re-check after
  a game update. If a structured biome source (a tag or DataCore field) turns up,
  replace this parse with it.

## The `system_locations` MCP tool

`mcp/src/system_locations.rs` implements the algorithm above; run it instead of
re-deriving by hand.

```text
system_locations(path, format = "table", named_only = true, usable_only, limit = 200)
```

- `format` — `table` (default) returns tab-separated `Biome`, `Sector`, `Count`,
  `Locations`, one row per biome and sector, over all matching locations, with a
  `WARNING:` line per failed summary check. `json` returns the summary and
  per-location detail described below.
- `usable_only` — defaults to `true` for `table` and `false` for `json`.
- `limit` — applies to `json` only.
- `path` — the container, e.g. `ObjectContainers\PU\system\<system>\<name>.socpak`.
  Its main `<name>.xml` entry is the location tree.
- The `summary` always covers every location; `locations` is filtered and
  truncated (`returned` / `matching` / `truncated` say so).
- `summary.orphan_nav_point_files` must be `0`; anything else means the key
  derivation is wrong for that build. `summary.marker_undetermined` counts
  records that lack a field the verdict needs (never defaulted).
- `summary.distinct_star_map_records` lists each record the nav points resolve
  to, with its struct type, verdict and how many locations use it.
- Each location carries name, entity id, class, guid, CRC key, position, the
  record, `marker` (usable, reason, the three deciding fields, type name,
  arrival radius), and `sector` (name and entity id of the enclosing sector)
  with `biome` (see above).

The pure parts (CRC-32C, name split, XML parsing, verdict logic) are unit-tested
without game data. `system_locations_links_every_nav_point_file_to_a_child` is a
live test that discovers containers by size and asserts only invariants
(zero orphans, counts reconcile). It skips without a `Data.p4k`; note that a
`.cargo/config.toml` `[env] SC_DATA_P4K` pointing at a missing file also makes it
skip.

## Status

Verified by hand and by the tool against one PTU build (Nyx). Other systems have
not been run; use the orphan and undetermined counts above as the first check on
a new build.

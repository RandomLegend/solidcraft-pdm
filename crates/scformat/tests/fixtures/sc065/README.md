Saved by SolidCraft 0.65.0 (design format 92, drawing format 27) with its command line
(`solidcraft-cli run`), 2026-12-15:

- `parts/plate.sc` (PL-100, rev A): one box; *Also save as* STL (`also_export: ["stl"]`, saved
  without writing it).
- `parts/bracket.sc`: one box and a parameter `k` = 200; its part number follows
  `part_number_expression` `'BR-' + number(k, 0)`, saved as BR-200.
- `parts/pin.sc` (PN-7): plain JSON (`file.save` with `format: json`), with a free property
  (`step.properties`: finish zinc) and non-ASCII text in its description.
- `asm/unit.sc` (UNIT-1): the plate once and the bracket twice, linked (`structure: true`, so
  each link keeps an empty `tree`). SolidCraft's `assembly.bom`: BR-200 × 2, PL-100 × 1.
- `asm/line.sc` (LINE-1): `unit.sc` placed twice as a linked subassembly (its link's `tree`
  keeps the unit's plate and bracket as components 4 and 5 inside it) and a plate of its own.
  SolidCraft's `assembly.bom`: BR-200 × 4, PL-100 × 3 (the unit has no body of its own).
- `asm/fixture.sc`: the pin and the bracket, linked without structure; the pin's component took
  its free property into its own `properties`, and the bracket's its part number expression.

Every link keeps its file's content fingerprint (`file_sha256: "content-v1:…"`, format 77).
Keep the files byte for byte: the tests depend on those fingerprints matching.

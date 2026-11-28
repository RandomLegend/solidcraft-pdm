Saved by SolidCraft 0.51.2 (design format 74, drawing format 11) with its command line
(`solidcraft-cli run`), 2026-11-28:

- `parts/plate.sc` (PL-100, rev A, finish "anodised, black") and `parts/bracket.sc` (BR-200,
  rev A): one box each.
- `asm/bench.sc` (ASM-1): `plate.sc` three times through one link, the third placement counted
  as reference (`occurrence.bom_type`), `bracket.sc` once, an ISO 4762 M6x20 socket head cap
  screw (`parts.insert`), and a drawing of itself (*Bench GA*, standard views). Each link keeps
  `file_sha256` and `inherited_metadata`. SolidCraft's `assembly.bom` lists the plate twice, the
  bracket once and the screw once.
- `drawings/parts-dwg.sc` (DWG-10): a container with no model of its own holding two drawings,
  of `../parts/plate.sc` and of `../parts/bracket.sc` (entries `drawings/<id>.json`).
- `drawings/bracket-dwg.sc`: the same as plain JSON (`file.save` with `format: json`), one
  drawing of `../parts/bracket.sc`, inline under `drawings`.
- `templates/company.scdwg`: the plate drawing saved as a template (`drawing.template.save`).

Keep the files byte for byte: the tests depend on the links' fingerprints matching.

Signed copies (SolidCraft's provenance, `docs/formats/cose-provenance.md`). SolidCraft 0.51's
command line can't sign (its desktop app signs on Save, with GnuPG), so these were signed with
`tests/signer/sign.py`, which writes the records as SolidCraft does; SolidCraft's `file.verify`
reports both `valid`, covering the file:

- `asm/bench-signed.sc`: `asm/bench.sc` signed with GnuPG (an OpenPGP record), key
  `50CF275A3909494CE9A155F2583BD9CA302C3AC4`, user id `PDM Test Signer <signer@example.invalid>`.
- `parts/bracket-signed.sc`: `parts/bracket.sc` signed with an Ed25519 key (a COSE record),
  seed `11` × 32, author "Test Signer".

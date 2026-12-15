# Changelog

The notes of each version become its GitLab release notes: the release job takes the section
whose heading starts with `## <version>`.

## 0.65.0 — 2026-12-15

For SolidCraft 0.65 (design format 92, drawing format 27). Designs saved by 0.52 to 0.65 read,
edit and export as before; these follow what changed:

### App and server

- Link fingerprints in SolidCraft 0.54's new form (`content-v1:`, a fingerprint of what the
  design says, leaving out caches, signatures and how the container is packed) are brought up
  to date like the older whole-file ones, each in the form its link keeps. Before, the PDM left
  such links alone after editing a part's properties, releasing it or moving it, and SolidCraft
  then showed them as changed.
- Linked subassemblies (SolidCraft 0.53: an assembly linked with its own parts kept inside the
  linked component) count once in the bill of materials, as SolidCraft counts them: by the parts
  the assembly keeps, each shown as the design it stands for, not again from the linked file.
  When the PDM brings such a link up to date, the parts the assembly keeps take their new
  properties too, as *Update Links* does.
- Part numbers that follow an expression (SolidCraft 0.55, `part_number_expression`): the
  details show it (*Part number from*), and the properties dialog says that typing another part
  number ends it, which saving then does, as in SolidCraft.
- When a component takes its part's new properties along with its fingerprint, free properties
  (material grade, finish, supplier…) are only added, as SolidCraft 0.65's *Update Links* does:
  one changed in the assembly, or one the part no longer has, stays.
- *Also save as* STL, 3MF, STEP (SolidCraft 0.62's `also_export`): shown in the details (*Also
  saves as*); moving or renaming a design takes those files along to its new name.
- *Tool data* in the details lists only other tools' data (`com.example.tool`), no longer
  SolidCraft's own newer properties.
- Release PDFs carry SolidCraft's provenance line (SolidCraft 0.56: the design, a fingerprint of
  the released version and the signer when signed), which SolidCraft's `file.verify_export`
  checks against the design. SolidCraft 0.65's command line still draws no views of a drawing of
  another design file: such a drawing gets no PDF, as before.
- Tests use designs saved by SolidCraft 0.65.0 (`crates/scformat/tests/fixtures/sc065`), checked
  against SolidCraft's own `assembly.bom`; with `SOLIDCRAFT_CLI` set, a test has SolidCraft 0.65
  check the assemblies the PDM brought up to date: every link current, *Update Links* with
  nothing left to do.

## 0.51.0 — 2026-11-28

For SolidCraft 0.51 (design format 74, drawing format 11). Designs saved by 0.42 to 0.51 read,
edit and export as before; these follow what changed:

### App and server

- Drawings live in the design they belong to since SolidCraft 0.51 (a container keeps each in
  `drawings/<id>.json`, a plain JSON design under `drawings`). A design's details list the
  *Drawings* it holds, with their sheets and what each draws, and a part's details the designs
  it is *Drawn in*. Moving or renaming a design updates the drawings in other designs that draw
  it, and a moved design's drawings keep finding what they draw. *Compare* names drawings added,
  removed, renamed or changed. Deleting a design that is drawn elsewhere warns, as for links.
- Releasing saves each drawing a design holds as a PDF, every sheet, kept with the release
  (*Settings > Production files > PDF*). SolidCraft's command line program doesn't draw the views
  of a drawing of another design file yet: such a drawing gets no PDF rather than empty views,
  and the PDM says so. A design holding only drawings gets only PDFs, and no SolidCraft thumbnail.
- *Pack and go* also packs what the drawings of the packed designs draw, and the designs that
  hold only drawings of packed designs.
- `.scdwg` files are drawing templates since SolidCraft 0.51: shown as *Drawing template*, and
  releasing one writes no revision into it (every drawing made from it would copy it).
- When the PDM brings an assembly's link fingerprints up to date (after editing a part's
  properties, releasing it or moving it), the linked component now also takes the part's new
  properties, as SolidCraft 0.51's *Update Links* does: the assembly's bill of materials and
  drawings in SolidCraft show the part's new revision. A property changed in the assembly
  itself stays. Assemblies saved before format 63 are left as SolidCraft left them.
- The bill of materials counts a placement as its own type when it has one (SolidCraft 0.51's
  *Bill of Materials Type* of an occurrence): one of three plates marked reference makes two.
- Designs signed in SolidCraft 0.51 (`provenance/log.cbor`): *signed* in the list, a *Signed*
  pill and a *Signature* card in the details with who signed, checked by SolidCraft's
  `file.verify` when selected (valid, changed since signed, not valid), and trusted keys
  (*Settings > Signatures*, *Trust this key*) shown with a green tick.
- The PDM can't sign, so it no longer changes a signed design without asking: releasing one
  whose file says another revision offers to keep its signature (the release is recorded, the
  file left as signed) or write the revision; editing its properties and moves that would
  update its links ask first; and link fingerprints are never brought up to date in a signed
  assembly (the PDM names them). The server refuses such changes unless asked (`signed` in the
  `release`, `properties` and `move` actions; `left_signed` in their answers); on the command
  line `--keep-signature` and `--unsign`. Keeping a signature on release needs a 0.51 server: the
  app refuses to ask it of an older one, which would write the revision anyway.
- Tests use designs saved by SolidCraft 0.51.2 (`crates/scformat/tests/fixtures/sc051`), checked
  against SolidCraft's own `component.links`, `assembly.bom`, `drawing.export`, `file.verify` and
  re-saving.

## 0.41.0 — 2026-11-13

The PDM's version now follows SolidCraft's: 0.41 is the release made for SolidCraft 0.41, and
the next ones keep that numbering (0.2.7 was the one before).

### App and server

- SolidCraft 0.41 (design format 55, drawing format 1): designs read, edit and export as before.
- Drawings (`.scdwg`, as a container or plain JSON) are kept like designs: versions, check-out,
  releases (the revision goes into the drawing's properties), properties, deleting, on the
  server and in workspaces. A drawing lists the designs it *Draws*, a design its *Drawings*;
  moving a design updates the drawings that draw it, and a moved drawing keeps its sources.
  No production files or thumbnails for drawings: SolidCraft's command line can't make them yet.
- The bill of materials counts every placement of a component (a part inserted four times
  through one link was counted once), follows components nested in the design, lists standard
  parts and components defined in the design, and honours SolidCraft's bill of materials types
  (phantom, reference, purchased, inseparable). The CSV has a *Type* column.
- *Pack and go* also packs the drawings of the packed designs that draw nothing else.
- Link fingerprints (SolidCraft 0.41 keeps the SHA-256 of each linked file, and shows a link as
  changed when the file no longer has it): when the PDM changes a design without changing its
  bodies (its properties, the revision a release writes, its links after a move), the
  assemblies whose links knew it as it was take its new fingerprint, and so on up through
  sub-assemblies, as SolidCraft's *Update Links* would. SolidCraft no longer reports those links
  as changed. A link that already showed a real change keeps showing it; an assembly someone has
  checked out is left alone. Such an assembly gets a version that keeps its release, as after a
  move; the server reports them and workspaces fetch them.
- *Compare* shows a link read again (a new fingerprint for the same file).
- Tests use designs saved by SolidCraft 0.41 (`crates/scformat/tests/fixtures/sc041`), checked
  against SolidCraft's own `component.links` and `assembly.bom`.

## 0.2.7 — 2026-10-28

### App and server

- `.sc` designs, SolidCraft's extension since 0.25, alongside `.solidcraft` and `.solvecraft`
  (any letter case): in vaults, on the server, in workspaces and on the command line. New designs
  are `.sc`; a name typed with `.solidcraft` keeps that extension.
- SolidCraft 0.25's new desktop entry (`io.tangencylabs.solidcraft`) is found, and preferred over
  an older SolidCraft's entry still installed.
- Checked with SolidCraft 0.25.1 (format 41): reading, editing properties, releasing and
  exporting work unchanged.

## 0.2.6 — 2026-10-23

### App

- Settings are a page of their own, with sections (opening designs, production files, versions,
  thumbnails, appearance, updates), instead of one long dialog.
- Production files have icons, and *Open* or *Open in …*: the program for each type is chosen in
  *Settings > Production files* (installed slicers and CAD programs are offered).
- The list shows designs without their `.solidcraft` ending.
- SolidCraft's colour themes (the 20 of SolidCraft 0.20: Gruvbox, Catppuccin Mocha, Nord, Tokyo
  Night and more) in *Settings > Appearance*, and importing a theme file exported from SolidCraft.
- Checked with SolidCraft 0.20 (formats 30 and 31): nothing changes for the PDM.

### CI

- A release's tests are skipped when the commit before its version commit passed already and the
  version commit changes only the version, changelog and docs; the AppImage is built by hand on
  branches (every release builds its own).

## 0.2.5 — 2026-10-22

### App

- Production files: releasing a design exports it as STEP, STL and 3MF with SolidCraft and
  keeps them with the release (*Production files* in the details: *Save…*, *Save all…*, *Make
  them* for older releases). *Settings > Production files* chooses the formats.
- Assemblies: a *Bill of materials* with quantities through sub-assemblies, *Save as CSV…*, and
  *Pack and go…* (a zip of the assembly and every design it uses, links intact). Releasing an
  assembly with unreleased parts names them first.
- *Compare* shows large pictures of both versions drawn by SolidCraft, side by side or overlaid
  with a slider, from the isometric, front, top or right view.
- Vaults use schema 5 (release files): once opened by this version, older versions of the app
  cannot open them.

### Server

- Keeps a release's production files, uploaded by the app that released it (new action
  `release-files`; the release's `files` in the API).

## 0.2.4 — 2026-10-22

### Windows

- Every release has a Windows installer (`SolidCraft-PDM-<version>-setup.exe`), built on
  Linux; the installed app updates itself from the following release on. Not tried on a real
  Windows machine yet: see [docs/windows.md](docs/windows.md).

### App

- Designs can be deleted (right-click, or *···* in the details). In a vault of your own they
  wait in *Recently deleted* for 30 days, with all their versions, and can be restored.
- Right-clicking anywhere in an empty folder's list offers a new design or folder there.
- Vaults use schema 4 (deleted designs): once opened by this version, older versions of the app
  cannot open them.

### Server

- Deleting a design deletes it for everyone (unchanged copies in workspaces go too); the server
  keeps it 7 days (adjustable) on the administration page's new *Deleted* page, where an
  administrator restores it or deletes it for good. An hourly clean-up removes what is older.

## 0.2.3 — 2026-10-22

### App

- Thumbnails drawn by SolidCraft itself, with the edges outlined as on SolidCraft's start page
  (`solidcraft-cli`, found on `PATH`, next to SolidCraft or in its AppImage), each version once,
  kept in the cache; the picture saved in the file is the fallback. *Settings > Thumbnails*.
- *Settings > Versions > Check in automatically*: saved designs become versions by themselves.
- Server vaults without check-outs: a saved design shows as *Changed* and is checked in directly.

### Server

- Check-out can be made optional per vault (*Vaults* on the administration page, or
  `scpdm-server vault checkout NAME optional`), for a vault one person uses.
- Docker: `PUID` and `PGID` run the server as another user, such as the owner of a backup
  folder on a share. A backup folder the server may not write to now says which user needs
  access.

## 0.2.2 — 2026-10-21

### App

- A new look, the one of SolidCraft itself: its colours (dark, or light; *Settings >
  Appearance*), IBM Plex Sans and Mono, its icons. A dark app bar with the open vault and the
  server connection, a toolbar with the search, a navigation column, a cleaner list with
  status dots and release pills, the details as cards with one primary action, a start page.

### Server

- Automatic backups of users and every vault to another folder: a second disk, or an SMB or
  NFS share. Each backup is a complete data folder the server runs from as it is; unchanged
  version files are hard-linked to the previous backup where the folder allows it. A schedule
  (every hour to every week), how many to keep and for how long, on the administration page's
  new *Backups* page, with the runs, their results and the backups in the folder.
- `--backup-dir` / `SCPDM_BACKUP_DIR` fixes the folder (and switches backups on); in Docker the
  `/backups` volume. `scpdm-server backup` makes one from a script.
- See [Backups](docs/server.md#backups) in the server guide, also for restoring.

## 0.2.1 — 2026-10-21

### Server

- An administration page in the browser at the server's address: a dashboard (users online,
  vaults, designs, versions, check-outs, disk use, check-ins per day, recent activity),
  managing users and their access to vaults, adding vaults, breaking a check-out.

### App

- In a workspace, the filters and the status bar say *Not downloaded* and *Not on the server*
  instead of *Missing* and *Untracked*.

### Builds

- The AppImage is built on `main` only when a push changes the app (by hand otherwise).

## 0.2.0 — 2026-10-21

Shared vaults for a small team, with an optional server, and updates for the app.

### Team server

- `scpdm-server`: shared vaults for a small team, with users, logins and read / write / admin
  access per vault. See [docs/server.md](docs/server.md).
- Workspaces: a local folder per server vault, where SolidCraft opens and saves the designs.
- Get, check out (one person at a time), check in, undo check-out; a change made without
  checking out, or on an old version, is caught and never overwritten.
- Moves update links on the server; other workspaces follow. Releases, revisions, obsolete,
  properties, folders and reference images are shared.
- The app: *Vault > Connect to a server…*, server statuses and who has a design checked out.
- The command line: `scpdm remote …`.
- Runs with Docker: the image `registry.gitlab.com/randomlegend/solidcraft-pdm/server` and a
  `compose.yml` (with optional HTTPS through Caddy), or as a program of its own
  (`scpdm-server-0.2.0-x86_64-linux`).

### Updates

- The AppImage (and the Windows installation) looks for a new release once a day, shows what
  is new and, if you want, installs it and restarts. Downloads are checked against the
  release's `SHA256SUMS`. *Settings > Updates* switches it off or checks now.

## 0.1.0 — 2026-10-21

The first release: a PDM for SolidCraft designs, for one person, native on Linux.

### Vault and versions

- A vault is any folder of SolidCraft designs: versions live in a hidden `.pdm` folder, your
  files stay where they are and open in SolidCraft as before.
- Check in, history with a thumbnail per version, restore (never loses unsaved work), save a
  copy of any version, open an old version read-only.
- Compare two versions: properties, parameters, features, components, links.
- Lifecycle: in progress, released, obsolete. Releasing writes the revision (A, B, C … or 01,
  02 …) into the design and records which version it is.
- Move and rename keep the history and update the links between designs.
- Edit design properties (part number, description, …) right in the file.

### Desktop app

- Folder tree with drag and drop, new folders and new designs.
- Big thumbnails, fuzzy search through the whole vault, choosable columns.
- Reference images (PNG, JPEG, WebP) shown next to the designs in their folder.
- Opens designs in SolidCraft as installed (also as an AppImage), interface size up to 250 %.
- *Add SolidCraft PDM to the application menu* for the AppImage, with its icon.

### Command line

- `scpdm`: `init`, `status`, `ci`, `log`, `diff`, `restore`, `export`, `mv`, `release`,
  `revise`, `obsolete`, `props`, `new`, and more (`scpdm --help`); in the AppImage:
  `SolidCraft-PDM-0.1.0-x86_64.AppImage cli <command>`.

### Downloads

- Linux: `SolidCraft-PDM-0.1.0-x86_64.AppImage` (x86_64, glibc 2.36 or newer). Make it
  executable and start it.
- Windows: not built for this release (the Windows build is started by hand).

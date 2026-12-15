<p align="center">
  <img src="docs/images/cover.png" alt="SolidCraft PDM: folders, versions, thumbnails, search and releases for your SolidCraft designs" width="100%">
</p>

<p align="center">
  <a href="https://gitlab.com/randomlegend/solidcraft-pdm/-/releases"><img src="https://gitlab.com/randomlegend/solidcraft-pdm/-/badges/release.svg" alt="Latest release"></a>
  <a href="https://gitlab.com/randomlegend/solidcraft-pdm/-/pipelines"><img src="https://gitlab.com/randomlegend/solidcraft-pdm/badges/main/pipeline.svg" alt="Pipeline"></a>
</p>

<p align="center">
  <b><a href="#features">Features</a> · <a href="#team-server">Team server</a> · <a href="#install">Install</a> ·
  <a href="docs/guide.md">Guide</a> · <a href="docs/server.md">Server guide</a> · <a href="#command-line">Command line</a></b>
</p>

**SolidCraft PDM** keeps your [SolidCraft](https://github.com/tangency-labs/solidcraft) designs
in order: browse them by folder with big thumbnails, find anything with a fuzzy search, check in
versions, see what changed, release revisions, and move files without breaking the links between
them. Your designs stay ordinary files in an ordinary folder; SolidCraft opens and saves them as
before. Native on Linux, written in Rust; for one person, or for a small team with the
optional [team server](#team-server).

## Features

<img src="docs/images/vault.png" alt="The vault: designs with thumbnails, a released design with its history" width="100%">

- **Versions without ceremony.** Any folder becomes a vault. Saving in SolidCraft shows up as
  *Modified*; *Check in* records a version with a comment and a thumbnail. Restore any version
  (unsaved work is checked in first, so nothing is lost), save a copy of it, or open it
  read-only.
- **Revisions.** Release a design as A, B, C … (or 01, 02 …): the revision is written into the
  design and the version recorded. Designs are *in progress*, *released* or *obsolete*.
- **Production files.** Releasing makes STEP, STL and 3MF with SolidCraft, and a PDF of each
  drawing, and keeps them with the revision, ready to save for the workshop or the printer.
- **Properties.** Part number, description, project and more, edited right in the file, the
  same ones SolidCraft shows under *Design Properties*.
- **Signed designs.** Designs signed in SolidCraft show who signed them, checked by SolidCraft,
  with your trusted keys; the PDM asks before a change would leave a signature behind.
- **Assemblies.** A bill of materials counted as SolidCraft counts it (every placement, through
  sub-assemblies and linked subassemblies, with phantom, reference, purchased and inseparable
  parts and standard parts; also as CSV), *Pack and go* into a zip that keeps the links, and a warning before releasing an
  assembly with unreleased parts.
- **Drawings.** The drawings a design holds (SolidCraft 0.51) are listed with what they draw,
  versioned and released with it, saved as PDF, and keep finding what they draw when designs
  move. Drawing templates (`.scdwg`) are kept like designs.

<img src="docs/images/search.png" alt="Fuzzy search through every folder" width="100%">

- **Find anything.** The search (Ctrl+F) looks through the whole vault: file names, design names,
  part numbers, descriptions, fuzzy and ranked, with the matching letters highlighted.

<img src="docs/images/compare.png" alt="Comparing two versions of a design" width="100%">

- **See what changed** between any two versions: large pictures side by side or overlaid,
  properties, parameters (`height: 24 mm » 32
  mm`), features (added, removed, renamed, suppressed, which settings), components and links.

<img src="docs/images/folder.png" alt="A folder with designs and a reference image" width="100%">

- **Folders that fit how you work.** Drag designs between folders; links from assemblies to their
  parts are updated. Reference images (PNG, JPEG, WebP) show up next to the designs in their
  folder.
- **Made for SolidCraft.** Double-click opens a design in SolidCraft as installed, also as an
  AppImage; *+ New design* starts one. The interface scales up to 250 % for large screens, and
  takes SolidCraft's colour themes (Gruvbox, Catppuccin, Nord and more, or a theme file).

More in the [guide](docs/guide.md).

## Team server

Share vaults with a small team on your network or VPN. Everyone works in a folder of their own
(a *workspace*, where SolidCraft opens and saves the designs as usual) and **checks a design
out** before changing it: one person at a time, since CAD files cannot be merged. Checking in
uploads the new version; the others see it as *Newer on server* and get it with a click.

<img src="docs/images/server-app.png" alt="The app on a team server: designs up to date, newer on the server, checked out by you and by ben, not downloaded yet" width="100%">

- **Nothing is overwritten.** A change made without checking out, or on an old version, is
  caught; your copy stays as you made it.
- **Moves, releases and properties** are changed on the server, which updates the links in
  other designs; everyone's workspace follows.
- **The app and the command line** both work with it: *Vault > Connect to a server…*, or
  `scpdm remote …`.

<img src="docs/images/server-dashboard.png" alt="The server's administration page: users, vaults, designs, check-ins per day, recent activity and what is checked out" width="100%">

- **An administration page** in the browser, at the server's address: a dashboard with who is
  online, check-ins per day, recent activity and what is checked out (a forgotten check-out can
  be broken there); users, their passwords and their access to each vault; vaults.
- **Automatic backups** of all vaults to another disk or a network share (SMB, NFS): on a
  schedule, kept as long as you say, each one a complete copy that only stores what changed.

<img src="docs/images/server-users.png" alt="Users and their access to the vaults" width="100%">

Run it with Docker (with HTTPS through Caddy if you like), or as a single program:

```sh
curl -O https://gitlab.com/randomlegend/solidcraft-pdm/-/raw/main/packaging/docker/compose.yml
docker compose up -d
docker compose exec pdm scpdm-server user add admin --admin    # then open http://<server>:7380
```

Everything about it, from setup and [backups](docs/server.md#backups) to HTTPS: the
**[server guide](docs/server.md)**.

## Install

Download the AppImage from the [releases](https://gitlab.com/randomlegend/solidcraft-pdm/-/releases)
(x86_64 Linux, glibc 2.36 or newer), make it executable and start it:

```sh
chmod +x SolidCraft-PDM-*-x86_64.AppImage
./SolidCraft-PDM-*-x86_64.AppImage ~/CAD
```

Point it at the folder with your designs; it offers to make it a vault (a hidden `.pdm` folder,
your files are not changed). *Vault > Settings > Add SolidCraft PDM to the application menu* puts
it into your launcher, with its icon. The AppImage looks for a new release once a day and,
when you agree, replaces itself with it (checked against the release's `SHA256SUMS`) and
restarts; see the [guide](docs/guide.md#updates).

Windows 10 / 11: the installer `SolidCraft-PDM-*-setup.exe` from the same
[releases](https://gitlab.com/randomlegend/solidcraft-pdm/-/releases) (new, not tried much on
Windows yet; see [docs/windows.md](docs/windows.md)).

The team server: see [Team server](#team-server).

## Command line

The same vault from a terminal: `scpdm` (in the AppImage: `SolidCraft-PDM-….AppImage cli …`).

```text
scpdm init [dir]                 make a folder a vault
scpdm status                     untracked / modified / missing designs
scpdm ci <files…> -m "comment"   check in
scpdm log <file>                 versions, newest first
scpdm diff <file> <from> [to]    what changed (versions as 3 or v3, or "working"; to: working file)
scpdm restore <file> <n>         put version n back
scpdm export <file> <n> <out>    save a copy of version n
scpdm mv <from> <to>             move or rename, keeping history and updating links
scpdm release <file> [-m note] [--revision R]   release (revision written into the design)
scpdm revise <file> / obsolete <file> [--undo]  back to work in progress / obsolete
scpdm props <file> [--set key=value]… [--name N] [--check-in]  show or edit design properties
scpdm new <file> [--part-number P] [--description D]   create an empty design as v1
scpdm scheme [letters|numbers]   the vault's revision scheme
scpdm relink <missing> <to>      attach history to a file moved outside the PDM
scpdm ls [dir] / info <file> / thumb <file> <out.png>
scpdm remote …                   a workspace of a server vault (docs/server.md)
```

## Building

Rust 1.93 or newer:

```sh
cargo run --release -p scpdm-gui -- ~/CAD     # the desktop app
cargo run --release -p scpdm -- --help        # the command line
cargo run --release -p scpdm-server -- --help # the team server
cargo test --workspace                        # the tests (the GUI tests drive the real window)
packaging/linux/build-appimage.sh             # dist/SolidCraft-PDM-<version>-x86_64.AppImage
```

| Path | What |
|---|---|
| `crates/scformat` | SolidCraft design files (container or plain JSON): properties, links, thumbnail; exact edits; comparing versions |
| `crates/vault` | The vault: SQLite index (`.pdm/vault.db`), content-addressed store (`.pdm/objects/`), lifecycle |
| `crates/protocol` | The server's HTTP API: JSON types shared by server and client |
| `crates/remote` | Client: server connection and workspaces (a local folder of a server vault) |
| `apps/scpdm` | Command line |
| `apps/scpdm-server` | Team server (axum): users, sessions, access, check-out locks |
| `apps/scpdm-gui` | Desktop app (egui), binary `solidcraft-pdm` |
| `packaging/` | AppImage, Windows installer, server Docker image and compose file, icons (`make-icons.py`; the source is `assets/solidcraft-pdm.svg`) |
| `docs/` | [Guide](docs/guide.md), [Server](docs/server.md), [Windows](docs/windows.md), README images (`make-screenshots.sh`, `make-server-screenshots.sh`) |

## Releasing

1. Set the version in `Cargo.toml` (`[workspace.package]`) and add its section to
   [CHANGELOG.md](CHANGELOG.md) (`## 0.41.0 — date`). The version follows SolidCraft's: a
   release made for SolidCraft 0.41 is 0.41.0, a fix for it 0.41.1, and one for SolidCraft
   0.42 is 0.42.0.
2. Commit, then tag and push: `git tag v0.41.0 && git push origin v0.41.0`.

CI then builds the AppImage and the server (program and Docker image), and publishes a
release with the changelog section as its notes and the files with their `SHA256SUMS` (and the
same release on the GitHub mirror, when `GITHUB_REPO` and `GITHUB_TOKEN` are set). A tag
whose version does not match `Cargo.toml`, or without a changelog section, fails the pipeline
instead.

## Design decisions

- **Own reader, no dependency on SolidCraft's crates.** They need a newer Rust, pull in the
  geometry kernel, and would tie the PDM to one SolidCraft release. The parts a PDM needs are
  documented and stable (`docs/design-container.md` and `docs/book/src/guide/files.md` in
  SolidCraft's repository): the container's `document.json` and `cache/thumbnail.png`, the
  `metadata` design properties, and `links` between designs.
- **Careful writes to design files**, only for link updates, properties and releases: the other
  entries of a container are copied byte for byte, key order and every number survive exactly,
  writes are atomic, and an edit that changes nothing leaves the file alone.
  `crates/scformat/tests/solidcraft_cli.rs` has SolidCraft itself re-save what the PDM wrote.
- **Versions are whole-file copies, stored once per distinct content** (SHA-256) and verified on
  read.
- **Standalone first, server optional.** A vault on your own machine needs nothing else. The
  server keeps each shared vault as an ordinary vault and adds users, check-out locks and an
  HTTP API; people work in local workspaces (not temporary copies), so links between designs
  keep working and saved work is never lost. Locking instead of merging, since CAD files
  cannot be merged.

## Credits

The test fixtures and the designs in the screenshots are SolidCraft's own sample designs
(MIT/Apache-2.0, from [tangency-labs/solidcraft](https://github.com/tangency-labs/solidcraft));
their thumbnails were rendered by SolidCraft. The look follows SolidCraft's: its colour tokens,
its icons (`assets/icons/solidcraft/`, MIT/Apache-2.0, unmodified; a few in their style in
`assets/icons/pdm/`), its colour themes (`assets/themes/`, MIT/Apache-2.0, unmodified; some
map published palettes such as Gruvbox, Catppuccin, Nord and Dracula, MIT, credited in
`assets/themes/README.md`) and its interface fonts, IBM Plex Sans and Mono by IBM
(`assets/fonts/`, SIL Open Font License 1.1, see `assets/fonts/OFL-IBM-Plex.txt`).

# SolidCraft PDM guide

## Concepts

- A **vault** is a folder of designs with a hidden `.pdm/` folder. Your files stay ordinary files
  that SolidCraft opens and saves as before. Designs are `.sc` files (SolidCraft's extension
  since 0.25) or `.solidcraft` (earlier releases; SolidCraft still opens them and saves them under
  that name), also mixed in one vault.
- **Check in** records a file's current content as its next version (v1, v2, …) with a comment.
- Each design is **Untracked**, **Up to date**, **Modified** (changed since its last version)
  or **Missing** (tracked, but the file is gone).
- **Restore** puts an earlier version back. It never loses work: changes not checked in yet are
  checked in first, and the restore itself is recorded as a new version.
- **Lifecycle:** a tracked design is *in progress*, *released* or *obsolete*. *Release* gives it
  a revision (A, B, C … without I, O, Q, S, X, Z, or 01, 02 … per vault; a design never released
  here proposes the revision its file already has), writes it into the design's Revision
  property and records which version that revision is. Checking in a released design again
  starts work on the next revision. Released files are not made read-only (SolidCraft saves by
  renaming a new file over the old one): a released design that changed is shown as such.
- **Edit properties…** writes name, part number, revision, project, description, author,
  organization and licence into the design file (SolidCraft's *Design Properties*), and checks
  that in if you like.
- **Move / rename** inside the PDM keeps the history, and updates the links: in designs that
  link to the moved one, and the moved design's own relative links. An updated design that was
  up to date gets a new version saying why; one with changes not checked in yet keeps them and
  gets no version of its own. A file moved in the file manager is recognised by its content and
  can be relinked to its history.

## The window

**Settings** (the gear at the top right, or *Vault > Settings…*) take the window's place while
they are open, with their sections on the left: opening designs, production files, versions,
thumbnails, appearance and updates. Changes apply at once; *Done* or Esc goes back.

*Settings > Appearance* has SolidCraft's own colours (dark, light, or as the system) and the
colour themes SolidCraft 0.20 comes with: Gruvbox (dark and light, each also hard and soft),
Catppuccin Mocha, Nord, Tokyo Night, One Dark, Solarized Light, Nosferatu, Graphite, High
Contrast, Blueprint, the phosphor screens, SolidCraft 95, Platinum 9 and Cupertino, so the PDM
can look like SolidCraft in the same theme. *Import a theme file…* takes a theme exported from
SolidCraft (a `solidcraft-theme/1` file); right-click an imported one to remove it.

- **Top:** *+ New design* creates an empty design (name, folder, optional part number and
  description), checks it in as v1 and opens it in SolidCraft. *View* chooses the list columns
  (also by right-clicking the list header) and the interface size (also Ctrl + / Ctrl - /
  Ctrl 0; more presets in *Settings > Appearance*). The interface starts at 150 %.
- **Left:** status and lifecycle filters, and the folder tree (also empty folders).
  *+ New folder* creates one in the selected folder; right-click a folder for a subfolder,
  *Show in file manager* or *Delete* (empty folders only). Drag designs onto a folder, or use
  *Move to* in a design's right-click menu, to move them with their history.
- **Middle:** designs, and in folder views also the folder's reference images (PNG, JPEG,
  WebP): shown with a thumbnail, opened in your image viewer on double-click, moved like
  designs, but not versioned. Designs are listed without their `.sc` or `.solidcraft` ending (the details
  show the whole file name). Right-click a row, or below the list, for *New design here…*.
  The search bar (Ctrl+F, Esc clears) searches the whole vault, whatever folder is selected:
  fuzzy and ranked, each word matched within the file name, design name, part number,
  description, project or folder, with the matched letters highlighted. The slider sets the
  thumbnail size.
- **Right:** the selected design's lifecycle, properties, links (*Uses* / *Used in*), check-in
  and history with each version's thumbnail.
- **Compare…** on a version in the history shows what changed against the working file (or
  between any two versions): large pictures of both, side by side or *Overlay* (one over the
  other, a slider between them), from the isometric, front, top or right view; then properties,
  parameters, features (added, removed, renamed, suppressed, which settings), components, links,
  and which other parts of the design differ. The pictures are drawn by SolidCraft (see
  [Thumbnails](#thumbnails)); without it, the pictures saved in the files are shown.
- **Double-click** a design, its preview or the working version in the history to open it in
  SolidCraft; an older version opens as a read-only copy (to work on it, restore it first).

The vault is rescanned every few seconds while the window has focus, and when it regains focus,
so saving in SolidCraft shows up as *Modified* by itself.

## Opening designs

Double-click opens a design in SolidCraft as installed: the app finds SolidCraft's desktop entry
(the one the AppImage installs on its first run, or one from Gear Lever, AppImageLauncher,
appimaged, Flatpak or a package; `io.tangencylabs.solidcraft` since SolidCraft 0.25, the newest
when older ones are still installed) and runs its `Exec` line, else `solidcraft` on `PATH`. It
does not use `xdg-open`: without SolidCraft's MIME type registered, `xdg-open` guesses (from
the contents for `*.solidcraft`; `*.sc` is a Scala script to the system) and may pick an
unrelated program. *Settings > Opening designs* shows
what was found and takes another program or AppImage. On Windows see [windows.md](windows.md).

## New designs

New designs are `.sc` files, as SolidCraft names them since 0.25; type a name ending in
`.solidcraft` to keep the older extension. They are written as plain JSON in format 1, which
every SolidCraft release opens and upgrades (checked with SolidCraft 0.18.3, 0.20.0 and 0.25.1,
which also open such a file named `.sc`: they save it as a container in their format, up to
`solidcraft/41`, and keep its properties).

## Deleting designs

Right-click a design (or *···* in its details) > *Delete…*. In a vault of your own it goes into
*Recently deleted* (in the list on the left) with all its versions, for 30 days; *Restore*
brings it back where it was (or beside a design that took its name meanwhile). Changes not
checked in yet are checked in first, so what comes back is what you deleted. In a server vault
a design is deleted for everyone; the server keeps it for a while, and an administrator can
restore it ([server.md](server.md#deleted-designs)). The confirmation says when other designs
use the one you delete: their links to it break.

## Production files

Releasing a design also makes its production files: SolidCraft exports the released version as
STEP (for CAD and CNC), STL and 3MF (for 3D printing), named after the design and revision
(`pi4-case-B.step`), and the PDM keeps them with the release, in the vault or on the server for
everyone. The details panel lists them under *Production files*, each with its icon, *Open*
and *Save…* (*Save all…* for a release's files); *Make them* (or *Make them again*) exports a
release that has none, made before 0.2.5 say. *Open* starts the system's program for the type,
or the one chosen in *Settings > Production files > Open with*: a slicer for STL and 3MF
(PrusaSlicer, OrcaSlicer, Cura…), a CAD program for STEP. Installed programs that open the
type are offered there, any other one can be picked.
*Settings > Production files* chooses the formats, or none. It uses SolidCraft's command line
program as the [thumbnails](#thumbnails) do; an assembly is exported with the parts it links to
as they are in the vault.

A design holding [drawings](#drawings) also gets a PDF of each of them, every sheet
(`bench-B.pdf`, or `bench-Bench-GA-B.pdf` with the drawing's name when it holds several);
*Settings > Production files > PDF* switches that off. SolidCraft's command line program draws a
design's drawings of itself, but not yet the views of a drawing of another design file: such a
drawing gets no PDF (rather than one with empty views), and the PDM says so; export it from
SolidCraft. A design that holds only drawings gets only PDFs.

## Assemblies

A design with components (an assembly) has a **Bill of materials** in its details, counted as
SolidCraft counts it: every placement of a component is one piece, so a part inserted four
times is four, also when the four copies share one link. Linked sub-assemblies bring their own
parts along (two linked hinges with two screws each make four screws, plus the assembly's
own), and so do components nested in the design. Standard parts (fasteners, pins, bearings)
are rows by their size, and components defined in the design itself are rows of their own.
Each component's bill of materials type, set in SolidCraft's *Part Properties*, counts too: a
*phantom* has no row and what it holds counts in its parent, a *reference* counts nowhere, a
*purchased* component is one row with nothing inside it counted, and an *inseparable* one
(a welded frame) is one row of which only the purchased parts inside are counted. A single
placement can count as another type than its component (SolidCraft 0.51's *Bill of Materials
Type* of an occurrence): one of three plates marked reference makes two. A linked
design's row shows that design's own part number, description and revision (the vault's, after
a release); the part properties in the assembly are used when the file can't be read.
*Save as CSV…* writes it for a spreadsheet (quantity, part number, name, description, revision,
type, state, file). **Pack and go…** writes a zip of the assembly, every design it links to
(whatever their type: opening the assembly needs them all), what the drawings in them draw, and
the designs holding only drawings of them, in their vault folders, so the links work wherever
it is unpacked.

SolidCraft 0.41 remembers the fingerprint of each design an assembly links to and shows the
link as changed when the file is no longer the one it read. When the PDM changes a design
without changing its shape (editing its properties, writing the revision when releasing it,
updating its links after a move), it records the new fingerprint in the assemblies that link
to it, and in the assemblies above them, as SolidCraft's *Update Links* would: SolidCraft keeps
showing them as up to date. As *Update Links* does since SolidCraft 0.51, the linked component
takes the design's new properties along (part number, revision, description…), so the
assembly's bill of materials and drawings in SolidCraft show revision B after the part's
release; a property changed in the assembly itself stays. A link that already showed a change
made in SolidCraft keeps showing it, and an assembly someone has checked out is not touched. Those assemblies get a
version of their own (*Link to … brought up to date*) and stay released if they were.

Releasing an assembly whose parts are not released (or changed since their release) asks first
and names them: the release would link to working files that can still change.

## Drawings

Since SolidCraft 0.51 a drawing lives in the design it belongs to: a part's drawing is in the
part's file, and a design can also hold drawings of other design files (a design with no model
of its own that holds the drawings of several parts, say). A design's details list the
**Drawings** it holds, with their sheets and what each draws (*of this design*, or the files
it draws); a part's details list the designs it is **Drawn in**. Drawings are versioned,
released and compared with their design (*Compare* names a drawing added, removed, renamed or
changed). Moving or renaming a design updates the drawings that draw it, wherever they are, as
it updates assemblies, and a moved design's drawings keep finding what they draw. Releasing
can save each drawing as a PDF (see [Production files](#production-files)).

A `.scdwg` file is a drawing template (SolidCraft's *Save as Template*). Templates are kept like
designs: versions, releases, properties, deleting and restoring, on a server too. Releasing a
template writes no revision into it: every drawing made from it would copy that revision. An
older drawing on its own (a `.scdwg` with sources) still lists what it **Draws**.

## Signed designs

SolidCraft 0.51 can sign a design when it saves it (*Preferences › Security › Sign saved designs
with GnuPG*, a key on a YubiKey too): the file then carries a signature over its content, and
anyone can check that it is exactly what the key's holder saved. The PDM shows it: *signed* in
the list, a *Signed* pill and a **Signature** card in the details, with who signed. Selecting a
signed design has SolidCraft's command line program check it (`file.verify`): *Signed by …*
when the signature is valid, *Changed since signed* when the file was changed after it was
signed, *not valid* when it doesn't hold. A valid signature by one of your **trusted keys**
(*Settings › Signatures*, the keys' fingerprints; *Trust this key* in the card adds one) shows a
green tick; any other only says which key signed, as in SolidCraft.

Only SolidCraft's desktop app signs, so any change the PDM makes to a signed design leaves its
signature covering only the version before. The PDM asks first:

- **Releasing** a signed design whose file says another revision offers to *keep its signature*
  (the release is recorded in the vault, the file keeps saying the revision it was signed with)
  or to write the revision anyway. To have both, set the revision in SolidCraft, save signed,
  and release then: a release whose revision the file already says changes nothing.
- **Editing properties** of a signed design waits for *Change it here anyway*.
- **Moving** a design whose links a signed design holds (or a signed design to another folder)
  names the signed designs and waits for *Move anyway*.
- **Link fingerprints** are never brought up to date in a signed assembly: SolidCraft shows those
  links as changed, and *Update Links* there, saved signed, signs the result. The PDM says which
  assemblies it left.

On a server it is the same: the server refuses such a change unless the app asked for it. On
the command line, `release --keep-signature` or `--unsign`, `props --unsign` and `mv --unsign`
choose; `scpdm info` shows who the file says signed it.

## Checking in automatically

For one person, checking in by hand is often one step too many. *Settings > Versions >
Check in automatically*: a design you saved in SolidCraft becomes the next version a few
seconds later (the comment says it was checked in automatically), new designs in the vault
too, also while the PDM is in the background. In a server vault this happens where check-out
is optional (see [server.md](server.md)), and for designs you have checked out, which stay
checked out.

## Thumbnails

SolidCraft saves a small picture in each design. The PDM draws better ones with SolidCraft
itself (`solidcraft-cli`), shaded with the model's edges outlined, as on SolidCraft's start
page, while the saved picture is shown until then. It finds SolidCraft's command line program
on `PATH`, next to SolidCraft, or in SolidCraft's AppImage (taken out once, into the cache);
`SCPDM_SOLIDCRAFT_CLI` names it otherwise. Each version is drawn once, about a second each,
and kept in `~/.cache/solidcraft-pdm/thumbnails` (Windows: `%LOCALAPPDATA%\SolidCraft PDM`). A
design that this SolidCraft cannot read (a newer format) keeps its saved picture.
*Settings > Thumbnails* switches the drawing off.

## Updates

The AppImage and the Windows installation look for a new release once a day (asking
gitlab.com, nothing else is sent). A newer one shows as *⬆ Update to …* in the menu bar, with
its notes:

- *Install and restart*: downloads it, checks it against the release's `SHA256SUMS` (a broken
  or cut-off download changes nothing), puts it in place of the running AppImage (the version
  in the file name changes with it, and the menu entry follows) and starts it. On Windows the
  installer runs and starts the app again.
- *Release page*, *Skip this version* (not pointed out again), *Later*.

*Settings > Updates* switches the daily look off, or checks now. A build from source
does not look by itself; *Check now* still tells you about new releases.

## Working with a team

A vault can also live on a server that a small team shares: see [server.md](server.md).

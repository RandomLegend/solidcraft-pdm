//! Production files from a release: STEP, STL and 3MF, written by SolidCraft's command line
//! program (`solidcraft-cli run --in design --out part.step --out part.stl …`), and a PDF of each
//! drawing the design holds (SolidCraft 0.51: `drawing.open`, `drawing.export`), stored with the
//! release, so what went to the workshop stays with the revision it was made from.
//!
//! A drawing's PDF is kept only when SolidCraft drew every view of it: its command line program
//! draws a design's drawings of itself, while a view of another design file comes out empty
//! there (0.51), and an empty view is not what the workshop should get.
//!
//! The released version is written next to the design as a hidden file (the scans skip those),
//! so an assembly's relative links lead to the same parts as from the design itself; the files
//! are written into a temporary folder and read back.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui;

/// The formats SolidCraft writes, by file extension, with what they are for.
pub const FORMATS: [(&str, &str); 3] = [("step", "STEP: for CAD and CNC"), ("stl", "STL: for 3D printing"), ("3mf", "3MF: for 3D printing, with units")];

/// An assembly with many parts takes a while; longer than this is given up.
const TIMEOUT: Duration = Duration::from_secs(300);

/// A drawing the released design holds, to save as PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingRef {
    pub id: String,
    pub name: String,
}

/// A release to make production files of.
pub struct Request {
    pub path: String,
    pub version: u32,
    pub revision: String,
    /// The released version's content.
    pub bytes: Vec<u8>,
    /// Where the design is (its links are relative to that folder).
    pub file: PathBuf,
    /// Extensions from [`FORMATS`] (none for a design that only holds drawings).
    pub formats: Vec<String>,
    /// Its drawings to save as PDF.
    pub drawings: Vec<DrawingRef>,
}

pub struct Finished {
    pub path: String,
    pub version: u32,
    pub revision: String,
    /// The files, by name, or why they could not be made.
    pub result: Result<Vec<(String, Vec<u8>)>, String>,
    /// The drawings that got no PDF, and why.
    pub skipped: Vec<String>,
}

/// Makes the files on a worker thread; `cli`: SolidCraft's program, looked for there when
/// `None` (see [`crate::render::find_cli`]).
pub fn start(ctx: &egui::Context, request: Request, cli: Option<PathBuf>, solidcraft: Option<PathBuf>) -> Receiver<Finished> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let cli = cli.or_else(|| crate::render::cache_root().and_then(|root| crate::render::find_cli(solidcraft.as_deref(), &root)));
        let (result, skipped) = match cli {
            Some(cli) => match make(&cli, &request) {
                Ok(made) => (Ok(made.files), made.skipped),
                Err(e) => (Err(e), Vec::new()),
            },
            None => (
                Err("SolidCraft's command line program (solidcraft-cli) was not found. Set SCPDM_SOLIDCRAFT_CLI to it, or choose SolidCraft in the settings.".to_owned()),
                Vec::new(),
            ),
        };
        let _ = tx.send(Finished { path: request.path, version: request.version, revision: request.revision, result, skipped });
        ctx.request_repaint();
    });
    rx
}

/// `pi4-case-A.step`: the design's name, the revision, the format.
pub fn file_name(path: &str, revision: &str, extension: &str) -> String {
    let name = path.rsplit_once('/').map_or(path, |(_, n)| n);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let revision: String = revision.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    if revision.is_empty() { format!("{stem}.{extension}") } else { format!("{stem}-{revision}.{extension}") }
}

/// `bench-A.pdf` for a design's only drawing; `bench-Bench-GA-A.pdf`, with the drawing's name, for
/// one of several. `taken`: the names given already (a clash gets the drawing's id too).
pub fn drawing_file_name(path: &str, revision: &str, drawing: &DrawingRef, several: bool, taken: &[String]) -> String {
    let name = path.rsplit_once('/').map_or(path, |(_, n)| n);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let safe = |text: &str| -> String {
        let words: Vec<String> = text
            .split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        words.join("-")
    };
    let mut base = stem.to_owned();
    if several {
        let own = safe(&drawing.name);
        base = format!("{stem}-{}", if own.is_empty() { safe(&drawing.id) } else { own });
    }
    let mut out = file_name(&format!("{base}.sc"), revision, "pdf");
    if taken.contains(&out) {
        out = file_name(&format!("{base}-{}.sc", safe(&drawing.id)), revision, "pdf");
    }
    out
}

/// What [`make`] made: the files, and the drawings that got no PDF, with why.
#[derive(Debug, Default, PartialEq)]
pub struct Made {
    pub files: Vec<(String, Vec<u8>)>,
    pub skipped: Vec<String>,
}

fn make(cli: &Path, request: &Request) -> Result<Made, String> {
    if request.formats.is_empty() && request.drawings.is_empty() {
        return Ok(Made::default());
    }
    let folder = request.file.parent().ok_or("the design has no folder")?;
    // Unique, also for the same content made twice at once (two windows, say).
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let id = format!("{}-{}-{nanos}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let design = folder.join(format!(".scpdm-export-{id}.solidcraft"));
    let out = std::env::temp_dir().join(format!("scpdm-export-{id}"));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let result = (|| {
        std::fs::write(&design, &request.bytes).map_err(|e| format!("{}: {e}", design.display()))?;
        let mut made = Made::default();
        if !request.formats.is_empty() {
            let names: Vec<String> = request.formats.iter().map(|ext| file_name(&request.path, &request.revision, ext)).collect();
            let mut command = Command::new(cli);
            command.arg("run").arg("--in").arg(&design);
            for name in &names {
                command.arg("--out").arg(out.join(name));
            }
            command.arg("--quiet");
            run(&mut command, &out.join("errors.txt"))?;
            for name in names {
                match std::fs::read(out.join(&name)) {
                    Ok(bytes) if !bytes.is_empty() => made.files.push((name, bytes)),
                    _ => return Err(format!("SolidCraft did not write {name}")),
                }
            }
        }
        // Each drawing on its own: one that SolidCraft can't draw doesn't keep the others back.
        let several = request.drawings.len() > 1;
        for (i, drawing) in request.drawings.iter().enumerate() {
            let taken: Vec<String> = made.files.iter().map(|(n, _)| n.clone()).collect();
            let name = drawing_file_name(&request.path, &request.revision, drawing, several, &taken);
            match export_drawing(cli, &design, &out, i, drawing, &name) {
                Ok(bytes) => made.files.push((name, bytes)),
                Err(why) => made.skipped.push(format!("{}: {why}", drawing.name)),
            }
        }
        Ok(made)
    })();
    let _ = std::fs::remove_file(&design);
    let _ = std::fs::remove_dir_all(&out);
    result
}

/// Saves one drawing of `design` as a PDF of every sheet; refused unless SolidCraft drew each view.
fn export_drawing(cli: &Path, design: &Path, out: &Path, index: usize, drawing: &DrawingRef, name: &str) -> Result<Vec<u8>, String> {
    let pdf = out.join(name);
    let script = out.join(format!("drawing-{index}.json"));
    let results = out.join(format!("drawing-{index}-results.json"));
    let commands = serde_json::json!({"commands": [
        {"command": "drawing.open", "params": {"drawing": drawing.id}},
        {"command": "drawing.export", "params": {"format": "pdf", "path": pdf.to_string_lossy()}},
    ]});
    std::fs::write(&script, commands.to_string()).map_err(|e| format!("{}: {e}", script.display()))?;
    let mut command = Command::new(cli);
    command.arg("run").arg(&script).arg("--in").arg(design).arg("--results").arg("--json-out").arg(&results).arg("--quiet");
    run(&mut command, &out.join(format!("drawing-{index}-errors.txt")))?;
    let report: serde_json::Value = std::fs::read(&results)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("SolidCraft did not say what it drew")?;
    let views = report[1]["views"].as_array().cloned().unwrap_or_default();
    let undrawn: Vec<&serde_json::Value> = views.iter().filter(|v| v["status"] != "drawn").collect();
    if let Some(first) = undrawn.first() {
        let why = first["reason"].as_str().unwrap_or("not drawn");
        return Err(format!("{} of its {} views came out empty ({why}): open the design in SolidCraft to export it", undrawn.len(), views.len()));
    }
    match std::fs::read(&pdf) {
        Ok(bytes) if bytes.starts_with(b"%PDF") => Ok(bytes),
        _ => Err(format!("SolidCraft did not write {name}")),
    }
}

/// Runs the program to its end (at most [`TIMEOUT`]); on failure, what it said.
fn run(command: &mut Command, errors: &Path) -> Result<(), String> {
    let log = std::fs::File::create(errors).map_err(|e| e.to_string())?;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    // A program written a moment ago can be "busy" while another thread starts a process.
    let mut tries = 0;
    let mut child = loop {
        match command.spawn() {
            Ok(child) => break child,
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("could not start SolidCraft's command line program: {e}")),
        }
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                let said = std::fs::read_to_string(errors).unwrap_or_default();
                let last: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
                let tail = last[last.len().saturating_sub(3)..].join(" ");
                return Err(if tail.is_empty() { "SolidCraft could not export the design".to_owned() } else { format!("SolidCraft: {tail}") });
            }
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("SolidCraft took longer than {} minutes", TIMEOUT.as_secs() / 60));
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for solidcraft-cli: writes "<extension> of <design>" to each --out, unless the
    /// design says "bad". Given a script (a drawing's export), writes "%PDF of <drawing id>" and
    /// reports its view drawn, or empty when the design says "elsewhere" (a drawing of another file).
    fn fake_cli(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            r#"#!/bin/sh
[ "$1" = run ] || exit 2
shift
script=""
case "$1" in --*) ;; *) script="$1"; shift;; esac
while [ $# -gt 0 ]; do case "$1" in --in) shift; in="$1";; --out) shift; outs="$outs $1";; --json-out) shift; json="$1";; esac; shift; done
grep -q bad "$in" && { echo "error: feature 3 failed" >&2; exit 1; }
if [ -n "$script" ]; then
  id=$(sed 's/.*"drawing":"\([^"]*\)".*/\1/' "$script")
  pdf=$(sed 's/.*"path":"\([^"]*\)".*/\1/' "$script")
  status=drawn; grep -q elsewhere "$in" && status=placeholder
  printf '%%PDF of %s' "$id" > "$pdf"
  printf '[{"id":"%s"},{"views":[{"status":"%s","reason":"the view'"'"'s source has no bodies"}]}]' "$id" "$status" > "$json"
  exit 0
fi
for o in $outs; do printf '%s of %s' "${o##*.}" "$(cat "$in")" > "$o"; done
"#,
        )
        .unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn request(dir: &Path, bytes: &[u8]) -> Request {
        Request {
            path: "parts/lid.solidcraft".into(),
            version: 3,
            revision: "B".into(),
            bytes: bytes.to_vec(),
            file: dir.join("parts/lid.solidcraft"),
            formats: vec!["step".into(), "stl".into()],
            drawings: Vec::new(),
        }
    }

    fn drawing(id: &str, name: &str) -> DrawingRef {
        DrawingRef { id: id.into(), name: name.into() }
    }

    /// With SolidCraft's own program, when `SCPDM_SOLIDCRAFT_CLI` names it.
    #[test]
    fn exports_with_solidcraft() {
        let Some(cli) = std::env::var_os("SCPDM_SOLIDCRAFT_CLI").map(PathBuf::from) else { return };
        let dir = tempfile::tempdir().unwrap();
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/scformat/tests/fixtures/json-pi-case.solidcraft");
        let mut request = request(dir.path(), &std::fs::read(fixture).unwrap());
        std::fs::create_dir_all(dir.path().join("parts")).unwrap();
        request.formats = FORMATS.iter().map(|(ext, _)| (*ext).to_owned()).collect();
        let files = make(&cli, &request).unwrap().files;
        assert_eq!(files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["lid-B.step", "lid-B.stl", "lid-B.3mf"]);
        assert!(files[0].1.starts_with(b"ISO-10303-21;"));
    }

    /// SolidCraft 0.51 saves a design's drawing of itself as PDF; a drawing of another design file
    /// comes out empty from its command line program, so it gets none.
    #[test]
    fn saves_drawings_as_pdf_with_solidcraft() {
        let Some(cli) = std::env::var_os("SCPDM_SOLIDCRAFT_CLI").map(PathBuf::from) else { return };
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/scformat/tests/fixtures/sc051");
        let dir = tempfile::tempdir().unwrap();
        for file in ["parts/plate.sc", "parts/bracket.sc", "asm/bench.sc", "drawings/parts-dwg.sc"] {
            std::fs::create_dir_all(dir.path().join(file).parent().unwrap()).unwrap();
            std::fs::copy(fixtures.join(file), dir.path().join(file)).unwrap();
        }
        let request = |path: &str, formats: &[&str], drawings: Vec<DrawingRef>| Request {
            path: path.into(),
            version: 1,
            revision: "A".into(),
            bytes: std::fs::read(dir.path().join(path)).unwrap(),
            file: dir.path().join(path),
            formats: formats.iter().map(|f| (*f).to_owned()).collect(),
            drawings,
        };
        let made = make(&cli, &request("asm/bench.sc", &["step"], vec![drawing("6beh86r9g1ndb", "Bench GA")])).unwrap();
        assert_eq!(made.files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["bench-A.step", "bench-A.pdf"]);
        assert!(made.files[1].1.starts_with(b"%PDF"));
        assert!(made.skipped.is_empty());

        let made = make(&cli, &request("drawings/parts-dwg.sc", &[], vec![drawing("dz56zq9nmgc1d", "Plate drawing")])).unwrap();
        assert!(made.files.is_empty());
        assert_eq!(made.skipped.len(), 1);
        assert!(made.skipped[0].starts_with("Plate drawing: 4 of its 4 views came out empty"), "{:?}", made.skipped);
    }

    #[test]
    fn names_the_files_after_the_design_and_revision() {
        assert_eq!(file_name("parts/lid.solidcraft", "B", "step"), "lid-B.step");
        assert_eq!(file_name("lid.solidcraft", "a/b", "3mf"), "lid-ab.3mf");
        assert_eq!(file_name("lid.solidcraft", "", "stl"), "lid.stl");
    }

    #[test]
    fn exports_the_released_content_next_to_the_design() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("parts")).unwrap();
        let cli = dir.path().join("bin/solidcraft-cli");
        fake_cli(&cli);
        let files = make(&cli, &request(dir.path(), b"released lid")).unwrap().files;
        assert_eq!(files, [("lid-B.step".to_owned(), b"step of released lid".to_vec()), ("lid-B.stl".to_owned(), b"stl of released lid".to_vec())]);
        assert_eq!(std::fs::read_dir(dir.path().join("parts")).unwrap().count(), 0, "the hidden copy is gone");

        let error = make(&cli, &request(dir.path(), b"a bad lid")).unwrap_err();
        assert_eq!(error, "SolidCraft: error: feature 3 failed");
    }


    #[test]
    fn names_drawing_pdfs_after_the_design_and_the_drawing() {
        let one = DrawingRef { id: "6beh86r9g1ndb".into(), name: "Bench GA".into() };
        assert_eq!(drawing_file_name("asm/bench.sc", "A", &one, false, &[]), "bench-A.pdf");
        assert_eq!(drawing_file_name("asm/bench.sc", "A", &one, true, &[]), "bench-Bench-GA-A.pdf");
        let unnamed = DrawingRef { id: "x1".into(), name: " / ".into() };
        assert_eq!(drawing_file_name("asm/bench.sc", "", &unnamed, true, &[]), "bench-x1.pdf");
        assert_eq!(drawing_file_name("asm/bench.sc", "A", &one, true, &["bench-Bench-GA-A.pdf".into()]), "bench-Bench-GA-6beh86r9g1ndb-A.pdf");
    }

    #[test]
    fn saves_each_drawing_as_pdf_and_names_the_ones_solidcraft_could_not_draw() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("asm")).unwrap();
        let cli = dir.path().join("bin/solidcraft-cli");
        fake_cli(&cli);
        let mut request = Request {
            path: "asm/bench.sc".into(),
            version: 2,
            revision: "B".into(),
            bytes: b"released bench".to_vec(),
            file: dir.path().join("asm/bench.sc"),
            formats: vec!["step".into()],
            drawings: vec![DrawingRef { id: "d1".into(), name: "Bench GA".into() }, DrawingRef { id: "d2".into(), name: "Details".into() }],
        };
        let made = make(&cli, &request).unwrap();
        let names: Vec<&str> = made.files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["bench-B.step", "bench-Bench-GA-B.pdf", "bench-Details-B.pdf"]);
        assert_eq!(made.files[2].1, b"%PDF of d2");
        assert!(made.skipped.is_empty());

        // Only drawings (no model formats), of another file: none drawn, none kept.
        request.formats.clear();
        request.drawings.truncate(1);
        request.bytes = b"drawings of parts elsewhere".to_vec();
        let made = make(&cli, &request).unwrap();
        assert!(made.files.is_empty());
        assert_eq!(made.skipped, ["Bench GA: 1 of its 1 views came out empty (the view's source has no bodies): open the design in SolidCraft to export it"]);
        assert_eq!(std::fs::read_dir(dir.path().join("asm")).unwrap().count(), 0, "the hidden copy is gone");
    }
}

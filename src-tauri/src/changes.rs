//! Registro de cambios con Deshacer seguro. Junto con `obsapply` (códecs de OBS, con copia
//! previa) es el único camino por el que la app escribe fuera de `%APPDATA%/VRStreamTuner/`: guarda copia del original, anota la
//! huella de lo que escribió y solo deshace si el archivo sigue exactamente así.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ChangeOp {
    WriteCfg { path: PathBuf },
    Rename { from: PathBuf, to: PathBuf },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Change {
    pub id: String,
    pub game_exe: String,
    pub step_id: String,
    pub op: ChangeOp,
    pub at: String,
    pub after_sha256: Option<String>,
    pub undone: bool,
}

pub struct Journal {
    root: PathBuf,
}

/// Quita el prefijo `\\?\` que deja `canonicalize` en Windows.
fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Ruta canónica; si el destino aún no existe, canoniza la carpeta y le une el nombre.
fn canonical(path: &Path) -> Option<PathBuf> {
    if let Ok(c) = fs::canonicalize(path) {
        return Some(strip_verbatim(&c));
    }
    let name = path.file_name()?; // `..` no tiene nombre de archivo: se rechaza
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Some(strip_verbatim(&fs::canonicalize(parent).ok()?).join(name))
}

fn lower_components(p: &Path) -> Vec<String> {
    p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
}

/// ¿La ruta (ya resuelta: `..` y enlaces) cae bajo alguna de las raíces?
pub fn allowed(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(p) = canonical(path) else { return false };
    let pc = lower_components(&p);
    roots.iter().filter_map(|r| fs::canonicalize(r).ok()).any(|r| {
        let rc = lower_components(&strip_verbatim(&r));
        !rc.is_empty() && pc.len() > rc.len() && pc.starts_with(&rc)
    })
}

fn name_lower(p: &Path) -> Option<String> {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase())
}

fn is_cfg(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg"))
}

/// `winhttp.dll`/`version.dll` ↔ `<nombre>.disabled`, en la misma carpeta.
fn is_loader_rename(from: &Path, to: &Path) -> bool {
    let (Some(f), Some(t)) = (name_lower(from), name_lower(to)) else { return false };
    let loader = |n: &str| n == "winhttp.dll" || n == "version.dll";
    if from.parent() != to.parent() {
        return false;
    }
    (loader(&f) && t == format!("{f}.disabled")) || (loader(&t) && f == format!("{t}.disabled"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Archivo temporal único en la misma carpeta, sincronizado, y renombrado.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".vrst-{}-{}.tmp", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let tmp = path.with_file_name(name);
    let result = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Id válido: `YYYYMMDD-HHMMSS-<n>` (solo dígitos).
pub(crate) fn valid_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    let digits = |p: &str, n: Option<usize>| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && n.is_none_or(|n| p.len() == n);
    parts.len() == 3 && digits(parts[0], Some(8)) && digits(parts[1], Some(6)) && digits(parts[2], None)
}

impl Journal {
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// `%APPDATA%/VRStreamTuner/changes`.
    pub fn default_dir() -> Self {
        Self { root: crate::store::Store::default_root().join("changes") }
    }

    /// Crea la carpeta del cambio con un id único (`YYYYMMDD-HHMMSS-<n>`).
    fn new_entry(&self) -> Result<(String, PathBuf), &'static str> {
        fs::create_dir_all(&self.root).map_err(|_| "io")?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        for n in 1u32.. {
            let id = format!("{stamp}-{n}");
            let dir = self.root.join(&id);
            match fs::create_dir(&dir) {
                Ok(()) => return Ok((id, dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("io"),
            }
        }
        Err("io")
    }

    fn save(&self, change: &Change) -> Result<(), &'static str> {
        let json = serde_json::to_vec_pretty(change).map_err(|_| "io")?;
        write_atomic(&self.root.join(&change.id).join("change.json"), &json).map_err(|_| "io")
    }

    pub fn load(&self, id: &str) -> Result<Change, &'static str> {
        if !valid_id(id) {
            return Err("not_found");
        }
        let bytes = fs::read(self.root.join(id).join("change.json")).map_err(|_| "not_found")?;
        let change: Change = serde_json::from_slice(&bytes).map_err(|_| "not_found")?;
        // Un change.json manipulado no puede apuntar a otra carpeta.
        if change.id != id {
            return Err("not_found");
        }
        Ok(change)
    }

    fn now() -> String {
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
    }

    /// Los llamadores deben validar antes qué se escribe (ajuste, archivo, valor);
    /// aquí solo se garantiza el destino permitido, la copia y la huella.
    /// Orden: copia del original y `change.json` primero, el archivo destino al final.
    pub fn write_cfg(&self, game_exe: &str, step_id: &str, path: &Path, new_text: &str, roots: &[PathBuf]) -> Result<Change, &'static str> {
        let path = canonical(path).ok_or("not_allowed")?;
        if !is_cfg(&path) || !allowed(&path, roots) {
            return Err("not_allowed");
        }
        let original = fs::read(&path).map_err(|_| "io")?; // bytes, no texto: copia exacta
        let (id, dir) = self.new_entry()?;
        let change = Change {
            id: id.clone(),
            game_exe: game_exe.to_string(),
            step_id: step_id.to_string(),
            op: ChangeOp::WriteCfg { path: path.clone() },
            at: Self::now(),
            after_sha256: Some(sha256_hex(new_text.as_bytes())),
            undone: false,
        };
        let prepared = write_synced(&dir.join("original"), &original).map_err(|_| "io").and_then(|_| self.save(&change));
        if let Err(e) = prepared {
            let _ = fs::remove_dir_all(&dir); // el destino aún no se tocó
            return Err(e);
        }
        if write_atomic(&path, new_text.as_bytes()).is_err() {
            let _ = fs::remove_dir_all(&dir); // el renombrado atómico no llegó a cambiar el destino
            return Err("io");
        }
        Ok(change)
    }

    /// Mismo orden que `write_cfg`: registro primero, renombrado después.
    pub fn rename(&self, game_exe: &str, step_id: &str, from: &Path, to: &Path, roots: &[PathBuf]) -> Result<Change, &'static str> {
        let (Some(from), Some(to)) = (canonical(from), canonical(to)) else { return Err("not_allowed") };
        if !is_loader_rename(&from, &to) || !allowed(&from, roots) || !allowed(&to, roots) {
            return Err("not_allowed");
        }
        if fs::symlink_metadata(&to).is_ok() {
            return Err("exists");
        }
        if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
            return Err("io");
        }
        let (id, dir) = self.new_entry()?;
        let change = Change {
            id: id.clone(),
            game_exe: game_exe.to_string(),
            step_id: step_id.to_string(),
            op: ChangeOp::Rename { from: from.clone(), to: to.clone() },
            at: Self::now(),
            after_sha256: None,
            undone: false,
        };
        if let Err(e) = self.save(&change) {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        if fs::rename(&from, &to).is_err() {
            let _ = fs::remove_dir_all(&dir);
            return Err("io");
        }
        Ok(change)
    }

    /// Deshace un cambio. Vuelve a exigir tipo de operación y raíces permitidas sobre
    /// la ruta canónica, y solo actúa si el archivo sigue como lo dejó la app.
    pub fn undo_within(&self, id: &str, roots: &[PathBuf]) -> Result<(), &'static str> {
        let mut change = self.load(id)?;
        if change.undone {
            return Err("changed_since");
        }
        match &change.op {
            ChangeOp::WriteCfg { path } => {
                let path = canonical(path).ok_or("not_allowed")?;
                if !is_cfg(&path) || !allowed(&path, roots) {
                    return Err("not_allowed");
                }
                let current = match fs::read(&path) {
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("changed_since"),
                    Err(_) => return Err("io"),
                };
                if change.after_sha256.as_deref() != Some(sha256_hex(&current).as_str()) {
                    return Err("changed_since");
                }
                let original = fs::read(self.root.join(id).join("original")).map_err(|_| "not_found")?;
                write_atomic(&path, &original).map_err(|_| "io")?;
            }
            ChangeOp::Rename { from, to } => {
                let (Some(from), Some(to)) = (canonical(from), canonical(to)) else { return Err("not_allowed") };
                if !is_loader_rename(&from, &to) || !allowed(&from, roots) || !allowed(&to, roots) {
                    return Err("not_allowed");
                }
                if fs::symlink_metadata(&to).is_err() || fs::symlink_metadata(&from).is_ok() {
                    return Err("changed_since");
                }
                fs::rename(&to, &from).map_err(|_| "io")?;
            }
        }
        change.undone = true;
        self.save(&change)
    }

    /// Cambios del juego, el más reciente primero; ignora carpetas rotas.
    pub fn list(&self, game_exe: &str) -> Vec<Change> {
        let Ok(entries) = fs::read_dir(&self.root) else { return Vec::new() };
        let mut out: Vec<Change> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| self.load(&e.file_name().to_string_lossy()).ok())
            .filter(|c| c.game_exe.eq_ignore_ascii_case(game_exe))
            .collect();
        // Por fecha-hora del id y, dentro del mismo segundo, por el contador numérico.
        let key = |c: &Change| {
            let (stamp, n) = c.id.rsplit_once('-').unwrap_or((&c.id, "0"));
            (stamp.to_string(), n.parse::<u32>().unwrap_or(0))
        };
        out.sort_by(|a, b| key(b).cmp(&key(a)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env {
        _tmp: tempfile::TempDir,
        game: PathBuf,
        roots: Vec<PathBuf>,
        journal: Journal,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        fs::create_dir_all(game.join("BepInEx").join("config")).unwrap();
        let journal = Journal::at(tmp.path().join("changes"));
        Env { roots: vec![game.clone()], game, journal, _tmp: tmp }
    }

    #[test]
    fn write_then_undo_restores() {
        let e = env();
        let cfg = e.game.join("BepInEx").join("config").join("mod.cfg");
        let original: &[u8] = b"\xEF\xBB\xBF## a\r\nx = 1\r\n\xFF\xFE";
        fs::write(&cfg, original).unwrap();
        let c = e.journal.write_cfg("g.exe", "s1", &cfg, "x = 2\n", &e.roots).unwrap();
        assert_eq!(fs::read(&cfg).unwrap(), b"x = 2\n");
        assert_eq!(c.after_sha256.as_deref(), Some(sha256_hex(b"x = 2\n").as_str()));
        e.journal.undo_within(&c.id, &e.roots).unwrap();
        assert_eq!(fs::read(&cfg).unwrap(), original);
        assert!(e.journal.list("g.exe")[0].undone);
    }

    #[test]
    fn undo_refuses_after_user_edit() {
        let e = env();
        let cfg = e.game.join("mod.cfg");
        fs::write(&cfg, "x = 1\n").unwrap();
        let c = e.journal.write_cfg("g.exe", "s1", &cfg, "x = 2\n", &e.roots).unwrap();
        fs::write(&cfg, "x = 3 # mío\n").unwrap();
        assert_eq!(e.journal.undo_within(&c.id, &e.roots), Err("changed_since"));
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "x = 3 # mío\n");
        assert!(!e.journal.list("g.exe")[0].undone);
    }

    #[test]
    fn rename_then_undo() {
        let e = env();
        let dll = e.game.join("winhttp.dll");
        let off = e.game.join("winhttp.dll.disabled");
        fs::write(&dll, "dll").unwrap();
        let c = e.journal.rename("g.exe", "s2", &dll, &off, &e.roots).unwrap();
        assert!(!dll.exists() && off.exists());
        assert_eq!(e.journal.rename("g.exe", "s2", &dll, &off, &e.roots).err(), Some("exists")); // el destino ya está ocupado
        e.journal.undo_within(&c.id, &e.roots).unwrap();
        assert!(dll.exists() && !off.exists());
        // `to` ya existe
        fs::write(&off, "otro").unwrap();
        assert_eq!(e.journal.rename("g.exe", "s2", &dll, &off, &e.roots).err(), Some("exists"));
    }

    #[test]
    fn undo_when_file_vanished() {
        let e = env();
        let dll = e.game.join("version.dll");
        let off = e.game.join("version.dll.disabled");
        fs::write(&dll, "dll").unwrap();
        let c = e.journal.rename("g.exe", "s2", &dll, &off, &e.roots).unwrap();
        fs::remove_file(&off).unwrap();
        assert_eq!(e.journal.undo_within(&c.id, &e.roots), Err("changed_since"));
        // Rai Pal reinstala el original: tampoco se pisa.
        let c2 = {
            fs::write(&off, "dll").unwrap();
            e.journal.rename("g.exe", "s3", &off, &dll, &e.roots).unwrap()
        };
        fs::write(&off, "reinstalado").unwrap();
        assert_eq!(e.journal.undo_within(&c2.id, &e.roots), Err("changed_since"));
        assert_eq!(e.journal.undo_within("no-existe", &e.roots), Err("not_found"));
    }

    #[test]
    fn not_allowed_outside_roots_or_wrong_kind() {
        let e = env();
        let outside = e._tmp.path().join("fuera.cfg");
        fs::write(&outside, "x").unwrap();
        assert_eq!(e.journal.write_cfg("g.exe", "s", &outside, "y", &e.roots).err(), Some("not_allowed"));
        let dll = e.game.join("a.dll");
        fs::write(&dll, "x").unwrap();
        assert_eq!(e.journal.write_cfg("g.exe", "s", &dll, "y", &e.roots).err(), Some("not_allowed"));
        let exe = e.game.join("game.exe");
        fs::write(&exe, "x").unwrap();
        assert_eq!(e.journal.rename("g.exe", "s", &exe, &e.game.join("game.exe.disabled"), &e.roots).err(), Some("not_allowed"));
        // `..` no escapa
        let sneaky = e.game.join("..").join("fuera.cfg");
        assert!(!allowed(&sneaky, &e.roots));
        assert_eq!(e.journal.write_cfg("g.exe", "s", &sneaky, "y", &e.roots).err(), Some("not_allowed"));
        assert_eq!(fs::read_to_string(&outside).unwrap(), "x");
        // mayúsculas distintas siguen dentro; una carpeta hermana con prefijo común no
        assert!(allowed(&PathBuf::from(e.game.to_string_lossy().to_uppercase()).join("mod.cfg"), &e.roots));
        let sibling = e._tmp.path().join("game2");
        fs::create_dir_all(&sibling).unwrap();
        assert!(!allowed(&sibling.join("x.cfg"), &e.roots));
        // `undo_within` también vuelve a comprobar
        let cfg = e.game.join("m.cfg");
        fs::write(&cfg, "1").unwrap();
        let c = e.journal.write_cfg("g.exe", "s", &cfg, "2", &e.roots).unwrap();
        assert_eq!(e.journal.undo_within(&c.id, &[sibling]), Err("not_allowed"));
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "2");
    }

    #[test]
    fn list_newest_first() {
        let e = env();
        let cfg = e.game.join("m.cfg");
        fs::write(&cfg, "0").unwrap();
        let ids: Vec<String> = (1..=11)
            .map(|i| e.journal.write_cfg("g.exe", &format!("s{i}"), &cfg, &i.to_string(), &e.roots).unwrap().id)
            .collect();
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), 11);
        let steps: Vec<String> = e.journal.list("G.EXE").into_iter().map(|c| c.step_id).collect();
        let expected: Vec<String> = (1..=11).rev().map(|i| format!("s{i}")).collect();
        assert_eq!(steps, expected);
        assert!(e.journal.list("otro.exe").is_empty());
        fs::create_dir_all(e.journal.root.join("roto")).unwrap();
        assert_eq!(e.journal.list("g.exe").len(), 11);
    }

    #[test]
    fn failed_target_write_leaves_no_entry_and_file_untouched() {
        let e = env();
        let cfg = e.game.join("m.cfg");
        fs::write(&cfg, "orig").unwrap();
        // Un directorio con el nombre del temporal no es posible de predecir; se fuerza el
        // fallo haciendo que el destino sea un directorio en vez de un archivo.
        let dir_cfg = e.game.join("d.cfg");
        fs::create_dir(&dir_cfg).unwrap();
        assert!(e.journal.write_cfg("g.exe", "s", &dir_cfg, "x", &e.roots).is_err());
        assert!(e.journal.list("g.exe").is_empty());
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "orig");
        let entries = fs::read_dir(&e.journal.root).map(|d| d.count()).unwrap_or(0);
        assert_eq!(entries, 0);
    }

    #[test]
    fn tampered_journal_ids_are_rejected() {
        let e = env();
        let cfg = e.game.join("m.cfg");
        fs::write(&cfg, "1").unwrap();
        let c = e.journal.write_cfg("g.exe", "s", &cfg, "2", &e.roots).unwrap();
        let file = e.journal.root.join(&c.id).join("change.json");
        for bad in ["..\\x", "C:foo", "C:\\abs", "20200101-000000-1x", "../x"] {
            let mut t = c.clone();
            t.id = bad.to_string();
            fs::write(&file, serde_json::to_vec(&t).unwrap()).unwrap();
            assert_eq!(e.journal.undo_within(&c.id, &e.roots), Err("not_found"), "{bad}");
            assert!(e.journal.list("g.exe").is_empty(), "{bad}");
        }
        assert_eq!(e.journal.undo_within("..\\x", &e.roots), Err("not_found"));
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "2");
    }

    #[test]
    fn symlink_cfg_to_non_cfg_is_refused() {
        let e = env();
        let target = e.game.join("data.bin");
        fs::write(&target, "bin").unwrap();
        let link = e.game.join("mod.cfg");
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            eprintln!("symlink sin privilegios: prueba omitida");
            return;
        }
        assert_eq!(e.journal.write_cfg("g.exe", "s", &link, "x", &e.roots).err(), Some("not_allowed"));
        assert_eq!(fs::read_to_string(&target).unwrap(), "bin");
    }
}

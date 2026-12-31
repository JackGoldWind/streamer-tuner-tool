//! Bibliotecas de Steam y juego instalado por ejecutable (solo lectura).

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SteamGame {
    pub app_id: String,
    pub name: String,
    pub install_dir: PathBuf,
    /// Última vez que se jugó, en segundos desde 1970. `None` si nunca.
    pub played: Option<u64>,
}

/// Cadenas entre comillas de una línea, desescapando las barras invertidas dobles.
fn quoted_strings(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('\\') => s.push('\\'),
                    Some('"') => s.push('"'),
                    Some(other) => {
                        s.push('\\');
                        s.push(other);
                    }
                    None => s.push('\\'),
                },
                '"' => {
                    closed = true;
                    break;
                }
                other => s.push(other),
            }
        }
        if closed {
            out.push(s);
        }
    }
    out
}

/// Pares `"clave" "valor"` de cada línea, en orden. Ignora llaves y líneas sin dos cadenas.
pub fn parse_vdf_pairs(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut strings = quoted_strings(line);
            if strings.len() != 2 {
                return None;
            }
            let value = strings.pop()?;
            let key = strings.pop()?;
            Some((key, value))
        })
        .collect()
}

/// Valores de las claves `path` de `libraryfolders.vdf`.
pub fn library_paths(libraryfolders_vdf: &str) -> Vec<PathBuf> {
    parse_vdf_pairs(libraryfolders_vdf)
        .into_iter()
        .filter(|(k, _)| k == "path")
        .map(|(_, v)| PathBuf::from(v))
        .collect()
}

/// Juego de un `appmanifest_*.acf`; `None` si falta `appid`, `name` o `installdir`.
pub fn parse_manifest(acf: &str, library: &Path) -> Option<SteamGame> {
    let (mut app_id, mut name, mut install, mut played) = (None, None, None, None);
    for (k, v) in parse_vdf_pairs(acf) {
        match k.as_str() {
            "appid" => app_id = app_id.or(Some(v)),
            "name" => name = name.or(Some(v)),
            "installdir" => install = install.or(Some(v)),
            "LastPlayed" => played = v.parse().ok().filter(|t| *t > 0),
            _ => {}
        }
    }
    Some(SteamGame {
        app_id: app_id?,
        name: name?,
        install_dir: library.join("steamapps").join("common").join(install?),
        played,
    })
}

/// Lee `SteamPath` de `HKCU\Software\Valve\Steam` (solo lectura).
fn read_steam_path() -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let key = wide(r"Software\Valve\Steam");
    let name = wide("SteamPath");
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    if rc.0 != 0 {
        return None;
    }
    let len = (bytes as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    if s.is_empty() { None } else { Some(s) }
}

/// Carpeta de Steam: registro (`SteamPath`, con `/`) o la ruta por defecto si existe.
pub fn steam_root() -> Option<PathBuf> {
    if let Some(p) = read_steam_path() {
        let path = PathBuf::from(p.replace('/', "\\"));
        if path.is_dir() {
            return Some(path);
        }
    }
    let default = PathBuf::from("C:/Program Files (x86)/Steam");
    default.is_dir().then_some(default)
}

/// Juegos instalados en todas las bibliotecas de Steam. Lo ilegible se salta.
pub fn installed_games(root: &Path) -> Vec<SteamGame> {
    let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) else {
        return Vec::new();
    };
    let mut games = Vec::new();
    for library in library_paths(&vdf) {
        let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else {
            continue;
        };
        let mut manifests: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    let n = n.to_ascii_lowercase();
                    n.starts_with("appmanifest_") && n.ends_with(".acf")
                })
            })
            .collect();
        manifests.sort();
        for path in manifests {
            if let Some(game) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|acf| parse_manifest(&acf, &library))
            {
                games.push(game);
            }
        }
    }
    games
}

/// Ruta del archivo `exe` (sin distinguir mayúsculas) directamente en `dir`.
fn file_in(dir: &Path, exe: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let name = e.file_name();
        let matches = name.to_str().is_some_and(|n| n.eq_ignore_ascii_case(exe));
        (matches && e.path().is_file()).then(|| e.path())
    })
}

/// Ruta del exe en `install_dir` o en una subcarpeta directa.
fn exe_in_game(game: &SteamGame, exe: &str) -> Option<PathBuf> {
    if let Some(path) = file_in(&game.install_dir, exe) {
        return Some(path);
    }
    std::fs::read_dir(&game.install_dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().is_dir())
        .find_map(|e| file_in(&e.path(), exe))
}

/// Juego cuyo `install_dir` (o una subcarpeta directa) contiene `exe`, y la ruta completa del exe.
pub fn find_by_exe<'a>(games: &'a [SteamGame], exe: &str) -> Option<(&'a SteamGame, PathBuf)> {
    find_all_by_exe(games, exe).into_iter().next()
}

/// Todos los juegos que contienen un exe con ese nombre (los nombres como Game.exe se repiten).
pub fn find_all_by_exe<'a>(games: &'a [SteamGame], exe: &str) -> Vec<(&'a SteamGame, PathBuf)> {
    games.iter().filter_map(|g| exe_in_game(g, exe).map(|p| (g, p))).collect()
}

/// Componentes de una ruta en minúsculas, para comparar sin distinguir mayúsculas.
fn lower_components(p: &Path) -> Vec<String> {
    p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
}

/// Juego cuyo `install_dir` es prefijo (por componentes, sin distinguir mayúsculas) de `exe_path`.
/// Con varios, gana la carpeta más profunda.
pub fn find_by_path<'a>(games: &'a [SteamGame], exe_path: &Path) -> Option<&'a SteamGame> {
    let exe = lower_components(exe_path);
    games
        .iter()
        .filter_map(|g| {
            let dir = lower_components(&g.install_dir);
            (!dir.is_empty() && exe.len() > dir.len() && exe.starts_with(&dir)).then_some((dir.len(), g))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, g)| g)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const LIBRARYFOLDERS: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Games\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"949863243"
		}
	}
	"1"
	{
		"path"		"J:\\SteamLibrary"
		"label"		""
	}
	"2"
	{
		"path"		"D:\\Otra Biblioteca"
	}
}
"#;

    const MANIFEST: &str = r#""AppState"
{
	"appid"		"1703340"
	"Universe"		"1"
	"name"		"The Stanley Parable: Ultra Deluxe"
	"StateFlags"		"4"
	"installdir"		"The Stanley Parable Ultra Deluxe"
	"UserConfig"
	{
		"language"		"english"
	}
}
"#;

    #[test]
    fn vdf_pairs_unescape() {
        let pairs = parse_vdf_pairs(r#""path"		"J:\\SteamLibrary""#);
        assert_eq!(pairs, vec![("path".to_string(), r"J:\SteamLibrary".to_string())]);
    }

    #[test]
    fn library_paths_reads_all() {
        assert_eq!(
            library_paths(LIBRARYFOLDERS),
            vec![
                PathBuf::from(r"C:\Games\Steam"),
                PathBuf::from(r"J:\SteamLibrary"),
                PathBuf::from(r"D:\Otra Biblioteca"),
            ]
        );
    }

    #[test]
    fn manifest_parses() {
        let g = parse_manifest(MANIFEST, Path::new("J:/SteamLibrary")).unwrap();
        assert_eq!(g.app_id, "1703340");
        assert_eq!(g.name, "The Stanley Parable: Ultra Deluxe");
        assert!(g.install_dir.ends_with("steamapps/common/The Stanley Parable Ultra Deluxe"));
    }

    #[test]
    fn manifest_says_when_it_was_played() {
        let acf = |v: &str| parse_manifest(&format!("\"appid\" \"1\"\n\"name\" \"X\"\n\"installdir\" \"X\"\n\"LastPlayed\" \"{v}\"\n"), Path::new("J:/L")).unwrap().played;
        assert_eq!((acf("1797147430"), acf("0"), acf("x")), (Some(1797147430), None, None));
    }

    #[test]
    fn manifest_missing_field_is_none() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"1\"\n\t\"name\"\t\t\"X\"\n}\n";
        assert!(parse_manifest(acf, Path::new("J:/SteamLibrary")).is_none());
    }

    #[test]
    fn installed_games_skips_missing_library() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Steam");
        let lib = tmp.path().join("Lib");
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(lib.join("steamapps")).unwrap();
        fs::write(lib.join("steamapps/appmanifest_1703340.acf"), MANIFEST).unwrap();
        fs::write(lib.join("steamapps/appmanifest_9.acf"), "basura").unwrap();
        let esc = |p: &Path| p.to_string_lossy().replace('\\', r"\\");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            esc(&lib),
            esc(&tmp.path().join("NoExiste"))
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        let games = installed_games(&root);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].app_id, "1703340");
    }

    #[test]
    fn find_by_exe_root_and_subfolder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Juego");
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("The Stanley Parable Ultra Deluxe.exe"), "").unwrap();
        fs::write(dir.join("bin").join("launcher.exe"), "").unwrap();
        let games = vec![SteamGame {
            app_id: "1".into(),
            name: "Juego".into(),
            install_dir: dir.clone(),
            played: None,
        }];
        let (g, p) = find_by_exe(&games, "The Stanley Parable Ultra Deluxe.exe").unwrap();
        assert_eq!(g.app_id, "1");
        assert_eq!(p, dir.join("The Stanley Parable Ultra Deluxe.exe"));
        let (_, p) = find_by_exe(&games, "launcher.exe").unwrap();
        assert_eq!(p, dir.join("bin").join("launcher.exe"));
        assert!(find_by_exe(&games, "THE STANLEY PARABLE ULTRA DELUXE.EXE").is_some());
        assert!(find_by_exe(&games, "otro.exe").is_none());
    }

    fn game(id: &str, dir: &str) -> SteamGame {
        SteamGame { played: None, app_id: id.into(), name: id.into(), install_dir: PathBuf::from(dir) }
    }

    #[test]
    fn find_by_path_matches_install_folder() {
        let games = [game("1", "J:/SteamLibrary/steamapps/common/Game")];
        let found = find_by_path(&games, Path::new("J:/SteamLibrary/steamapps/common/Game/Game.exe"));
        assert_eq!(found.map(|g| g.app_id.as_str()), Some("1"));
    }

    #[test]
    fn find_by_path_rejects_sibling_with_same_prefix() {
        let games = [game("1", "J:/SteamLibrary/steamapps/common/Game")];
        assert!(find_by_path(&games, Path::new("J:/SteamLibrary/steamapps/common/Game2/x.exe")).is_none());
    }

    #[test]
    fn find_by_path_ignores_case() {
        let games = [game("1", "J:/SteamLibrary/steamapps/common/Game")];
        let found = find_by_path(&games, Path::new("j:/steamlibrary/STEAMAPPS/common/game/X.EXE"));
        assert_eq!(found.map(|g| g.app_id.as_str()), Some("1"));
    }

    #[test]
    fn find_by_path_finds_deep_unreal_exe() {
        let games = [game("1", "J:/SteamLibrary/steamapps/common/Other"), game("2", "J:/SteamLibrary/steamapps/common/Proj")];
        let found = find_by_path(&games, Path::new("J:/SteamLibrary/steamapps/common/Proj/Proj/Binaries/Win64/Proj-Win64-Shipping.exe"));
        assert_eq!(found.map(|g| g.app_id.as_str()), Some("2"));
    }
}

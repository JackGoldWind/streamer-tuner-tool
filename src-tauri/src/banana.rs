//! GameBanana: deja buscar y bajar mods sin cuenta, y dice si su antivirus los dio por limpios.

use crate::modsearch::{clear, match_game, text, words_of, Found, Games, Order, Page, Site};
use md5::{Digest, Md5};
use serde::Serialize;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

const PER: u32 = 15;
const MAX_FILE: u64 = 20_000_000_000;

pub(crate) fn ask(path: &str) -> Result<Value, &'static str> {
    serde_json::from_slice(&crate::net::banana(path).map_err(|_| "network")?).map_err(|_| "network")
}

fn query(words: &str) -> String {
    words.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn games_in(v: &Value) -> Vec<Site> {
    let all = v["_aRecords"].as_array().into_iter().flatten();
    all.filter_map(|g| Some(Site { domain: g["_idRow"].as_u64()?.to_string(), name: text(&g["_sName"]), mods: 0, number: g["_idRow"].as_u64()? })).collect()
}

pub(crate) fn find_games(name: &str) -> Result<Games, &'static str> {
    match_game(name, |s| Ok(games_in(&ask(&format!("Util/Search/Results?_sModelName=Game&_sOrder=best_match&_sSearchString={}", query(s)))?)))
}

fn day(v: &Value) -> String {
    v.as_i64().and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn picture(m: &Value) -> Option<String> {
    let i = m["_aPreviewMedia"]["_aImages"].as_array()?.first()?;
    let file = ["_sFile530", "_sFile220", "_sFile"].iter().map(|k| text(&i[*k])).find(|f| !f.is_empty())?;
    Some(format!("{}/{file}", text(&i["_sBaseUrl"])))
}

fn mods(v: &Value, adult: bool, clear: bool) -> Vec<Found> {
    let all = v["_aRecords"].as_array().into_iter().flatten();
    all.filter_map(|m| {
        // Lo que la página tapa o avisa.
        let risky = m["_sInitialVisibility"] != "show";
        (m["_bHasFiles"] == true && (adult || !risky)).then_some(())?;
        Some(Found {
            id: m["_idRow"].as_u64()?,
            name: text(&m["_sName"]),
            summary: [&m["_aRootCategory"]["_sName"], &m["_aSubCategory"]["_sName"]].iter().map(|c| text(c)).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" · "),
            author: text(&m["_aSubmitter"]["_sName"]),
            version: text(&m["_sVersion"]),
            downloads: 0,
            likes: m["_nLikeCount"].as_u64().unwrap_or(0),
            updated: day(&m["_tsDateModified"]),
            adult: risky,
            slug: None,
            count: 0,
            bytes: 0,
            pic: false,
            // No tiene versión borrosa.
            needs: vec![],
            image: if risky && !clear { String::new() } else { picture(m).unwrap_or_default() },
        })
    })
    .collect()
}

pub(crate) fn search(name: &str, site: Option<String>, words: &str, order: Order, page: u32, adult: bool) -> Result<Page, &'static str> {
    let mut games = find_games(name)?;
    games.choose(site.as_deref());
    let Games { all: games, sure } = games;
    let Some(game) = games.first().filter(|_| sure).map(|g| g.number) else { return Ok(Page { games, sure, total: 0, per: PER, mods: vec![] }) };
    let (words, page) = (words_of(words), page.min(50) + 1);
    let v = if words.is_empty() {
        let by = match order {
            Order::Likes => "Generic_MostLiked",
            Order::Downloads => "Generic_MostDownloaded",
            Order::Updated => "Generic_LatestModified",
        };
        ask(&format!("Mod/Index?_nPerpage={PER}&_nPage={page}&_sSort={by}&_aFilters%5BGeneric_Game%5D={game}"))?
    } else {
        ask(&format!("Util/Search/Results?_sModelName=Mod&_sOrder=best_match&_idGameRow={game}&_nPage={page}&_sSearchString={}", query(&words)))?
    };
    Ok(Page { games, sure, total: v["_aMetadata"]["_nRecordCount"].as_u64().unwrap_or(0), per: PER, mods: mods(&v, adult, clear()) })
}

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct ModFile {
    id: u64,
    name: String,
    bytes: u64,
    note: String,
    updated: String,
    /// El antivirus de la página lo dio por limpio.
    clean: bool,
    #[serde(skip)]
    md5: String,
}

fn files_in(v: &Value) -> Vec<ModFile> {
    let all = v["_aFiles"].as_array().into_iter().flatten().filter(|f| f["_bIsArchived"] != true);
    all.filter_map(|f| {
        Some(ModFile {
            id: f["_idRow"].as_u64()?,
            name: text(&f["_sFile"]),
            bytes: f["_nFilesize"].as_u64().unwrap_or(0),
            note: text(&f["_sDescription"]).chars().take(200).collect(),
            updated: day(&f["_tsDateAdded"]),
            clean: f["_sAvResult"] == "clean" && f["_sAnalysisResult"] == "ok",
            md5: text(&f["_sMd5Checksum"]).to_lowercase(),
        })
    })
    .collect()
}

fn files(id: u64) -> Result<Vec<ModFile>, &'static str> {
    Ok(files_in(&ask(&format!("Mod/{id}/DownloadPage"))?))
}

#[tauri::command]
pub async fn banana_files(id: u64) -> Result<Vec<ModFile>, String> {
    tauri::async_runtime::spawn_blocking(move || files(id)).await.map_err(|_| "network")?.map_err(String::from)
}

/// Un nombre de archivo y nada más.
fn plain_file(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.') && !name.ends_with(['.', ' ']) && !name.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
}

/// Baja un archivo de un mod y comprueba que llegó entero. Lo deja en `dir`.
pub(crate) fn fetch(id: u64, file: u64, dir: &Path) -> Result<PathBuf, &'static str> {
    let f = files(id)?.into_iter().find(|f| f.id == file).ok_or("mod_missing")?;
    if !f.clean {
        return Err("mod_unsafe");
    }
    if !plain_file(&f.name) || f.bytes > MAX_FILE || f.md5.len() != 32 {
        return Err("mod_damaged");
    }
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(crate::mods::why)?;
    let to = dir.join(&f.name);
    let mut out = std::fs::File::create(&to).map_err(crate::mods::why)?;
    let (mut got, mut h) = (0, Md5::new());
    crate::net::banana_file(file, |chunk| {
        crate::mods::go_on()?;
        got += chunk.len() as u64;
        if got > f.bytes {
            return Err("mod_damaged");
        }
        h.update(chunk);
        out.write_all(chunk).map_err(crate::mods::why)?;
        crate::mods::tell("download", got, f.bytes);
        Ok(())
    })?;
    if crate::mods::hex(&h.finalize()) == f.md5 { Ok(to) } else { Err("mod_damaged") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_games_mods_and_files() {
        let g = json!({ "_aRecords": [{ "_idRow": 3, "_sName": "Silent Hill 2 Remake" }, { "_sName": "roto" }] });
        assert_eq!(games_in(&g).iter().map(|s| s.number).collect::<Vec<_>>(), [3]);
        let m = |id: u64, seen: &str| json!({ "_idRow": id, "_sName": "x", "_bHasFiles": true, "_sInitialVisibility": seen, "_tsDateModified": 1712345678, "_aPreviewMedia": { "_aImages": [{ "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods", "_sFile": "a.jpg", "_sFile530": "530-90_a.jpg" }] } });
        let v = json!({ "_aRecords": [m(1, "show"), m(2, "hide")] });
        let l = mods(&v, false, true);
        assert_eq!((l.len(), l[0].image.as_str(), l[0].updated.as_str()), (1, "https://images.gamebanana.com/img/ss/mods/530-90_a.jpg", "2024-04-05"));
        assert!(mods(&v, true, false)[1].image.is_empty() && !mods(&v, true, true)[1].image.is_empty());
        let f = files_in(&json!({ "_aFiles": [{ "_idRow": 5, "_sFile": "a.zip", "_sAvResult": "clean", "_sAnalysisResult": "ok" }, { "_idRow": 6, "_sFile": "b.zip", "_sAvResult": "infected", "_sAnalysisResult": "ok" }, { "_idRow": 7, "_sFile": "c.zip" }] }));
        assert_eq!(f.iter().map(|f| f.clean).collect::<Vec<_>>(), [true, false, false]);
        assert!(plain_file("a b.zip") && !plain_file("..\\a.zip") && !plain_file("a/b.zip") && !plain_file("a:b") && !plain_file(".."));
    }

    /// Busca de verdad. Con `BANANA_FILE=1` baja también un mod pequeño a una carpeta temporal.
    #[test]
    #[ignore]
    fn live_banana() {
        for g in ["Devil May Cry 5", "SILENT HILL 2", "Cyberpunk 2077", "NieR:Automata™"] {
            let p = search(g, None, "", Order::Downloads, 0, false).unwrap();
            println!("{g}: {:?} {} {:?}", p.games.iter().map(|g| &g.name).collect::<Vec<_>>(), p.total, p.mods.iter().take(3).map(|m| (&m.name, &m.image)).collect::<Vec<_>>());
        }
        let p = search("Devil May Cry 5", None, "dante", Order::Likes, 0, false).unwrap();
        println!("{} {:?} {:?}", p.total, p.mods[0].name, files(442124).unwrap());
        println!("imagen: {:?}", crate::net::image(&p.mods[0].image).map(|b| b.len()));
        if std::env::var("BANANA_FILE").is_ok() {
            let t = tempfile::tempdir().unwrap();
            println!("{:?}", fetch(442124, 978097, &t.path().join("d")).map(|p| p.metadata().unwrap().len()));
        }
    }
}

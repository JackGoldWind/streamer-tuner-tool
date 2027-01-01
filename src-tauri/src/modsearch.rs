//! Buscador de mods de un juego en Nexus Mods. Solo busca y abre la página: bajar e instalar
//! es cosa del usuario, con su cuenta. Se envía el nombre del juego y lo que escriba.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PAGE: u32 = 20;
const MAX_TEXT: usize = 60;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Site {
    /// Nombre del juego en la dirección de Nexus.
    domain: String,
    name: String,
    mods: u64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Found {
    id: u64,
    name: String,
    summary: String,
    author: String,
    version: String,
    downloads: u64,
    likes: u64,
    /// AAAA-MM-DD.
    updated: String,
    /// Solo para adultos: sale si el usuario lo pidió.
    adult: bool,
}

#[derive(Serialize, Debug)]
pub struct Page {
    /// El elegido va primero.
    games: Vec<Site>,
    total: u64,
    mods: Vec<Found>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Likes,
    Downloads,
    Updated,
}

/// Sin marcas ni lo que va entre paréntesis.
fn plain(name: &str) -> String {
    name.split('(').next().unwrap_or_default().to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Lo que se busca primero y, si no sale nada, sin el subtítulo ni la edición.
fn spellings(name: &str) -> Vec<String> {
    let clean: String = name.chars().filter(|c| !"™®©\"*?\\".contains(*c)).map(|c| if "’‘`".contains(c) { '\'' } else { c }).collect();
    let mut out = vec![clean.trim().to_string()];
    for cut in [":", " - ", " – "] {
        if let Some((a, _)) = clean.split_once(cut) {
            out.push(a.trim().to_string());
        }
    }
    let words: Vec<&str> = clean.split_whitespace().take_while(|w| !["remastered", "definitive", "complete", "goty", "edition", "deluxe", "enhanced", "ultimate"].contains(&w.to_lowercase().as_str())).collect();
    out.push(words.join(" "));
    let mut seen = std::collections::HashSet::new();
    out.retain(|s| s.len() >= 3 && seen.insert(s.to_lowercase()));
    out
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn ask(query: &str, variables: Value) -> Result<Value, &'static str> {
    let body = crate::net::nexus(&json!({ "query": query, "variables": variables }).to_string()).map_err(|_| "network")?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "network")?;
    if v["data"].is_object() { Ok(v["data"].clone()) } else { Err("network") }
}

fn sites(v: &Value) -> Vec<Site> {
    let all = v["games"]["nodes"].as_array().into_iter().flatten();
    all.map(|g| Site { domain: text(&g["domainName"]), name: text(&g["name"]), mods: g["modCount"].as_u64().unwrap_or(0) }).filter(|g| good_domain(&g.domain)).collect()
}

fn good_domain(d: &str) -> bool {
    !d.is_empty() && d.len() <= 80 && d.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// El que se llama igual y, entre varios, el que más mods tiene.
fn best_first(mut all: Vec<Site>, name: &str) -> Vec<Site> {
    let want = plain(name);
    all.sort_by_key(|s| (plain(&s.name) != want, std::cmp::Reverse(s.mods)));
    all
}

fn mods(v: &Value, adult: bool) -> (u64, Vec<Found>) {
    let all = v["mods"]["nodes"].as_array().into_iter().flatten().filter(|m| m["status"] == "published" && (adult || m["adultContent"] != true));
    let found = all
        .filter_map(|m| {
            Some(Found {
                id: m["modId"].as_u64()?,
                name: text(&m["name"]),
                summary: text(&m["summary"]).chars().take(300).collect(),
                author: text(&m["author"]),
                version: text(&m["version"]),
                downloads: m["downloads"].as_u64().unwrap_or(0),
                likes: m["endorsements"].as_u64().unwrap_or(0),
                updated: text(&m["updatedAt"]).chars().take(10).collect(),
                adult: m["adultContent"] == true,
            })
        })
        .collect();
    (v["mods"]["totalCount"].as_u64().unwrap_or(0), found)
}

fn search(name: &str, domain: Option<String>, words: &str, order: Order, page: u32, adult: bool) -> Result<Page, &'static str> {
    let mut games = Vec::new();
    for s in spellings(name) {
        let v = ask("query($f:GamesSearchFilter){games(filter:$f,count:12){nodes{name domainName modCount}}}", json!({ "f": { "name": [{ "value": s, "op": "WILDCARD" }] } }))?;
        games = best_first(sites(&v), name);
        if !games.is_empty() {
            break;
        }
    }
    if let Some(at) = domain.and_then(|d| games.iter().position(|g| g.domain == d)) {
        games[..=at].rotate_right(1);
    }
    let Some(game) = games.first() else { return Ok(Page { games, total: 0, mods: vec![] }) };
    let mut filter = json!({ "gameDomainName": [{ "value": game.domain, "op": "EQUALS" }] });
    if !adult {
        filter["adultContent"] = json!([{ "value": false, "op": "EQUALS" }]);
    }
    let words: String = words.trim().chars().filter(|c| !"*?\\\"".contains(*c)).take(MAX_TEXT).collect();
    if !words.is_empty() {
        filter["name"] = json!([{ "value": words, "op": "WILDCARD" }]);
    }
    let by = match order {
        Order::Likes => "endorsements",
        Order::Downloads => "downloads",
        Order::Updated => "updatedAt",
    };
    let v = ask(
        "query($f:ModsFilter,$s:[ModsSort!],$n:Int,$o:Int){mods(filter:$f,sort:$s,count:$n,offset:$o){totalCount nodes{modId name summary author version downloads endorsements updatedAt status adultContent}}}",
        json!({ "f": filter, "s": [{ by: { "direction": "DESC" } }], "n": PAGE, "o": page.min(50) * PAGE }),
    )?;
    let (total, mods) = mods(&v, adult);
    Ok(Page { games, total, mods })
}

#[tauri::command]
pub async fn modsearch(game: String, site: Option<String>, words: String, order: Order, page: u32, adult: bool) -> Result<Page, String> {
    let find = move || search(&crate::library::chosen(&game).ok_or("game_gone")?.name, site, &words, order, page, adult);
    tauri::async_runtime::spawn_blocking(find).await.map_err(|_| "network")?.map_err(String::from)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Un mod encontrado.
    Mod { site: String, id: u64 },
    Workshop,
    Gamebanana,
    Nexus,
}

/// La pantalla manda números y nombres; la dirección se escribe aquí.
fn address(p: &Place, app: Option<&str>, name: &str) -> Option<String> {
    let query: String = name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>().split_whitespace().map(|w| w.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>()).collect::<Vec<_>>().join("%20");
    match p {
        Place::Mod { site, id } => good_domain(site).then(|| format!("https://www.nexusmods.com/{site}/mods/{id}")),
        Place::Workshop => app.filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit())).map(|a| format!("https://steamcommunity.com/app/{a}/workshop/")),
        Place::Gamebanana => Some(format!("https://gamebanana.com/search?_sSearchString={query}")),
        Place::Nexus => Some(format!("https://www.nexusmods.com/search/?gsearch={query}")),
    }
}

#[tauri::command]
pub async fn modsearch_open(game: String, place: Place) -> Result<(), String> {
    let g = crate::library::chosen(&game).ok_or("game_gone")?;
    let url = address(&place, g.app.as_deref(), &g.name).ok_or("not_allowed")?;
    let open = tauri::async_runtime::spawn_blocking(move || crate::commands::shell_open(&url)).await;
    if open.unwrap_or(false) { Ok(()) } else { Err("failed".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_name_goes_first_and_names_are_shortened() {
        let s = |n: &str, mods| Site { domain: "a".into(), name: n.into(), mods };
        let l = best_first(vec![s("Silent Hill 2: Director's Cut", 900), s("Silent Hill 2 (2001)", 3), s("Silent Hill 2 (2024)", 371)], "SILENT HILL 2");
        assert_eq!(l[0].mods, 371);
        assert_eq!(spellings("Marvel’s Spider-Man™ Remastered"), ["Marvel's Spider-Man Remastered", "Marvel's Spider-Man"]);
        assert_eq!(spellings("NieR:Automata™")[1], "NieR");
    }

    #[test]
    fn adult_and_hidden_mods_are_left_out() {
        let m = |id: u64, status: &str, adult: bool| json!({ "modId": id, "name": "x", "status": status, "adultContent": adult, "updatedAt": "2026-02-11T22:24:09Z" });
        let (total, l) = mods(&json!({ "mods": { "totalCount": 3, "nodes": [m(1, "published", false), m(2, "hidden", false), m(3, "published", true)] } }), false);
        assert_eq!((total, l.len(), l[0].id, l[0].updated.as_str()), (3, 1, 1, "2026-02-11"));
    }

    #[test]
    fn addresses_are_built_here() {
        let a = |p, app| address(&p, app, "Niño & Cía™ 2");
        assert_eq!(a(Place::Mod { site: "silenthill2".into(), id: 24 }, None).unwrap(), "https://www.nexusmods.com/silenthill2/mods/24");
        assert_eq!(a(Place::Mod { site: "../x".into(), id: 24 }, None), None);
        assert_eq!(a(Place::Workshop, None), None);
        assert_eq!(a(Place::Workshop, Some("620")).unwrap(), "https://steamcommunity.com/app/620/workshop/");
        assert_eq!(a(Place::Gamebanana, None).unwrap(), "https://gamebanana.com/search?_sSearchString=Ni%C3%B1o%20C%C3%ADa%202");
    }

    /// `cargo test live_search -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_search() {
        for n in ["Silent Hill 2", "Persona 5 Royal", "Cyberpunk 2077", "RESIDENT EVIL 2", "NieR:Automata™", "Marvel’s Spider-Man Remastered"] {
            let p = search(n, None, "", Order::Likes, 0, false).unwrap();
            println!("{n}: {:?} · {} · {:?}", p.games.first(), p.total, p.mods.first().map(|m| &m.name));
            assert!(!p.mods.is_empty());
        }
        assert!(!search("Silent Hill 2", None, "optimizer", Order::Downloads, 0, false).unwrap().mods.is_empty());
    }
}

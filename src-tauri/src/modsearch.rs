//! Buscador de mods de un juego. En Nexus Mods solo busca y abre la página: sus reglas piden
//! bajar desde la web, con la cuenta del usuario (`downloads.rs` espera el archivo). GameBanana
//! sí deja bajar (`banana.rs`). Se envía el nombre del juego y lo que escriba.

use crate::gamematch::{rank, related, spellings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PAGE: u32 = 20;
const MAX_TEXT: usize = 60;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Site {
    /// Nombre del juego en la dirección de Nexus.
    pub(crate) domain: String,
    pub(crate) name: String,
    pub(crate) mods: u64,
    #[serde(skip)]
    pub(crate) number: u64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Found {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) summary: String,
    pub(crate) author: String,
    pub(crate) version: String,
    pub(crate) downloads: u64,
    pub(crate) likes: u64,
    /// AAAA-MM-DD.
    pub(crate) updated: String,
    /// Solo para adultos: sale si el usuario lo pidió.
    pub(crate) adult: bool,
    /// Solo en los paquetes: su nombre en la dirección, cuántos mods trae y cuánto ocupan.
    pub(crate) slug: Option<String>,
    pub(crate) count: u64,
    pub(crate) bytes: u64,
    /// Hay imagen: se pide con `modsearch_image`.
    pub(crate) pic: bool,
    /// Lo que pide, según su página.
    pub(crate) needs: Vec<crate::needs::Need>,
    #[serde(skip)]
    pub(crate) image: String,
}

#[derive(Serialize, Debug)]
pub struct Page {
    /// El elegido va primero.
    pub(crate) games: Vec<Site>,
    /// Si no, el juego no está claro: son parecidos y no se buscaron mods.
    pub(crate) sure: bool,
    pub(crate) total: u64,
    /// Cuántos por página.
    pub(crate) per: u32,
    pub(crate) mods: Vec<Found>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Likes,
    Downloads,
    Updated,
}

pub(crate) fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

pub(crate) fn ask(query: &str, variables: Value) -> Result<Value, &'static str> {
    let body = crate::net::nexus(&json!({ "query": query, "variables": variables }).to_string()).map_err(|_| "network")?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "network")?;
    if v["data"].is_object() { Ok(v["data"].clone()) } else { Err("network") }
}

fn sites(v: &Value) -> Vec<Site> {
    let all = v["games"]["nodes"].as_array().into_iter().flatten();
    all.map(|g| Site { domain: text(&g["domainName"]), name: text(&g["name"]), mods: g["modCount"].as_u64().unwrap_or(0), number: g["id"].as_u64().or_else(|| g["id"].as_str()?.parse().ok()).unwrap_or(0) }).filter(|g| good_domain(&g.domain)).collect()
}

fn good_domain(d: &str) -> bool {
    !d.is_empty() && d.len() <= 80 && d.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// El usuario, mayor de edad, pidió ver sin difuminar las imágenes de adultos.
static CLEAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn clear() -> bool {
    CLEAR.load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
pub fn modsearch_clear(on: bool) {
    CLEAR.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn words_of(words: &str) -> String {
    words.trim().chars().filter(|c| !"*?\\\"".contains(*c)).take(MAX_TEXT).collect()
}

/// Las de adultos, borrosas si no se pidió otra cosa.
fn picture(m: &Value, clear: bool) -> String {
    if clear || m["adultContent"] == false {
        let large = text(&m["thumbnailLargeUrl"]);
        if large.is_empty() { text(&m["thumbnailUrl"]) } else { large }
    } else {
        text(&m["thumbnailLargeBlurredUrl"])
    }
}

/// Direcciones de las imágenes de lo último que se buscó.
static PICTURES: std::sync::Mutex<std::collections::BTreeMap<String, String>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Las apunta y deja dicho cuáles hay. La pantalla no ve las direcciones.
fn remember(site: &str, all: &mut [Found]) {
    let mut p = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if p.len() > 2000 {
        p.clear();
    }
    for f in all {
        f.pic = !f.image.is_empty();
        if f.pic {
            p.insert(f.slug.clone().unwrap_or_else(|| format!("{site}/{}", f.id)), std::mem::take(&mut f.image));
        }
    }
}

pub(crate) fn picture_now(key: &str) -> Option<Vec<u8>> {
    let url = PICTURES.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned()?;
    crate::net::image(&url)
}

/// Vacía si no hay.
#[tauri::command]
pub async fn modsearch_image(key: String) -> tauri::ipc::Response {
    let url = PICTURES.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned();
    let bytes = tauri::async_runtime::spawn_blocking(move || crate::net::image(&url?)).await;
    tauri::ipc::Response::new(bytes.ok().flatten().unwrap_or_default())
}

/// Imagen de un mod bajado de Nexus, por el número que lleva su archivo.
pub(crate) fn picture_of(game: &str, id: u64) -> Option<Vec<u8>> {
    let site = find_games(game).ok().filter(|g| g.sure)?.all.into_iter().next()?.number;
    let filter = json!({ "gameId": [{ "value": site.to_string(), "op": "EQUALS" }], "modId": [{ "value": id.to_string(), "op": "EQUALS" }] });
    let v = ask("query($f:ModsFilter){mods(filter:$f,count:1){nodes{adultContent thumbnailUrl thumbnailLargeUrl thumbnailLargeBlurredUrl}}}", json!({ "f": filter })).ok()?;
    crate::net::image(&picture(&v["mods"]["nodes"][0], clear()))
}

/// `game`: número del juego en Nexus.
fn mods(v: &Value, adult: bool, game: u64) -> (u64, Vec<Found>) {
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
                slug: None,
                count: 0,
                bytes: 0,
                pic: false,
                needs: crate::needs::of_nexus(m, game),
                image: picture(m, clear()),
            })
        })
        .collect();
    (v["mods"]["totalCount"].as_u64().unwrap_or(0), found)
}

/// Paquetes: listas de mods que alguien preparó para usarse juntos.
fn packs(v: &Value, adult: bool) -> (u64, Vec<Found>) {
    let all = v["collectionsV2"]["nodes"].as_array().into_iter().flatten();
    let found = all
        .filter_map(|m| {
            let last = &m["latestPublishedRevision"];
            let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0);
            let slug = text(&m["slug"]);
            let risky = last["adultContent"] != false;
            (m["collectionStatus"] == "listed" && good_domain(&slug) && (adult || !risky)).then(|| Found {
                id: 0,
                name: text(&m["name"]),
                summary: text(&m["summary"]).chars().take(300).collect(),
                author: text(&m["user"]["name"]),
                version: String::new(),
                downloads: number(&m["totalDownloads"]),
                likes: number(&m["endorsements"]),
                updated: text(&m["updatedAt"]).chars().take(10).collect(),
                adult: risky,
                slug: Some(slug),
                count: number(&last["modCount"]),
                bytes: number(&last["totalSize"]),
                pic: false,
                // Nexus no da una versión borrosa de las de adultos: esas van sin imagen si no se pidió ver.
                needs: vec![],
                image: if risky && !clear() { String::new() } else { text(&m["tileImage"]["thumbnailUrl"]) },
            })
        })
        .collect();
    (v["collectionsV2"]["totalCount"].as_u64().unwrap_or(0), found)
}

/// Juegos de una página. Si `sure`, el primero es el del usuario; si no, son parecidos.
#[derive(Debug)]
pub(crate) struct Games {
    pub(crate) all: Vec<Site>,
    pub(crate) sure: bool,
}

/// Busca con cada forma del nombre hasta dar con el mismo juego.
pub(crate) fn match_game(name: &str, mut ask: impl FnMut(&str) -> Result<Vec<Site>, &'static str>) -> Result<Games, &'static str> {
    let mut all: Vec<Site> = Vec::new();
    for s in spellings(name) {
        for g in ask(&s)? {
            if !all.iter().any(|a| a.domain == g.domain) && (rank(name, &g.name).is_some() || related(name, &g.name)) {
                all.push(g);
            }
        }
        if all.iter().any(|g| rank(name, &g.name).is_some()) {
            break;
        }
    }
    all.sort_by_key(|g| (rank(name, &g.name).unwrap_or(u8::MAX), std::cmp::Reverse(g.mods)));
    all.truncate(12);
    Ok(Games { sure: all.first().is_some_and(|g| rank(name, &g.name).is_some()), all })
}

impl Games {
    /// El que eligió el usuario va primero.
    pub(crate) fn choose(&mut self, site: Option<&str>) {
        if let Some(at) = self.all.iter().position(|g| Some(g.domain.as_str()) == site) {
            self.all[..=at].rotate_right(1);
            self.sure = true;
        }
    }
}

pub(crate) fn find_games(name: &str) -> Result<Games, &'static str> {
    match_game(name, |s| Ok(sites(&ask("query($f:GamesSearchFilter){games(filter:$f,count:40){nodes{id name domainName modCount}}}", json!({ "f": { "name": [{ "value": s, "op": "WILDCARD" }] } }))?)))
}

fn search(name: &str, domain: Option<String>, words: &str, order: Order, page: u32, adult: bool, bundles: bool) -> Result<Page, &'static str> {
    let mut games = find_games(name)?;
    games.choose(domain.as_deref());
    let Games { all: games, sure } = games;
    let Some(game) = games.first().filter(|_| sure) else { return Ok(Page { games, sure, total: 0, per: PAGE, mods: vec![] }) };
    let mut filter = json!({});
    filter[if bundles { "gameDomain" } else { "gameDomainName" }] = json!([{ "value": game.domain, "op": "EQUALS" }]);
    if !adult {
        filter["adultContent"] = json!([{ "value": false, "op": "EQUALS" }]);
    }
    let words = words_of(words);
    if !words.is_empty() {
        filter["name"] = json!([{ "value": words, "op": "WILDCARD" }]);
    }
    let by = match order {
        Order::Likes => "endorsements",
        Order::Downloads => "downloads",
        Order::Updated => "updatedAt",
    };
    if bundles {
        filter["collectionStatus"] = json!([{ "value": "listed", "op": "EQUALS" }]);
        let v = ask(
            "query($f:CollectionsSearchFilter,$s:[CollectionsSearchSort!],$n:Int,$o:Int){collectionsV2(filter:$f,sort:$s,count:$n,offset:$o){totalCount nodes{slug name summary endorsements totalDownloads updatedAt collectionStatus tileImage{thumbnailUrl(size:med)} user{name} latestPublishedRevision{modCount totalSize adultContent}}}}",
            json!({ "f": filter, "s": [{ by: { "direction": "DESC" } }], "n": PAGE, "o": page.min(50) * PAGE }),
        )?;
        let (total, mut mods) = packs(&v, adult);
        remember(&game.domain, &mut mods);
        return Ok(Page { games, sure, total, per: PAGE, mods });
    }
    let v = ask(
        &format!("query($f:ModsFilter,$s:[ModsSort!],$n:Int,$o:Int){{mods(filter:$f,sort:$s,count:$n,offset:$o){{totalCount nodes{{modId name summary author version downloads endorsements updatedAt status adultContent thumbnailUrl thumbnailLargeUrl thumbnailLargeBlurredUrl {}}}}}}}", crate::needs::ASKED),
        json!({ "f": filter, "s": [{ by: { "direction": "DESC" } }], "n": PAGE, "o": page.min(50) * PAGE }),
    )?;
    let (total, mut mods) = mods(&v, adult, game.number);
    remember(&game.domain, &mut mods);
    Ok(Page { games, sure, total, per: PAGE, mods })
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Shop {
    Nexus,
    Gamebanana,
    /// Solo para Minecraft: Java Edition.
    Modrinth,
}

/// Juegos que se llaman igual que su versión antigua: (página, número en Steam, el suyo).
const SAME_NAME: &[(Shop, &str, &str)] = &[(Shop::Gamebanana, "2124490", "22075"), (Shop::Gamebanana, "2050650", "18219")];

fn known(shop: Shop, steam: Option<&str>) -> Option<String> {
    SAME_NAME.iter().find(|k| k.0 == shop && Some(k.1) == steam).map(|k| k.2.to_string())
}

/// Con qué nombre se busca ese juego en esa página, y cuál eligió el usuario allí.
pub(crate) fn asked(shop: Shop, g: &crate::library::Chosen, called: Option<String>, site: Option<String>) -> (String, Option<String>) {
    // El usuario puede escribir cómo se llama en esa página.
    let typed = called.map(|c| words_of(&c)).filter(|c| !c.is_empty());
    let site = site.or_else(|| typed.is_none().then(|| known(shop, g.app.as_deref()))?);
    (typed.unwrap_or_else(|| g.name.clone()), site)
}

#[tauri::command]
pub async fn modsearch(shop: Shop, game: String, called: Option<String>, site: Option<String>, words: String, order: Order, page: u32, adult: bool, bundles: bool, what: Option<crate::modrinth::What>) -> Result<Page, String> {
    let find = move || {
        let g = crate::library::chosen(&game).ok_or("game_gone")?;
        let (name, site) = asked(shop, &g, called, site);
        match shop {
            Shop::Modrinth => crate::minecraft::about(&g.dir).ok_or("mc_not_mod").and_then(|c| crate::modrinth::search(&c, what.unwrap_or(crate::modrinth::What::Mod), &words, order, page)).map(|mut p| {
                remember("modrinth", &mut p.mods);
                p
            }),
            Shop::Nexus => search(&name, site, &words, order, page, adult, bundles),
            Shop::Gamebanana => crate::banana::search(&name, site, &words, order, page, adult).map(|mut p| {
                remember("gamebanana", &mut p.mods);
                p
            }),
        }
    };
    tauri::async_runtime::spawn_blocking(find).await.map_err(|_| "network")?.map_err(String::from)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Un mod encontrado.
    Mod { site: String, id: u64 },
    /// Los archivos para bajar de un mod de Nexus.
    Files { site: String, id: u64 },
    /// Un mod de GameBanana.
    Banana { id: u64 },
    /// Un mod de Modrinth.
    Modrinth { id: u64 },
    /// Páginas con paquetes para Bedrock.
    Bedrock,
    Mcpedl,
    CurseMinecraft,
    /// Cómo poner Fabric.
    Fabric,
    /// Un paquete encontrado.
    Pack { site: String, slug: String },
    /// Una página que añadió el usuario.
    Own { id: String },
    Workshop,
    Gamebanana,
    Nexus,
    Moddb,
    Curseforge,
    Thunderstore,
    Github,
}

fn encoded(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>().split_whitespace().map(|w| w.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>()).collect::<Vec<_>>().join("%20")
}

/// La pantalla manda números y nombres; la dirección se escribe aquí.
fn address(p: &Place, app: Option<&str>, name: &str) -> Option<String> {
    let query = encoded(name);
    match p {
        Place::Mod { site, id } => good_domain(site).then(|| format!("https://www.nexusmods.com/{site}/mods/{id}")),
        Place::Files { site, id } => good_domain(site).then(|| format!("https://www.nexusmods.com/{site}/mods/{id}?tab=files")),
        Place::Banana { id } => Some(format!("https://gamebanana.com/mods/{id}")),
        Place::Modrinth { id } => Some(format!("https://modrinth.com/project/{}", crate::modrinth::to_id(*id))),
        Place::Bedrock => Some("https://www.curseforge.com/minecraft-bedrock".into()),
        Place::Mcpedl => Some("https://mcpedl.com/".into()),
        Place::CurseMinecraft => Some("https://www.curseforge.com/minecraft".into()),
        Place::Fabric => Some("https://fabricmc.net/use/installer/".into()),
        Place::Workshop => app.filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit())).map(|a| format!("https://steamcommunity.com/app/{a}/workshop/")),
        Place::Gamebanana => Some(format!("https://gamebanana.com/search?_sSearchString={query}")),
        Place::Pack { site, slug } => (good_domain(site) && good_domain(slug)).then(|| format!("https://www.nexusmods.com/games/{site}/collections/{slug}")),
        Place::Own { .. } => None,
        Place::Moddb => Some(format!("https://www.moddb.com/search?q={query}")),
        Place::Curseforge => Some(format!("https://www.curseforge.com/search?search={query}")),
        Place::Thunderstore => Some("https://thunderstore.io/".into()),
        Place::Github => Some(format!("https://github.com/search?type=repositories&q={query}%20mod")),
        Place::Nexus => Some(format!("https://www.nexusmods.com/search/?gsearch={query}")),
    }
}

#[tauri::command]
pub async fn modsearch_open(game: String, place: Place, app: tauri::AppHandle) -> Result<(), String> {
    let g = crate::library::chosen(&game).ok_or("game_gone")?;
    let url = match &place {
        Place::Own { id } => own_sites(&app).into_iter().find(|u| site_id(u) == *id).map(|u| u.replace("[juego]", &encoded(&g.name)).replace("[game]", &encoded(&g.name))),
        _ => address(&place, g.app.as_deref(), &g.name),
    }
    .ok_or("not_allowed")?;
    let open = tauri::async_runtime::spawn_blocking(move || crate::commands::shell_open(&url)).await;
    if open.unwrap_or(false) { Ok(()) } else { Err("failed".into()) }
}

// ---------- Páginas del usuario ----------

const MAX_SITES: usize = 30;

#[derive(Serialize, Debug, PartialEq)]
pub struct OwnSite {
    id: String,
    name: String,
}

fn sites_file(app: &tauri::AppHandle) -> std::path::PathBuf {
    crate::mods::shelf(app).root().join("paginas.json")
}

fn own_sites(app: &tauri::AppHandle) -> Vec<String> {
    let all: Vec<String> = std::fs::read(sites_file(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all.into_iter().filter(|u| good_site(u).as_ref() == Some(u)).collect()
}

fn site_id(url: &str) -> String {
    use sha2::{Digest, Sha256};
    crate::mods::hex(&Sha256::digest(url))[..12].to_string()
}

/// Solo páginas web seguras. Sin «https://» se le pone.
fn good_site(text: &str) -> Option<String> {
    let t = text.trim();
    let t = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let rest = t.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let fine = host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    (fine && t.len() <= 300 && !rest.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'<>\\^`|".contains(c))).then_some(t)
}

fn shown(url: &str) -> OwnSite {
    let host = url.trim_start_matches("https://").split(['/', '?', '#']).next().unwrap_or_default();
    OwnSite { id: site_id(url), name: host.trim_start_matches("www.").to_string() }
}

#[tauri::command]
pub async fn modsites(app: tauri::AppHandle) -> Vec<OwnSite> {
    own_sites(&app).iter().map(|u| shown(u)).collect()
}

#[tauri::command]
pub async fn modsites_add(address: String, app: tauri::AppHandle) -> Result<(), String> {
    let url = good_site(&address).ok_or("mod_bad_site")?;
    let mut all = own_sites(&app);
    if all.len() >= MAX_SITES {
        return Err("mod_bad_site".into());
    }
    if !all.contains(&url) {
        all.push(url);
    }
    crate::store::write_json_atomic(&sites_file(&app), &all).map_err(|_| "failed".into())
}

#[tauri::command]
pub async fn modsites_remove(id: String, app: tauri::AppHandle) -> Result<(), String> {
    let all: Vec<String> = own_sites(&app).into_iter().filter(|u| site_id(u) != id).collect();
    crate::store::write_json_atomic(&sites_file(&app), &all).map_err(|_| "failed".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_right_game_or_none() {
        let s = |n: &str, mods: u64| Site { domain: format!("d{mods}"), name: n.into(), mods, number: 0 };
        let g = match_game("SILENT HILL 2", |_| Ok(vec![s("Silent Hill 2: Director's Cut", 900), s("Silent Hill 2 (2001)", 3), s("Silent Hill 2 (2024)", 371), s("Silent Hill f", 9999)])).unwrap();
        assert_eq!((g.all[0].mods, g.sure, g.all.len()), (371, true, 4));
        let mut g = match_game("Resident Evil 0", |_| Ok(vec![s("Resident Evil 4 (2023)", 9000), s("Otro", 1)])).unwrap();
        assert_eq!((g.sure, g.all.len()), (false, 1));
        g.choose(Some("d9000"));
        assert!(g.sure);
    }

    #[test]
    fn adult_and_hidden_mods_are_left_out() {
        let m = |id: u64, status: &str, adult: bool| json!({ "modId": id, "name": "x", "status": status, "adultContent": adult, "updatedAt": "2026-02-11T22:24:09Z" });
        let (total, l) = mods(&json!({ "mods": { "totalCount": 3, "nodes": [m(1, "published", false), m(2, "hidden", false), m(3, "published", true)] } }), false, 1);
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
            let p = search(n, None, "", Order::Likes, 0, false, false).unwrap();
            println!("{n}: {:?} · {} · {:?}", p.games.first(), p.total, p.mods.first().map(|m| &m.name));
            assert!(!p.mods.is_empty());
        }
        assert!(!search("Silent Hill 2", None, "optimizer", Order::Downloads, 0, false, false).unwrap().mods.is_empty());
    }

    #[test]
    fn only_safe_sites_are_kept() {
        assert_eq!(good_site(" www.ejemplo.com/mods?q=[juego] ").as_deref(), Some("https://www.ejemplo.com/mods?q=[juego]"));
        for bad in ["http://a.com", "file:///c:/x", "https://a@b.com", "localhost", "a b.com", "javascript:alert(1)", "https://a.com/\"x", ""] {
            assert_eq!(good_site(bad), None, "{bad}");
        }
        assert_eq!(shown("https://www.ejemplo.com/a").name, "ejemplo.com");
    }

    #[test]
    fn adult_bundles_need_the_box() {
        let p = |s: &str, adult: Value| json!({ "slug": s, "name": s, "collectionStatus": "listed", "latestPublishedRevision": { "modCount": 3, "totalSize": "99", "adultContent": adult } });
        let v = json!({ "collectionsV2": { "totalCount": 3, "nodes": [p("a", json!(false)), p("b", json!(true)), p("c", Value::Null)] } });
        let list = |adult| packs(&v, adult).1.into_iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!((list(false), list(true).len()), (vec!["a".to_string()], 3));
        assert_eq!((packs(&v, false).1[0].count, packs(&v, false).1[0].bytes), (3, 99));
        assert_eq!(address(&Place::Pack { site: "x".into(), slug: "ab1".into() }, None, "").as_deref(), Some("https://www.nexusmods.com/games/x/collections/ab1"));
    }

    #[test]
    #[ignore]
    fn live_bundles() {
        for adult in [false, true] {
            let p = search("Cyberpunk 2077", None, "", Order::Likes, 0, adult, true).unwrap();
            println!("{} · {:?}", p.total, p.mods.iter().take(3).map(|m| (&m.name, m.count, m.adult)).collect::<Vec<_>>());
            assert!(!p.mods.is_empty());
            let m = search("Cyberpunk 2077", None, "", Order::Downloads, 0, adult, false).unwrap();
            println!("con imagen: {} de {}, {} de {}", p.mods.iter().filter(|f| f.pic).count(), p.mods.len(), m.mods.iter().filter(|f| f.pic).count(), m.mods.len());
        }
        let urls: Vec<String> = PICTURES.lock().unwrap().values().cloned().collect();
        let hosts: std::collections::BTreeSet<&str> = urls.iter().filter_map(|u| u.split('/').nth(2)).collect();
        println!("{hosts:?} · {:?}", urls.iter().step_by(9).map(|u| crate::net::image(u).map(|b| b.len())).collect::<Vec<_>>());
        println!("por número: {:?}", picture_of("Cyberpunk 2077", 107).map(|b| b.len()));
        assert!(!search("Cyberpunk 2077", None, "graphics", Order::Updated, 0, false, true).unwrap().mods.is_empty());
    }

    /// Qué juego elige para cada uno de los instalados en este PC.
    #[test]
    #[ignore]
    fn live_matches() {
        for g in crate::library::all_names() {
            let n = |l: Result<Games, &'static str>| l.map(|l| (l.sure, l.all.iter().take(3).map(|s| s.name.clone()).collect::<Vec<_>>()));
            println!("{g} => N {:?} | G {:?}", n(find_games(&g)), n(crate::banana::find_games(&g)));
        }
    }
}

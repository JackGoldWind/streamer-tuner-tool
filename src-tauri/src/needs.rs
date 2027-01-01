//! Lo que pide cada mod según su página, y qué cambia según su autor.

use crate::modsearch::{ask, find_games, text};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const MAX_MODS: usize = 40;
const MAX_NEEDS: usize = 12;
/// Lo que se pide a Nexus de cada mod.
pub(crate) const ASKED: &str = "modRequirements{nexusRequirements(count:12){nodes{externalRequirement gameId modId modName notes url}}}";

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum From {
    Nexus,
    Gamebanana,
    /// La pone la app: `tool` dice cuál.
    Tool,
    /// Contenido del juego que se compra en su tienda.
    Store,
    /// Está en otra página: la app no puede saber si se tiene.
    Else,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Need {
    from: From,
    id: u64,
    tool: Option<&'static str>,
    name: String,
    notes: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct About {
    /// Resumen del autor, en su idioma.
    summary: String,
    needs: Vec<Need>,
}

#[derive(Serialize, Debug, Default)]
pub struct Told {
    /// Nombre del juego en la dirección de Nexus.
    site: String,
    mods: BTreeMap<String, About>,
}

fn clean(v: &Value, max: usize) -> String {
    let s = text(v).replace("&amp;", "&").replace("&#39;", "'").replace("&#039;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">");
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Programas para poner mods: aquí los pone la app.
fn is_manager(name: &str) -> bool {
    let n = name.to_lowercase();
    ["fluffy", "fluffyquack", "vortex", "nexus mod manager"].iter().any(|m| n.starts_with(m))
}

fn need(name: String, notes: String, url: &str, from: From, id: u64) -> Option<Need> {
    if name.is_empty() || is_manager(&name) {
        return None;
    }
    let tool = crate::kit::called(&name, url);
    let from = if tool.is_some() {
        From::Tool
    } else if url.starts_with("https://store.steampowered.com/") {
        From::Store
    } else {
        from
    };
    Some(Need { from, id: if matches!(from, From::Nexus | From::Gamebanana) { id } else { 0 }, tool, name, notes })
}

fn number(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

/// Los de un mod de Nexus. `game`: el número de su juego allí.
pub(crate) fn of_nexus(m: &Value, game: u64) -> Vec<Need> {
    let all = m["modRequirements"]["nexusRequirements"]["nodes"].as_array().into_iter().flatten();
    let all = all.filter_map(|r| {
        let id = number(&r["modId"]);
        // Un mod de otro juego se abriría en la página equivocada.
        let here = r["externalRequirement"] != true && id > 0 && number(&r["gameId"]) == game;
        need(clean(&r["modName"], 80), clean(&r["notes"], 160), &text(&r["url"]), if here { From::Nexus } else { From::Else }, id)
    });
    all.take(MAX_NEEDS).collect()
}

fn of_banana(v: &Value) -> Vec<Need> {
    let all = v["_aRequirements"].as_array().into_iter().flatten();
    let all = all.filter_map(|r| {
        let url = text(&r[1]);
        let id = url.strip_prefix("https://gamebanana.com/mods/").and_then(|i| i.parse().ok());
        need(clean(&r[0], 80), String::new(), &url, if id.is_some() { From::Gamebanana } else { From::Else }, id.unwrap_or(0))
    });
    all.take(MAX_NEEDS).collect()
}

/// «nexus/562» → 562.
fn ids(all: &[String], shop: &str) -> Vec<u64> {
    all.iter().filter_map(|s| s.strip_prefix(shop)?.strip_prefix('/')?.parse().ok()).take(MAX_MODS).collect()
}

fn look(name: &str, site: Option<&str>, all: &[String]) -> Result<Told, &'static str> {
    let mut out = Told::default();
    let nexus = ids(all, "nexus");
    if !nexus.is_empty() {
        let mut games = find_games(name)?;
        games.choose(site);
        if let Some(g) = games.all.first().filter(|_| games.sure) {
            out.site = g.domain.clone();
            let is = |v: String| json!([{ "value": v, "op": "EQUALS" }]);
            let each: Vec<Value> = nexus.iter().map(|i| json!({ "op": "AND", "gameId": is(g.number.to_string()), "modId": is(i.to_string()) })).collect();
            let v = ask(&format!("query($f:ModsFilter){{mods(filter:$f,count:{MAX_MODS}){{nodes{{modId summary {ASKED}}}}}}}"), json!({ "f": { "op": "OR", "filter": each } }))?;
            for m in v["mods"]["nodes"].as_array().into_iter().flatten() {
                out.mods.insert(format!("nexus/{}", number(&m["modId"])), About { summary: clean(&m["summary"], 300), needs: of_nexus(m, g.number) });
            }
        }
    }
    for i in ids(all, "gamebanana").into_iter().take(12) {
        if let Ok(v) = crate::banana::ask(&format!("Mod/{i}/ProfilePage")) {
            out.mods.insert(format!("gamebanana/{i}"), About { summary: clean(&v["_sDescription"], 300), needs: of_banana(&v) });
        }
    }
    Ok(out)
}

/// `sources`: de dónde salieron los mods, como los dice `packs_list`.
#[tauri::command]
pub async fn mod_needs(game: String, called: Option<String>, site: Option<String>, sources: Vec<String>) -> Result<Told, String> {
    let work = move || {
        let g = crate::library::chosen(&game).ok_or("game_gone")?;
        let (name, site) = crate::modsearch::asked(crate::modsearch::Shop::Nexus, &g, called, site);
        look(&name, site.as_deref(), &sources)
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "network")?.map_err(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, out: bool, url: &str) -> Value {
        json!({ "externalRequirement": out, "gameId": "5195", "modId": id, "modName": name, "notes": "Main files\n(first)", "url": url })
    }

    #[test]
    fn nexus_needs_are_sorted_out() {
        let m = json!({ "modRequirements": { "nexusRequirements": { "nodes": [
            row("562", "Ashley &amp; co", false, ""),
            row("14", "Fluffy Mod Manager", false, ""),
            row("12", "REFramework", false, ""),
            row("0", "REFramework nightly", true, "https://github.com/praydog/REFramework-nightly/releases"),
            row("83", "REFramework Direct2D", false, ""),
            row("0", "SEPARATE WAYS", true, "https://store.steampowered.com/app/2050650/"),
            row("0", "Otra cosa", true, "https://ejemplo.com"),
        ] } } });
        let l = of_nexus(&m, 5195);
        assert_eq!((l[0].from, l[0].id, l[0].name.as_str(), l[0].notes.as_str()), (From::Nexus, 562, "Ashley & co", "Main files (first)"));
        assert_eq!(l.iter().map(|n| n.from).collect::<Vec<_>>(), [From::Nexus, From::Tool, From::Tool, From::Nexus, From::Store, From::Else]);
        assert_eq!((l[1].tool, l[3].tool), (Some("reframework"), None));
        assert_eq!(of_nexus(&m, 1)[0].from, From::Else);
        assert!(of_nexus(&json!({}), 1).is_empty());
    }

    #[test]
    fn banana_needs_link_only_to_mods() {
        let l = of_banana(&json!({ "_aRequirements": [["Base", "https://gamebanana.com/mods/33843"], ["Aemulus", "https://gamebanana.com/tools/6878"], ["Malo", "https://gamebanana.com/mods/1/../2"]] }));
        assert_eq!(l.iter().map(|n| (n.from, n.id)).collect::<Vec<_>>(), [(From::Gamebanana, 33843), (From::Else, 0), (From::Else, 0)]);
    }

    #[test]
    fn only_numbers_are_asked() {
        assert_eq!(ids(&["nexus/562".into(), "nexus/1\"){x".into(), "tool/reframework".into(), "".into()], "nexus"), [562]);
    }

    #[test]
    #[ignore]
    fn live_needs() {
        let t = look("Resident Evil 4", Some("residentevil42023"), &["nexus/1425".into(), "nexus/562".into(), "nexus/42".into(), "nexus/99999999".into(), "gamebanana/438014".into()]).unwrap();
        println!("{t:#?}");
        assert_eq!(t.mods["nexus/1425"].needs[0].id, 562);
        assert_eq!(t.mods["gamebanana/438014"].needs[0].id, 33843);
        assert_eq!(t.mods.len(), 4);
    }
}

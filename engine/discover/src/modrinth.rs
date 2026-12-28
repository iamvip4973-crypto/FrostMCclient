//! Modrinth's API, version 2: <https://docs.modrinth.com/api/>. Open to other launchers without a key, 300 requests a
//! minute, if the program says its name (read 2026-12-25).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::names::{escape, is_id, is_plain};
use crate::{Details, Kind, Page, Problem, Project, Query, Release, Remote, Result, Shot, Sort, Source, Wanted, Web};

pub const API: &str = "https://api.modrinth.com/v2";
/// Icons, screenshots and files.
pub const FILES: &str = "https://cdn.modrinth.com/";
const PER_PAGE: u32 = 20;

pub struct Modrinth<'a> {
    pub web: &'a dyn Web,
    pub api: &'a str,
}

fn strange<T>() -> Result<T> {
    Err(Problem::Network("Modrinth's answer could not be understood.".to_owned()))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

/// Pictures only from where Modrinth keeps them, so that nobody else learns who looks.
fn picture(value: &Value) -> Option<String> {
    value.as_str().filter(|url| url.starts_with(FILES)).map(str::to_owned)
}

/// The words of Modrinth for loaders. A mod for Fabric also runs on Quilt.
fn loader_names(loader: &str) -> Vec<&str> {
    if loader == "quilt" { vec!["quilt", "fabric"] } else { vec![loader] }
}

fn search_address(api: &str, query: &Query) -> Result<String> {
    let refused = |text: &str| Err(Problem::Refused(text.to_owned()));
    if query.text.chars().count() > 100 {
        return refused("Use at most 100 characters.");
    }
    if query.page > 500 {
        return refused("There are no more pages.");
    }
    let mut facets = vec![vec![format!(
        "project_type:{}",
        match query.kind {
            Kind::Mod => "mod",
            Kind::Modpack => "modpack",
            Kind::Shader => "shader",
            Kind::ResourcePack => "resourcepack",
        }
    )]];
    if let Some(category) = &query.category {
        if !is_id(category) {
            return refused("Unknown category.");
        }
        facets.push(vec![format!("categories:{category}")]);
    }
    if let Some(version) = &query.minecraft_version {
        facets.push(vec![format!("versions:{version}")]);
    }
    if let Some(loader) = &query.loader {
        facets.push(loader_names(loader).iter().map(|l| format!("categories:{l}")).collect());
    }
    let sort = match query.sort {
        Sort::Relevance => "relevance",
        Sort::Downloads => "downloads",
        Sort::Updated => "updated",
        Sort::Newest => "newest",
    };
    Ok(format!(
        "{api}/search?query={}&facets={}&index={sort}&limit={PER_PAGE}&offset={}",
        escape(query.text.trim()),
        escape(&json!(facets).to_string()),
        query.page * PER_PAGE
    ))
}

fn read_release(v: &Value) -> Option<Release> {
    let files = v["files"].as_array()?;
    let file = files.iter().find(|f| f["primary"] == true).or(files.first())?;
    let mut needs = Vec::new();
    let mut refuses = Vec::new();
    for needed in v["dependencies"].as_array().into_iter().flatten() {
        let project = needed["project_id"].as_str().filter(|id| is_id(id)).map(str::to_owned);
        let release = needed["version_id"].as_str().filter(|id| is_id(id)).map(str::to_owned);
        match needed["dependency_type"].as_str() {
            // A certain release only counts if the project is not named: it is often an old one.
            Some("required") => needs.extend(project.map(Wanted::Project).or(release.map(Wanted::Release))),
            Some("incompatible") if release.is_none() => refuses.extend(project),
            _ => {}
        }
    }
    let release = Release {
        id: text(&v["id"]),
        project: text(&v["project_id"]),
        name: text(&v["name"]),
        number: text(&v["version_number"]),
        channel: text(&v["version_type"]),
        published: text(&v["date_published"]),
        minecraft_versions: texts(&v["game_versions"]),
        loaders: texts(&v["loaders"]),
        file: Remote {
            url: text(&file["url"]),
            name: text(&file["filename"]),
            sha512: text(&file["hashes"]["sha512"]).to_ascii_lowercase(),
            size: file["size"].as_u64()?,
        },
        needs,
        refuses,
    };
    let sound = is_id(&release.id)
        && is_id(&release.project)
        && is_plain(&release.file.name)
        && !release.file.name.starts_with('.')
        && release.file.sha512.len() == 128
        && release.file.sha512.bytes().all(|b| b.is_ascii_hexdigit());
    sound.then_some(release)
}

impl Modrinth<'_> {
    fn ask(&self, path: &str, body: Option<&Value>) -> Result<Value> {
        let body = body.map(Value::to_string);
        let answer = self.web.ask(&format!("{}/{path}", self.api), body.as_deref())?;
        serde_json::from_slice(&answer).or_else(|_| strange())
    }

    fn checked<'t>(&self, id: &'t str) -> Result<&'t str> {
        if is_id(id) { Ok(id) } else { Err(Problem::Refused("This project does not exist.".to_owned())) }
    }

    pub fn search(&self, query: &Query) -> Result<Page> {
        let answer = self.web.ask(&search_address(self.api, query)?, None)?;
        let answer: Value = serde_json::from_slice(&answer).or_else(|_| strange())?;
        let Some(hits) = answer["hits"].as_array() else { return strange() };
        let projects = hits.iter().filter(|hit| hit["project_id"].as_str().is_some_and(is_id)).map(|hit| Project {
            source: Source::Modrinth,
            id: text(&hit["project_id"]),
            title: text(&hit["title"]),
            author: hit["organization"].as_str().map_or_else(|| text(&hit["author"]), str::to_owned),
            summary: text(&hit["description"]),
            categories: texts(&hit["display_categories"]),
            downloads: hit["downloads"].as_u64().unwrap_or(0),
            updated: text(&hit["date_modified"]),
            icon: picture(&hit["icon_url"]),
        });
        let total = answer["total_hits"].as_u64().unwrap_or(0);
        Ok(Page { projects: projects.collect(), total, page: query.page, per_page: PER_PAGE })
    }

    pub fn details(&self, id: &str) -> Result<Details> {
        let v = self.ask(&format!("project/{}", self.checked(id)?), None)?;
        let gallery = v["gallery"].as_array().into_iter().flatten();
        let id = text(&v["id"]);
        if !is_id(&id) {
            return strange();
        }
        let shots = gallery.filter_map(|shot| Some(Shot { url: picture(&shot["url"])?, title: text(&shot["title"]) }));
        Ok(Details {
            address: format!("https://modrinth.com/project/{id}"),
            id,
            title: text(&v["title"]),
            summary: text(&v["description"]),
            body: text(&v["body"]),
            license: text(&v["license"]["id"]),
            gallery: shots.collect(),
            minecraft_versions: texts(&v["game_versions"]),
            loaders: texts(&v["loaders"]),
        })
    }

    /// The releases for a version of Minecraft and a loader, the newest first.
    pub fn releases(&self, project: &str, minecraft: Option<&str>, loader: Option<&str>) -> Result<Vec<Release>> {
        let mut path = format!("project/{}/version?include_changelog=false", self.checked(project)?);
        if let Some(minecraft) = minecraft {
            path += &format!("&game_versions={}", escape(&json!([minecraft]).to_string()));
        }
        if let Some(loader) = loader {
            path += &format!("&loaders={}", escape(&json!(loader_names(loader)).to_string()));
        }
        let answer = self.ask(&path, None)?;
        let Some(list) = answer.as_array() else { return strange() };
        Ok(list.iter().filter_map(read_release).collect())
    }

    pub fn release(&self, id: &str) -> Result<Release> {
        read_release(&self.ask(&format!("version/{}", self.checked(id)?), None)?).map_or_else(strange, Ok)
    }

    /// The names of projects by their ids.
    pub fn titles(&self, ids: &[String]) -> Result<HashMap<String, String>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let answer = self.ask(&format!("projects?ids={}", escape(&json!(ids).to_string())), None)?;
        let Some(list) = answer.as_array() else { return strange() };
        Ok(list.iter().map(|p| (text(&p["id"]), text(&p["title"]))).collect())
    }

    /// Which releases files are, by their SHA-512. Unknown ones are left out.
    pub fn known(&self, hashes: &[String]) -> Result<HashMap<String, Release>> {
        self.by_hash("version_files", hashes, json!({}))
    }

    /// The newest release for each file that is known, by the SHA-512 of the file that is there.
    pub fn newest(&self, hashes: &[String], minecraft: &str, loader: Option<&str>) -> Result<HashMap<String, Release>> {
        let mut more = json!({"game_versions": [minecraft]});
        if let Some(loader) = loader {
            more["loaders"] = json!(loader_names(loader));
        }
        self.by_hash("version_files/update", hashes, more)
    }

    fn by_hash(&self, path: &str, hashes: &[String], mut body: Value) -> Result<HashMap<String, Release>> {
        if hashes.is_empty() {
            return Ok(HashMap::new());
        }
        body["hashes"] = json!(hashes);
        body["algorithm"] = json!("sha512");
        let answer = self.ask(path, Some(&body))?;
        let Some(found) = answer.as_object() else { return strange() };
        Ok(found.iter().filter_map(|(hash, v)| Some((hash.clone(), read_release(v)?))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> Query {
        Query {
            source: Source::Modrinth,
            kind: Kind::Mod,
            text: "mini map".to_owned(),
            category: Some("utility".to_owned()),
            minecraft_version: Some("26.4.1".to_owned()),
            loader: Some("quilt".to_owned()),
            sort: Sort::Downloads,
            page: 2,
        }
    }

    #[test]
    fn a_search_becomes_an_address() {
        let address = search_address("x", &query()).unwrap();
        let facets =
            r#"[["project_type:mod"],["categories:utility"],["versions:26.4.1"],["categories:quilt","categories:fabric"]]"#;
        assert_eq!(address, format!("x/search?query=mini%20map&facets={}&index=downloads&limit=20&offset=40", escape(facets)));
        for bad in [Query { text: "x".repeat(101), ..query() }, Query { category: Some("a\"]&x=".to_owned()), ..query() }] {
            assert!(matches!(search_address("x", &bad), Err(Problem::Refused(_))));
        }
    }

    #[test]
    fn releases_with_unsafe_names_or_without_a_hash_are_left_out() {
        let release = |name: &str, hash: &str| {
            json!({"id": "a", "project_id": "b", "files": [
                {"url": "u", "filename": "sources.jar", "size": 1, "hashes": {"sha512": "0".repeat(128)}},
                {"url": "u", "filename": name, "size": 5, "primary": true, "hashes": {"sha512": hash}},
            ], "dependencies": [
                {"project_id": "need", "version_id": "old", "dependency_type": "required"},
                {"project_id": null, "version_id": "exact", "dependency_type": "required"},
                {"project_id": "bad", "version_id": null, "dependency_type": "incompatible"},
                {"project_id": "nice", "version_id": null, "dependency_type": "optional"},
            ]})
        };
        let good = read_release(&release("m.jar", &"A".repeat(128))).unwrap();
        assert_eq!((good.file.name.as_str(), good.file.size), ("m.jar", 5));
        assert_eq!(good.needs, [Wanted::Project("need".to_owned()), Wanted::Release("exact".to_owned())]);
        assert_eq!(good.refuses, ["bad"]);
        for (name, hash) in [("../m.jar", "a".repeat(128)), (".frost", "a".repeat(128)), ("m.jar", "a".repeat(40))] {
            assert_eq!(read_release(&release(name, &hash)), None, "{name}");
        }
        assert_eq!(picture(&json!("https://example.org/a.png")), None);
    }
}

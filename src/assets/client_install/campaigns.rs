// Modified for IronSandbox (2026-12-17) — GPLv3-only
use std::collections::BTreeMap;
use std::path::Path;

use super::{ClientIni, path_parts, relative_file_name, resolve_file, theme_file};

/// One non-header [Battles] row in the launcher's menu order. Each menu may
/// reuse section names from another menu; the index identifies a selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientCampaign {
    pub id: String,
    pub chapter: String,
    pub group: String,
    pub description: String,
    pub scenario: String,
    /// The scenario must come from its loose file inside the selected package.
    pub loose_scenario: bool,
    pub cd: i32,
    pub final_movie: String,
    pub enabled: bool,
    pub no_difficulty: bool,
    pub build_off_ally: bool,
}

// In addition to the per-INI limits, bound work across a selector that
// points to many catalogs (including many references to the same file).
const MAX_CATALOGS: usize = 32;
const MAX_BATTLE_ROWS: usize = 4096;

pub(super) fn read(
    root: &Path,
    definitions: &ClientIni,
    theme_dir: Option<&str>,
    allow_unauthored_loose: bool,
) -> Result<Option<Vec<ClientCampaign>>, String> {
    let mut catalog = CampaignReader {
        root,
        rows: Vec::new(),
        visited_rows: 0,
    };
    // CampaignStory.ini documents the chapter-button and group formats in
    // the selector itself. Only the active resource names a menu; adjacent
    // backups and unlisted Battle*.ini files do not add missions.
    if let Some(path) = theme_file(root, theme_dir, "CampaignStory.ini")? {
        let selector = ClientIni::read(&path)?;
        let chapters = selector.entries("ChapterButtons");
        if chapters.len() > MAX_CATALOGS {
            return Err("Too many campaign chapters in ChapterButtons".into());
        }
        let mut groups = BTreeMap::new();
        for (_, value) in selector.entries("CampaignGroups") {
            let mut fields = value.split(',').map(str::trim);
            if let (Some(key), Some(display)) = (fields.next(), fields.next())
                && !display.is_empty()
            {
                groups.insert(key.to_ascii_lowercase(), display);
            }
        }
        for (index, (_, value)) in chapters.iter().enumerate() {
            let mut fields = value.split(',').map(str::trim);
            let (Some(title), Some(name)) = (fields.next(), fields.next()) else {
                continue;
            };
            let fallback = format!("Chapter {}", index + 1);
            catalog.append(
                name,
                if title.is_empty() { &fallback } else { title },
                &groups,
            )?;
        }
        if selector.section("ChapterButtons").is_some() {
            // A package may have both a CnCNet chapter selector and Reunion's
            // per-MOD task-pack catalogs. Retain the authored client rows and
            // append any task-pack missions that are not already present.
            catalog.append_task_pack_catalogs()?;
            append_loose_custom_missions(root, &mut catalog.rows);
            return Ok(Some(catalog.rows));
        }
    }

    // Reunion-style MOD task packs register their missions separately from
    // the game's native BATTLEMD.INI. When present, use that authored roster
    // as the selector source rather than flattening every loose MAP file.
    if catalog.append_task_pack_catalogs()? {
        append_loose_custom_missions(root.as_path(), &mut catalog.rows);
        return Ok(Some(catalog.rows));
    }

    // Classic RA2/YR mods commonly keep their native campaign roster in
    // the game root's BATTLEMD.ini. Prefer it over generic CnCNet campaign
    // fallbacks so unrelated Battle*.ini files cannot be merged into it.
    // Some packages place the same catalog under INI/, so probe that location
    // only when the root-level file is absent.
    let battlemd = if resolve_file(root, "BATTLEMD.ini")?.is_some() {
        Some("BATTLEMD.ini")
    } else if resolve_file(root, "INI/BATTLEMD.ini")?.is_some() {
        Some("INI/BATTLEMD.ini")
    } else {
        None
    };
    if let Some(name) = battlemd {
        catalog.append(name, "Campaign", &BTreeMap::new())?;
        append_loose_custom_missions(root, &mut catalog.rows);
        return Ok(Some(catalog.rows));
    }

    // CampaignSelector.ReadMissionList tries INI/Battle.ini first (unless
    // IgnoreBattleIni); BattleFSFileName defaults to BattleFS.ini in INI/.
    // Numbered BattleFSFileName entries go with btnNewCampaign2, etc.
    // https://github.com/CnCNet/xna-cncnet-client/blob/6bc55d45/DXMainClient/DXGUI/Campaign/CampaignSelector.cs
    let menu =
        theme_file(root, theme_dir, "MainMenu.ini")?.and_then(|path| ClientIni::read(&path).ok());
    let label = |section: &str| {
        menu.as_ref()?
            .value(section, "Text")
            .filter(|s| !s.is_empty())
    };
    let title = label("btnNewCampaign").unwrap_or("Campaign");
    let groups = BTreeMap::new();
    let mut authored = !definitions.enabled("Settings", "IgnoreBattleIni")
        && catalog.append("INI/Battle.ini", title, &groups)?;
    let mut buttons = BTreeMap::new();
    let primary = definitions.value("Settings", "BattleFSFileName");
    if catalog.rows.is_empty() {
        let name = primary.unwrap_or("BattleFS.ini");
        if !name.is_empty() {
            authored |= primary.is_some();
            buttons.insert(1, name);
        }
    }
    for (key, name) in definitions.entries("Settings") {
        let lower = key.to_ascii_lowercase();
        if let Some(index) = lower
            .strip_prefix("battlefsfilename")
            .and_then(|s| s.parse::<u32>().ok())
            && index > 1
            && !name.is_empty()
        {
            authored = true;
            buttons.insert(index, name);
            if buttons.len() > MAX_CATALOGS {
                return Err("Too many numbered campaign buttons".into());
            }
        }
    }
    let mut primary_loaded = !catalog.rows.is_empty();
    for (index, name) in buttons {
        // A path from this setting is relative to INI/, not the game root.
        if let Err(error) = path_parts(name) {
            log::warn!("Skipping campaign button {index}: {error}");
            continue;
        }
        let fallback = format!("Campaign {index}");
        let chapter = if index == 1 {
            title
        } else {
            label(&format!("btnNewCampaign{index}")).unwrap_or(&fallback)
        };
        let before = catalog.rows.len();
        authored |= catalog.append(&format!("INI/{name}"), chapter, &groups)?;
        if index == 1 && catalog.rows.len() > before {
            primary_loaded = true;
        }
    }
    if !primary_loaded {
        // Explicit standalone fallback for client installs whose primary
        // campaign selector lives in INI/BattleClient.ini without naming it in
        // BattleFSFileName (even when numbered bonus campaign buttons exist).
        authored |= catalog.append("INI/BattleClient.ini", title, &groups)?;
    }
    if authored {
        append_loose_custom_missions(root, &mut catalog.rows);
        Ok(Some(catalog.rows))
    } else if allow_unauthored_loose {
        let mut loose = Vec::new();
        append_loose_custom_missions(root, &mut loose);
        Ok((!loose.is_empty()).then_some(loose))
    } else {
        Ok(None)
    }
}

/// Purely additive generic probe: scan likely mission-package directories
/// (`missions*`, `custom_missions*`, `maps`, `campaigns`, and single-player folders)
/// under `root` (depth <= 2, capped at 256 files, skipping symlinks) for standalone
/// single-player `.map` files not already listed by the authored campaign catalog.
fn append_loose_custom_missions(root: &Path, rows: &mut Vec<ClientCampaign>) {
    use std::collections::HashSet;

    const MAX_PROBED_FILES: usize = 256;

    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut subdirs: Vec<std::path::PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if ft.is_symlink() || !ft.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("missions")
                || name.starts_with("custom_missions")
                || matches!(
                    name.as_str(),
                    "maps" | "campaigns" | "campaign" | "singleplayer" | "single_player"
                )
            {
                Some(entry.path())
            } else {
                None
            }
        })
        .collect();
    if subdirs.is_empty() {
        return;
    }
    subdirs.sort();

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    for row in rows.iter() {
        let norm = row.scenario.replace('\\', "/").to_ascii_lowercase();
        if let Some(file_name) = norm.rsplit('/').next() {
            seen_names.insert(file_name.to_owned());
        }
        seen_paths.insert(norm);
    }

    let mut map_files: Vec<(String, std::path::PathBuf)> = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, usize, String)> = subdirs
        .into_iter()
        .map(|dir| {
            let group = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Custom".to_owned());
            (dir, 0usize, group)
        })
        .collect();

    while let Some((dir, depth, group)) = stack.pop() {
        // A directory with campaign.ini is a structured series. Its stages are
        // added by the campaign manifest reader, not as unrelated loose maps.
        if dir.join("campaign.ini").is_file() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<_> = rd.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for entry in children {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                if depth < 1 {
                    let sub_group = entry.file_name().to_string_lossy().into_owned();
                    stack.push((path, depth + 1, sub_group));
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let is_map = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("map"));
            if !is_map {
                continue;
            }
            map_files.push((group.clone(), path));
            if map_files.len() >= MAX_PROBED_FILES {
                break;
            }
        }
        if map_files.len() >= MAX_PROBED_FILES {
            break;
        }
    }

    map_files.sort_by(|a, b| a.1.cmp(&b.1));
    let mut added = 0usize;
    for (group, path) in map_files {
        let Ok(rel) = relative_file_name(root, &path) else {
            continue;
        };
        let rel_lower = rel.to_ascii_lowercase();
        let file_lower = rel_lower
            .rsplit('/')
            .next()
            .unwrap_or(rel_lower.as_str())
            .to_owned();
        // Skip maps already listed in the authored catalog (by relative path or basename) and
        // exact duplicate relative paths, while preserving distinct subfolder loose missions
        // that share a filename (e.g. `Missions/Allies/01.map` vs `Missions/Soviets/01.map`).
        if seen_paths.contains(&rel_lower) || seen_names.contains(&file_lower) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let Some(title) = parse_loose_singleplayer_map_file(file) else {
            continue;
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("CUSTOM_{}", added + 1));
        let description = if title.is_empty() { stem.clone() } else { title };
        seen_paths.insert(rel_lower);
        added += 1;
        rows.push(ClientCampaign {
            id: format!("CUSTOM_{added}"),
            chapter: "Custom Missions".to_owned(),
            group,
            description,
            scenario: rel,
            loose_scenario: true,
            cd: 0,
            final_movie: "none".to_owned(),
            enabled: true,
            no_difficulty: false,
            build_off_ally: false,
        });
    }
}

/// Stream a `.map` file (up to 16 MiB) looking for `[Basic]` and `[Map]` headers anywhere in the
/// file, skipping heavy data sections cleanly. Returns `Some(name)` only for valid single-player
/// missions (`[Basic]` + `[Map]`, non-empty `Player=`, and `MultiplayerOnly` not enabled).
fn parse_loose_singleplayer_map_file(file: std::fs::File) -> Option<String> {
    use std::io::{BufRead, BufReader, Read};
    const MAX_SCAN_BYTES: u64 = 16 * 1024 * 1024;
    let mut reader = BufReader::new(file.take(MAX_SCAN_BYTES + 1));
    let mut total_bytes: u64 = 0;
    let mut line_buf = Vec::with_capacity(256);
    let mut in_basic = false;
    let mut has_basic = false;
    let mut has_map = false;
    let mut has_player = false;
    let mut multiplayer_only = false;
    let mut name = String::new();
    loop {
        line_buf.clear();
        let n = reader.read_until(b'\n', &mut line_buf).ok()?;
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(n as u64);
        if total_bytes > MAX_SCAN_BYTES {
            // Reject truncated scans so overriding keys past the scan cap cannot be missed.
            return None;
        }
        let line_owned = String::from_utf8_lossy(&line_buf);
        let stripped = line_owned.trim_start_matches('\u{feff}').trim();
        if let Some(rest) = stripped.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                let sec = rest[..end].trim();
                in_basic = sec.eq_ignore_ascii_case("Basic");
                if in_basic {
                    has_basic = true;
                } else if sec.eq_ignore_ascii_case("Map") {
                    has_map = true;
                }
            } else {
                in_basic = false;
            }
            continue;
        }
        if !in_basic {
            continue;
        }
        let line = stripped.split(';').next().unwrap_or("").trim();
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Player") {
                has_player = !val.is_empty();
            } else if key.eq_ignore_ascii_case("MultiplayerOnly") {
                multiplayer_only = matches!(
                    val.to_ascii_lowercase().as_str(),
                    "1" | "yes" | "true" | "y" | "t"
                );
            } else if key.eq_ignore_ascii_case("Name") && !val.is_empty() {
                name = val.to_owned();
            }
        }
    }
    if has_basic && has_map && has_player && !multiplayer_only {
        Some(name)
    } else {
        None
    }
}

#[cfg(all(test, tests_assets))]
mod loose_custom_mission_tests {
    use super::*;

    #[test]
    fn discovers_reunion_task_pack_catalogs_and_groups_by_side() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_reunion_taskpacks_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cp = dir.join("Maps").join("Cp");
        std::fs::create_dir_all(&cp).unwrap();
        std::fs::write(
            dir.join("RSOV05.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("RSOV06.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            cp.join("battle123.ini"),
            r#"[MissionPack]
Kutuzov=库图佐夫行动

[Battles]
1=KUT01
2=KUT02

[KUT01]
Scenario=RSOV05.MAP
Description=西进之钥
MissionPack=Kutuzov
SideName=Soviet

[KUT02]
Scenario=RSOV06.MAP
Description=反击
MissionPack=Kutuzov
SideName=Allied
"#,
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].chapter, "库图佐夫行动");
        assert_eq!(rows[0].group, "Soviet");
        assert_eq!(rows[0].description, "西进之钥");
        assert_eq!(rows[0].scenario, "RSOV05.MAP");
        assert!(rows[0].enabled);
        assert_eq!(rows[1].group, "Allied");
    }

    #[test]
    fn task_pack_registry_filters_entries_to_the_selected_mod() {
        let base = std::env::temp_dir().join(format!(
            "vera20k_taskpack_selected_mod_{}",
            std::process::id()
        ));
        let dir = base.join("SelectedMod");
        let _ = std::fs::remove_dir_all(&base);
        let cp = dir.join("Maps").join("Cp");
        std::fs::create_dir_all(&cp).unwrap();
        std::fs::write(dir.join("mod.ini"), "[Mod]\nName=Selected Mod\n").unwrap();
        std::fs::write(
            dir.join("SELECTED.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("OTHER.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            cp.join("BattleCollection.ini"),
            r#"[MissionPack]
Selected=Selected Campaign
Other=Other Campaign

[Selected]
Mission=Mod&AI\Selected Mod
Mod=Selected Mod

[Other]
Mission=Mod&AI\Other Mod
Mod=Other Mod

[Battles]
1=SEL01
2=OTH01

[SEL01]
Scenario=SELECTED.MAP
Description=Selected Mission
MissionPack=Selected

[OTH01]
Scenario=OTHER.MAP
Description=Other Mission
MissionPack=Other
"#,
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "SEL01");
        assert_eq!(rows[0].chapter, "Selected Campaign");
    }

    #[test]
    fn task_pack_mission_directory_resolves_nested_loose_maps() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_taskpack_mission_dir_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cp = dir.join("Maps").join("Cp");
        let mission_dir = dir.join("Maps").join("PackOne");
        std::fs::create_dir_all(&cp).unwrap();
        std::fs::create_dir_all(&mission_dir).unwrap();
        std::fs::write(
            mission_dir.join("OPENING.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            cp.join("BattlePack.ini"),
            r#"[MissionPack]
Pack=Pack One

[Pack]
Mission=Maps/PackOne

[Battles]
1=PACK01

[PACK01]
Scenario=OPENING.MAP
Description=Opening
MissionPack=Pack
SideName=Allied
"#,
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].scenario, "Maps/PackOne/OPENING.MAP");
        assert!(rows[0].loose_scenario && rows[0].enabled);
    }

    #[test]
    fn task_pack_catalogs_precede_native_battlemd_and_ignore_debug_entries() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_reunion_taskpacks_priority_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cp = dir.join("Maps").join("Cp");
        std::fs::create_dir_all(&cp).unwrap();
        std::fs::write(
            dir.join("PACK.MAP"),
            "[Map]\n[Basic]\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("BATTLEMD.INI"),
            "[Battles]\n1=VANILLA\n[VANILLA]\nScenario=VANILLA.MAP\n",
        )
        .unwrap();
        std::fs::write(
            cp.join("BattlePack.ini"),
            r#"[MissionPack]
Pack=Pack

[Battles]
1=PACK1
2=DEBUG

[PACK1]
Scenario=PACK.MAP
Description=Pack Mission

[DEBUG]
Scenario=DEBUG.MAP
DebugOnly=yes
"#,
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "PACK1");
    }

    #[test]
    fn discovers_root_battlemd_and_filters_debug_only_entries() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_root_battlemd_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ALL01.MAP"), "[Basic]\nPlayer=Americans\n").unwrap();
        std::fs::write(
            dir.join("BATTLEMD.ini"),
            "[Battles]\n1=ALL1\n2=TEST\n[ALL1]\nScenario=all01.map\nDescription=Allied Mission\n[TEST]\nScenario=TEST.MAP\nDescription=Debug Placeholder\nDebugOnly=yes\n",
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "ALL1");
        assert_eq!(rows[0].description, "Allied Mission");
        assert_eq!(rows[0].scenario, "ALL01.MAP");
        assert!(rows[0].loose_scenario && rows[0].enabled);
    }

    #[test]
    fn discovers_ini_battlemd_when_root_catalog_is_absent() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_ini_battlemd_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("INI")).unwrap();
        std::fs::write(
            dir.join("INI/BATTLEMD.INI"),
            "[Battles]\n1=SOV1\n[SOV1]\nScenario=PACKED.MAP\nDescription=Soviet Mission\n",
        )
        .unwrap();

        let rows = read(&dir, &ClientIni::default(), None, true)
            .unwrap()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "SOV1");
        assert_eq!(rows[0].scenario, "PACKED.MAP");
        assert!(!rows[0].loose_scenario);
    }

    #[test]
    fn probes_singleplayer_maps_in_common_maps_directory() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_maps_folder_missions_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let maps = dir.join("Maps").join("CampaignPack");
        std::fs::create_dir_all(&maps).unwrap();
        std::fs::write(
            maps.join("branch01.map"),
            "[IsoMapPack5]\n1=AAAA\n[Map]\nSize=0,0,50,50\n[Basic]\nName=Branch One\nPlayer=Americans\n",
        )
        .unwrap();
        std::fs::write(
            maps.join("skirmish.map"),
            "[Map]\nSize=0,0,50,50\n[Basic]\nName=Skirmish\nPlayer=Americans\nMultiplayerOnly=yes\n",
        )
        .unwrap();
        let mut rows = Vec::new();
        append_loose_custom_missions(&dir, &mut rows);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].scenario, "Maps/CampaignPack/branch01.map");
        assert_eq!(rows[0].group, "CampaignPack");
        assert_eq!(rows[0].description, "Branch One");
    }

    #[test]
    fn probes_loose_singleplayer_maps_and_skips_multiplayer_and_duplicates() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_loose_missions_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let missions = dir.join("Missions").join("PackA");
        std::fs::create_dir_all(&missions).unwrap();
        std::fs::write(
            missions.join("sp01.map"),
            "[IsoMapPack5]\n1=AAAA\n[Map]\nSize=0,0,50,50\n[Basic]\nName=Custom Op 1\nPlayer=Americans\nMultiplayerOnly=0\n",
        )
        .unwrap();
        std::fs::write(
            missions.join("mp01.map"),
            "[Map]\nSize=0,0,50,50\n[Basic]\nName=Skirmish Map\nPlayer=Americans\nMultiplayerOnly=1\n",
        )
        .unwrap();
        std::fs::write(
            missions.join("dup.map"),
            "[Map]\nSize=0,0,50,50\n[Basic]\nName=Already Listed\nPlayer=Americans\n",
        )
        .unwrap();
        let mut rows = vec![ClientCampaign {
            id: "EXIST1".to_owned(),
            chapter: "Main".to_owned(),
            group: "Allies".to_owned(),
            description: "Existing".to_owned(),
            scenario: "DUP.MAP".to_owned(),
            loose_scenario: false,
            cd: 0,
            final_movie: "none".to_owned(),
            enabled: true,
            no_difficulty: false,
            build_off_ally: false,
        }];
        append_loose_custom_missions(&dir, &mut rows);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rows.len(), 2, "must append only the 1 new single-player map");
        assert_eq!(rows[1].chapter, "Custom Missions");
        assert_eq!(rows[1].group, "PackA");
        assert_eq!(rows[1].description, "Custom Op 1");
        assert!(rows[1].loose_scenario);
        assert!(rows[1].enabled);
    }
}

struct CampaignReader<'a> {
    root: &'a Path,
    rows: Vec<ClientCampaign>,
    visited_rows: usize,
}

impl CampaignReader<'_> {
    /// Read Reunion/RF-Client task-pack catalogs from Maps/Cp/Battle*.ini.
    /// Each [Battles] row becomes one selectable mission; MissionPack names
    /// become chapters and SideName is used as the faction filter label.
    fn append_task_pack_catalogs(&mut self) -> Result<bool, String> {
        const MAX_TASK_PACK_FILES: usize = 2048;
        const MAX_TASK_PACK_BYTES: u64 = 64 * 1024 * 1024;

        let directory = self.root.join("Maps").join("Cp");
        let Ok(entries) = std::fs::read_dir(&directory) else {
            return Ok(false);
        };
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() || !kind.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("battle") && name.ends_with(".ini") {
                files.push(entry.path());
                if files.len() > MAX_TASK_PACK_FILES {
                    return Err("Too many MOD task-pack catalogs under Maps/Cp".into());
                }
            }
        }
        files.sort();

        let mut total_bytes = 0u64;
        let mut found = false;
        let mut seen_scenarios = std::collections::HashSet::new();
        for row in &self.rows {
            seen_scenarios.insert(row.scenario.replace('\\', "/").to_ascii_lowercase());
        }

        let mut active_mod_names = std::collections::HashSet::new();
        if let Some(name) = self.root.file_name() {
            active_mod_names.insert(name.to_string_lossy().to_ascii_lowercase());
        }
        if let Ok(mod_ini) = ClientIni::read(&self.root.join("mod.ini"))
            && let Some(name) = mod_ini.value("Mod", "Name")
            && !name.trim().is_empty()
        {
            active_mod_names.insert(name.trim().to_ascii_lowercase());
        }
        let identity_leaf = |value: &str| {
            value
                .trim()
                .replace('\\', "/")
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        };

        for path in files {
            let size = match std::fs::metadata(&path) {
                Ok(metadata) => metadata.len(),
                Err(_) => continue,
            };
            total_bytes = total_bytes.saturating_add(size);
            if total_bytes > MAX_TASK_PACK_BYTES {
                return Err("MOD task-pack catalogs exceed the 64 MiB scan budget".into());
            }
            let ini = match ClientIni::read(&path) {
                Ok(ini) => ini,
                Err(error) => {
                    log::warn!("Skipping invalid MOD task-pack catalog {}: {error}", path.display());
                    continue;
                }
            };
            let packs = ini.entries("MissionPack");
            if packs.is_empty() {
                continue;
            }
            let battles = ini.entries("Battles");
            let has_explicit_pack_identity = packs.iter().any(|(id, _)| {
                ini.value(id, "Mod").is_some_and(|value| !value.trim().is_empty())
                    || ini.value(id, "DefaultMod").is_some_and(|value| !value.trim().is_empty())
                    || ini.value(id, "Mission").is_some_and(|value| {
                        let first = value.trim().replace('\\', "/");
                        first
                            .split('/')
                            .next()
                            .is_some_and(|part| part.eq_ignore_ascii_case("Mod&AI") || part.eq_ignore_ascii_case("Mods"))
                    })
            });
            let mut selected_pack_ids = std::collections::HashSet::new();
            let mut selected_pack_count = 0usize;
            let mut pack_titles = BTreeMap::new();
            let mut pack_mission_dirs = BTreeMap::new();
            for (id, title) in &packs {
                let title = if title.trim().is_empty() { id.as_str() } else { title.trim() };
                let mod_identity = ini
                    .value(id, "Mod")
                    .filter(|value| !value.trim().is_empty())
                    .map(identity_leaf);
                let default_mod_identity = ini
                    .value(id, "DefaultMod")
                    .filter(|value| !value.trim().is_empty())
                    .map(identity_leaf);
                let mission_identity = ini
                    .value(id, "Mission")
                    .filter(|value| {
                        let first = value.trim().replace('\\', "/");
                        first
                            .split('/')
                            .next()
                            .is_some_and(|part| part.eq_ignore_ascii_case("Mod&AI") || part.eq_ignore_ascii_case("Mods"))
                    })
                    .map(identity_leaf);
                let matches_active_mod = !has_explicit_pack_identity
                    || mod_identity
                        .iter()
                        .chain(default_mod_identity.iter())
                        .chain(mission_identity.iter())
                        .any(|identity| active_mod_names.contains(identity));
                if !matches_active_mod {
                    continue;
                }
                selected_pack_count += 1;
                selected_pack_ids.insert(id.to_ascii_lowercase());
                selected_pack_ids.insert(title.to_ascii_lowercase());
                pack_titles.insert(id.to_ascii_lowercase(), title.to_owned());
                pack_titles.insert(title.to_ascii_lowercase(), title.to_owned());
                if let Some(directory) = ini.value(id, "Mission").filter(|value| !value.trim().is_empty()) {
                    let directory = directory.trim().replace('\\', "/");
                    pack_mission_dirs.insert(id.to_ascii_lowercase(), directory.clone());
                    pack_mission_dirs.insert(title.to_ascii_lowercase(), directory);
                }
            }
            if selected_pack_count == 0 {
                continue;
            }
            let fallback_chapter = packs
                .iter()
                .find(|(id, _)| selected_pack_ids.contains(&id.to_ascii_lowercase()))
                .map(|(id, title)| if title.trim().is_empty() { id.as_str() } else { title.trim() })
                .unwrap_or("MOD Campaigns")
                .to_owned();
            let mut header = String::new();

            for (_, id) in battles {
                if ini.enabled(id, "DebugOnly") || ini.entries(id).is_empty() {
                    continue;
                }
                let description = ini.value(id, "Description").unwrap_or(id).to_owned();
                let scenario = ini.value(id, "Scenario").unwrap_or_default().trim();
                if scenario.is_empty() {
                    header = description;
                    continue;
                }

                let pack_id = ini.value(id, "MissionPack").unwrap_or("");
                if has_explicit_pack_identity
                    && !pack_id.is_empty()
                    && !selected_pack_ids.contains(&pack_id.to_ascii_lowercase())
                {
                    continue;
                }
                if has_explicit_pack_identity && pack_id.is_empty() && packs.len() != 1 {
                    continue;
                }
                let mission_dir = pack_mission_dirs
                    .get(&pack_id.to_ascii_lowercase())
                    .map(String::as_str);
                let resolved = match resolve_file(self.root, scenario) {
                    Ok(Some(path)) => Some(path),
                    Ok(None) => {
                        let candidate = mission_dir.map(|directory| {
                            format!(
                                "{}/{}",
                                directory.trim_end_matches(['/', '\\']),
                                scenario.trim_start_matches(['/', '\\'])
                            )
                        });
                        match candidate.as_deref().map(|name| resolve_file(self.root, name)) {
                            Some(Ok(Some(path))) => Some(path),
                            Some(Err(error)) => {
                                log::warn!("Ignoring invalid Mission= path for {scenario:?}: {error}");
                                None
                            }
                            _ => None,
                        }
                    }
                    Err(error) => {
                        log::warn!("Skipping invalid task-pack scenario {scenario:?}: {error}");
                        continue;
                    }
                };
                let (scenario, loose_scenario, available) = if let Some(path) = resolved {
                    (relative_file_name(self.root, &path)?, true, true)
                } else if !scenario.contains(['/', '\\']) {
                    // A bare Scenario may be stored in a MIX archive rather than
                    // as a loose file. Keep its logical name when neither the
                    // package root nor its authored Mission= directory has it.
                    (scenario.to_owned(), false, true)
                } else {
                    (scenario.replace('\\', "/"), true, false)
                };
                let normalized = scenario.replace('\\', "/").to_ascii_lowercase();
                if !seen_scenarios.insert(normalized) {
                    continue;
                }
                self.visited_rows = self.visited_rows.saturating_add(1);
                if self.visited_rows > MAX_BATTLE_ROWS {
                    return Err("Too many selectable missions across MOD task-pack catalogs".into());
                }
                let chapter = pack_titles
                    .get(&pack_id.to_ascii_lowercase())
                    .map(String::as_str)
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&fallback_chapter);
                let group = ini
                    .value(id, "SideName")
                    .filter(|value| !value.is_empty())
                    .or_else(|| ini.value(id, "Group").filter(|value| !value.is_empty()))
                    .unwrap_or(&header);
                let enabled = ini.value(id, "Enabled").is_none() || ini.enabled(id, "Enabled");
                self.rows.push(ClientCampaign {
                    id: id.clone(),
                    chapter: chapter.to_owned(),
                    group: group.to_owned(),
                    description,
                    scenario,
                    loose_scenario,
                    cd: ini.value(id, "CD").and_then(|value| value.parse().ok()).unwrap_or(0),
                    final_movie: ini.value(id, "FinalMovie").unwrap_or("none").to_owned(),
                    enabled: enabled && available,
                    no_difficulty: ini.enabled(id, "NoDifficulty"),
                    build_off_ally: ini.enabled(id, "BuildOffAlly"),
                });
                found = true;
            }
        }
        Ok(found)
    }

    fn append(
        &mut self,
        name: &str,
        chapter: &str,
        groups: &BTreeMap<String, &str>,
    ) -> Result<bool, String> {
        let source = resolve_file(self.root, name)
            .and_then(|path| path.map(|path| ClientIni::read(&path)).transpose());
        let ini = match source {
            Ok(Some(ini)) => ini,
            Ok(None) => return Ok(false),
            Err(error) => {
                log::warn!("Skipping the campaign chapter {name:?}: {error}");
                return Ok(true);
            }
        };
        let battles = ini.entries("Battles");
        self.visited_rows += battles.len();
        if self.visited_rows > MAX_BATTLE_ROWS {
            return Err("Too many [Battles] rows across the campaign menus".into());
        }
        let mut header = "";
        for (_, id) in battles {
            // DebugOnly entries are editor/test placeholders, not playable
            // campaign missions. Keep them out of the normal player selector.
            if ini.enabled(id, "DebugOnly") {
                continue;
            }
            if ini.entries(id).is_empty() {
                continue;
            }
            // CnCNet Mission.cs and CampaignSelector.LoadMissionsWithFilter:
            // an empty scenario is a group header; Enabled=no disables launch.
            let description = ini.value(id, "Description").unwrap_or(id);
            let scenario = ini.value(id, "Scenario").unwrap_or_default();
            if scenario.is_empty() {
                header = description;
                continue;
            }
            let (scenario, loose_scenario, available) = match resolve_file(self.root, scenario) {
                Ok(Some(path)) => (relative_file_name(self.root, &path)?, true, true),
                Ok(None) if !scenario.contains(['/', '\\']) => (scenario.to_owned(), false, true), // MIX
                Ok(None) => (scenario.replace('\\', "/"), true, false),
                Err(_) => continue,
            };
            let group = ini
                .value(id, "Group")
                .filter(|s| !s.is_empty())
                .unwrap_or(header);
            let enabled = ini.value(id, "Enabled").is_none() || ini.enabled(id, "Enabled");
            self.rows.push(ClientCampaign {
                id: id.clone(),
                chapter: chapter.to_owned(),
                group: groups
                    .get(&group.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(group)
                    .to_owned(),
                description: description.to_owned(),
                cd: ini
                    .value(id, "CD")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
                final_movie: ini.value(id, "FinalMovie").unwrap_or("none").to_owned(),
                enabled: enabled && available,
                no_difficulty: ini.enabled(id, "NoDifficulty"),
                build_off_ally: ini.enabled(id, "BuildOffAlly"),
                scenario,
                loose_scenario,
            });
        }
        Ok(true)
    }
}

#[cfg(all(test, tests_assets))]
mod campaign_manifest_loose_map_tests {
    use super::*;

    #[test]
    fn structured_campaign_maps_are_not_duplicated_as_loose_custom_missions() {
        let dir = std::env::temp_dir().join(format!(
            "vera20k_manifest_loose_map_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let series = dir.join("campaigns").join("StormEye");
        std::fs::create_dir_all(series.join("Maps")).unwrap();
        std::fs::write(series.join("campaign.ini"), "[Stage Opening]\nMap=Maps/opening.map\n").unwrap();
        std::fs::write(series.join("Maps/opening.map"), "[Basic]\nPlayer=Americans\n[Map]\n").unwrap();

        let mut rows = Vec::new();
        append_loose_custom_missions(&dir, &mut rows);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(rows.is_empty(), "manifest stages must be emitted only once");
    }
}

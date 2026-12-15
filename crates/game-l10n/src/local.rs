//! Read-only discovery of translation files in an installed game directory.
//!
//! Nothing is unpacked to disk and every file, archive and table is size
//! bounded. Layers stay lazy: discovery indexes the files, and only the
//! requested language's MO files are parsed when a key is actually looked up.
//! Missing or corrupt files simply produce no value so the caller can fall
//! back to the bundled dictionary.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::language::{GameClient, GameLanguage};
use crate::mo::{MoCatalog, MoMetadata};
use crate::resolve::{TextProvider, TextSourceKind};

const MAX_ANCESTOR_DEPTH: usize = 4;
const MAX_BUILD_ENTRIES: usize = 64;
const MAX_DIRECTORY_ENTRIES: usize = 512;
const MAX_MARKER_ENTRIES: usize = 5_000;
const MAX_MO_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 512;
const MAX_INSTALL_INFO_BYTES: u64 = 64 * 1024;
const MAX_MOD_ARCHIVES: usize = 256;
const MAX_MOD_MO_ENTRIES: usize = 4_096;
const MAX_MOD_SCAN_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LOCAL_LOAD_BYTES: u64 = 128 * 1024 * 1024;
const WG_GLOBAL_CODES: [&str; 9] = [
    "zh_sg", "zh", "zh_tw", "en", "ru", "de", "ja", "es", "es_mx",
];
const MK_MO_PREFIX: &str = "texts/ru/lc_messages/";
const MK_GLOBAL_NAME: &str = "global.mo";
const WOWS_MARKER: &str = "WorldOfWarships.exe";
const MK_MARKER: &str = "Korabli.exe";

#[derive(Debug, Clone)]
enum Source {
    File(PathBuf),
    Zip { archive: PathBuf, member: String },
}

#[derive(Debug)]
struct Layer {
    source: Source,
    size: u64,
    id: String,
    name: String,
    parsed: OnceLock<Option<MoCatalog>>,
}

impl Layer {
    fn new(source: Source, size: u64, descriptor: String) -> Self {
        Self {
            source,
            size,
            id: layer_id(&descriptor),
            name: display_layer_name(&descriptor),
            parsed: OnceLock::new(),
        }
    }

    fn catalog(&self, budget: &Arc<AtomicU64>) -> Option<&MoCatalog> {
        self.parsed
            .get_or_init(|| {
                if !reserve_load(budget, self.size) {
                    return None;
                }
                let loaded = match &self.source {
                    Source::File(path) => read_mo_file(path),
                    Source::Zip { archive, member } => read_mo_from_zip_member(archive, member),
                };
                if loaded.is_none() {
                    release_load(budget, self.size);
                }
                loaded
            })
            .as_ref()
    }

    fn lookup(&self, budget: &Arc<AtomicU64>, key: &str) -> Option<&str> {
        self.catalog(budget)?
            .lookup(key)
            .filter(|value| !value.trim().is_empty())
    }
}

/// Stable metadata for one discovered local MO layer.
///
/// `id` is an opaque identifier scoped to the client and locale that owns the
/// layer. It is derived from the layer's path relative to the build directory
/// (and the archive member for mod archives), so a numeric build update keeps
/// the same identity. `name` is a concise, user-visible path relative to the
/// build directory and never contains an absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalLayerInfo {
    /// Opaque stable identifier used by preference storage and IPC.
    pub id: String,
    /// Concise path relative to the build directory.
    pub name: String,
    /// Indexed size in bytes.
    pub size: u64,
}

/// Whether a value looks like a local layer identifier produced by this crate.
pub fn is_local_layer_id(value: &str) -> bool {
    value.len() == 20
        && value.starts_with("loc-")
        && value.as_bytes()[4..]
            .iter()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn stable_hash(value: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn layer_id(descriptor: &str) -> String {
    format!("loc-{:016x}", stable_hash(descriptor))
}

fn display_layer_name(descriptor: &str) -> String {
    let cleaned: String = descriptor
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    if cleaned.chars().count() <= 240 {
        return cleaned;
    }
    let truncated: String = cleaned.chars().take(200).collect();
    format!("{truncated}...{:016x}", stable_hash(descriptor))
}

fn relative_descriptor(build_dir: &Path, path: &Path) -> String {
    let relative = path
        .strip_prefix(build_dir)
        .ok()
        .and_then(|relative| relative.to_str())
        .map(str::to_owned)
        .or_else(|| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "layer".to_owned());
    relative.replace('\\', "/")
}

fn layer_for(build_dir: &Path, source: Source, size: u64) -> Layer {
    let descriptor = match &source {
        Source::File(path) => relative_descriptor(build_dir, path),
        Source::Zip { archive, member } => format!(
            "{}!{}",
            relative_descriptor(build_dir, archive),
            member.replace('\\', "/")
        ),
    };
    Layer::new(source, size, descriptor)
}

fn reserve_load(budget: &Arc<AtomicU64>, bytes: u64) -> bool {
    budget
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            let next = current.checked_add(bytes)?;
            (next <= MAX_LOCAL_LOAD_BYTES).then_some(next)
        })
        .is_ok()
}

fn release_load(budget: &Arc<AtomicU64>, bytes: u64) {
    let _ = budget.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        Some(current.saturating_sub(bytes))
    });
}

/// Text layers discovered for one installed client.
#[derive(Debug)]
pub struct LocalText {
    client: GameClient,
    build: String,
    layers: BTreeMap<GameLanguage, Vec<Layer>>,
    load_budget: Arc<AtomicU64>,
}

impl LocalText {
    /// Discovers the latest valid numeric build under a game root.
    ///
    /// The supplied path may be the game root itself or a replay folder below
    /// it; up to four parent levels are inspected. World of Warships reads
    /// `res/texts/<code>/LC_MESSAGES/global.mo`, trying `es` before `es_mx`
    /// and `zh_sg` before `zh` for Simplified Chinese. Мир кораблей always
    /// keeps `res/texts/ru/LC_MESSAGES/global.mo` as the Russian layer and
    /// detects the actual language of community MO files in mod archives and
    /// `res_mods` instead of trusting the `ru` folder name.
    ///
    /// Discovery only indexes file paths. A language is listed once its files
    /// exist, and its MO contents are parsed lazily on the first lookup.
    pub fn discover(client: GameClient, game_root: &Path) -> Option<Self> {
        let (build_number, root, build_dir) = find_build(client, game_root)?;
        let mut layers = BTreeMap::new();
        match client {
            GameClient::Wargaming => add_wows_layers(&mut layers, &build_dir),
            GameClient::Lesta => add_lesta_layers(&mut layers, &root, &build_dir, &build_number),
        }
        if layers.is_empty() {
            return None;
        }
        Some(Self {
            client,
            build: build_number,
            layers,
            load_budget: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Client these layers belong to.
    pub fn client(&self) -> GameClient {
        self.client
    }

    /// Numeric build directory that supplied the layers.
    pub fn build(&self) -> &str {
        &self.build
    }

    /// Locales that have at least one local layer.
    ///
    /// This only inspects the indexed paths and never reads any MO contents.
    pub fn languages(&self) -> Vec<GameLanguage> {
        self.layers.keys().copied().collect()
    }

    /// Number of ordered MO layers for one locale.
    pub fn layer_count(&self, language: GameLanguage) -> usize {
        self.layers.get(&language).map_or(0, Vec::len)
    }

    /// Combined indexed size of one locale's MO layers.
    ///
    /// Only file sizes recorded during discovery are added; no MO contents
    /// are read. `None` means no layer exists for the locale.
    pub fn language_bytes(&self, language: GameLanguage) -> Option<u64> {
        self.layers.get(&language).map(|layers| {
            layers
                .iter()
                .fold(0u64, |total, layer| total.saturating_add(layer.size))
        })
    }

    /// Stable metadata for every local layer of one locale, in discovery
    /// order. No MO contents are read.
    pub fn layer_infos(&self, language: GameLanguage) -> Vec<LocalLayerInfo> {
        self.layers
            .get(&language)
            .map(|layers| {
                layers
                    .iter()
                    .map(|layer| LocalLayerInfo {
                        id: layer.id.clone(),
                        name: layer.name.clone(),
                        size: layer.size,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Exact lookup in the ordered layers of one locale.
    ///
    /// Only layers that are needed to answer this lookup are parsed.
    pub fn lookup(&self, language: GameLanguage, key: &str) -> Option<&str> {
        self.layers
            .get(&language)?
            .iter()
            .find_map(|layer| layer.lookup(&self.load_budget, key))
    }

    /// Exact lookup through a caller-ordered and caller-filtered subset of the
    /// layers of one locale.
    ///
    /// Unknown identifiers are ignored. Only the listed layers are considered
    /// and only the layers needed to answer this lookup are parsed, using the
    /// same lazy byte budget as [`LocalText::lookup`].
    pub fn lookup_selected(
        &self,
        language: GameLanguage,
        key: &str,
        layer_ids: &[String],
    ) -> Option<&str> {
        let layers = self.layers.get(&language)?;
        for id in layer_ids {
            if let Some(layer) = layers.iter().find(|layer| layer.id == *id) {
                if let Some(value) = layer.lookup(&self.load_budget, key) {
                    return Some(value);
                }
            }
        }
        None
    }
}

impl TextProvider for LocalText {
    fn kind(&self) -> TextSourceKind {
        TextSourceKind::Local
    }

    fn lookup(&self, client: GameClient, language: GameLanguage, key: &str) -> Option<String> {
        if client != self.client {
            return None;
        }
        LocalText::lookup(self, language, key).map(str::to_owned)
    }
}

fn add_wows_layers(layers: &mut BTreeMap<GameLanguage, Vec<Layer>>, build_dir: &Path) {
    let texts = build_dir.join("res").join("texts");
    for language in GameLanguage::ALL {
        let mut files = Vec::new();
        for code in wg_codes(language) {
            let path = texts.join(code).join("LC_MESSAGES").join("global.mo");
            if let Some(size) = mo_file_size(&path) {
                files.push(layer_for(build_dir, Source::File(path), size));
            }
        }
        if !files.is_empty() {
            layers.insert(language, files);
        }
    }
}

fn add_lesta_layers(
    layers: &mut BTreeMap<GameLanguage, Vec<Layer>>,
    root: &Path,
    build_dir: &Path,
    build_number: &str,
) {
    let builtin = build_dir
        .join("res")
        .join("texts")
        .join("ru")
        .join("LC_MESSAGES")
        .join("global.mo");
    if let Some(size) = mo_file_size(&builtin) {
        layers.entry(GameLanguage::Ru).or_default().push(layer_for(
            build_dir,
            Source::File(builtin),
            size,
        ));
    }
    let hint = installation_language(root, build_number);
    // The standard bin64/paths.xml order is lk_mods, res_mods, mods, then the
    // built-in res tree. Only the global.mo files establish a community
    // language; supplemental MO files join a language that has a global.
    let mut scan = ModScan::new();
    scan_archives(&build_dir.join("lk_mods"), &mut scan);
    scan_res_mods(
        &build_dir
            .join("res_mods")
            .join("texts")
            .join("ru")
            .join("LC_MESSAGES"),
        &mut scan,
    );
    scan_archives(&build_dir.join("mods"), &mut scan);

    let groups = scan.groups;
    let mut global_languages: Vec<GameLanguage> = Vec::new();
    let mut group_language: Vec<Option<GameLanguage>> = vec![None; groups.len()];
    for (index, group) in groups.iter().enumerate() {
        for entry in &group.globals {
            if let Some(language) = detect_language(&entry.metadata, hint) {
                if !global_languages.contains(&language) {
                    global_languages.push(language);
                }
                if group_language[index].is_none() {
                    group_language[index] = Some(language);
                }
            }
        }
    }
    for (index, group) in groups.iter().enumerate() {
        for entry in &group.globals {
            let Some(language) = detect_language(&entry.metadata, hint) else {
                continue;
            };
            if language == GameLanguage::Ru {
                continue;
            }
            layers
                .entry(language)
                .or_default()
                .push(entry.layer(build_dir));
        }
        for entry in &group.supplementals {
            let language = detect_language(&entry.metadata, None).or(group_language[index]);
            let Some(language) = language else {
                continue;
            };
            if language == GameLanguage::Ru || !global_languages.contains(&language) {
                continue;
            }
            layers
                .entry(language)
                .or_default()
                .push(entry.layer(build_dir));
        }
    }
}

#[derive(Debug)]
struct ScannedMo {
    source: Source,
    size: u64,
    metadata: MoMetadata,
}

impl ScannedMo {
    fn layer(&self, build_dir: &Path) -> Layer {
        layer_for(build_dir, self.source.clone(), self.size)
    }
}

#[derive(Debug, Default)]
struct SourceGroup {
    globals: Vec<ScannedMo>,
    supplementals: Vec<ScannedMo>,
}

#[derive(Debug)]
struct ModScan {
    groups: Vec<SourceGroup>,
    archives: usize,
    mo_entries: usize,
    remaining: u64,
    exhausted: bool,
}

impl ModScan {
    fn new() -> Self {
        Self {
            groups: Vec::new(),
            archives: 0,
            mo_entries: 0,
            remaining: MAX_MOD_SCAN_BYTES,
            exhausted: false,
        }
    }

    fn reserve(&mut self, bytes: u64) -> bool {
        if self.exhausted || self.mo_entries >= MAX_MOD_MO_ENTRIES {
            self.exhausted = true;
            return false;
        }
        let Some(next) = self.remaining.checked_sub(bytes) else {
            self.exhausted = true;
            return false;
        };
        self.remaining = next;
        true
    }

    fn release(&mut self, bytes: u64) {
        self.remaining = self.remaining.saturating_add(bytes).min(MAX_MOD_SCAN_BYTES);
    }
}

fn add_scanned(
    scan: &mut ModScan,
    group: &mut SourceGroup,
    source: Source,
    size: u64,
    bytes: &[u8],
) {
    let metadata = match MoCatalog::read_metadata(bytes) {
        Ok(metadata) => metadata,
        Err(_) => {
            scan.release(size);
            return;
        }
    };
    scan.mo_entries += 1;
    let entry = ScannedMo {
        source,
        size,
        metadata,
    };
    if is_global_mo_name(&entry.source) {
        group.globals.push(entry);
    } else {
        group.supplementals.push(entry);
    }
}

fn scan_archives(directory: &Path, scan: &mut ModScan) {
    for archive_path in sorted_mkmods(directory) {
        if scan.exhausted || scan.archives >= MAX_MOD_ARCHIVES {
            break;
        }
        scan.archives += 1;
        let Some(group) = scan_mkmod(&archive_path, scan) else {
            continue;
        };
        if !group.globals.is_empty() || !group.supplementals.is_empty() {
            scan.groups.push(group);
        }
    }
}

fn scan_mkmod(path: &Path, scan: &mut ModScan) -> Option<SourceGroup> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ARCHIVE_BYTES {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return None;
    }
    let mut names = Vec::new();
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let raw_name = entry.name().to_owned();
        if !is_locale_mo(&raw_name) || entry.size() > MAX_MO_FILE_BYTES {
            continue;
        }
        names.push((raw_name, entry.size()));
    }
    let mut group = SourceGroup::default();
    for (name, size) in names {
        if !scan.reserve(size) {
            break;
        }
        let Ok(member) = archive.by_name(&name) else {
            scan.release(size);
            continue;
        };
        let mut bytes = Vec::with_capacity(size as usize);
        if member
            .take(MAX_MO_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 != size
            || bytes.len() as u64 > MAX_MO_FILE_BYTES
        {
            scan.release(size);
            continue;
        }
        let source = Source::Zip {
            archive: path.to_path_buf(),
            member: name,
        };
        add_scanned(scan, &mut group, source, size, &bytes);
    }
    Some(group)
}

fn scan_res_mods(directory: &Path, scan: &mut ModScan) {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
        if scan.exhausted || files.len() >= MAX_MOD_MO_ENTRIES {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_mo = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mo"));
        if is_mo {
            files.push(path);
        }
    }
    files.sort_by(|left, right| left.file_name().cmp(&right.file_name()));
    let mut group = SourceGroup::default();
    for path in files {
        let Some(size) = mo_file_size(&path) else {
            continue;
        };
        if !scan.reserve(size) {
            break;
        }
        let Some(bytes) = read_limited(&path, MAX_MO_FILE_BYTES) else {
            scan.release(size);
            continue;
        };
        add_scanned(
            scan,
            &mut group,
            Source::File(path.to_path_buf()),
            size,
            &bytes,
        );
    }
    if !group.globals.is_empty() || !group.supplementals.is_empty() {
        scan.groups.push(group);
    }
}

fn is_global_mo_name(source: &Source) -> bool {
    let name = match source {
        Source::File(path) => path.file_name().and_then(|name| name.to_str()),
        Source::Zip { member, .. } => member.rsplit(['/', '\\']).next(),
    };
    name.is_some_and(|name| name.eq_ignore_ascii_case(MK_GLOBAL_NAME))
}

fn is_locale_mo(name: &str) -> bool {
    let normalized = name.replace('\\', "/");
    let normalized = normalized.to_ascii_lowercase();
    let Some(leaf) = normalized.strip_prefix(MK_MO_PREFIX) else {
        return false;
    };
    !leaf.is_empty() && !leaf.contains('/') && leaf.ends_with(".mo")
}

fn wg_codes(language: GameLanguage) -> &'static [&'static str] {
    match language {
        GameLanguage::ZhCn => &["zh_sg", "zh"],
        GameLanguage::ZhTw => &["zh_tw"],
        GameLanguage::En => &["en"],
        GameLanguage::Ru => &["ru"],
        GameLanguage::De => &["de"],
        GameLanguage::Ja => &["ja"],
        GameLanguage::Es => &["es", "es_mx"],
    }
}

fn find_build(client: GameClient, game_root: &Path) -> Option<(String, PathBuf, PathBuf)> {
    for directory in candidate_roots(game_root) {
        if !marker_allows(client, &directory) {
            continue;
        }
        let bin = directory.join("bin");
        let mut builds = Vec::new();
        if let Ok(entries) = fs::read_dir(&bin) {
            for entry in entries.flatten().take(MAX_BUILD_ENTRIES) {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
                    continue;
                }
                let Ok(number) = name.parse::<u64>() else {
                    continue;
                };
                let path = entry.path();
                if path.is_dir() {
                    builds.push((number, name.to_owned(), path));
                }
            }
        }
        builds.sort_by_key(|build| std::cmp::Reverse(build.0));
        for (_, name, path) in builds {
            if valid_build(client, &path) {
                return Some((name, directory, path));
            }
        }
        // A user may select ...\bin\<build> directly.
        if let Some(name) = directory.file_name().and_then(|name| name.to_str()) {
            if !name.is_empty()
                && name.bytes().all(|byte| byte.is_ascii_digit())
                && valid_build(client, &directory)
            {
                let root = directory
                    .parent()
                    .and_then(Path::parent)
                    .unwrap_or(&directory)
                    .to_path_buf();
                if marker_allows(client, &root) {
                    return Some((name.to_owned(), root, directory));
                }
            }
        }
    }
    None
}

fn marker_allows(client: GameClient, root: &Path) -> bool {
    let (mut wows, mut lesta) = (false, false);
    let Ok(entries) = fs::read_dir(root) else {
        return true;
    };
    for entry in entries.flatten().take(MAX_MARKER_ENTRIES) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.eq_ignore_ascii_case(WOWS_MARKER) {
            wows = true;
        } else if name.eq_ignore_ascii_case(MK_MARKER) {
            lesta = true;
        }
    }
    match client {
        GameClient::Wargaming => !lesta,
        GameClient::Lesta => !wows,
    }
}

fn candidate_roots(root: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let mut current = Some(root);
    while let Some(directory) = current {
        if directories.len() > MAX_ANCESTOR_DEPTH {
            break;
        }
        directories.push(directory.to_path_buf());
        current = directory.parent();
    }
    directories
}

fn valid_build(client: GameClient, build_dir: &Path) -> bool {
    match client {
        GameClient::Wargaming => {
            let texts = build_dir.join("res").join("texts");
            WG_GLOBAL_CODES.iter().any(|code| {
                texts
                    .join(code)
                    .join("LC_MESSAGES")
                    .join("global.mo")
                    .is_file()
            })
        }
        GameClient::Lesta => build_dir
            .join("res")
            .join("texts")
            .join("ru")
            .join("LC_MESSAGES")
            .join("global.mo")
            .is_file(),
    }
}

fn sorted_mkmods(directory: &Path) -> Vec<PathBuf> {
    let mut archives = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return archives;
    };
    for entry in entries.flatten().take(MAX_DIRECTORY_ENTRIES) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_mkmod = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mkmod"));
        if is_mkmod {
            archives.push(path);
        }
    }
    archives.sort_by(|left, right| left.file_name().cmp(&right.file_name()));
    archives
}

fn mo_file_size(path: &Path) -> Option<u64> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_MO_FILE_BYTES {
        return None;
    }
    Some(metadata.len())
}

fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    Some(bytes)
}

fn read_mo_file(path: &Path) -> Option<MoCatalog> {
    let bytes = read_limited(path, MAX_MO_FILE_BYTES)?;
    MoCatalog::parse(&bytes).ok()
}

fn read_mo_from_zip_member(archive_path: &Path, member: &str) -> Option<MoCatalog> {
    let metadata = fs::metadata(archive_path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ARCHIVE_BYTES {
        return None;
    }
    let file = fs::File::open(archive_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return None;
    }
    let member = archive.by_name(member).ok()?;
    if member.size() > MAX_MO_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(member.size() as usize);
    member
        .take(MAX_MO_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_MO_FILE_BYTES {
        return None;
    }
    MoCatalog::parse(&bytes).ok()
}

fn installation_language(root: &Path, build: &str) -> Option<GameLanguage> {
    let path = root
        .join("lki")
        .join("info")
        .join(build)
        .join("installation_info.json");
    let bytes = read_limited(&path, MAX_INSTALL_INFO_BYTES)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let code = value.get("lang_code")?.as_str()?;
    GameLanguage::from_tag(code)
}

/// Detects the actual language of a community MO file.
///
/// The `Language` field wins when it names a concrete locale. A bare `zh`
/// (used by the Traditional Chinese community pack) is resolved from the
/// `Project-Id-Version` text, and the installation's `lang_code` is the last
/// resort. The `ru` folder name is never used as evidence.
pub fn detect_language(
    metadata: &MoMetadata,
    installation_hint: Option<GameLanguage>,
) -> Option<GameLanguage> {
    let project = metadata.project_id_version.as_deref().unwrap_or("").trim();
    let from_project = project_language(project);
    if let Some(raw) = metadata.language.as_deref() {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if let Some(language) = GameLanguage::from_tag(&normalized) {
            return Some(language);
        }
        if normalized == "zh" {
            if let Some(language) = from_project {
                return Some(language);
            }
            if let Some(language) = installation_hint {
                if matches!(language, GameLanguage::ZhCn | GameLanguage::ZhTw) {
                    return Some(language);
                }
            }
            return None;
        }
    }
    from_project.or(installation_hint)
}

fn project_language(project: &str) -> Option<GameLanguage> {
    let upper = project.to_ascii_uppercase();
    let tokens: Vec<&str> = upper
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.contains(&"CHT")
        || tokens.contains(&"TRADITIONAL")
        || project.contains("繁體")
        || project.contains("繁体")
    {
        return Some(GameLanguage::ZhTw);
    }
    if tokens.contains(&"CHS")
        || tokens.contains(&"SIMPLIFIED")
        || project.contains("简体")
        || project.contains("簡體")
    {
        return Some(GameLanguage::ZhCn);
    }
    if tokens.contains(&"LOCALIZATION") {
        for token in &tokens {
            let language = match *token {
                "EN" | "ENG" | "ENGLISH" => GameLanguage::En,
                "RU" | "RUS" | "RUSSIAN" => GameLanguage::Ru,
                "DE" | "DEU" | "GERMAN" => GameLanguage::De,
                "JA" | "JPN" | "JAPANESE" => GameLanguage::Ja,
                "ES" | "ESP" | "SPANISH" => GameLanguage::Es,
                _ => continue,
            };
            return Some(language);
        }
        return None;
    }
    if tokens.contains(&"KORABLEY") {
        return Some(GameLanguage::Ru);
    }
    if tokens.contains(&"WARSHIPS") {
        return Some(GameLanguage::En);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    const MK_GLOBAL_MEMBER: &str = "texts/ru/LC_MESSAGES/global.mo";

    fn temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tomato-game-l10n-{label}-{}-{}-{stamp}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temp directory");
        path
    }

    fn mo_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value) in entries {
            keys.extend_from_slice(key.as_bytes());
            keys.push(0);
            values.extend_from_slice(value.as_bytes());
            values.push(0);
        }
        let mut key_offsets = Vec::new();
        let mut value_offsets = Vec::new();
        let mut cursor = 28 + entries.len() * 16;
        for (key, _) in entries {
            key_offsets.push((cursor, key.len()));
            cursor += key.len() + 1;
        }
        for (_, value) in entries {
            value_offsets.push((cursor, value.len()));
            cursor += value.len() + 1;
        }
        let mut out = Vec::with_capacity(cursor);
        let mut push = |value: u32| out.extend_from_slice(&value.to_le_bytes());
        push(0x9504_12de);
        push(0);
        push(entries.len() as u32);
        push(28);
        push((28 + entries.len() * 8) as u32);
        push(0);
        push(0);
        for (offset, length) in &key_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        for (offset, length) in &value_offsets {
            push(*length as u32);
            push(*offset as u32);
        }
        out.extend_from_slice(&keys);
        out.extend_from_slice(&values);
        out
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, bytes).expect("write fixture");
    }

    fn write_mkmod_entries(path: &Path, entries: &[(&str, &[u8])]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (member, bytes) in entries {
            writer
                .start_file(*member, zip::write::SimpleFileOptions::default())
                .expect("start member");
            writer.write_all(bytes).expect("write member");
        }
        let archive = writer.finish().expect("finish archive");
        fs::write(path, archive.into_inner()).expect("write archive");
    }

    fn write_mkmod(path: &Path, member: &str, bytes: &[u8]) {
        write_mkmod_entries(path, &[(member, bytes)]);
    }

    fn wg_install(root: &Path, build: &str, code: &str, entries: &[(&str, &str)]) {
        let path = root
            .join("bin")
            .join(build)
            .join("res")
            .join("texts")
            .join(code)
            .join("LC_MESSAGES")
            .join("global.mo");
        write(&path, &mo_bytes(entries));
    }

    fn mk_install(root: &Path, build: &str) -> PathBuf {
        let build_dir = root.join("bin").join(build);
        let builtin = build_dir
            .join("res")
            .join("texts")
            .join("ru")
            .join("LC_MESSAGES")
            .join("global.mo");
        write(
            &builtin,
            &mo_bytes(&[
                ("", "Project-Id-Version: Mir Korabley\n"),
                ("IDS_SPACES/40_OKINAWA", "Окинава"),
            ]),
        );
        build_dir
    }

    #[test]
    fn wows_uses_latest_numeric_build_and_locale_code_order() {
        let root = temp_dir("wg");
        wg_install(
            &root,
            "100",
            "en",
            &[("IDS_SPACES/28_NAVAL_MISSION", "old")],
        );
        wg_install(
            &root,
            "200",
            "en",
            &[("IDS_SPACES/28_NAVAL_MISSION", "new")],
        );
        wg_install(
            &root,
            "200",
            "zh_sg",
            &[("IDS_SPACES/28_NAVAL_MISSION", "zh-sg")],
        );
        wg_install(
            &root,
            "200",
            "zh",
            &[
                ("IDS_SPACES/28_NAVAL_MISSION", "zh"),
                ("IDS_SPACES/40_OKINAWA", "zh-only"),
            ],
        );
        wg_install(
            &root,
            "200",
            "es_mx",
            &[("IDS_SPACES/28_NAVAL_MISSION", "es-mx")],
        );
        wg_install(&root, "200", "es", &[("IDS_SPACES/40_OKINAWA", "es")]);
        let local = LocalText::discover(GameClient::Wargaming, &root).expect("local wg");
        assert_eq!(local.build(), "200");
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("new")
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("zh-sg")
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
            Some("zh-only")
        );
        assert_eq!(
            local.lookup(GameLanguage::Es, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("es-mx"),
            "es is tried first, es_mx fills missing keys"
        );
        assert_eq!(
            local.lookup(GameLanguage::Es, "IDS_SPACES/40_OKINAWA"),
            Some("es")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn wows_discovers_all_locales_without_parsing_their_mos() {
        let root = temp_dir("wg-lazy");
        for code in WG_GLOBAL_CODES {
            let path = root
                .join("bin")
                .join("77")
                .join("res")
                .join("texts")
                .join(code)
                .join("LC_MESSAGES")
                .join("global.mo");
            write(&path, b"not an mo file");
        }
        let local = LocalText::discover(GameClient::Wargaming, &root)
            .expect("discovery lists files without parsing them");
        assert_eq!(local.languages(), GameLanguage::ALL.to_vec());
        assert_eq!(local.layer_count(GameLanguage::ZhCn), 2);
        assert_eq!(local.layer_count(GameLanguage::Es), 2);
        assert_eq!(local.layer_count(GameLanguage::En), 1);
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
            None,
            "a corrupt MO is only rejected when that locale is requested"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replay_folder_resolves_the_game_root() {
        let root = temp_dir("nested");
        wg_install(&root, "77", "en", &[("IDS_SPACES/28_NAVAL_MISSION", "map")]);
        let replay = root.join("replays").join("versions").join("15.4");
        fs::create_dir_all(&replay).expect("replay folder");
        let local = LocalText::discover(GameClient::Wargaming, &replay).expect("nested local");
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("map")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_files_do_not_break_discovery() {
        let root = temp_dir("corrupt");
        let path = root
            .join("bin")
            .join("5")
            .join("res")
            .join("texts")
            .join("en")
            .join("LC_MESSAGES")
            .join("global.mo");
        write(&path, b"not an mo file");
        wg_install(&root, "5", "de", &[("IDS_SPACES/28_NAVAL_MISSION", "de")]);
        let local = LocalText::discover(GameClient::Wargaming, &root).expect("local");
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
            None
        );
        assert_eq!(
            local.lookup(GameLanguage::De, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("de")
        );
        let empty = temp_dir("empty");
        assert!(LocalText::discover(GameClient::Wargaming, &empty).is_none());
        let _ = fs::remove_dir_all(&empty);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_markers_block_the_wrong_client_even_from_replays_and_builds() {
        let root = temp_dir("marker-mk");
        write(&root.join("Korabli.exe"), b"marker");
        let build_dir = mk_install(&root, "8873943");
        wg_install(
            &root,
            "8873943",
            "en",
            &[("IDS_SPACES/28_NAVAL_MISSION", "wg")],
        );
        let replay = root.join("replays").join("versions").join("15.4");
        fs::create_dir_all(&replay).expect("replay folder");

        assert!(
            LocalText::discover(GameClient::Wargaming, &root).is_none(),
            "a Korabli install is never treated as World of Warships"
        );
        assert!(LocalText::discover(GameClient::Wargaming, &replay).is_none());
        assert!(LocalText::discover(GameClient::Wargaming, &build_dir).is_none());
        let lesta = LocalText::discover(GameClient::Lesta, &root).expect("MK local");
        assert_eq!(
            lesta.lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        assert_eq!(
            LocalText::discover(GameClient::Lesta, &replay)
                .expect("MK replay folder")
                .lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        assert_eq!(
            LocalText::discover(GameClient::Lesta, &build_dir)
                .expect("MK build folder")
                .lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        let _ = fs::remove_dir_all(&root);

        let root = temp_dir("marker-wg");
        write(&root.join("WorldOfWarships.exe"), b"marker");
        wg_install(&root, "77", "en", &[("IDS_SPACES/28_NAVAL_MISSION", "wg")]);
        let build_dir = root.join("bin").join("77");
        let replay = root.join("replays").join("versions").join("15.4");
        fs::create_dir_all(&replay).expect("replay folder");
        assert!(LocalText::discover(GameClient::Lesta, &root).is_none());
        assert!(LocalText::discover(GameClient::Lesta, &replay).is_none());
        assert!(LocalText::discover(GameClient::Lesta, &build_dir).is_none());
        assert_eq!(
            LocalText::discover(GameClient::Wargaming, &root)
                .expect("WoWs local")
                .lookup(GameLanguage::En, "IDS_SPACES/28_NAVAL_MISSION"),
            Some("wg")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn lesta_reads_community_packs_with_detected_language_not_folder() {
        let root = temp_dir("mk");
        let build_dir = mk_install(&root, "8873943");
        write_mkmod(
            &build_dir.join("lk_mods").join("aa_pack.mkmod"),
            MK_GLOBAL_MEMBER,
            &mo_bytes(&[
                (
                    "",
                    "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n",
                ),
                ("IDS_SPACES/40_OKINAWA", "冲绳岛"),
                ("IDS_OP_01_04_ATAKER_C1", "Dami"),
            ]),
        );
        write_mkmod(
            &build_dir.join("lk_mods").join("bb_pack.mkmod"),
            MK_GLOBAL_MEMBER,
            &mo_bytes(&[
                (
                    "",
                    "Project-Id-Version: Mir Korabley Localization CHT by test\nLanguage: zh\n",
                ),
                ("IDS_SPACES/40_OKINAWA", "沖繩島"),
            ]),
        );
        write_mkmod(
            &build_dir.join("lk_mods").join("cc_other.mkmod"),
            "texts/ru/LC_MESSAGES/other.mo",
            b"ignored",
        );
        let local = LocalText::discover(GameClient::Lesta, &root).expect("local mk");
        assert_eq!(
            local.lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава"),
            "Russian always comes from the built-in file"
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
            Some("冲绳岛")
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_OP_01_04_ATAKER_C1"),
            Some("Dami")
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhTw, "IDS_SPACES/40_OKINAWA"),
            Some("沖繩島")
        );
        assert_eq!(
            local.lookup(GameLanguage::Ru, "IDS_OP_01_04_ATAKER_C1"),
            None,
            "a Chinese community pack must not leak into Russian"
        );
        assert_eq!(local.layer_count(GameLanguage::Ru), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mkmods_match_paths_case_insensitively_and_merge_supplemental_mos() {
        let root = temp_dir("mk-supplemental");
        let build_dir = mk_install(&root, "8873943");
        let zh_global = mo_bytes(&[
            (
                "",
                "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n",
            ),
            ("IDS_SPACES/40_OKINAWA", "冲绳岛"),
        ]);
        let zh_extra = mo_bytes(&[
            (
                "",
                "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n",
            ),
            ("IDS_SUPPLEMENT", "补充"),
        ]);
        write_mkmod_entries(
            &build_dir.join("lk_mods").join("aa_pack.mkmod"),
            &[
                ("TEXTS/RU/lc_messages/GLOBAL.MO", &zh_global),
                ("texts/ru/LC_MESSAGES/extra.MO", &zh_extra),
            ],
        );
        // This unrelated mod has no global.mo for English, so English must not
        // appear as an installed language even though it carries extra.mo.
        write_mkmod_entries(
            &build_dir.join("mods").join("unrelated.mkmod"),
            &[(
                "texts/ru/LC_MESSAGES/research_tree.mo",
                &mo_bytes(&[
                    ("", "Project-Id-Version: Some Mod\nLanguage: en\n"),
                    ("IDS_UNRELATED", "mod text"),
                ]),
            )],
        );
        let local = LocalText::discover(GameClient::Lesta, &root).expect("local mk");
        assert!(local.languages().contains(&GameLanguage::ZhCn));
        assert!(
            !local.languages().contains(&GameLanguage::En),
            "supplemental MOs without a global do not make a language available"
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
            Some("冲绳岛")
        );
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SUPPLEMENT"),
            Some("补充")
        );
        assert_eq!(local.layer_count(GameLanguage::ZhCn), 2);
        assert_eq!(local.lookup(GameLanguage::En, "IDS_UNRELATED"), None);
        assert_eq!(local.layer_count(GameLanguage::En), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn res_mods_globals_and_supplementals_are_detected_case_insensitively() {
        let root = temp_dir("mk-res-mods");
        let build_dir = mk_install(&root, "900");
        let dir = build_dir
            .join("res_mods")
            .join("texts")
            .join("ru")
            .join("LC_MESSAGES");
        write(
            &dir.join("GLOBAL.MO"),
            &mo_bytes(&[
                (
                    "",
                    "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
                ),
                ("IDS_SPACES/40_OKINAWA", "Okinawa"),
            ]),
        );
        write(
            &dir.join("extra.MO"),
            &mo_bytes(&[
                (
                    "",
                    "Project-Id-Version: Mir Korabley Localization EN by test\nLanguage: en\n",
                ),
                ("IDS_SUPPLEMENT", "supplement"),
            ]),
        );
        let local = LocalText::discover(GameClient::Lesta, &root).expect("local mk");
        assert!(local.languages().contains(&GameLanguage::En));
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SPACES/40_OKINAWA"),
            Some("Okinawa")
        );
        assert_eq!(
            local.lookup(GameLanguage::En, "IDS_SUPPLEMENT"),
            Some("supplement")
        );
        assert_eq!(local.layer_count(GameLanguage::En), 2);
        assert_eq!(
            local.lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn installation_lang_code_resolves_metadata_without_a_language_line() {
        let root = temp_dir("mk-hint");
        let build_dir = mk_install(&root, "900");
        write(
            &root
                .join("lki")
                .join("info")
                .join("900")
                .join("installation_info.json"),
            br#"{"lang_code":"zh_CN"}"#,
        );
        write_mkmod(
            &build_dir.join("mods").join("pack.mkmod"),
            MK_GLOBAL_MEMBER,
            &mo_bytes(&[("IDS_SPACES/40_OKINAWA", "冲绳岛")]),
        );
        let local = LocalText::discover(GameClient::Lesta, &root).expect("local mk");
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
            Some("冲绳岛")
        );
        assert_eq!(
            local.lookup(GameLanguage::Ru, "IDS_SPACES/40_OKINAWA"),
            Some("Окинава")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn language_detection_uses_language_project_and_hint() {
        let cht = MoMetadata {
            language: Some("zh".to_owned()),
            project_id_version: Some("Mir Korabley Localization CHT by 澪刻".to_owned()),
            content_type: None,
        };
        assert_eq!(detect_language(&cht, None), Some(GameLanguage::ZhTw));
        let chs = MoMetadata {
            language: Some("zh_CN".to_owned()),
            project_id_version: Some("Mir Korabley Localization CHS by 澪刻".to_owned()),
            content_type: None,
        };
        assert_eq!(detect_language(&chs, None), Some(GameLanguage::ZhCn));
        let bare = MoMetadata {
            language: None,
            project_id_version: Some("Mir Korabley".to_owned()),
            content_type: None,
        };
        assert_eq!(detect_language(&bare, None), Some(GameLanguage::Ru));
        assert_eq!(
            detect_language(&MoMetadata::default(), Some(GameLanguage::ZhCn)),
            Some(GameLanguage::ZhCn)
        );
        assert_eq!(detect_language(&MoMetadata::default(), None), None);
    }

    #[test]
    fn indexed_language_bytes_do_not_parse_mo_contents() {
        let root = temp_dir("bytes");
        let path = root
            .join("bin")
            .join("7")
            .join("res")
            .join("texts")
            .join("en")
            .join("LC_MESSAGES")
            .join("global.mo");
        write(&path, b"bogus");
        let local = LocalText::discover(GameClient::Wargaming, &root).expect("local");
        assert_eq!(local.language_bytes(GameLanguage::En), Some(5));
        assert_eq!(local.language_bytes(GameLanguage::De), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn local_layers_expose_relative_stable_ids_and_ordered_lazy_lookup() {
        let root = temp_dir("layer-meta");
        let build_dir = mk_install(&root, "8873943");
        let metadata =
            "Project-Id-Version: Mir Korabley Localization CHS by test\nLanguage: zh_CN\n";
        write_mkmod(
            &build_dir.join("lk_mods").join("aa_pack.mkmod"),
            MK_GLOBAL_MEMBER,
            &mo_bytes(&[("", metadata), ("IDS_SPACES/40_OKINAWA", "Alpha")]),
        );
        write_mkmod(
            &build_dir.join("lk_mods").join("bb_pack.mkmod"),
            MK_GLOBAL_MEMBER,
            &mo_bytes(&[("", metadata), ("IDS_SPACES/40_OKINAWA", "Beta")]),
        );
        let local = LocalText::discover(GameClient::Lesta, &root).expect("local mk");
        let infos = local.layer_infos(GameLanguage::ZhCn);
        assert_eq!(infos.len(), 2);
        for info in &infos {
            assert!(is_local_layer_id(&info.id), "opaque stable id");
            assert_eq!(info.id.len(), 20);
            assert!(
                !info.name.starts_with('/')
                    && !info.name.contains('\\')
                    && !info.name.contains(":\\\\"),
                "layer name is a relative path: {}",
                info.name
            );
            assert!(
                info.name.starts_with("lk_mods/") && info.name.contains("!"),
                "archive and member stay distinguishable: {}",
                info.name
            );
            assert!(info.size > 0);
        }
        assert_ne!(infos[0].id, infos[1].id);
        assert_eq!(
            local.lookup(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA"),
            Some("Alpha"),
            "default discovery order is unchanged"
        );
        let reversed = vec![infos[1].id.clone(), infos[0].id.clone()];
        assert_eq!(
            local.lookup_selected(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA", &reversed),
            Some("Beta"),
            "caller order wins"
        );
        assert_eq!(
            local.lookup_selected(
                GameLanguage::ZhCn,
                "IDS_SPACES/40_OKINAWA",
                &[infos[0].id.clone()]
            ),
            Some("Alpha")
        );
        assert_eq!(
            local.lookup_selected(GameLanguage::ZhCn, "IDS_SPACES/40_OKINAWA", &[]),
            None,
            "no enabled layer means no local value"
        );
        assert_eq!(
            local.lookup_selected(
                GameLanguage::ZhCn,
                "IDS_SPACES/40_OKINAWA",
                &["not-a-layer".to_owned()]
            ),
            None
        );

        // The same relative layers under a newer numeric build keep identity.
        let newer = temp_dir("layer-meta-newer");
        let newer_build = mk_install(&newer, "9999999");
        for name in ["aa_pack.mkmod", "bb_pack.mkmod"] {
            write(
                &newer_build.join("lk_mods").join(name),
                &fs::read(build_dir.join("lk_mods").join(name)).expect("archive"),
            );
        }
        let newer_local = LocalText::discover(GameClient::Lesta, &newer).expect("newer local");
        let newer_infos = newer_local.layer_infos(GameLanguage::ZhCn);
        assert_eq!(
            infos.iter().map(|info| &info.id).collect::<Vec<_>>(),
            newer_infos.iter().map(|info| &info.id).collect::<Vec<_>>(),
            "layer ids survive a numeric build change"
        );
        let _ = fs::remove_dir_all(&newer);
        let _ = fs::remove_dir_all(&root);
    }
}

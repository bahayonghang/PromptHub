use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::AppError;
use crate::models::{Folder, Prompt, PromptRevisionSource, PromptTypeDefinition, PromptVersion};
use crate::state::RuntimePaths;
use crate::storage::mapping::{folder_from_row, prompt_from_row, prompt_version_from_row};
use crate::storage::time::{iso8601_to_millis, now_millis};

const FORMAT_VERSION: u32 = 2;
const MANIFEST_NAME: &str = "manifest.json";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MEDIA_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptBundleManifest {
    pub format_version: u32,
    pub exported_at: String,
    pub prompts: Vec<Prompt>,
    pub revisions: Vec<PromptVersion>,
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub type_definitions: Vec<PromptTypeDefinition>,
    #[serde(default)]
    pub references: Vec<crate::services::reference::PromptReferenceRecord>,
    pub media_files: Vec<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportConflictPolicy {
    Skip,
    Duplicate,
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundlePreview {
    pub format_version: u32,
    pub prompts: usize,
    pub revisions: usize,
    pub folders: usize,
    pub media_files: usize,
    pub additions: usize,
    pub conflicts: usize,
    pub private_prompts: usize,
    pub type_definition_additions: usize,
    pub type_definition_conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableExportResult {
    pub file_path: String,
    pub prompts: usize,
    pub revisions: usize,
    pub media_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableImportResult {
    pub added: usize,
    pub skipped: usize,
    pub replaced: usize,
    pub backup_id: String,
}

#[derive(Debug)]
struct LoadedBundle {
    manifest: PromptBundleManifest,
    media: Vec<(PathBuf, Vec<u8>)>,
}

struct BundleData {
    prompts: Vec<Prompt>,
    revisions: Vec<PromptVersion>,
    folders: Vec<Folder>,
    type_definitions: Vec<PromptTypeDefinition>,
}

fn db_err(context: &str, error: rusqlite::Error) -> AppError {
    AppError::internal(format!("{context}: {error}"))
}

fn enum_wire<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_value(value)
        .map_err(|error| AppError::internal(format!("failed to encode enum: {error}")))?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| AppError::internal("enum did not encode as a string"))
}

fn json<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value)
        .map_err(|error| AppError::internal(format!("failed to encode bundle value: {error}")))
}

fn safe_relative_path(raw: &str) -> Result<PathBuf, AppError> {
    let path = Path::new(raw);
    if raw.trim().is_empty()
        || path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(AppError::validation(format!("unsafe bundle path `{raw}`")));
    }
    Ok(path.to_path_buf())
}

fn archive_name(prefix: &str, path: &Path) -> String {
    let suffix = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    format!("{prefix}/{suffix}")
}

fn load_all(conn: &Connection) -> Result<BundleData, AppError> {
    let prompts = crate::services::prompt::list(conn)?;
    let revisions = {
        let mut stmt = conn
            .prepare("SELECT * FROM prompt_versions ORDER BY prompt_id, version")
            .map_err(|error| db_err("failed to prepare revision export", error))?;
        let rows = stmt
            .query_map([], prompt_version_from_row)
            .map_err(|error| db_err("failed to query revisions", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| db_err("failed to read revisions", error))?;
        rows
    };
    let folders = {
        let mut stmt = conn
            .prepare("SELECT * FROM folders ORDER BY sort_order, id")
            .map_err(|error| db_err("failed to prepare folder export", error))?;
        let rows = stmt
            .query_map([], folder_from_row)
            .map_err(|error| db_err("failed to query folders", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| db_err("failed to read folders", error))?;
        rows
    };
    let referenced_definition_ids: HashSet<&str> = prompts
        .iter()
        .filter_map(|prompt| prompt.type_definition_id.as_deref())
        .chain(
            revisions
                .iter()
                .filter_map(|revision| revision.type_definition_id.as_deref()),
        )
        .collect();
    let type_definitions = crate::services::prompt_type::list(conn)?
        .into_iter()
        .filter(|definition| referenced_definition_ids.contains(definition.id.as_str()))
        .collect();
    Ok(BundleData {
        prompts,
        revisions,
        folders,
        type_definitions,
    })
}

/// Resolves a bundle export destination. The default file is created under the
/// backup root. A custom path must canonicalize into a RuntimePaths directory.
pub fn resolve_bundle_destination(
    destination: Option<&str>,
    paths: &RuntimePaths,
) -> Result<PathBuf, AppError> {
    match destination.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(paths.backup.join(format!(
            "prompts-{}.prompthub",
            crate::storage::time::now_millis()
        ))),
        Some(raw) => crate::services::data_path::ensure_destination_under_runtime_paths(
            Path::new(raw),
            paths,
        ),
    }
}

pub fn export_bundle(
    conn: &Connection,
    media_root: &Path,
    destination: &Path,
) -> Result<PortableExportResult, AppError> {
    let BundleData {
        prompts,
        revisions,
        folders,
        type_definitions,
    } = load_all(conn)?;
    let mut media_files = Vec::new();
    let mut seen = HashSet::new();
    for reference in prompts
        .iter()
        .flat_map(|prompt| prompt.images.iter().chain(prompt.videos.iter()))
    {
        let relative = safe_relative_path(reference)?;
        if media_root.join(&relative).is_file() && seen.insert(reference.clone()) {
            media_files.push(reference.clone());
        }
    }
    media_files.sort();

    let prompt_ids: Vec<String> = prompts.iter().map(|prompt| prompt.id.clone()).collect();
    let references = crate::services::reference::list_for_prompts(conn, &prompt_ids)?;
    let manifest = PromptBundleManifest {
        format_version: FORMAT_VERSION,
        exported_at: crate::storage::time::millis_to_iso8601(now_millis()),
        prompts,
        revisions,
        folders,
        type_definitions,
        references,
        media_files,
    };
    validate_manifest(&manifest)?;
    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| AppError::internal(format!("failed to encode bundle: {error}")))?;

    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| AppError::io(format!("failed to create export directory: {error}")))?;
    }
    let temporary = destination.with_extension("prompthub.partial");
    let file = fs::File::create(&temporary)
        .map_err(|error| AppError::io(format!("failed to create bundle: {error}")))?;
    let mut archive = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    archive
        .start_file(MANIFEST_NAME, options)
        .map_err(|error| AppError::io(format!("failed to add manifest: {error}")))?;
    archive
        .write_all(&manifest_json)
        .map_err(|error| AppError::io(format!("failed to write manifest: {error}")))?;
    for reference in &manifest.media_files {
        let relative = safe_relative_path(reference)?;
        let name = archive_name("media", &relative);
        archive
            .start_file(&name, options)
            .map_err(|error| AppError::io(format!("failed to add media `{name}`: {error}")))?;
        let mut source = fs::File::open(media_root.join(&relative))
            .map_err(|error| AppError::io(format!("failed to read media `{name}`: {error}")))?;
        std::io::copy(&mut source, &mut archive)
            .map_err(|error| AppError::io(format!("failed to write media `{name}`: {error}")))?;
    }
    archive
        .finish()
        .map_err(|error| AppError::io(format!("failed to finalize bundle: {error}")))?;
    fs::rename(&temporary, destination)
        .map_err(|error| AppError::io(format!("failed to publish bundle: {error}")))?;

    Ok(PortableExportResult {
        file_path: destination.to_string_lossy().to_string(),
        prompts: manifest.prompts.len(),
        revisions: manifest.revisions.len(),
        media_files: manifest.media_files.len(),
    })
}

/// Reads at most `limit` bytes. Header `size()` is not trusted.
fn read_capped(reader: &mut impl Read, limit: u64, too_large: &str) -> Result<Vec<u8>, AppError> {
    let mut limited = reader.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::io(format!("failed to read bundle entry: {error}")))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(AppError::validation(too_large));
    }
    Ok(bytes)
}

fn load_bundle(path: &Path) -> Result<LoadedBundle, AppError> {
    let file = fs::File::open(path)
        .map_err(|error| AppError::io(format!("failed to open prompt bundle: {error}")))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| AppError::parse(format!("invalid prompt bundle ZIP: {error}")))?;
    let mut manifest = None;
    let mut media = Vec::new();
    let mut media_total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| AppError::parse(format!("invalid bundle entry: {error}")))?;
        let enclosed = entry
            .enclosed_name()
            .ok_or_else(|| AppError::validation("bundle contains a traversal path"))?
            .to_path_buf();
        let normalized = archive_name("", &enclosed)
            .trim_start_matches('/')
            .to_string();
        if normalized == MANIFEST_NAME {
            if manifest.is_some() {
                return Err(AppError::validation(
                    "bundle manifest is missing or too large",
                ));
            }
            let bytes = read_capped(
                &mut entry,
                MAX_MANIFEST_BYTES,
                "bundle manifest is missing or too large",
            )?;
            manifest =
                Some(serde_json::from_slice(&bytes).map_err(|error| {
                    AppError::parse(format!("invalid bundle manifest: {error}"))
                })?);
        } else if let Ok(relative) = enclosed.strip_prefix("media") {
            if entry.is_dir() {
                continue;
            }
            let relative = safe_relative_path(&relative.to_string_lossy())?;
            let remaining = MAX_MEDIA_BYTES.saturating_sub(media_total);
            let bytes = read_capped(&mut entry, remaining, "bundle media exceeds 100 MB")?;
            media_total = media_total.saturating_add(bytes.len() as u64);
            if media_total > MAX_MEDIA_BYTES {
                return Err(AppError::validation("bundle media exceeds 100 MB"));
            }
            media.push((relative, bytes));
        } else {
            return Err(AppError::validation(format!(
                "unsupported bundle entry `{normalized}`"
            )));
        }
    }
    let manifest = manifest.ok_or_else(|| AppError::validation("bundle has no manifest"))?;
    validate_manifest(&manifest)?;
    let payloads: HashSet<String> = media
        .iter()
        .map(|(path, _)| archive_name("", path).trim_start_matches('/').to_string())
        .collect();
    if payloads.len() != media.len() {
        return Err(AppError::validation(
            "bundle contains duplicate media payloads",
        ));
    }
    let expected_payloads = manifest
        .media_files
        .iter()
        .map(|path| {
            safe_relative_path(path)
                .map(|path| archive_name("", &path).trim_start_matches('/').to_string())
        })
        .collect::<Result<HashSet<_>, _>>()?;
    if payloads != expected_payloads {
        return Err(AppError::validation(
            "bundle media payloads do not match the manifest",
        ));
    }
    Ok(LoadedBundle { manifest, media })
}

fn validate_unique<'a>(values: impl Iterator<Item = &'a str>, label: &str) -> Result<(), AppError> {
    let mut seen = HashSet::new();
    for value in values {
        if value.is_empty() || !seen.insert(value) {
            return Err(AppError::validation(format!(
                "bundle has an empty or duplicate {label} `{value}`"
            )));
        }
    }
    Ok(())
}

fn validate_manifest(manifest: &PromptBundleManifest) -> Result<(), AppError> {
    if !(1..=FORMAT_VERSION).contains(&manifest.format_version) {
        return Err(AppError::validation(format!(
            "unsupported prompt bundle version {}",
            manifest.format_version
        )));
    }
    validate_unique(
        manifest.prompts.iter().map(|prompt| prompt.id.as_str()),
        "prompt id",
    )?;
    validate_unique(
        manifest
            .type_definitions
            .iter()
            .map(|definition| definition.id.as_str()),
        "prompt type definition id",
    )?;
    let mut normalized_names = HashSet::new();
    for definition in &manifest.type_definitions {
        let name = definition.name.trim();
        let normalized = crate::services::prompt_type::normalize_name(name);
        if name.is_empty()
            || name.chars().count() > crate::services::prompt_type::MAX_TYPE_NAME_CHARS
            || !normalized_names.insert(normalized)
        {
            return Err(AppError::validation(format!(
                "bundle has an invalid or duplicate prompt type name `{}`",
                definition.name
            )));
        }
    }
    let definitions_by_id: HashMap<&str, &PromptTypeDefinition> = manifest
        .type_definitions
        .iter()
        .map(|definition| (definition.id.as_str(), definition))
        .collect();
    validate_unique(
        manifest
            .revisions
            .iter()
            .map(|revision| revision.id.as_str()),
        "revision id",
    )?;
    validate_unique(
        manifest.folders.iter().map(|folder| folder.id.as_str()),
        "folder id",
    )?;
    let folders_by_id: HashMap<&str, &Folder> = manifest
        .folders
        .iter()
        .map(|folder| (folder.id.as_str(), folder))
        .collect();
    for folder in &manifest.folders {
        let mut ancestors = HashSet::new();
        let mut parent = folder.parent_id.as_deref();
        while let Some(parent_id) = parent {
            let parent_folder = folders_by_id.get(parent_id).ok_or_else(|| {
                AppError::validation(format!(
                    "folder `{}` references missing parent `{parent_id}`",
                    folder.id
                ))
            })?;
            if !ancestors.insert(parent_id) {
                return Err(AppError::validation(format!(
                    "folder `{}` has a cyclic parent chain",
                    folder.id
                )));
            }
            parent = parent_folder.parent_id.as_deref();
        }
    }
    let prompt_ids: HashSet<&str> = manifest
        .prompts
        .iter()
        .map(|prompt| prompt.id.as_str())
        .collect();
    for prompt in &manifest.prompts {
        if let Some(definition_id) = prompt.type_definition_id.as_deref() {
            let definition = definitions_by_id.get(definition_id).ok_or_else(|| {
                AppError::validation(format!(
                    "prompt `{}` references missing prompt type definition `{definition_id}`",
                    prompt.id
                ))
            })?;
            if definition.base_kind != prompt.prompt_type {
                return Err(AppError::validation(format!(
                    "prompt `{}` has a mismatched prompt type definition",
                    prompt.id
                )));
            }
        }
        if let Some(folder_id) = prompt.folder_id.as_deref() {
            if !folders_by_id.contains_key(folder_id) {
                return Err(AppError::validation(format!(
                    "prompt `{}` references missing folder `{folder_id}`",
                    prompt.id
                )));
            }
        }
    }
    let revisions_by_id: HashMap<&str, &PromptVersion> = manifest
        .revisions
        .iter()
        .map(|revision| (revision.id.as_str(), revision))
        .collect();
    let mut prompt_versions = HashSet::new();
    for revision in &manifest.revisions {
        if let Some(definition_id) = revision.type_definition_id.as_deref() {
            let definition = definitions_by_id.get(definition_id).ok_or_else(|| {
                AppError::validation(format!(
                    "revision `{}` references missing prompt type definition `{definition_id}`",
                    revision.id
                ))
            })?;
            if definition.base_kind != revision.prompt_type
                || revision.type_definition.as_ref().is_none_or(|snapshot| {
                    snapshot.id != definition.id
                        || snapshot.name != definition.name
                        || snapshot.base_kind != definition.base_kind
                })
            {
                return Err(AppError::validation(format!(
                    "revision `{}` has mismatched prompt type metadata",
                    revision.id
                )));
            }
        }
        if !prompt_ids.contains(revision.prompt_id.as_str()) {
            return Err(AppError::validation(format!(
                "revision `{}` references missing prompt",
                revision.id
            )));
        }
        if revision.version < 1
            || !prompt_versions.insert((revision.prompt_id.as_str(), revision.version))
        {
            return Err(AppError::validation(format!(
                "revision `{}` has an invalid or duplicate version",
                revision.id
            )));
        }
        if let Some(folder_id) = revision.folder_id.as_deref() {
            if !folders_by_id.contains_key(folder_id) {
                return Err(AppError::validation(format!(
                    "revision `{}` references missing folder `{folder_id}`",
                    revision.id
                )));
            }
        }
        if let Some(parent) = revision.parent_revision_id.as_deref() {
            let Some(parent_revision) = revisions_by_id.get(parent) else {
                return Err(AppError::validation(format!(
                    "revision `{}` references missing parent",
                    revision.id
                )));
            };
            if parent_revision.prompt_id != revision.prompt_id
                || parent_revision.version >= revision.version
            {
                return Err(AppError::validation(format!(
                    "revision `{}` has an invalid parent",
                    revision.id
                )));
            }
        }
    }
    for path in &manifest.media_files {
        safe_relative_path(path)?;
    }
    Ok(())
}

fn require_encrypted(label: &str, value: Option<&str>) -> Result<(), AppError> {
    if value.is_some_and(|value| !crate::services::security::is_encrypted_value(value)) {
        return Err(AppError::validation(format!(
            "private bundle field `{label}` is not encrypted"
        )));
    }
    Ok(())
}

fn validate_private_bundle_key(
    manifest: &PromptBundleManifest,
    encryption_key: Option<&[u8]>,
) -> Result<(), AppError> {
    if !manifest.prompts.iter().any(|prompt| prompt.is_private)
        && !manifest
            .revisions
            .iter()
            .any(|revision| revision.is_private)
    {
        return Ok(());
    }
    let key = encryption_key.ok_or_else(|| {
        AppError::unauthorized(
            "unlock with the bundle encryption key before importing private prompts",
        )
    })?;

    for prompt in manifest.prompts.iter().filter(|prompt| prompt.is_private) {
        require_encrypted("prompt.description", prompt.description.as_deref())?;
        require_encrypted("prompt.systemPrompt", prompt.system_prompt.as_deref())?;
        require_encrypted("prompt.userPrompt", Some(&prompt.user_prompt))?;
        for message in &prompt.messages {
            require_encrypted("prompt.messages.content", Some(&message.content))?;
        }
        require_encrypted("prompt.source", prompt.source.as_deref())?;
        require_encrypted("prompt.notes", prompt.notes.as_deref())?;
        require_encrypted("prompt.lastAiResponse", prompt.last_ai_response.as_deref())?;
        crate::services::prompt::present_prompt(prompt.clone(), Some(key))?;
    }
    for revision in manifest
        .revisions
        .iter()
        .filter(|revision| revision.is_private)
    {
        require_encrypted("revision.description", revision.description.as_deref())?;
        require_encrypted("revision.systemPrompt", revision.system_prompt.as_deref())?;
        require_encrypted("revision.userPrompt", Some(&revision.user_prompt))?;
        for message in &revision.messages {
            require_encrypted("revision.messages.content", Some(&message.content))?;
        }
        require_encrypted("revision.source", revision.source.as_deref())?;
        require_encrypted("revision.notes", revision.notes.as_deref())?;
        require_encrypted("revision.aiResponse", revision.ai_response.as_deref())?;
        crate::services::prompt::present_version(revision.clone(), Some(key))?;
    }
    Ok(())
}

struct DefinitionImportPlan {
    id_map: HashMap<String, String>,
    inserts: Vec<(PromptTypeDefinition, String)>,
    conflicts: usize,
}

fn plan_type_definitions(
    conn: &Connection,
    definitions: &[PromptTypeDefinition],
) -> Result<DefinitionImportPlan, AppError> {
    let mut id_map = HashMap::new();
    let mut inserts = Vec::new();
    let mut conflicts = 0;
    for definition in definitions {
        let normalized = crate::services::prompt_type::normalize_name(&definition.name);
        let existing = conn
            .query_row(
                "SELECT id,base_kind FROM prompt_type_definitions WHERE normalized_name=?1",
                [&normalized],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|error| db_err("failed to inspect prompt type conflict", error))?;
        if let Some((id, base_kind)) = existing {
            if crate::services::prompt_type::parse_base_kind(&base_kind)? != definition.base_kind {
                conflicts += 1;
            } else {
                id_map.insert(definition.id.clone(), id);
            }
            continue;
        }

        let id_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM prompt_type_definitions WHERE id=?1)",
                [&definition.id],
                |row| row.get(0),
            )
            .map_err(|error| db_err("failed to inspect prompt type id", error))?;
        let target_id = if id_exists {
            uuid::Uuid::new_v4().to_string()
        } else {
            definition.id.clone()
        };
        id_map.insert(definition.id.clone(), target_id.clone());
        inserts.push((definition.clone(), target_id));
    }
    Ok(DefinitionImportPlan {
        id_map,
        inserts,
        conflicts,
    })
}

fn insert_type_definitions(
    tx: &Transaction<'_>,
    inserts: &[(PromptTypeDefinition, String)],
) -> Result<(), AppError> {
    for (definition, id) in inserts {
        tx.execute(
            "INSERT INTO prompt_type_definitions (id,name,normalized_name,base_kind,created_at) VALUES (?1,?2,?3,?4,?5)",
            params![
                id,
                definition.name.trim(),
                crate::services::prompt_type::normalize_name(&definition.name),
                crate::services::prompt_type::base_kind_wire(definition.base_kind),
                iso8601_to_millis(&definition.created_at)?,
            ],
        )
        .map_err(|error| db_err("failed to import prompt type definition", error))?;
    }
    Ok(())
}

pub fn preview_bundle(conn: &Connection, path: &Path) -> Result<BundlePreview, AppError> {
    let loaded = load_bundle(path)?;
    let definition_plan = plan_type_definitions(conn, &loaded.manifest.type_definitions)?;
    let mut conflicts = 0;
    for prompt in &loaded.manifest.prompts {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM prompts WHERE id = ?1)",
                [&prompt.id],
                |row| row.get(0),
            )
            .map_err(|error| db_err("failed to preview prompt conflict", error))?;
        conflicts += usize::from(exists);
    }
    Ok(BundlePreview {
        format_version: loaded.manifest.format_version,
        prompts: loaded.manifest.prompts.len(),
        revisions: loaded.manifest.revisions.len(),
        folders: loaded.manifest.folders.len(),
        media_files: loaded.manifest.media_files.len(),
        additions: loaded.manifest.prompts.len() - conflicts,
        conflicts,
        private_prompts: loaded
            .manifest
            .prompts
            .iter()
            .filter(|prompt| prompt.is_private)
            .count(),
        type_definition_additions: definition_plan.inserts.len(),
        type_definition_conflicts: definition_plan.conflicts,
    })
}

fn insert_folder(
    tx: &Transaction<'_>,
    folder: &Folder,
    id: &str,
    parent_id: Option<&str>,
) -> Result<(), AppError> {
    tx.execute(
        "INSERT OR IGNORE INTO folders (id,name,icon,parent_id,sort_order,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            id,
            folder.name,
            folder.icon,
            parent_id,
            folder.sort_order,
            iso8601_to_millis(&folder.created_at)?,
            folder.updated_at.as_deref().map(iso8601_to_millis).transpose()?,
        ],
    )
    .map_err(|error| db_err("failed to import folder", error))?;
    Ok(())
}

fn insert_folders(
    tx: &Transaction<'_>,
    folders: &[Folder],
    folder_map: &HashMap<String, String>,
) -> Result<(), AppError> {
    let mut inserted = HashSet::new();
    while inserted.len() < folders.len() {
        let mut progressed = false;
        for folder in folders {
            if inserted.contains(&folder.id)
                || folder
                    .parent_id
                    .as_ref()
                    .is_some_and(|parent| !inserted.contains(parent))
            {
                continue;
            }
            let parent = folder
                .parent_id
                .as_ref()
                .and_then(|parent| folder_map.get(parent))
                .map(String::as_str);
            insert_folder(tx, folder, &folder_map[&folder.id], parent)?;
            inserted.insert(folder.id.clone());
            progressed = true;
        }
        if !progressed {
            return Err(AppError::validation(
                "bundle folder hierarchy could not be ordered",
            ));
        }
    }
    Ok(())
}

fn insert_prompt(
    tx: &Transaction<'_>,
    prompt: &Prompt,
    id: &str,
    folder_id: Option<&str>,
    type_definition_id: Option<&str>,
) -> Result<(), AppError> {
    tx.execute(
        "INSERT INTO prompts (id,title,description,prompt_type,type_definition_id,system_prompt,user_prompt,messages,variables,tags,folder_id,images,videos,is_favorite,is_pinned,is_private,current_version,usage_count,source,notes,last_ai_response,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)",
        params![
            id, prompt.title, prompt.description, enum_wire(&prompt.prompt_type)?,
            type_definition_id, prompt.system_prompt, prompt.user_prompt, json(&prompt.messages)?, json(&prompt.variables)?, json(&prompt.tags)?,
            folder_id, json(&prompt.images)?, json(&prompt.videos)?, prompt.is_favorite,
            prompt.is_pinned, prompt.is_private, prompt.current_version, prompt.usage_count,
            prompt.source, prompt.notes, prompt.last_ai_response,
            iso8601_to_millis(&prompt.created_at)?, iso8601_to_millis(&prompt.updated_at)?,
        ],
    )
    .map_err(|error| db_err("failed to import prompt", error))?;
    Ok(())
}

fn insert_revision(
    tx: &Transaction<'_>,
    revision: &PromptVersion,
    id: &str,
    prompt_id: &str,
    parent_revision_id: Option<&str>,
    type_definition_id: Option<&str>,
) -> Result<(), AppError> {
    tx.execute(
        "INSERT INTO prompt_versions (id,prompt_id,version,system_prompt,user_prompt,messages,variables,title,description,prompt_type,type_definition_id,type_definition_name,type_definition_base_kind,tags,folder_id,images,videos,is_favorite,is_pinned,is_private,source,notes,note,ai_response,source_action,parent_revision_id,created_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27)",
        params![
            id, prompt_id, revision.version, revision.system_prompt, revision.user_prompt, json(&revision.messages)?,
            json(&revision.variables)?, revision.title, revision.description,
            enum_wire(&revision.prompt_type)?, type_definition_id,
            revision.type_definition.as_ref().map(|definition| &definition.name),
            revision.type_definition.as_ref().map(|definition| enum_wire(&definition.base_kind)).transpose()?,
            json(&revision.tags)?, revision.folder_id,
            json(&revision.images)?, json(&revision.videos)?, revision.is_favorite,
            revision.is_pinned, revision.is_private, revision.source, revision.notes,
            revision.note, revision.ai_response, enum_wire(&revision.source_action)?,
            parent_revision_id, iso8601_to_millis(&revision.created_at)?,
        ],
    )
    .map_err(|error| db_err("failed to import revision", error))?;
    Ok(())
}

fn replace_prompt(
    tx: &Transaction<'_>,
    incoming: &Prompt,
    type_definition_id: Option<&str>,
) -> Result<(), AppError> {
    tx.execute(
        "UPDATE prompts SET title=?1,description=?2,prompt_type=?3,type_definition_id=?4,system_prompt=?5,user_prompt=?6,messages=?7,variables=?8,tags=?9,folder_id=?10,images=?11,videos=?12,is_favorite=?13,is_pinned=?14,is_private=?15,source=?16,notes=?17,last_ai_response=?18,updated_at=?19 WHERE id=?20",
        params![
            incoming.title, incoming.description, enum_wire(&incoming.prompt_type)?,
            type_definition_id, incoming.system_prompt, incoming.user_prompt, json(&incoming.messages)?, json(&incoming.variables)?,
            json(&incoming.tags)?, incoming.folder_id, json(&incoming.images)?,
            json(&incoming.videos)?, incoming.is_favorite, incoming.is_pinned,
            incoming.is_private, incoming.source, incoming.notes, incoming.last_ai_response,
            now_millis(), incoming.id,
        ],
    )
    .map_err(|error| db_err("failed to replace prompt", error))?;
    let replaced = tx
        .query_row(
            "SELECT * FROM prompts WHERE id = ?1",
            [&incoming.id],
            prompt_from_row,
        )
        .map_err(|error| db_err("failed to read replaced prompt", error))?;
    crate::services::version::append_snapshot(
        tx,
        &replaced,
        Some("Portable bundle replacement".into()),
        PromptRevisionSource::Replace,
        None,
    )?;
    Ok(())
}

fn import_references(
    tx: &Transaction<'_>,
    records: &[crate::services::reference::PromptReferenceRecord],
    prompt_map: &HashMap<String, String>,
    skipped_sources: &HashSet<String>,
    replaced_sources: &HashSet<String>,
) -> Result<(), AppError> {
    for original_id in replaced_sources {
        let Some(new_id) = prompt_map.get(original_id) else {
            continue;
        };
        crate::services::reference::delete_outgoing(tx, new_id)?;
    }
    for record in records {
        if skipped_sources.contains(&record.source_prompt_id) {
            continue;
        }
        let Some(source_id) = prompt_map.get(&record.source_prompt_id) else {
            continue;
        };
        let remapped_target = record
            .target_prompt_id
            .as_ref()
            .and_then(|id| prompt_map.get(id).map(String::as_str));
        crate::services::reference::insert_imported(
            tx,
            source_id,
            remapped_target,
            &record.token_title,
            &record.resolution,
        )?;
    }
    Ok(())
}

pub fn import_bundle(
    conn: &Connection,
    path: &Path,
    policy: ImportConflictPolicy,
    data_root: &Path,
    backup_root: &Path,
    media_root: &Path,
    encryption_key: Option<&[u8]>,
) -> Result<PortableImportResult, AppError> {
    let mut media = ImportMedia::new(media_root, &FsImportMediaIo);
    import_bundle_with_media(
        conn,
        path,
        policy,
        data_root,
        backup_root,
        &mut media,
        encryption_key,
    )
}

fn import_bundle_with_media(
    conn: &Connection,
    path: &Path,
    policy: ImportConflictPolicy,
    data_root: &Path,
    backup_root: &Path,
    media: &mut ImportMedia<'_>,
    encryption_key: Option<&[u8]>,
) -> Result<PortableImportResult, AppError> {
    let loaded = load_bundle(path)?;
    validate_private_bundle_key(&loaded.manifest, encryption_key)?;
    let definition_plan = plan_type_definitions(conn, &loaded.manifest.type_definitions)?;
    if definition_plan.conflicts > 0 {
        return Err(AppError::conflict(
            "bundle contains a prompt type name with a different base format",
        ));
    }
    validate_existing_media(media.root, &loaded.media)?;
    let backup = crate::services::sync::backup_create(data_root, backup_root)?;
    media.stage(&loaded.media)?;

    let folder_map: HashMap<String, String> = loaded
        .manifest
        .folders
        .iter()
        .map(|folder| {
            let id = if matches!(policy, ImportConflictPolicy::Duplicate) {
                uuid::Uuid::new_v4().to_string()
            } else {
                folder.id.clone()
            };
            (folder.id.clone(), id)
        })
        .collect();
    let prompt_map: HashMap<String, String> = loaded
        .manifest
        .prompts
        .iter()
        .map(|prompt| {
            let id = if matches!(policy, ImportConflictPolicy::Duplicate) {
                uuid::Uuid::new_v4().to_string()
            } else {
                prompt.id.clone()
            };
            (prompt.id.clone(), id)
        })
        .collect();
    let revision_map: HashMap<String, String> = loaded
        .manifest
        .revisions
        .iter()
        .map(|revision| {
            let id = if matches!(policy, ImportConflictPolicy::Duplicate) {
                uuid::Uuid::new_v4().to_string()
            } else {
                revision.id.clone()
            };
            (revision.id.clone(), id)
        })
        .collect();

    let result = (|| -> Result<PortableImportResult, AppError> {
        let tx = conn
            .unchecked_transaction()
            .map_err(|error| db_err("failed to start bundle import", error))?;
        insert_type_definitions(&tx, &definition_plan.inserts)?;
        insert_folders(&tx, &loaded.manifest.folders, &folder_map)?;

        let mut added = 0;
        let mut skipped = 0;
        let mut replaced = 0;
        let mut skipped_prompt_ids = HashSet::new();
        let mut replaced_prompt_ids = HashSet::new();
        for prompt in &loaded.manifest.prompts {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM prompts WHERE id = ?1)",
                    [&prompt.id],
                    |row| row.get(0),
                )
                .map_err(|error| db_err("failed to check import conflict", error))?;
            if exists && matches!(policy, ImportConflictPolicy::Skip) {
                skipped += 1;
                skipped_prompt_ids.insert(prompt.id.clone());
                continue;
            }
            if exists && matches!(policy, ImportConflictPolicy::Replace) {
                let type_definition_id = prompt
                    .type_definition_id
                    .as_ref()
                    .and_then(|id| definition_plan.id_map.get(id))
                    .map(String::as_str);
                replace_prompt(&tx, prompt, type_definition_id)?;
                replaced += 1;
                replaced_prompt_ids.insert(prompt.id.clone());
                continue;
            }
            let folder = prompt
                .folder_id
                .as_ref()
                .and_then(|folder| folder_map.get(folder))
                .map(String::as_str);
            let type_definition_id = prompt
                .type_definition_id
                .as_ref()
                .and_then(|id| definition_plan.id_map.get(id))
                .map(String::as_str);
            insert_prompt(
                &tx,
                prompt,
                &prompt_map[&prompt.id],
                folder,
                type_definition_id,
            )?;
            added += 1;
        }
        for revision in &loaded.manifest.revisions {
            if skipped_prompt_ids.contains(&revision.prompt_id)
                || replaced_prompt_ids.contains(&revision.prompt_id)
            {
                continue;
            }
            let parent = revision
                .parent_revision_id
                .as_ref()
                .and_then(|parent| revision_map.get(parent))
                .map(String::as_str);
            let type_definition_id = revision
                .type_definition_id
                .as_ref()
                .and_then(|id| definition_plan.id_map.get(id))
                .map(String::as_str);
            insert_revision(
                &tx,
                revision,
                &revision_map[&revision.id],
                &prompt_map[&revision.prompt_id],
                parent,
                type_definition_id,
            )?;
        }

        import_references(
            &tx,
            &loaded.manifest.references,
            &prompt_map,
            &skipped_prompt_ids,
            &replaced_prompt_ids,
        )?;

        media.install()?;
        tx.commit()
            .map_err(|error| db_err("failed to commit bundle import", error))?;

        Ok(PortableImportResult {
            added,
            skipped,
            replaced,
            backup_id: backup.id.clone(),
        })
    })();

    media.committed = result.is_ok();
    result
}

fn validate_existing_media(
    media_root: &Path,
    media: &[(PathBuf, Vec<u8>)],
) -> Result<(), AppError> {
    for (relative, bytes) in media {
        let destination = media_root.join(relative);
        if !destination.exists() {
            continue;
        }
        let existing = fs::read(&destination)
            .map_err(|error| AppError::io(format!("failed to inspect existing media: {error}")))?;
        if existing != *bytes {
            return Err(AppError::validation(format!(
                "bundle media `{}` conflicts with an existing file",
                relative.display()
            )));
        }
    }
    Ok(())
}

// Private I/O boundary for deterministic partial-write and cleanup failures.
trait ImportMediaIo {
    fn write_staged(&self, file: &mut fs::File, bytes: &[u8]) -> std::io::Result<()> {
        file.write_all(bytes)
    }

    fn install(&self, source: &Path, destination: &mut fs::File) -> std::io::Result<()> {
        std::io::copy(&mut fs::File::open(source)?, destination).map(|_| ())
    }

    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        fs::remove_file(path)
    }

    fn warn(&self, message: &str) {
        crate::logging::event(crate::logging::Level::Warn, "portable", message);
    }
}

struct FsImportMediaIo;
impl ImportMediaIo for FsImportMediaIo {}

struct CreatedImportPath {
    path: PathBuf,
    directory: bool,
    keep_on_commit: bool,
}

struct ImportMedia<'a> {
    root: &'a Path,
    io: &'a dyn ImportMediaIo,
    staged: Vec<(PathBuf, PathBuf)>,
    created: Vec<CreatedImportPath>,
    committed: bool,
}

impl<'a> ImportMedia<'a> {
    fn new(root: &'a Path, io: &'a dyn ImportMediaIo) -> Self {
        Self {
            root,
            io,
            staged: Vec::new(),
            created: Vec::new(),
            committed: false,
        }
    }

    fn ensure_directory(&mut self, path: &Path) -> Result<(), AppError> {
        if path.as_os_str().is_empty() || path.is_dir() {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            self.ensure_directory(parent)?;
        }
        match fs::create_dir(path) {
            Ok(()) => self.created.push(CreatedImportPath {
                path: path.to_path_buf(),
                directory: true,
                keep_on_commit: true,
            }),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => {}
            Err(error) => {
                return Err(AppError::io(format!(
                    "failed to create media directory `{}`: {error}",
                    path.display()
                )))
            }
        }
        Ok(())
    }

    fn stage(&mut self, media: &[(PathBuf, Vec<u8>)]) -> Result<(), AppError> {
        if media.is_empty() {
            return Ok(());
        }
        self.ensure_directory(self.root)?;
        let directory = self
            .root
            .join(format!(".prompthub-import-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).map_err(|error| {
            AppError::io(format!("failed to create media staging directory: {error}"))
        })?;
        self.created.push(CreatedImportPath {
            path: directory.clone(),
            directory: true,
            keep_on_commit: false,
        });
        for (index, (relative, bytes)) in media.iter().enumerate() {
            let path = directory.join(index.to_string());
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| AppError::io(format!("failed to create staged media: {error}")))?;
            // Register ownership before a write can leave a partial file.
            self.created.push(CreatedImportPath {
                path: path.clone(),
                directory: false,
                keep_on_commit: false,
            });
            self.io
                .write_staged(&mut file, bytes)
                .map_err(|error| AppError::io(format!("failed to stage bundle media: {error}")))?;
            self.staged.push((relative.clone(), path));
        }
        Ok(())
    }

    fn install(&mut self) -> Result<(), AppError> {
        for index in 0..self.staged.len() {
            let (relative, staged) = self.staged[index].clone();
            let destination = self.root.join(&relative);
            if let Some(parent) = destination.parent() {
                self.ensure_directory(parent)?;
            }
            let mut file = match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination)
            {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let existing = fs::read(&destination).map_err(|error| {
                        AppError::io(format!("failed to inspect existing media: {error}"))
                    })?;
                    let incoming = fs::read(&staged).map_err(|error| {
                        AppError::io(format!("failed to read staged media: {error}"))
                    })?;
                    if existing != incoming {
                        return Err(AppError::validation(format!(
                            "bundle media `{}` conflicts with an existing file",
                            relative.display()
                        )));
                    }
                    continue;
                }
                Err(error) => {
                    return Err(AppError::io(format!(
                        "failed to create bundle media `{}`: {error}",
                        destination.display()
                    )))
                }
            };
            self.created.push(CreatedImportPath {
                path: destination,
                directory: false,
                keep_on_commit: true,
            });
            self.io.install(&staged, &mut file).map_err(|error| {
                AppError::io(format!("failed to install bundle media: {error}"))
            })?;
        }
        Ok(())
    }
}

impl Drop for ImportMedia<'_> {
    fn drop(&mut self) {
        for created in self.created.iter().rev() {
            if self.committed && created.keep_on_commit {
                continue;
            }
            let result = if created.directory {
                fs::remove_dir(&created.path)
            } else {
                self.io.remove_file(&created.path)
            };
            if let Err(error) = result {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.io.warn(&format!(
                        "import cleanup leftover `{}`: {error}",
                        created.path.display()
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::prompt::{self, PromptCreate};
    use crate::storage::{create_memory_pool, init_schema};
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    struct AtomicityFixture {
        root: tempfile::TempDir,
        conn: Connection,
        bundle: PathBuf,
    }

    impl AtomicityFixture {
        fn new(media: &[&str]) -> Self {
            let root = tempfile::tempdir().unwrap();
            let source_pool = create_memory_pool().unwrap();
            let source = source_pool.get().unwrap();
            init_schema(&source).unwrap();
            source.execute(
                "INSERT INTO folders (id,name,sort_order,created_at) VALUES ('existing-folder','Existing',0,0)",
                [],
            ).unwrap();
            let definition = crate::services::prompt_type::create(
                &source,
                crate::services::prompt_type::PromptTypeCreate {
                    name: "Existing type".into(),
                    base_kind: "text".into(),
                },
            )
            .unwrap();
            let existing = prompt::create(
                &source,
                PromptCreate {
                    title: "Existing".into(),
                    user_prompt: "original body".into(),
                    folder_id: Some("existing-folder".into()),
                    type_definition_id: Some(definition.id),
                    images: Some(vec!["existing.png".into()]),
                    ..Default::default()
                },
            )
            .unwrap();
            prompt::create(
                &source,
                PromptCreate {
                    title: "Existing reference".into(),
                    user_prompt: "see @@Existing".into(),
                    ..Default::default()
                },
            )
            .unwrap();
            let source_media = root.path().join("source-media");
            fs::create_dir_all(&source_media).unwrap();
            fs::write(source_media.join("existing.png"), b"existing bytes").unwrap();
            let seed = root.path().join("seed.prompthub");
            export_bundle(&source, &source_media, &seed).unwrap();
            let target = Connection::open_in_memory().unwrap();
            target.execute_batch("PRAGMA foreign_keys = ON").unwrap();
            init_schema(&target).unwrap();
            let data = root.path().join("data");
            fs::create_dir_all(&data).unwrap();
            import_bundle(
                &target,
                &seed,
                ImportConflictPolicy::Skip,
                &data,
                &root.path().join("backups"),
                &root.path().join("media"),
                None,
            )
            .unwrap();
            for relative in media {
                let path = source_media.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, relative.as_bytes()).unwrap();
            }
            let mut images = vec!["existing.png".to_owned()];
            images.extend(media.iter().map(|path| (*path).to_owned()));
            prompt::update(
                &source,
                &existing.id,
                prompt::PromptUpdate {
                    user_prompt: Some("replacement body".into()),
                    images: Some(images),
                    ..Default::default()
                },
            )
            .unwrap();
            source.execute(
                "INSERT INTO folders (id,name,sort_order,created_at) VALUES ('new-folder','Imported',1,0)",
                [],
            ).unwrap();
            let definition = crate::services::prompt_type::create(
                &source,
                crate::services::prompt_type::PromptTypeCreate {
                    name: "Imported type".into(),
                    base_kind: "text".into(),
                },
            )
            .unwrap();
            prompt::create(
                &source,
                PromptCreate {
                    title: "Imported".into(),
                    user_prompt: "see @@Existing".into(),
                    folder_id: Some("new-folder".into()),
                    type_definition_id: Some(definition.id),
                    ..Default::default()
                },
            )
            .unwrap();
            let bundle = root.path().join("atomicity.prompthub");
            export_bundle(&source, &source_media, &bundle).unwrap();
            Self {
                root,
                conn: target,
                bundle,
            }
        }

        fn media(&self) -> PathBuf {
            self.root.path().join("media")
        }

        fn import_with_io(&self, io: &dyn ImportMediaIo) -> Result<PortableImportResult, AppError> {
            let root = self.media();
            let mut media = ImportMedia::new(&root, io);
            import_bundle_with_media(
                &self.conn,
                &self.bundle,
                ImportConflictPolicy::Replace,
                &self.root.path().join("data"),
                &self.root.path().join("backups"),
                &mut media,
                None,
            )
        }

        fn reject_commit(&self) {
            self.conn
                .execute_batch(
                    "CREATE TABLE import_commit_guard (
                    prompt_id TEXT REFERENCES prompts(id) DEFERRABLE INITIALLY DEFERRED
                 );
                 CREATE TRIGGER reject_import_commit AFTER INSERT ON prompts
                 WHEN NEW.title = 'Imported' BEGIN
                    INSERT INTO import_commit_guard VALUES ('missing-prompt');
                 END;",
                )
                .unwrap();
        }
    }

    #[derive(Default)]
    struct FailingMediaIo {
        fail_stage_at: Option<usize>,
        fail_install_at: Option<usize>,
        fail_remove: Option<PathBuf>,
        staged: Cell<usize>,
        installed: Cell<usize>,
        warnings: RefCell<Vec<String>>,
    }

    impl ImportMediaIo for FailingMediaIo {
        fn write_staged(&self, file: &mut fs::File, bytes: &[u8]) -> std::io::Result<()> {
            self.staged.set(self.staged.get() + 1);
            if self.fail_stage_at == Some(self.staged.get()) {
                file.write_all(b"partial stage")?;
                return Err(std::io::Error::other("injected staging failure"));
            }
            FsImportMediaIo.write_staged(file, bytes)
        }

        fn install(&self, source: &Path, destination: &mut fs::File) -> std::io::Result<()> {
            self.installed.set(self.installed.get() + 1);
            if self.fail_install_at == Some(self.installed.get()) {
                destination.write_all(b"partial install")?;
                return Err(std::io::Error::other("injected installation failure"));
            }
            FsImportMediaIo.install(source, destination)
        }

        fn remove_file(&self, path: &Path) -> std::io::Result<()> {
            if self.fail_remove.as_deref() == Some(path) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected unlink failure",
                ));
            }
            fs::remove_file(path)
        }

        fn warn(&self, message: &str) {
            self.warnings.borrow_mut().push(message.to_owned());
        }
    }

    fn database_snapshot(conn: &Connection) -> Vec<Vec<Vec<rusqlite::types::Value>>> {
        [
            "prompts",
            "prompt_versions",
            "prompt_references",
            "folders",
            "prompt_type_definitions",
        ]
        .iter()
        .map(|table| {
            let mut statement = conn
                .prepare(&format!("SELECT * FROM {table} ORDER BY id"))
                .unwrap();
            let columns = statement.column_count();
            statement
                .query_map([], |row| {
                    (0..columns).map(|column| row.get(column)).collect()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        })
        .collect()
    }

    fn media_snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        fn visit(root: &Path, directory: &Path, snapshot: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                if path.is_dir() {
                    snapshot.insert(relative, None);
                    visit(root, &path, snapshot);
                } else {
                    snapshot.insert(relative, Some(fs::read(path).unwrap()));
                }
            }
        }
        let mut snapshot = BTreeMap::new();
        visit(root, root, &mut snapshot);
        snapshot
    }

    #[test]
    fn import_ancestor_and_later_media_collisions_preserve_all_state() {
        for media in [
            vec!["blocked/image.png"],
            vec!["a-new/image.png", "blocked/image.png"],
        ] {
            for policy in [
                ImportConflictPolicy::Skip,
                ImportConflictPolicy::Duplicate,
                ImportConflictPolicy::Replace,
            ] {
                let fixture = AtomicityFixture::new(&media);
                let conn = &fixture.conn;
                fs::write(fixture.media().join("blocked"), b"original blocker").unwrap();
                let before_db = database_snapshot(conn);
                let before_media = media_snapshot(&fixture.media());
                let error = import_bundle(
                    conn,
                    &fixture.bundle,
                    policy,
                    &fixture.root.path().join("data"),
                    &fixture.root.path().join("backups"),
                    &fixture.media(),
                    None,
                )
                .unwrap_err();
                assert_eq!(error.code_str(), "IO");
                assert_eq!(
                    database_snapshot(conn),
                    before_db,
                    "policy {policy:?}, media {media:?}"
                );
                assert_eq!(media_snapshot(&fixture.media()), before_media);
                assert!(conn.is_autocommit());
            }
        }
    }

    #[test]
    fn import_partial_staging_write_removes_partial_file() {
        let fixture = AtomicityFixture::new(&["a-new.png", "b-new.png"]);
        let before_db = database_snapshot(&fixture.conn);
        let before_media = media_snapshot(&fixture.media());
        let io = FailingMediaIo {
            fail_stage_at: Some(2),
            ..Default::default()
        };
        let error = fixture.import_with_io(&io).unwrap_err();
        assert_eq!(error.code_str(), "IO");
        assert!(error.message.contains("injected staging failure"));
        assert_eq!(io.staged.get(), 2);
        assert_eq!(io.installed.get(), 0);
        assert_eq!(database_snapshot(&fixture.conn), before_db);
        assert_eq!(media_snapshot(&fixture.media()), before_media);
        assert!(io.warnings.borrow().is_empty());
        assert!(fixture.conn.is_autocommit());
    }

    #[test]
    fn import_partial_install_rolls_back_rows_and_new_files() {
        let fixture = AtomicityFixture::new(&["new/a-complete.png", "new/b-partial.png"]);
        let before_db = database_snapshot(&fixture.conn);
        let before_media = media_snapshot(&fixture.media());
        let io = FailingMediaIo {
            fail_install_at: Some(2),
            ..Default::default()
        };
        let error = fixture.import_with_io(&io).unwrap_err();
        assert_eq!(error.code_str(), "IO");
        assert!(error.message.contains("injected installation failure"));
        assert_eq!(io.installed.get(), 2);
        assert_eq!(database_snapshot(&fixture.conn), before_db);
        assert_eq!(media_snapshot(&fixture.media()), before_media);
        assert!(io.warnings.borrow().is_empty());
        assert!(fixture.conn.is_autocommit());
    }

    #[test]
    fn import_deferred_commit_failure_rolls_back_installed_media() {
        let fixture = AtomicityFixture::new(&["new/a.png", "new/b.png"]);
        fixture.reject_commit();
        let before_db = database_snapshot(&fixture.conn);
        let before_media = media_snapshot(&fixture.media());
        let io = FailingMediaIo::default();
        let error = fixture.import_with_io(&io).unwrap_err();
        assert_eq!(error.code_str(), "INTERNAL");
        assert!(error.message.contains("failed to commit bundle import"));
        assert!(error.message.contains("FOREIGN KEY constraint failed"));
        assert_eq!(io.installed.get(), 2);
        assert_eq!(database_snapshot(&fixture.conn), before_db);
        assert_eq!(media_snapshot(&fixture.media()), before_media);
        let pending: i64 = fixture
            .conn
            .query_row("SELECT COUNT(*) FROM import_commit_guard", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(pending, 0);
        assert!(io.warnings.borrow().is_empty());
        assert!(fixture.conn.is_autocommit());
    }

    #[test]
    fn import_cleanup_failure_preserves_original_error_and_logs_exact_residue() {
        for commit_failure in [false, true] {
            let fixture = AtomicityFixture::new(&["a-complete.png", "b-partial.png"]);
            if commit_failure {
                fixture.reject_commit();
            }
            let before_db = database_snapshot(&fixture.conn);
            let mut expected_media = media_snapshot(&fixture.media());
            let residue = fixture.media().join("b-partial.png");
            let io = FailingMediaIo {
                fail_install_at: if commit_failure { None } else { Some(2) },
                fail_remove: Some(residue.clone()),
                ..Default::default()
            };
            let error = fixture.import_with_io(&io).unwrap_err();
            if commit_failure {
                assert_eq!(error.code_str(), "INTERNAL");
                assert!(error.message.contains("failed to commit bundle import"));
                expected_media.insert(
                    PathBuf::from("b-partial.png"),
                    Some(b"b-partial.png".to_vec()),
                );
            } else {
                assert_eq!(error.code_str(), "IO");
                assert!(error.message.contains("injected installation failure"));
                expected_media.insert(
                    PathBuf::from("b-partial.png"),
                    Some(b"partial install".to_vec()),
                );
            }
            assert!(!error.message.contains("injected unlink failure"));
            assert_eq!(database_snapshot(&fixture.conn), before_db);
            assert_eq!(media_snapshot(&fixture.media()), expected_media);
            let warnings = io.warnings.borrow();
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].contains(&format!("`{}`", residue.display())));
            assert!(warnings[0].contains("injected unlink failure"));
            assert!(fixture.conn.is_autocommit());
        }
    }

    #[test]
    fn bundle_round_trip_preserves_unicode_revisions_media_and_preview() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        let root = tempfile::tempdir().unwrap();
        let media = root.path().join("media");
        fs::create_dir_all(&media).unwrap();
        fs::write(media.join("image.png"), b"image-bytes").unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Unicode prompt".into(),
                user_prompt: "hello".into(),
                images: Some(vec!["image.png".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let bundle = root.path().join("bundle.prompthub");
        export_bundle(&source, &media, &bundle).unwrap();

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let preview = preview_bundle(&target, &bundle).unwrap();
        assert_eq!(preview.additions, 1);
        assert_eq!(preview.revisions, 1);
        assert_eq!(preview.media_files, 1);

        let data = root.path().join("data");
        let backups = root.path().join("backups");
        let target_media = root.path().join("target-media");
        fs::create_dir_all(&data).unwrap();
        let imported = import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &backups,
            &target_media,
            None,
        )
        .unwrap();
        assert_eq!(imported.added, 1);
        assert_eq!(crate::services::prompt::list(&target).unwrap().len(), 1);
        assert_eq!(
            fs::read_to_string(target_media.join("image.png")).unwrap(),
            "image-bytes"
        );
    }

    #[test]
    fn bundle_rejects_traversal_and_duplicate_ids_before_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bad.prompthub");
        let file = fs::File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file("../escape", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        assert_eq!(load_bundle(&path).unwrap_err().code_str(), "VALIDATION");
        assert!(!root.path().join("escape").exists());
    }

    #[test]
    fn bundle_rejects_missing_folder_and_undeclared_media() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Broken manifest".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let BundleData {
            mut prompts,
            revisions,
            folders,
            type_definitions,
        } = load_all(&source).unwrap();
        prompts[0].folder_id = Some("missing-folder".into());
        let manifest = PromptBundleManifest {
            format_version: FORMAT_VERSION,
            exported_at: crate::storage::time::millis_to_iso8601(now_millis()),
            prompts,
            revisions,
            folders,
            type_definitions,
            references: Vec::new(),
            media_files: Vec::new(),
        };

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bad-manifest.prompthub");
        let file = fs::File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(MANIFEST_NAME, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.start_file("media/extra.png", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"extra").unwrap();
        zip.finish().unwrap();

        let error = load_bundle(&path).unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(error.message.contains("missing folder"));

        let valid = load_all(&source).unwrap();
        let manifest = PromptBundleManifest {
            format_version: FORMAT_VERSION,
            exported_at: crate::storage::time::millis_to_iso8601(now_millis()),
            prompts: valid.prompts,
            revisions: valid.revisions,
            folders: valid.folders,
            type_definitions: valid.type_definitions,
            references: Vec::new(),
            media_files: Vec::new(),
        };
        let path = root.path().join("extra-media.prompthub");
        let file = fs::File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(MANIFEST_NAME, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.start_file("media/extra.png", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"extra").unwrap();
        zip.finish().unwrap();

        let error = load_bundle(&path).unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(error.message.contains("do not match"));
    }

    #[test]
    fn private_bundle_requires_the_matching_unlocked_key_before_writes() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        let encryption = Mutex::new(crate::state::EncryptionState::default());
        crate::services::security::set_master_password(&source, &encryption, "source-password")
            .unwrap();
        prompt::create_secure(
            &source,
            &encryption,
            PromptCreate {
                title: "Private".into(),
                user_prompt: "secret body".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("private.prompthub");
        export_bundle(&source, &root.path().join("source-media"), &bundle).unwrap();

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let wrong_key = [7_u8; 32];
        let backup_root = root.path().join("backups");
        let error = import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &root.path().join("data"),
            &backup_root,
            &root.path().join("target-media"),
            Some(&wrong_key),
        )
        .unwrap_err();

        assert_eq!(error.code_str(), "UNAUTHORIZED");
        assert!(prompt::list(&target).unwrap().is_empty());
        assert!(!backup_root.exists());
    }

    #[test]
    fn media_conflict_rolls_back_database_and_cleans_staging() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        let root = tempfile::tempdir().unwrap();
        let source_media = root.path().join("source-media");
        fs::create_dir_all(&source_media).unwrap();
        fs::write(source_media.join("image.png"), b"incoming").unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Media".into(),
                user_prompt: "body".into(),
                images: Some(vec!["image.png".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let bundle = root.path().join("media.prompthub");
        export_bundle(&source, &source_media, &bundle).unwrap();

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let target_media = root.path().join("target-media");
        fs::create_dir_all(&target_media).unwrap();
        fs::write(target_media.join("image.png"), b"existing").unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();

        let error = import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups"),
            &target_media,
            None,
        )
        .unwrap_err();

        assert_eq!(error.code_str(), "VALIDATION");
        assert!(prompt::list(&target).unwrap().is_empty());
        assert_eq!(
            fs::read(target_media.join("image.png")).unwrap(),
            b"existing"
        );
        assert!(fs::read_dir(&target_media).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".prompthub-import-")));
    }

    fn patch_zip_uncompressed_sizes(path: &Path, uncompressed: u32) {
        let mut data = fs::read(path).unwrap();
        let size = uncompressed.to_le_bytes();
        let mut offset = 0;
        while offset + 30 <= data.len() {
            if data[offset..offset + 4] == [0x50, 0x4b, 0x03, 0x04] {
                data[offset + 22..offset + 26].copy_from_slice(&size);
                offset += 30;
                continue;
            }
            if offset + 46 <= data.len() && data[offset..offset + 4] == [0x50, 0x4b, 0x01, 0x02] {
                data[offset + 24..offset + 28].copy_from_slice(&size);
                offset += 46;
                continue;
            }
            offset += 1;
        }
        fs::write(path, data).unwrap();
    }

    #[test]
    fn load_bundle_rejects_header_size_one_with_huge_manifest_payload() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("huge-manifest.prompthub");
        let file = fs::File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(
            MANIFEST_NAME,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(&vec![b'x'; (MAX_MANIFEST_BYTES as usize) + 1])
            .unwrap();
        zip.finish().unwrap();
        patch_zip_uncompressed_sizes(&path, 1);

        let error = load_bundle(&path).unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(error.message.contains("too large"));

        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let media = root.path().join("media");
        let error = import_bundle(
            &conn,
            &path,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups"),
            &media,
            None,
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(prompt::list(&conn).unwrap().is_empty());
        assert!(!media.exists() || fs::read_dir(&media).unwrap().next().is_none());
    }

    #[test]
    fn nested_folders_import_even_when_child_sorts_before_parent() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        source
            .execute_batch(
                r#"
                INSERT INTO folders (id,name,sort_order,created_at)
                  VALUES ('z-parent','Parent',0,0);
                INSERT INTO folders (id,name,parent_id,sort_order,created_at)
                  VALUES ('a-child','Child','z-parent',0,0);
                "#,
            )
            .unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Nested".into(),
                user_prompt: "body".into(),
                folder_id: Some("a-child".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("nested.prompthub");
        export_bundle(&source, &root.path().join("source-media"), &bundle).unwrap();
        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();

        import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups"),
            &root.path().join("target-media"),
            None,
        )
        .unwrap();

        let parent: String = target
            .query_row(
                "SELECT parent_id FROM folders WHERE id = 'a-child'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(parent, "z-parent");
    }

    #[test]
    fn custom_type_round_trips_and_reuses_matching_definition_for_all_policies() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        let source_definition = crate::services::prompt_type::create(
            &source,
            crate::services::prompt_type::PromptTypeCreate {
                name: "Storyboard".into(),
                base_kind: "image".into(),
            },
        )
        .unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Custom type".into(),
                user_prompt: "body".into(),
                type_definition_id: Some(source_definition.id),
                ..Default::default()
            },
        )
        .unwrap();
        crate::services::prompt_type::create(
            &source,
            crate::services::prompt_type::PromptTypeCreate {
                name: "Unused definition".into(),
                base_kind: "video".into(),
            },
        )
        .unwrap();

        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("custom-type.prompthub");
        export_bundle(&source, &root.path().join("source-media"), &bundle).unwrap();
        assert_eq!(
            load_bundle(&bundle)
                .unwrap()
                .manifest
                .type_definitions
                .len(),
            1
        );

        for (index, policy) in [
            ImportConflictPolicy::Skip,
            ImportConflictPolicy::Duplicate,
            ImportConflictPolicy::Replace,
        ]
        .into_iter()
        .enumerate()
        {
            let target_pool = create_memory_pool().unwrap();
            let target = target_pool.get().unwrap();
            init_schema(&target).unwrap();
            let target_definition = crate::services::prompt_type::create(
                &target,
                crate::services::prompt_type::PromptTypeCreate {
                    name: " storyboard ".into(),
                    base_kind: "image".into(),
                },
            )
            .unwrap();
            let preview = preview_bundle(&target, &bundle).unwrap();
            assert_eq!(preview.type_definition_additions, 0);
            assert_eq!(preview.type_definition_conflicts, 0);

            let data = root.path().join(format!("data-{index}"));
            fs::create_dir_all(&data).unwrap();
            import_bundle(
                &target,
                &bundle,
                policy,
                &data,
                &root.path().join(format!("backups-{index}")),
                &root.path().join(format!("media-{index}")),
                None,
            )
            .unwrap();
            let imported = prompt::list(&target).unwrap();
            assert_eq!(imported.len(), 1);
            assert_eq!(
                imported[0].type_definition_id.as_deref(),
                Some(target_definition.id.as_str())
            );
            assert_eq!(imported[0].prompt_type, crate::models::PromptType::Image);
            let revisions = crate::services::version::list(&target, &imported[0].id).unwrap();
            assert_eq!(
                revisions[0]
                    .type_definition
                    .as_ref()
                    .map(|snapshot| snapshot.name.as_str()),
                Some("Storyboard")
            );
        }
    }

    #[test]
    fn custom_type_name_with_different_base_is_previewed_and_rejected_before_backup() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        let source_definition = crate::services::prompt_type::create(
            &source,
            crate::services::prompt_type::PromptTypeCreate {
                name: "Campaign".into(),
                base_kind: "text".into(),
            },
        )
        .unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Campaign prompt".into(),
                user_prompt: "body".into(),
                type_definition_id: Some(source_definition.id),
                ..Default::default()
            },
        )
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("conflict.prompthub");
        export_bundle(&source, &root.path().join("source-media"), &bundle).unwrap();

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        crate::services::prompt_type::create(
            &target,
            crate::services::prompt_type::PromptTypeCreate {
                name: "campaign".into(),
                base_kind: "video".into(),
            },
        )
        .unwrap();
        let preview = preview_bundle(&target, &bundle).unwrap();
        assert_eq!(preview.type_definition_conflicts, 1);

        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let backups = root.path().join("backups");
        let error = import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &backups,
            &root.path().join("media"),
            None,
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "CONFLICT");
        assert!(!backups.exists());
    }

    #[test]
    fn old_manifest_without_references_defaults_empty() {
        let json = r#"{
            "formatVersion":2,
            "exportedAt":"2020-01-01T00:00:00.000Z",
            "prompts":[],
            "revisions":[],
            "folders":[],
            "mediaFiles":[]
        }"#;
        let manifest: PromptBundleManifest = serde_json::from_str(json).unwrap();
        assert!(manifest.references.is_empty());
        assert_eq!(manifest.format_version, FORMAT_VERSION);
    }

    #[test]
    fn references_round_trip_under_skip_duplicate_and_replace() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "A".into(),
                user_prompt: "body-a".into(),
                ..Default::default()
            },
        )
        .unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "S".into(),
                user_prompt: "see @@A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("refs.prompthub");
        export_bundle(&source, &root.path().join("source-media"), &bundle).unwrap();

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups-skip"),
            &root.path().join("media-skip"),
            None,
        )
        .unwrap();
        let prompts = prompt::list(&target).unwrap();
        let source_prompt = prompts.iter().find(|item| item.title == "S").unwrap();
        let listed = crate::services::reference::list(&target, &source_prompt.id).unwrap();
        assert_eq!(listed.outgoing.len(), 1);
        assert_eq!(listed.outgoing[0].resolution, "resolved");

        let skip_again = import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups-skip-2"),
            &root.path().join("media-skip-2"),
            None,
        )
        .unwrap();
        assert_eq!(skip_again.skipped, 2);
        assert_eq!(
            crate::services::reference::list(&target, &source_prompt.id)
                .unwrap()
                .outgoing
                .len(),
            1
        );

        import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Duplicate,
            &data,
            &root.path().join("backups-dup"),
            &root.path().join("media-dup"),
            None,
        )
        .unwrap();
        let after_dup = prompt::list(&target).unwrap();
        assert_eq!(after_dup.len(), 4);
        let copies: Vec<_> = after_dup.iter().filter(|item| item.title == "S").collect();
        assert_eq!(copies.len(), 2);
        for copy in copies {
            let listed = crate::services::reference::list(&target, &copy.id).unwrap();
            assert_eq!(listed.outgoing.len(), 1);
            assert_eq!(listed.outgoing[0].resolution, "resolved");
        }

        prompt::update(
            &target,
            &source_prompt.id,
            prompt::PromptUpdate {
                user_prompt: Some("changed".into()),
                ..Default::default()
            },
        )
        .unwrap();
        import_bundle(
            &target,
            &bundle,
            ImportConflictPolicy::Replace,
            &data,
            &root.path().join("backups-replace"),
            &root.path().join("media-replace"),
            None,
        )
        .unwrap();
        let replaced = prompt::get(&target, &source_prompt.id).unwrap();
        assert_eq!(replaced.user_prompt, "see @@A");
        let listed = crate::services::reference::list(&target, &source_prompt.id).unwrap();
        assert_eq!(listed.outgoing.len(), 1);
        assert_eq!(listed.outgoing[0].resolution, "resolved");
    }

    fn write_bundle(path: &Path, manifest: &PromptBundleManifest) {
        let file = fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(MANIFEST_NAME, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(manifest).unwrap())
            .unwrap();
        zip.finish().unwrap();
    }

    fn empty_manifest(format_version: u32) -> PromptBundleManifest {
        PromptBundleManifest {
            format_version,
            exported_at: "2026-01-01T00:00:00.000Z".into(),
            prompts: Vec::new(),
            revisions: Vec::new(),
            folders: Vec::new(),
            type_definitions: Vec::new(),
            references: Vec::new(),
            media_files: Vec::new(),
        }
    }

    #[test]
    fn unsupported_format_version_is_validation_and_creates_no_backup() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        for version in [0_u32, 3_u32] {
            let path = root.path().join(format!("v{version}.prompthub"));
            write_bundle(&path, &empty_manifest(version));
            let backups = root.path().join(format!("backups-{version}"));
            let error = import_bundle(
                &conn,
                &path,
                ImportConflictPolicy::Skip,
                &data,
                &backups,
                &root.path().join("media"),
                None,
            )
            .unwrap_err();
            assert_eq!(error.code_str(), "VALIDATION");
            assert!(!backups.exists());
            assert!(prompt::list(&conn).unwrap().is_empty());
        }
    }

    #[test]
    fn format_version_1_bundle_without_type_definitions_imports() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Legacy".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let BundleData {
            prompts,
            revisions,
            folders,
            type_definitions,
        } = load_all(&source).unwrap();
        assert!(type_definitions.is_empty());
        let manifest = PromptBundleManifest {
            format_version: 1,
            exported_at: "2020-01-01T00:00:00.000Z".into(),
            prompts,
            revisions,
            folders,
            type_definitions: Vec::new(),
            references: Vec::new(),
            media_files: Vec::new(),
        };

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("v1.prompthub");
        write_bundle(&path, &manifest);

        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let imported = import_bundle(
            &target,
            &path,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups"),
            &root.path().join("media"),
            None,
        )
        .unwrap();
        assert_eq!(imported.added, 1);
        assert_eq!(prompt::list(&target).unwrap().len(), 1);
        assert_eq!(prompt::list(&target).unwrap()[0].title, "Legacy");
    }

    #[test]
    fn cyclic_folder_parent_chain_is_validation_before_backup() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let mut manifest = empty_manifest(FORMAT_VERSION);
        manifest.folders = vec![
            Folder {
                id: "a".into(),
                name: "A".into(),
                icon: None,
                parent_id: Some("b".into()),
                sort_order: 0,
                created_at: "2026-01-01T00:00:00.000Z".into(),
                updated_at: None,
            },
            Folder {
                id: "b".into(),
                name: "B".into(),
                icon: None,
                parent_id: Some("a".into()),
                sort_order: 1,
                created_at: "2026-01-01T00:00:00.000Z".into(),
                updated_at: None,
            },
        ];
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cycle.prompthub");
        write_bundle(&path, &manifest);
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let backups = root.path().join("backups");
        let error = import_bundle(
            &conn,
            &path,
            ImportConflictPolicy::Skip,
            &data,
            &backups,
            &root.path().join("media"),
            None,
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(!backups.exists());
        assert!(crate::services::folder::list(&conn).unwrap().is_empty());
    }

    #[test]
    fn plaintext_private_fields_are_validation_before_backup() {
        let source_pool = create_memory_pool().unwrap();
        let source = source_pool.get().unwrap();
        init_schema(&source).unwrap();
        prompt::create(
            &source,
            PromptCreate {
                title: "Leaked".into(),
                user_prompt: "plaintext secret".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let BundleData {
            mut prompts,
            mut revisions,
            folders,
            type_definitions,
        } = load_all(&source).unwrap();
        prompts[0].is_private = true;
        prompts[0].user_prompt = "plaintext secret".into();
        revisions[0].is_private = true;
        revisions[0].user_prompt = "plaintext secret".into();
        let manifest = PromptBundleManifest {
            format_version: FORMAT_VERSION,
            exported_at: "2026-01-01T00:00:00.000Z".into(),
            prompts,
            revisions,
            folders,
            type_definitions,
            references: Vec::new(),
            media_files: Vec::new(),
        };

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("plaintext-private.prompthub");
        write_bundle(&path, &manifest);
        let target_pool = create_memory_pool().unwrap();
        let target = target_pool.get().unwrap();
        init_schema(&target).unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let backups = root.path().join("backups");
        let error = import_bundle(
            &target,
            &path,
            ImportConflictPolicy::Skip,
            &data,
            &backups,
            &root.path().join("media"),
            Some(&[0u8; 32]),
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(!backups.exists());
        assert!(prompt::list(&target).unwrap().is_empty());
    }

    #[test]
    fn default_bundle_destination_is_under_backup_root() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = crate::services::data_path::resolve_runtime_paths(tmp.path());
        crate::services::data_path::ensure_directories(&paths).unwrap();
        let destination = resolve_bundle_destination(None, &paths).unwrap();
        assert!(destination.starts_with(&paths.backup));
        assert!(destination
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".prompthub")));
    }

    #[test]
    fn unauthorized_bundle_destination_is_validation() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = crate::services::data_path::resolve_runtime_paths(&tmp.path().join("app"));
        crate::services::data_path::ensure_directories(&paths).unwrap();
        let dest = tmp.path().join("outside.prompthub");
        let error = resolve_bundle_destination(dest.to_str(), &paths).unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert!(!dest.exists());
    }
}

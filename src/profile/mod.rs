//! Workspace profile resolution and isolated runtime paths.

use crate::config::{ProfileConfig, ProfilesConfig};
use crate::session::memory::MemoryStore;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;
use thiserror::Error;

const MAX_ENV_FILE_BYTES: u64 = 1_048_576;
const MAX_ENV_ENTRIES: usize = 256;
const MAX_ENV_KEY_BYTES: usize = 128;
const MAX_ENV_VALUE_BYTES: usize = 65_536;

mod migration;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("profile configuration is invalid: {0}")]
    Invalid(String),
    #[error("profile path error: {0}")]
    Io(#[from] std::io::Error),
    #[error("legacy state migration failed: {0}")]
    Migration(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    id: String,
    root_path: PathBuf,
    custom_env: HashMap<String, String>,
    active_skills: Vec<String>,
    skill_paths: Vec<PathBuf>,
    state_dir: PathBuf,
    memory_path: PathBuf,
    context_path: PathBuf,
    sessions_dir: PathBuf,
    daemon_dir: PathBuf,
    managed_skills_dir: PathBuf,
    /// The directory the state directory must stay inside: the profile root
    /// for a configured `state_dir`, else the project's state directory.
    state_scope: PathBuf,
    /// The directory the session directory must stay inside.
    sessions_scope: PathBuf,
    /// Whether the configuration names the state directory.
    configured_state: bool,
}

/// Where a profile keeps its state and sessions.
struct ProfileDirs {
    state_dir: PathBuf,
    sessions_dir: PathBuf,
    state_scope: PathBuf,
    sessions_scope: PathBuf,
}

impl ProfileDirs {
    /// A configured `state_dir` holds everything, inside the profile root.
    /// The default keeps the state and the session directory in the
    /// project's state directory; in the user home the sessions themselves
    /// live in the session database (T082 phase 4).
    fn resolve(root: &Path, id: &str, configured: Option<&Path>) -> Result<Self, ProfileError> {
        if let Some(relative) = configured {
            validate_relative_path(relative, "state_dir")?;
            let state_dir = resolve_scoped_path(root, relative, "state_dir")?;
            return Ok(Self {
                sessions_dir: state_dir.join("sessions"),
                sessions_scope: state_dir.clone(),
                state_scope: root.to_path_buf(),
                state_dir,
            });
        }
        let legacy = resolve_scoped_path(
            root,
            &crate::paths::NibPaths::relative_profile_state(id),
            "state_dir",
        )?;
        let state_dir = crate::paths::NibPaths::profile_state(root, id);
        let state_scope = crate::paths::NibPaths::project_state(root);
        let (state_dir, state_scope) =
            if state_dir.starts_with(crate::paths::NibPaths::project_dir(root)) {
                (legacy.clone(), root.to_path_buf())
            } else {
                (state_dir, state_scope)
            };
        Ok(Self {
            sessions_dir: state_dir.join("sessions"),
            sessions_scope: state_scope.clone(),
            state_dir,
            state_scope,
        })
    }
}

impl Profile {
    pub fn from_config(base: &Path, config: &ProfileConfig) -> Result<Self, ProfileError> {
        validate_id(&config.id)?;
        if config.root.as_os_str().is_empty() {
            return Err(ProfileError::Invalid(format!(
                "profile {} has an empty root",
                config.id
            )));
        }

        let root_candidate = if config.root.is_absolute() {
            config.root.clone()
        } else {
            base.join(&config.root)
        };
        let root_path = root_candidate.canonicalize()?;
        if !root_path.is_dir() {
            return Err(ProfileError::Invalid(format!(
                "profile {} root is not a directory: {}",
                config.id,
                root_path.display()
            )));
        }

        let ProfileDirs {
            state_dir,
            sessions_dir,
            state_scope,
            sessions_scope,
        } = ProfileDirs::resolve(&root_path, &config.id, config.state_dir.as_deref())?;

        let custom_env = match &config.env_file {
            Some(env_file) => {
                let env_path = resolve_scoped_path(&root_path, env_file, "env_file")?;
                load_env_file(&env_path)?
            }
            None => HashMap::new(),
        };

        let mut skill_paths = Vec::with_capacity(config.skill_paths.len());
        for path in &config.skill_paths {
            skill_paths.push(resolve_scoped_path(&root_path, path, "skill_paths")?);
        }
        for skill in &config.active_skills {
            let mut components = Path::new(skill).components();
            if skill.trim().is_empty()
                || !matches!(components.next(), Some(Component::Normal(_)))
                || components.next().is_some()
            {
                return Err(ProfileError::Invalid(format!(
                    "profile {} has an invalid active skill id: {skill}",
                    config.id
                )));
            }
        }

        Ok(Self {
            id: config.id.clone(),
            root_path,
            custom_env,
            active_skills: config.active_skills.clone(),
            skill_paths,
            memory_path: state_dir.join("memory.json"),
            context_path: state_dir.join("context.json"),
            sessions_dir,
            daemon_dir: state_dir.join("daemons"),
            managed_skills_dir: state_dir.join("managed-skills"),
            state_dir,
            state_scope,
            sessions_scope,
            configured_state: config.state_dir.is_some(),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    pub fn custom_env(&self) -> &HashMap<String, String> {
        &self.custom_env
    }

    pub fn active_skills(&self) -> &[String] {
        &self.active_skills
    }

    pub fn skill_paths(&self) -> &[PathBuf] {
        &self.skill_paths
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn memory_path(&self) -> &Path {
        &self.memory_path
    }

    pub fn sessions_dir(&self) -> &Path {
        &self.sessions_dir
    }

    pub fn daemon_dir(&self) -> &Path {
        &self.daemon_dir
    }

    pub fn managed_skills_dir(&self) -> &Path {
        &self.managed_skills_dir
    }

    pub fn memory_store(&self) -> MemoryStore {
        MemoryStore::at_path(self.memory_path.clone())
    }

    pub fn ensure_state_dirs(&self) -> Result<(), ProfileError> {
        let unsafe_state = |error: std::io::Error| {
            ProfileError::Invalid(format!(
                "profile {} state directory is unsafe: {error}",
                self.id
            ))
        };
        let state_scope = crate::state_migration::ensure_state_directory(&self.state_scope)
            .map_err(unsafe_state)?;
        let canonical_state =
            crate::fs_security::ensure_directory_without_symlinks(&self.state_dir)
                .map_err(unsafe_state)?;
        if !canonical_state.starts_with(&state_scope) {
            return Err(ProfileError::Invalid(format!(
                "profile {} state directory escapes its workspace: {}",
                self.id,
                canonical_state.display()
            )));
        }
        let sessions_scope = self.sessions_scope.canonicalize().map_err(unsafe_state)?;
        for (directory, scope) in [
            (&self.sessions_dir, &sessions_scope),
            (&self.daemon_dir, &canonical_state),
            (&self.managed_skills_dir, &canonical_state),
        ] {
            let canonical =
                crate::state_migration::ensure_state_directory(directory).map_err(|error| {
                    ProfileError::Invalid(format!(
                        "profile {} state child escapes or is unsafe: {} ({error})",
                        self.id,
                        directory.display()
                    ))
                })?;
            if !canonical.starts_with(scope) {
                return Err(ProfileError::Invalid(format!(
                    "profile {} state child escapes its state directory: {}",
                    self.id,
                    directory.display()
                )));
            }
        }
        for file in [&self.memory_path, &self.context_path] {
            if std::fs::symlink_metadata(file)
                .is_ok_and(|metadata| metadata.file_type().is_symlink())
            {
                return Err(ProfileError::Invalid(format!(
                    "profile {} state file must not be a symlink: {}",
                    self.id,
                    file.display()
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ProfileRegistry {
    default_id: String,
    profiles: BTreeMap<String, Profile>,
}

impl ProfileRegistry {
    pub fn load(base: &Path, config: &ProfilesConfig) -> Result<Self, ProfileError> {
        let mut registry = Self::resolve(base, config, None)?;
        let unfinished = registry.unfinished_state_moves(base)?;
        if !unfinished.is_empty() {
            // A stopped move finishes before anything below creates profile
            // folders or copies older memory where its entries belong (T099).
            // Only the stopped ones: the other roots still need the older
            // profile migration first. One that cannot finish is an error.
            registry.migrate_state_roots(&unfinished)?;
            registry = Self::resolve(base, config, None)?;
        }
        migration::migrate_legacy_state(
            base,
            registry.default_profile(),
            &registry.profile_state_dirs(),
        )?;
        let state_before = registry.state_locations();
        if registry.migrate_project_state(base)? || registry.state_locations() != state_before {
            // The default state directories moved with the state, or the
            // migration recorded that this folder's state lives in the user
            // home.
            return Self::resolve(base, config, None);
        }
        Ok(registry)
    }

    /// The project memory from before profiles that no profile of `base` took,
    /// and where the default profile keeps its memory.
    pub fn unused_project_memory(&self, base: &Path) -> Option<(PathBuf, PathBuf)> {
        migration::unused_project_memory(base, self.default_profile(), &self.profile_state_dirs())
    }

    fn profile_state_dirs(&self) -> Vec<PathBuf> {
        self.all()
            .map(|profile| profile.state_dir().to_path_buf())
            .collect()
    }

    /// The folder a run started in `base` works in. Unlike [`Self::load`],
    /// this never migrates state.
    pub(crate) fn execution_root(
        base: &Path,
        config: &ProfilesConfig,
    ) -> Result<PathBuf, ProfileError> {
        if config.active.is_empty() {
            return Ok(base.to_path_buf());
        }
        let registry = Self::resolve(base, config, None)?;
        let profile = registry
            .for_workspace(base)
            .unwrap_or_else(|| registry.default_profile());
        Ok(profile.root_path().to_path_buf())
    }

    /// Where the project state of every profile root resolves now.
    fn state_locations(&self) -> Vec<PathBuf> {
        self.profiles
            .values()
            .map(|profile| crate::paths::NibPaths::project_state(&profile.root_path))
            .collect()
    }

    /// The project folder and every other profile root.
    fn state_roots(&self, base: &Path) -> Result<Vec<PathBuf>, ProfileError> {
        let mut roots = vec![base.canonicalize()?];
        for profile in self.profiles.values() {
            if !roots.contains(&profile.root_path) {
                roots.push(profile.root_path.clone());
            }
        }
        Ok(roots)
    }

    /// The roots whose state move stopped before it finished.
    fn unfinished_state_moves(&self, base: &Path) -> Result<Vec<PathBuf>, ProfileError> {
        let mut unfinished = Vec::new();
        for root in self.state_roots(base)? {
            if crate::state_migration::is_move_unfinished(&root).map_err(ProfileError::Migration)? {
                unfinished.push(root);
            }
        }
        Ok(unfinished)
    }

    /// Moves the legacy runtime state of the project and of every profile
    /// root to the user home (T082 phase 3). Configured state directories
    /// stay where they are. Returns whether anything moved.
    fn migrate_project_state(&self, base: &Path) -> Result<bool, ProfileError> {
        self.migrate_state_roots(&self.state_roots(base)?)
    }

    fn migrate_state_roots(&self, roots: &[PathBuf]) -> Result<bool, ProfileError> {
        let keep: Vec<PathBuf> = self
            .profiles
            .values()
            .filter(|profile| profile.configured_state)
            .map(|profile| profile.state_dir.clone())
            .collect();
        let mut moved = false;
        for root in roots {
            let profiles: Vec<String> = self
                .profiles
                .values()
                .filter(|profile| !profile.configured_state && profile.root_path == *root)
                .map(|profile| profile.id.clone())
                .collect();
            match crate::state_migration::migrate_project_state(root, &keep, &profiles)
                .map_err(ProfileError::Migration)?
            {
                crate::state_migration::StateMigration::Moved(entries) => {
                    tracing::info!(
                        "moved nib runtime state of {} to the user home: {}",
                        root.display(),
                        entries.join(", ")
                    );
                    moved = true;
                }
                crate::state_migration::StateMigration::Deferred(reason) => {
                    tracing::warn!(
                        "nib runtime state of {} was not moved: {reason}",
                        root.display()
                    );
                }
                crate::state_migration::StateMigration::NotApplicable
                | crate::state_migration::StateMigration::Current => {}
            }
        }
        Ok(moved)
    }

    pub(crate) fn resolve_sessions_dir_without_migration_until(
        base: &Path,
        config: &ProfilesConfig,
        deadline: Instant,
    ) -> Result<PathBuf, ProfileError> {
        Self::resolve_profile_sessions_without_migration_until(base, config, deadline)
            .map(|(_, sessions_dir)| sessions_dir)
    }

    pub(crate) fn resolve_profile_sessions_without_migration_until(
        base: &Path,
        config: &ProfilesConfig,
        deadline: Instant,
    ) -> Result<(String, PathBuf), ProfileError> {
        ensure_profile_resolution_deadline(Some(deadline))?;
        let entries = if config.active.is_empty() {
            vec![ProfileConfig {
                id: config.default.clone(),
                root: PathBuf::from("."),
                ..ProfileConfig::default()
            }]
        } else {
            config.active.clone()
        };
        let workspace = base.canonicalize()?;
        let mut resolved = BTreeMap::new();
        let mut state_owners = BTreeMap::new();
        for entry in entries {
            ensure_profile_resolution_deadline(Some(deadline))?;
            validate_id(&entry.id)?;
            if entry.root.as_os_str().is_empty() {
                return Err(ProfileError::Invalid(format!(
                    "profile {} has an empty root",
                    entry.id
                )));
            }
            let root_candidate = if entry.root.is_absolute() {
                entry.root.clone()
            } else {
                base.join(&entry.root)
            };
            let root = root_candidate.canonicalize()?;
            if !root.is_dir() {
                return Err(ProfileError::Invalid(format!(
                    "profile {} root is not a directory: {}",
                    entry.id,
                    root.display()
                )));
            }
            let ProfileDirs {
                state_dir,
                sessions_dir,
                ..
            } = ProfileDirs::resolve(&root, &entry.id, entry.state_dir.as_deref())?;
            if let Some(existing) = state_owners.insert(state_dir.clone(), entry.id.clone()) {
                return Err(ProfileError::Invalid(format!(
                    "profiles {existing} and {} share state directory {}",
                    entry.id,
                    state_dir.display()
                )));
            }
            if resolved
                .insert(entry.id.clone(), (root, sessions_dir))
                .is_some()
            {
                return Err(ProfileError::Invalid(format!(
                    "duplicate profile id: {}",
                    entry.id
                )));
            }
        }
        ensure_profile_resolution_deadline(Some(deadline))?;
        let default = resolved.get(&config.default).ok_or_else(|| {
            ProfileError::Invalid(format!(
                "default profile does not exist: {}",
                config.default
            ))
        })?;
        let selected = if default.0 == workspace {
            default
        } else {
            resolved
                .values()
                .find(|(root, _)| *root == workspace)
                .unwrap_or(default)
        };
        let selected_id = resolved
            .iter()
            .find_map(|(id, candidate)| std::ptr::eq(candidate, selected).then(|| id.clone()))
            .ok_or_else(|| {
                ProfileError::Invalid("selected profile disappeared during resolution".to_string())
            })?;
        Ok((selected_id, selected.1.clone()))
    }

    fn resolve(
        base: &Path,
        config: &ProfilesConfig,
        deadline: Option<Instant>,
    ) -> Result<Self, ProfileError> {
        ensure_profile_resolution_deadline(deadline)?;
        let entries = if config.active.is_empty() {
            vec![ProfileConfig {
                id: config.default.clone(),
                root: PathBuf::from("."),
                ..ProfileConfig::default()
            }]
        } else {
            config.active.clone()
        };

        let mut profiles = BTreeMap::new();
        let mut state_owners = BTreeMap::new();
        for entry in entries {
            ensure_profile_resolution_deadline(deadline)?;
            let profile = Profile::from_config(base, &entry)?;
            ensure_profile_resolution_deadline(deadline)?;
            if let Some(existing) =
                state_owners.insert(profile.state_dir().to_path_buf(), profile.id().to_string())
            {
                return Err(ProfileError::Invalid(format!(
                    "profiles {existing} and {} share state directory {}",
                    profile.id(),
                    profile.state_dir().display()
                )));
            }
            if profiles.insert(entry.id.clone(), profile).is_some() {
                return Err(ProfileError::Invalid(format!(
                    "duplicate profile id: {}",
                    entry.id
                )));
            }
        }
        if !profiles.contains_key(&config.default) {
            return Err(ProfileError::Invalid(format!(
                "default profile does not exist: {}",
                config.default
            )));
        }

        ensure_profile_resolution_deadline(deadline)?;
        Ok(Self {
            default_id: config.default.clone(),
            profiles,
        })
    }

    pub fn default_profile(&self) -> &Profile {
        self.profiles
            .get(&self.default_id)
            .expect("validated profile registry has a default")
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.get(id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Profile> {
        self.profiles.values()
    }

    pub fn for_workspace(&self, workspace: &Path) -> Option<&Profile> {
        let workspace = workspace.canonicalize().ok()?;
        let default = self.default_profile();
        if default.root_path == workspace {
            return Some(default);
        }
        self.profiles
            .values()
            .find(|profile| profile.root_path == workspace)
    }
}

fn ensure_profile_resolution_deadline(deadline: Option<Instant>) -> Result<(), ProfileError> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(ProfileError::Invalid(
            "profile resolution deadline elapsed".to_string(),
        ));
    }
    Ok(())
}

fn validate_id(id: &str) -> Result<(), ProfileError> {
    if id.is_empty()
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(ProfileError::Invalid(format!(
            "profile id contains unsupported characters: {id}"
        )));
    }
    Ok(())
}

fn validate_relative_path(path: &Path, field: &str) -> Result<(), ProfileError> {
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(ProfileError::Invalid(format!(
            "{field} must be a scoped relative path: {}",
            path.display()
        )));
    }
    Ok(())
}

fn resolve_scoped_path(root: &Path, relative: &Path, field: &str) -> Result<PathBuf, ProfileError> {
    validate_relative_path(relative, field)?;
    let mut resolved = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            continue;
        };
        let candidate = resolved.join(part);
        match std::fs::symlink_metadata(&candidate) {
            Ok(_) => {
                let canonical = candidate
                    .canonicalize()
                    .map_err(|error| unusable_path(&candidate, &error))?;
                if !canonical.starts_with(root) {
                    return Err(ProfileError::Invalid(format!(
                        "{field} escapes the profile workspace: {}",
                        relative.display()
                    )));
                }
                resolved = canonical;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                resolved = candidate;
            }
            Err(error) => return Err(unusable_path(&candidate, &error).into()),
        }
    }
    Ok(resolved)
}

/// `error` with the path and what to do about it, which it does not tell.
fn unusable_path(path: &Path, error: &std::io::Error) -> std::io::Error {
    std::io::Error::new(
        error.kind(),
        format!(
            "cannot use {}: {error}; make sure you may read it, that everything above it is a folder and that no link in it is broken, then start nib again",
            path.display()
        ),
    )
}

fn load_env_file(path: &Path) -> Result<HashMap<String, String>, ProfileError> {
    let metadata = std::fs::symlink_metadata(path)?;
    validate_env_file_metadata(path, &metadata)?;
    let file = std::fs::File::open(path)?;
    validate_env_file_metadata(path, &file.metadata()?)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_ENV_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ENV_FILE_BYTES {
        return Err(env_file_too_large(path));
    }
    validate_env_file_metadata(path, &std::fs::symlink_metadata(path)?)?;
    let contents = String::from_utf8(bytes).map_err(|error| {
        ProfileError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    })?;
    let mut env = HashMap::new();
    for (index, raw_line) in contents.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, raw_value) = line.split_once('=').ok_or_else(|| {
            ProfileError::Invalid(format!(
                "invalid environment entry at {}:{}",
                path.display(),
                index + 1
            ))
        })?;
        let key = key.trim();
        if key.len() > MAX_ENV_KEY_BYTES {
            return Err(ProfileError::Invalid(format!(
                "environment key exceeds the {MAX_ENV_KEY_BYTES}-byte limit at {}:{}",
                path.display(),
                index + 1
            )));
        }
        let mut chars = key.chars();
        let valid_first = chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_');
        if !valid_first || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
            return Err(ProfileError::Invalid(format!(
                "invalid environment key at {}:{}",
                path.display(),
                index + 1
            )));
        }
        let value = raw_value.trim();
        let value = if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        if value.len() > MAX_ENV_VALUE_BYTES {
            return Err(ProfileError::Invalid(format!(
                "environment value exceeds the {MAX_ENV_VALUE_BYTES}-byte limit at {}:{}",
                path.display(),
                index + 1
            )));
        }
        env.insert(key.to_string(), value.to_string());
        if env.len() > MAX_ENV_ENTRIES {
            return Err(ProfileError::Invalid(format!(
                "environment file contains more than {MAX_ENV_ENTRIES} entries: {}",
                path.display()
            )));
        }
    }
    Ok(env)
}

fn validate_env_file_metadata(
    path: &Path,
    metadata: &std::fs::Metadata,
) -> Result<(), ProfileError> {
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ProfileError::Invalid(format!(
            "environment path must be a regular local file: {}",
            path.display()
        )));
    }
    if metadata.len() > MAX_ENV_FILE_BYTES {
        return Err(env_file_too_large(path));
    }
    Ok(())
}

fn env_file_too_large(path: &Path) -> ProfileError {
    ProfileError::Invalid(format!(
        "environment file exceeds the {MAX_ENV_FILE_BYTES}-byte limit: {}",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProfilesConfig;
    use tempfile::tempdir;

    #[test]
    fn profiles_isolate_environment_skills_and_memory() {
        let base = tempdir().expect("base");
        let first = base.path().join("first");
        let second = base.path().join("second");
        std::fs::create_dir_all(&first).expect("first workspace");
        std::fs::create_dir_all(&second).expect("second workspace");
        std::fs::write(first.join(".env.nib"), "COLOR=green\n").expect("first env");
        std::fs::write(second.join(".env.nib"), "COLOR=blue\n").expect("second env");

        let config = ProfilesConfig {
            default: "first".to_string(),
            active: vec![
                ProfileConfig {
                    id: "first".to_string(),
                    root: first.clone(),
                    env_file: Some(PathBuf::from(".env.nib")),
                    active_skills: vec!["rust".to_string()],
                    ..ProfileConfig::default()
                },
                ProfileConfig {
                    id: "second".to_string(),
                    root: second.clone(),
                    env_file: Some(PathBuf::from(".env.nib")),
                    active_skills: vec!["docs".to_string()],
                    ..ProfileConfig::default()
                },
            ],
        };

        let registry = ProfileRegistry::load(base.path(), &config).expect("profiles");
        let first_profile = registry.get("first").expect("first profile");
        let second_profile = registry.get("second").expect("second profile");
        first_profile.ensure_state_dirs().expect("first state");
        second_profile.ensure_state_dirs().expect("second state");

        assert_eq!(first_profile.custom_env().get("COLOR").unwrap(), "green");
        assert_eq!(second_profile.custom_env().get("COLOR").unwrap(), "blue");
        assert_eq!(first_profile.active_skills(), &["rust"]);
        assert_eq!(second_profile.active_skills(), &["docs"]);
        assert_ne!(first_profile.memory_path(), second_profile.memory_path());
        assert_ne!(
            first_profile.managed_skills_dir(),
            second_profile.managed_skills_dir()
        );
        assert!(first_profile.managed_skills_dir().is_dir());
        assert!(second_profile.managed_skills_dir().is_dir());

        first_profile
            .memory_store()
            .set_environment("build", "task check")
            .expect("persist first memory");
        assert_eq!(
            first_profile.memory_store().environment("build").as_deref(),
            Some("task check")
        );
        assert_eq!(second_profile.memory_store().environment("build"), None);

        let reloaded = ProfileRegistry::load(base.path(), &config).expect("reload profiles");
        assert_eq!(
            reloaded
                .get("first")
                .unwrap()
                .memory_store()
                .environment("build")
                .as_deref(),
            Some("task check")
        );
    }

    #[test]
    fn profile_environment_is_bounded() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("large.env");
        std::fs::write(&path, "x".repeat((MAX_ENV_FILE_BYTES + 1) as usize))
            .expect("large environment fixture");

        let error = load_env_file(&path).expect_err("oversized environment rejected");
        assert!(error.to_string().contains("exceeds"));
    }

    #[test]
    fn rejects_profile_state_path_escape() {
        let base = tempdir().expect("base");
        let config = ProfileConfig {
            id: "unsafe".to_string(),
            root: base.path().to_path_buf(),
            state_dir: Some(PathBuf::from("../shared")),
            ..ProfileConfig::default()
        };

        assert!(Profile::from_config(base.path(), &config).is_err());
    }

    #[test]
    fn rejects_shared_profile_state_directory() {
        let base = tempdir().expect("base");
        let shared = Some(PathBuf::from(".nib/shared"));
        let config = ProfilesConfig {
            default: "first".to_string(),
            active: vec![
                ProfileConfig {
                    id: "first".to_string(),
                    root: PathBuf::from("."),
                    state_dir: shared.clone(),
                    ..ProfileConfig::default()
                },
                ProfileConfig {
                    id: "second".to_string(),
                    root: PathBuf::from("."),
                    state_dir: shared,
                    ..ProfileConfig::default()
                },
            ],
        };

        let error = ProfileRegistry::load(base.path(), &config)
            .expect_err("shared state must violate profile isolation")
            .to_string();
        assert!(error.contains("share state directory"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_profile_state_child_symlink_escape() {
        use std::os::unix::fs::symlink;

        let base = tempdir().expect("base");
        let outside = tempdir().expect("outside");
        let profile = Profile::from_config(
            base.path(),
            &ProfileConfig {
                id: "isolated".to_string(),
                root: PathBuf::from("."),
                ..ProfileConfig::default()
            },
        )
        .expect("profile");
        std::fs::create_dir_all(profile.state_dir()).expect("profile state");
        std::fs::create_dir_all(profile.sessions_dir().parent().expect("sessions parent"))
            .expect("profile sessions parent");
        symlink(outside.path(), profile.sessions_dir()).expect("sessions symlink");

        let error = profile
            .ensure_state_dirs()
            .expect_err("state child symlink must be rejected")
            .to_string();
        assert!(error.contains("state child escapes"));
    }

    #[cfg(unix)]
    #[test]
    fn state_creation_rechecks_ancestors_after_profile_construction() {
        use std::os::unix::fs::symlink;

        let base = tempdir().expect("base");
        let outside = tempdir().expect("outside");
        let profile = Profile::from_config(
            base.path(),
            &ProfileConfig {
                id: "raced".to_string(),
                root: PathBuf::from("."),
                ..ProfileConfig::default()
            },
        )
        .expect("construct profile before state exists");
        // The project's state directory in the user home is replaced by a link.
        let state = crate::paths::NibPaths::project_state(base.path());
        std::fs::create_dir_all(state.parent().expect("projects")).expect("projects");
        symlink(outside.path(), &state).expect("replace state ancestor");

        assert!(profile.ensure_state_dirs().is_err());
        assert!(!outside.path().join("profiles/raced").exists());
    }
}

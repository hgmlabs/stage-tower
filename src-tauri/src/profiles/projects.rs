use super::{validate, Profile, Server, FILE};
use crate::storage::{Result, Storage};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tauri::State;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: Uuid,
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct Catalog {
    pub projects: Vec<Project>,
    pub servers: Vec<Server>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviousServer {
    id: Uuid,
    profile: Profile,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Stored {
    Current {
        projects: Vec<Project>,
        servers: Vec<Server>,
    },
    Previous(Vec<PreviousServer>),
}

impl From<Stored> for Catalog {
    fn from(stored: Stored) -> Self {
        match stored {
            Stored::Current { projects, servers } => Self { projects, servers },
            Stored::Previous(items) if items.is_empty() => Self::default(),
            Stored::Previous(items) => {
                // Keep the ID stable between reads without rewriting the old file on launch.
                let id = Uuid::from_u128(0x856e56a3_dbe3_4189_8dd3_1a6817b310ec);
                let servers = items
                    .into_iter()
                    .map(|item| Server {
                        id: item.id,
                        profile: item.profile,
                        project_id: id,
                        tags: Vec::new(),
                    })
                    .collect();
                Self {
                    projects: vec![Project {
                        id,
                        name: "Existing servers".into(),
                    }],
                    servers,
                }
            }
        }
    }
}

impl Catalog {
    pub(super) fn load(storage: &Storage) -> Result<Self> {
        let catalog: Self = storage.read(FILE)?;
        catalog.validate()?;
        Ok(catalog)
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for project in &self.projects {
            let name = &project.name;
            if name.trim() != name
                || name.is_empty()
                || name.chars().count() > 80
                || name.contains(char::is_control)
            {
                return Err("Enter a project name of 1 to 80 characters.".into());
            }
            if !ids.insert(project.id) || !names.insert(name.to_lowercase()) {
                return Err("A project with this name already exists.".into());
            }
        }
        if self
            .servers
            .iter()
            .any(|server| !ids.contains(&server.project_id))
        {
            return Err("Choose an existing project.".into());
        }
        validate(&self.servers)
    }

    pub(super) fn change<T>(
        storage: &Storage,
        update: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        storage.change(FILE, |catalog: &mut Self| {
            catalog.validate()?;
            let result = update(catalog)?;
            catalog.validate()?;
            Ok(result)
        })
    }

    pub(super) fn rename(storage: &Storage, id: Uuid, name: String) -> Result<Project> {
        Self::change(storage, |catalog| {
            let project = catalog
                .projects
                .iter_mut()
                .find(|project| project.id == id)
                .ok_or("Project no longer exists.")?;
            project.name = name.trim().to_owned();
            Ok(project.clone())
        })
    }

    pub(super) fn remove(storage: &Storage, id: Uuid) -> Result<()> {
        Self::change(storage, |catalog| {
            if catalog.servers.iter().any(|server| server.project_id == id) {
                return Err("Move all servers out of this project before removing it.".into());
            }
            let index = catalog
                .projects
                .iter()
                .position(|project| project.id == id)
                .ok_or("Project no longer exists.")?;
            catalog.projects.remove(index);
            Ok(())
        })
    }

    pub(crate) fn create(storage: &Storage, name: String) -> Result<Project> {
        Self::change(storage, |catalog| {
            let project = Project {
                id: Uuid::new_v4(),
                name: name.trim().to_owned(),
            };
            catalog.projects.push(project.clone());
            Ok(project)
        })
    }
}

#[tauri::command]
pub fn add_project(storage: State<'_, Storage>, name: String) -> Result<Project> {
    Catalog::create(&storage, name)
}

#[tauri::command]
pub fn rename_project(storage: State<'_, Storage>, id: Uuid, name: String) -> Result<Project> {
    Catalog::rename(&storage, id, name)
}

#[tauri::command]
pub fn remove_project(storage: State<'_, Storage>, id: Uuid) -> Result<()> {
    Catalog::remove(&storage, id)
}

pub(super) fn validate_tags(tags: &[String]) -> Result<()> {
    if tags.len() > 20 {
        return Err("Use up to 20 tags per server.".into());
    }
    let mut unique = HashSet::new();
    for tag in tags {
        if tag.trim() != tag
            || tag.is_empty()
            || tag.chars().count() > 32
            || tag.contains(',')
            || tag.contains(char::is_control)
        {
            return Err("Use tags of 1 to 32 characters. Separate tags with commas.".into());
        }
        if !unique.insert(tag.to_lowercase()) {
            return Err("Use each tag only once.".into());
        }
    }
    Ok(())
}

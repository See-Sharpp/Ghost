use anyhow::{Context, Result};
use directories::ProjectDirs;
use rand::seq::IndexedRandom;
use serde_json::{Map, Value};
use std::{fs, path::PathBuf};

const STORE_FILE: &str = "store.json";
const TEMP_EXTENSION: &str = "json.tmp";

pub struct Store {
    path: PathBuf,
    data: Map<String, Value>,
}

#[allow(dead_code)]
impl Store {
    pub fn open(qualifier: &str, organization: &str, app: &str) -> Result<Self> {
        let dirs = ProjectDirs::from(qualifier, organization, app)
            .context("could not resolve a home directory")?;
        let dir = dirs.data_dir();
        fs::create_dir_all(dir)?;

        let path = dir.join(STORE_FILE);
        let data = match fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Map::new(),
        };
        Ok(Self { path, data })
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.data.keys()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }

    pub fn get_as<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.data
            .get(key)
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
    }

    pub fn put<T: serde::Serialize>(&mut self, key: &str, value: T) -> Result<()> {
        self.data
            .insert(key.to_string(), serde_json::to_value(value)?);
        self.save()
    }

    pub fn remove(&mut self, key: &str) -> Result<()> {
        self.data.remove(key);
        self.save()
    }

    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension(TEMP_EXTENSION);
        fs::write(&tmp, serde_json::to_string_pretty(&self.data)?)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn get_or_create(&mut self) -> Vec<String> {
        let key: &str = "five_words";

        if let Some(words) = self.get_as::<Vec<String>>(key) {
            return words;
        }

        let fresh: Vec<String> = Self::pick_unique(5).into_iter().map(String::from).collect();
        let _ = self.put(key, &fresh);
        fresh
    }

    fn words() -> Vec<&'static str> {
        static WORDS_RAW: &str = include_str!("english.txt");
        WORDS_RAW
            .lines()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .collect()
    }

    pub fn pick_unique(n: usize) -> Vec<&'static str> {
        let list = Self::words();
        let mut rng = rand::rng();
        list.sample(&mut rng, n).copied().collect()
    }
}

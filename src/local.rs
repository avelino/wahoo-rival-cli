//! The settings file. It is the source of truth that `config sync` applies.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde::Deserialize;
use toml_edit::{DocumentMut, Item, TableLike, Value};

use crate::config::{Accent, Change, Face, LightMode, Widget};

/// Every key is optional. A missing one is left alone on the watch.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    watch_face: Option<Face>,
    accent_color: Option<Accent>,
    light_mode: Option<LightMode>,
    notification_badge: Option<bool>,
    #[serde(default)]
    widgets: BTreeMap<Widget, bool>,
}

pub fn path() -> Result<PathBuf> {
    let home = std::env::home_dir().context("the home directory is unknown")?;
    Ok(home.join(".config/wahoo-rival.toml"))
}

pub fn load(path: &Path) -> Result<Vec<Change>> {
    let text = match std::fs::read_to_string(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => bail!(
            "{} does not exist, create it with `config pull`",
            path.display()
        ),
        text => text.with_context(|| format!("could not read {}", path.display()))?,
    };
    parse(&text).with_context(|| format!("invalid settings in {}", path.display()))
}

/// Updates the keys of `changes` and keeps the rest of the file as it is.
pub fn save(path: &Path, changes: &[Change]) -> Result<()> {
    let text = match std::fs::read_to_string(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        text => text.with_context(|| format!("could not read {}", path.display()))?,
    };
    let edited =
        edit(&text, changes).with_context(|| format!("invalid settings in {}", path.display()))?;
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("could not create {}", directory.display()))?;
    }
    replace(path, &edited).with_context(|| format!("could not write {}", path.display()))
}

/// Swaps the file in one step, so a failed write cannot empty it.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    // Follow the symlink of people who keep dotfiles elsewhere.
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let temporary = target.with_extension(format!("toml.{}.tmp", std::process::id()));
    let write = || {
        std::fs::write(&temporary, text)?;
        if let Ok(metadata) = std::fs::metadata(&target) {
            std::fs::set_permissions(&temporary, metadata.permissions())?;
        }
        std::fs::rename(&temporary, &target)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// Settings of the file that a `pull` did not refresh.
pub fn kept(file: &[Change], watch: &[Change]) -> Vec<Change> {
    let stale = file.iter().filter(|change| !watch.contains(change));
    stale.copied().collect()
}

/// A new settings file with only these changes.
pub fn render(changes: &[Change]) -> Result<String> {
    edit("", changes)
}

fn parse(text: &str) -> Result<Vec<Change>> {
    let document: Document = toml_edit::de::from_str(text)?;
    let widgets = document.widgets.into_iter();
    Ok([
        document.watch_face.map(Change::Face),
        document.accent_color.map(Change::Accent),
        document.light_mode.map(Change::LightMode),
        document.notification_badge.map(Change::Badge),
    ]
    .into_iter()
    .flatten()
    .chain(widgets.map(|(widget, on)| Change::Widget(widget, on)))
    .collect())
}

fn edit(text: &str, changes: &[Change]) -> Result<String> {
    // Never write on top of a file that `sync` would refuse.
    parse(text)?;
    let mut document: DocumentMut = text.parse()?;
    for change in changes {
        let root = document.as_table_mut();
        match *change {
            Change::Face(face) => put(root, "watch_face", name(face)),
            Change::Accent(accent) => put(root, "accent_color", name(accent)),
            Change::LightMode(mode) => put(root, "light_mode", name(mode)),
            Change::Badge(on) => put(root, "notification_badge", on),
            Change::Widget(widget, on) => {
                let widgets = root.entry("widgets").or_insert_with(toml_edit::table);
                let widgets = widgets
                    .as_table_like_mut()
                    .context("`widgets` is not a table")?;
                put(widgets, &name(widget), on);
            }
        }
    }
    Ok(document.to_string())
}

/// The spelling of the command line, which serde shares.
fn name(variant: impl ValueEnum) -> String {
    variant
        .to_possible_value()
        .map(|value| value.get_name().to_string())
        .unwrap_or_default()
}

/// Sets a key and keeps the comment next to it.
fn put(table: &mut dyn TableLike, key: &str, value: impl Into<Value>) {
    let mut value = value.into();
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_the_keys_present() {
        let text = "accent_color = \"red\"\n[widgets]\nheart-rate = true\n";
        let expected = [
            Change::Accent(Accent::Red),
            Change::Widget(Widget::HeartRate, true),
        ];
        assert_eq!(parse(text).expect("changes"), expected);
        assert!(parse("").expect("empty").is_empty());
    }

    #[test]
    fn rejects_typos() {
        for text in [
            "acent_color = \"red\"",
            "accent_color = \"pink\"",
            "[widgets]\nstep = true",
            "notification_badge = 1",
            "watch_face",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn edits_keep_comments_and_other_keys() {
        let text = "# mine\naccent_color = \"red\" # race day\nlight_mode = \"on\"\n";
        let changes = [
            Change::Accent(Accent::Blue),
            Change::Widget(Widget::WorldClock, true),
        ];
        let expected = "# mine\naccent_color = \"blue\" # race day\nlight_mode = \"on\"\n\n[widgets]\nworld-clock = true\n";
        assert_eq!(edit(text, &changes).expect("text"), expected);
        assert!(edit("widgets = 1", &changes).is_err());
    }

    #[test]
    fn every_change_round_trips() {
        let changes = [
            Change::Face(Face::UtilityDigital),
            Change::Accent(Accent::Gray),
            Change::LightMode(LightMode::Off),
            Change::Badge(true),
            Change::Widget(Widget::WorldClock, false),
            Change::Widget(Widget::Battery, true),
        ];
        let text = edit("", &changes).expect("text");
        assert_eq!(parse(&text).expect("changes"), changes);
    }

    #[test]
    fn saves_and_loads_a_new_file() {
        let directory = std::env::temp_dir().join(format!("wahoo-rival-{}", std::process::id()));
        let path = directory.join("nested/settings.toml");
        let missing = load(&path).expect_err("missing").to_string();
        assert!(missing.contains("config pull"), "{missing}");
        save(&path, &[Change::Badge(true)]).expect("create");
        save(&path, &[Change::Accent(Accent::Red)]).expect("update");
        let changes = load(&path).expect("changes");
        std::fs::remove_dir_all(&directory).expect("cleanup");
        assert_eq!(changes, [Change::Accent(Accent::Red), Change::Badge(true)]);
    }

    #[cfg(unix)]
    #[test]
    fn save_replaces_the_target_of_a_symlink() {
        use std::os::unix::fs::MetadataExt;

        let directory =
            std::env::temp_dir().join(format!("wahoo-rival-link-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("directory");
        let (target, link) = (directory.join("dotfile.toml"), directory.join("link.toml"));
        std::fs::write(&target, "# mine\n").expect("target");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        let before = std::fs::metadata(&target).expect("metadata").ino();
        save(&link, &[Change::Badge(true)]).expect("save");
        let after = std::fs::metadata(&target).expect("metadata").ino();
        let is_link = std::fs::symlink_metadata(&link).expect("link").is_symlink();
        let files = std::fs::read_dir(&directory).expect("list").count();
        let text = std::fs::read_to_string(&target).expect("text");
        std::fs::remove_dir_all(&directory).expect("cleanup");
        assert!(is_link);
        assert_ne!(before, after, "the file is replaced, not truncated");
        assert_eq!(files, 2, "no temporary file is left");
        assert!(text.contains("# mine") && text.contains("notification_badge = true"));
    }

    #[test]
    fn kept_lists_what_the_watch_did_not_report() {
        let file = [Change::LightMode(LightMode::Auto), Change::Badge(true)];
        let watch = [Change::Badge(true), Change::Accent(Accent::Red)];
        assert_eq!(kept(&file, &watch), [Change::LightMode(LightMode::Auto)]);
    }
}

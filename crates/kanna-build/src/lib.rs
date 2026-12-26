use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub mod tags;

pub const DEFAULT_INSTANCE: &str = "default";

pub const SOCKET: &str = "kanna.sock";

pub const OWN_SOCKET: &str = "kanna.own.sock";

pub fn instance_socket(folder: &Path) -> PathBuf {
    own_socket(&folder.join(SOCKET))
}

pub fn own_socket(socket: &Path) -> PathBuf {
    match std::fs::symlink_metadata(socket) {
        Ok(meta) if meta.file_type().is_symlink() => socket.with_file_name(OWN_SOCKET),
        _ => socket.to_path_buf(),
    }
}

pub const RECORD: &str = "instance.json";

pub const DAEMON: &str = "kanna-daemon";

pub const VERSION: &str = env!("KANNA_BUILD_VERSION");

pub const PROTOCOL: u32 = 6;

pub fn commit() -> &'static str {
    static READ: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let baked = env!("KANNA_BUILD_COMMIT");
    if !baked.is_empty() {
        return baked;
    }
    READ.get_or_init(|| head(Path::new(env!("KANNA_BUILD_CHECKOUT"))).unwrap_or_else(|| "unknown".into()))
}

fn head(checkout: &Path) -> Option<String> {
    let out = std::process::Command::new("git").arg("-C").arg(checkout).args(["rev-parse", "--short=12", "HEAD"]).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").stdin(std::process::Stdio::null()).output().ok()?;
    let commit = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !commit.is_empty()).then_some(commit)
}

pub const CLOUD: &str = env!("KANNA_BUILD_CLOUD");

pub fn build_id(binary: &Path) -> Option<String> {
    let mut file = std::fs::File::open(binary).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return None,
        }
    }
    Some(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn own_build_id() -> Option<String> {
    build_id(&std::env::current_exe().ok()?)
}

pub fn sibling_daemon_build_id() -> Option<String> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    build_id(&exe.parent()?.join(DAEMON))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Production,
    Staging,
    Dev,
}

impl Channel {
    pub const ALL: [Channel; 3] = [Channel::Production, Channel::Staging, Channel::Dev];

    pub fn parse(id: &str) -> Option<Channel> {
        Channel::ALL.into_iter().find(|c| c.id() == id)
    }

    pub const fn id(self) -> &'static str {
        match self {
            Channel::Production => "production",
            Channel::Staging => "staging",
            Channel::Dev => "dev",
        }
    }

    pub const fn folder(self) -> &'static str {
        match self {
            Channel::Production => "kanna-prod",
            Channel::Staging => "kanna-staging",
            Channel::Dev => "kanna-dev",
        }
    }

    pub const fn bundle_id(self) -> &'static str {
        match self {
            Channel::Production => "dev.kanna.app",
            Channel::Staging => "dev.kanna.app.staging",
            Channel::Dev => "dev.kanna.app.dev",
        }
    }

    pub const fn app_name(self) -> &'static str {
        match self {
            Channel::Production => "Kanna",
            Channel::Staging => "Kanna Staging",
            Channel::Dev => "Kanna Dev",
        }
    }

    pub fn instance_folder(self, name: &str) -> String {
        if name == DEFAULT_INSTANCE {
            self.folder().to_string()
        } else {
            format!("{}-{name}", self.folder())
        }
    }
}

pub fn parse_folder(folder: &str) -> Option<(Channel, String)> {
    Channel::ALL.into_iter().find_map(|channel| {
        if folder == channel.folder() {
            return Some((channel, DEFAULT_INSTANCE.to_string()));
        }
        let name = folder.strip_prefix(channel.folder())?.strip_prefix('-')?;
        valid_instance(name).then(|| (channel, name.to_string()))
    })
}

pub fn valid_instance(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn instance_for_worktree(folder: &str) -> String {
    let name: String = folder.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(32).collect();
    if name.is_empty() || name == DEFAULT_INSTANCE {
        return "worktree".into();
    }
    name
}

#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub channel: Channel,
    pub checkout: PathBuf,
    pub worktree: Option<String>,
}

impl Build {
    pub fn current() -> Build {
        let worktree = env!("KANNA_BUILD_WORKTREE");
        Build {
            channel: Channel::parse(env!("KANNA_BUILD_CHANNEL")).unwrap_or(Channel::Dev),
            checkout: PathBuf::from(env!("KANNA_BUILD_CHECKOUT")),
            worktree: (!worktree.is_empty()).then(|| worktree.to_string()),
        }
    }

    pub fn instance(&self) -> Option<String> {
        match (self.channel, &self.worktree) {
            (Channel::Dev, Some(folder)) => Some(instance_for_worktree(folder)),
            _ => None,
        }
    }

    pub fn default_instance(&self) -> String {
        self.instance().unwrap_or_else(|| DEFAULT_INSTANCE.to_string())
    }

    pub fn app_name(&self) -> String {
        match self.instance() {
            Some(name) => format!("{} {name}", self.channel.app_name()),
            None => self.channel.app_name().to_string(),
        }
    }

    pub fn bundle_id(&self) -> String {
        match self.instance() {
            Some(name) => format!("{}.{}", self.channel.bundle_id(), name.to_ascii_lowercase().replace('_', "-")),
            None => self.channel.bundle_id().to_string(),
        }
    }

    pub fn app(&self) -> Option<PathBuf> {
        (self.channel == Channel::Dev).then(|| self.checkout.join("target/Kanna.app"))
    }

    pub fn instance_folder(&self, support: &Path, name: &str) -> PathBuf {
        support.join(self.channel.instance_folder(name))
    }

    pub fn record(&self, app: Option<&Path>) -> Value {
        json!({
            "channel": self.channel.id(),
            "name": self.app_name(),
            "bundle": self.bundle_id(),
            "checkout": self.checkout,
            "worktree": self.instance().map(|_| &self.checkout),
            "version": VERSION,
            "app": app,
        })
    }

    pub fn refusal(&self, folder: &Path) -> Option<String> {
        let owner = Owner::of(folder)?;
        (owner.bundle != self.bundle_id()).then(|| {
            format!(
                "{} belongs to {}, and {} doesn't open, serve or replace another Kanna's daemon or keeper: unset KANNA_SOCKET and KANNA_STATE_DIR, or start it with scripts/run-kanna.sh",
                folder.display(),
                owner.described(),
                self.app_name()
            )
        })
    }

    pub fn shell(&self) -> String {
        [
            ("channel", self.channel.id().to_string()),
            ("name", self.app_name()),
            ("bundle_id", self.bundle_id()),
            ("instance", self.default_instance()),
            ("folder", self.channel.folder().to_string()),
            ("version", VERSION.to_string()),
            ("commit", commit().to_string()),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
    }
}

pub fn read_record(folder: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(folder.join(RECORD)).ok()?).ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    pub bundle: String,
    pub name: String,
    pub place: Option<String>,
}

impl Owner {
    pub fn of(folder: &Path) -> Option<Owner> {
        let record = read_record(folder)?;
        let text = |key: &str| record[key].as_str().filter(|v| !v.is_empty()).map(String::from);
        let bundle = text("bundle")?;
        Some(Owner { name: text("name").unwrap_or_else(|| bundle.clone()), place: text("app").or_else(|| text("checkout")), bundle })
    }

    pub fn described(&self) -> String {
        match &self.place {
            Some(place) => format!("{} ({place})", self.name),
            None => self.name.clone(),
        }
    }
}

pub fn older(version: &str, than: &str) -> bool {
    match (Version::parse(version), Version::parse(than)) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Identifier {
    Number(u64),
    Text(String),
}

#[derive(PartialEq, Eq)]
struct Version {
    core: [u64; 3],
    pre: Vec<Identifier>,
}

impl Version {
    fn parse(text: &str) -> Option<Version> {
        let (core, pre) = text.split_once('-').map_or((text, None), |(c, p)| (c, Some(p)));
        let numbers: Vec<u64> = core.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let core: [u64; 3] = numbers.try_into().ok()?;
        let pre = pre.map_or(vec![], |p| p.split('.').map(|i| i.parse().map_or_else(|_| Identifier::Text(i.to_string()), Identifier::Number)).collect());
        Some(Version { core, pre })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            (false, false) => self.pre.cmp(&other.pre),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_speaks_the_daemons_protocol() {
        let swift = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/kanna/Sources/KannaMachines/Protocols.swift")).unwrap();
        assert!(swift.contains(&format!("public static let mine = {PROTOCOL}")), "Protocols.swift's mine isn't {PROTOCOL}");
    }

    fn build(channel: Channel, worktree: Option<&str>) -> Build {
        Build { channel, checkout: PathBuf::from("/r/kanna"), worktree: worktree.map(String::from) }
    }

    #[test]
    fn a_build_id_is_the_binarys_sha256() {
        let file = std::env::temp_dir().join(format!("kanna-build-id-{}", std::process::id()));
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(build_id(&file).as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(build_id(&file), None);
    }

    #[test]
    fn each_channel_is_a_separate_app() {
        let names: Vec<(String, String, String)> = Channel::ALL.iter().map(|c| build(*c, None)).map(|b| (b.app_name(), b.bundle_id(), b.default_instance())).collect();
        assert_eq!(
            names,
            [
                ("Kanna".into(), "dev.kanna.app".into(), "default".into()),
                ("Kanna Staging".into(), "dev.kanna.app.staging".into(), "default".into()),
                ("Kanna Dev".into(), "dev.kanna.app.dev".into(), "default".into()),
            ]
        );
        assert_eq!(build(Channel::Dev, None).app(), Some(PathBuf::from("/r/kanna/target/Kanna.app")));
        assert_eq!(build(Channel::Production, None).app(), None);
    }

    #[test]
    fn a_dev_build_in_a_worktree_is_its_own_app_and_instance() {
        let dev = build(Channel::Dev, Some("task-3F9a_1c2e"));
        assert_eq!(dev.app_name(), "Kanna Dev task-3F9a_1c2e");
        assert_eq!(dev.bundle_id(), "dev.kanna.app.dev.task-3f9a-1c2e");
        assert_eq!(dev.default_instance(), "task-3F9a_1c2e");
        assert_eq!(dev.instance_folder(Path::new("/s"), &dev.default_instance()), PathBuf::from("/s/kanna-dev-task-3F9a_1c2e"));
        let production = build(Channel::Production, Some("task-1"));
        assert_eq!((production.bundle_id().as_str(), production.default_instance().as_str()), ("dev.kanna.app", "default"));
        assert_eq!(dev.record(None)["worktree"], "/r/kanna");
        assert_eq!(production.record(None)["worktree"], Value::Null);
        assert_eq!(instance_for_worktree("my feature.x"), "my-feature-x");
        assert_eq!(instance_for_worktree("default"), "worktree");
        assert_eq!(instance_for_worktree(&"a".repeat(40)).len(), 32);
    }

    #[test]
    fn a_folder_belongs_to_the_kanna_its_record_names() {
        let folder = std::env::temp_dir().join(format!("kanna-build-owner-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let dev = build(Channel::Dev, Some("task-5b95ee09"));
        assert_eq!(dev.refusal(&folder), None);
        std::fs::write(folder.join(RECORD), dev.record(None).to_string()).unwrap();
        assert_eq!(dev.refusal(&folder), None);
        assert_eq!(build(Channel::Dev, Some("task-5b95ee09")).refusal(&folder), None);
        let staging = build(Channel::Staging, None);
        let mut record = staging.record(Some(Path::new("/Applications/Kanna Staging.app")));
        std::fs::write(folder.join(RECORD), record.to_string()).unwrap();
        let refusal = dev.refusal(&folder).unwrap();
        assert!(refusal.contains("belongs to Kanna Staging (/Applications/Kanna Staging.app)") && refusal.contains("Kanna Dev task-5b95ee09 doesn't open"), "{refusal}");
        assert_eq!(staging.refusal(&folder), None);
        assert!(build(Channel::Dev, Some("task-7c01d4aa")).refusal(&folder).is_some());
        assert!(build(Channel::Production, None).refusal(&folder).is_some());
        record["bundle"] = Value::Null;
        std::fs::write(folder.join(RECORD), record.to_string()).unwrap();
        assert_eq!(dev.refusal(&folder), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn versions_order_as_semver() {
        assert!(older("4.1.1", "4.1.2"));
        assert!(older("4.1.2-staging.3", "4.1.2-staging.10"));
        assert!(older("4.1.2-staging.9", "4.1.2"));
        assert!(older("4.1.1-dev", "4.1.2-dev"));
        assert!(!older("4.1.2-dev", "4.1.2-dev"));
        assert!(!older("4.2.0", "4.1.9"));
        assert!(!older("unknown", "4.1.2"));
        assert!(!older("4.1.2", "unknown"));
    }

    #[test]
    fn folders_name_their_channel_and_instance() {
        assert_eq!(parse_folder("kanna-prod"), Some((Channel::Production, "default".into())));
        assert_eq!(parse_folder("kanna-staging-work"), Some((Channel::Staging, "work".into())));
        assert_eq!(parse_folder("kanna-dev-task-3f9a1c2e"), Some((Channel::Dev, "task-3f9a1c2e".into())));
        for other in ["kanna", "Kanna", "kanna-devx", "kanna-dev-bad name", "kanna-dev-", "kanna3"] {
            assert_eq!(parse_folder(other), None, "{other}");
        }
        for channel in Channel::ALL {
            assert_eq!(parse_folder(&channel.instance_folder("x")), Some((channel, "x".into())));
        }
    }
}

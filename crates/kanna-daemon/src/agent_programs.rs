use crate::accounts::private_folder;
use crate::tasks::{planner_script, quote};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const FIND_LIMIT: Duration = Duration::from_secs(20);

const NOT_THERE: i32 = 4;

#[derive(Clone, Default)]
pub struct Lookup {
    env: Vec<(String, Option<String>)>,
}

#[derive(Debug, PartialEq)]
pub struct Program {
    path: PathBuf,
    env: Vec<(OsString, OsString)>,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    There(Program),
    Missing,
    Unsaid(String),
}

impl Program {
    fn read(said: &[u8]) -> Option<Program> {
        let end = said.iter().position(|b| *b == b'\n')?;
        let path = PathBuf::from(OsString::from_vec(said[..end].to_vec()));
        let env = said[end + 1..].split(|b| *b == 0).filter_map(|entry| {
            let at = entry.iter().position(|b| *b == b'=').filter(|at| *at > 0)?;
            Some((OsString::from_vec(entry[..at].to_vec()), OsString::from_vec(entry[at + 1..].to_vec())))
        });
        path.to_string_lossy().contains('/').then(|| Program { path, env: env.collect() })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.path);
        command.env_clear().envs(self.env.iter().map(|(key, value)| (key, value)));
        command
    }
}

impl Lookup {
    pub fn new(env: Vec<(String, Option<String>)>) -> Lookup {
        Lookup { env }
    }

    pub fn find(&self, program: &str, folder: Option<&Path>, limit: Duration) -> Found {
        self.ask(program, folder, limit).unwrap_or_else(Found::Unsaid)
    }

    fn ask(&self, program: &str, folder: Option<&Path>, limit: Duration) -> Result<Found, String> {
        let script = planner_script().ok_or("Kanna's planner script is missing")?;
        let private = private_folder("find")?;
        let said = private.join("found");
        let look = format!("exec {} --has {} {}", quote(&script.to_string_lossy()), quote(program), quote(&said.to_string_lossy()));
        let folder = folder.map(|folder| folder.to_string_lossy().into_owned());
        let ran = kanna_keeper::trial::run(&look, folder.as_deref(), &self.env, limit);
        let read = std::fs::read(&said);
        let _ = std::fs::remove_dir_all(&private);
        match ran?.map(|status| status.shell_status()) {
            None => Err(format!("a terminal here took over {limit:?} to look for it")),
            Some(0) => read.ok().as_deref().and_then(Program::read).map(Found::There).ok_or_else(|| "a terminal here found it but didn't say where".to_string()),
            Some(NOT_THERE) => Ok(Found::Missing),
            Some(status) => Err(format!("a terminal here couldn't look for it: it exited with {status}")),
        }
    }

    pub fn command(&self, program: &str, folder: Option<&Path>) -> Result<Command, String> {
        match self.find(program, folder, FIND_LIMIT) {
            Found::There(found) => Ok(found.command()),
            Found::Missing => Err(format!("{program} isn't installed here: a terminal doesn't find it")),
            Found::Unsaid(why) => Err(format!("can't tell where {program} is: {why}")),
        }
    }

    pub fn command_as_running(&self, program: &str, env: &[String]) -> Result<Command, String> {
        if env.is_empty() || !Path::new(program).is_absolute() {
            let mut command = self.command(program, None)?;
            command.envs(env.iter().filter_map(|entry| entry.split_once('=')));
            return Ok(command);
        }
        let mut command = Command::new(program);
        command.env_clear().envs(env.iter().filter_map(|entry| entry.split_once('=')));
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_terminal_said_is_a_path_then_its_environment() {
        let found = Program::read(b"/opt/bin/claude\nPATH=/opt/bin:/bin\0NOTE=two\nlines=yes\0=odd\0").unwrap();
        assert_eq!(found.path, Path::new("/opt/bin/claude"));
        assert_eq!(found.env, [("PATH".into(), "/opt/bin:/bin".into()), ("NOTE".into(), "two\nlines=yes".into())]);
        assert_eq!(Program::read(b"claude\nPATH=/bin\0"), None, "a shell's own word isn't a program to run");
        assert_eq!(Program::read(b""), None);
    }

    #[test]
    fn a_running_agent_is_run_again_as_the_file_and_environment_it_runs_with() {
        let command = Lookup::default().command_as_running("/opt/bin/claude", &["CLAUDE_CONFIG_DIR=/c".to_string()]).unwrap();
        assert_eq!(command.get_program(), "/opt/bin/claude");
        assert_eq!(command.get_envs().collect::<Vec<_>>(), [("CLAUDE_CONFIG_DIR".as_ref(), Some("/c".as_ref()))]);
    }
}

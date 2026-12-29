use serde::Serialize;
use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
    pub folder: String,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Resolved {
    pub argv: Vec<String>,
    pub folder: PathBuf,
    pub path: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Started {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub folder: String,
    pub life: Life,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Life {
    Running,
    NotStarted { why: String },
    Exited { code: i32 },
    Stopped { why: String },
    Unknown { why: String },
}

impl Invocation {
    pub fn resolve(self) -> Result<Resolved, String> {
        let missing = || format!("The folder {} does not exist", self.folder);
        let folder = std::path::absolute(&self.folder).map_err(|_| missing())?;
        if !folder.is_dir() {
            return Err(missing());
        }
        let path = super::path_with_command();
        let search = path
            .clone()
            .map(OsString::from)
            .or_else(|| std::env::var_os("PATH"));
        let found = which::which_in(&self.program, search, &folder).map_err(|_| {
            if self.program.contains('/') {
                format!("{} is not a program that can be run", self.program)
            } else {
                format!("No program named {} is on your PATH", self.program)
            }
        })?;
        let found = found
            .into_os_string()
            .into_string()
            .map_err(|_| "Executable path is not UTF-8")?;
        let mut argv = vec![found];
        argv.extend(self.args);
        Ok(Resolved { argv, folder, path })
    }
}

use std::ffi::OsString;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
    pub folder: String,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Resolved {
    pub argv: Vec<String>,
    pub folder: String,
    pub path: Option<String>,
}

fn existing_folder(named: &str) -> Result<String, String> {
    std::path::absolute(named)
        .ok()
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| format!("The folder {named} does not exist"))?
        .into_os_string()
        .into_string()
        .map_err(|_| "The folder path is not UTF-8".into())
}

impl Resolved {
    pub fn shell(folder: &str) -> Result<Self, String> {
        Ok(Self {
            argv: Vec::new(),
            folder: existing_folder(folder)?,
            path: super::path_with_command(),
        })
    }
}

impl Invocation {
    pub fn resolve(self) -> Result<Resolved, String> {
        let folder = existing_folder(&self.folder)?;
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

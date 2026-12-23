use std::fmt::Display;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use moldette::config::{Config, Examples, LoadError, Registry, Severity, Specs};

pub(crate) fn specs(path: &Path) -> Result<Specs, ExitCode> {
    config_and_specs(path).map(|(_, specs)| specs)
}

pub(crate) fn config_and_specs(path: &Path) -> Result<(Config, Specs), ExitCode> {
    let name = path.display();
    let config = read(path, Config::from_yaml, Config::from_json)?;
    let report = config.check();
    for diagnostic in report.diagnostics() {
        let severity = match diagnostic.severity() {
            Severity::Error => "error",
            _ => "warning",
        };
        eprintln!("{severity}: {name}: {diagnostic}");
    }
    if report.has_errors() {
        return Err(ExitCode::FAILURE);
    }
    match config.build(&Registry::new()) {
        Ok(specs) => Ok((config, specs)),
        Err(err) => Err(fail(path, &err)),
    }
}

pub(crate) fn examples(path: &Path) -> Result<Examples, ExitCode> {
    read(path, Examples::from_yaml, Examples::from_json)
}

fn read<T>(
    path: &Path,
    from_yaml: fn(&str) -> Result<T, LoadError>,
    from_json: fn(&str) -> Result<T, LoadError>,
) -> Result<T, ExitCode> {
    let text = fs::read_to_string(path).map_err(|err| fail(path, &err))?;
    let is_json = path
        .extension()
        .is_some_and(|extension| extension == "json");
    let read = if is_json { from_json } else { from_yaml };
    read(&text).map_err(|err| fail(path, &err))
}

fn fail(path: &Path, message: &dyn Display) -> ExitCode {
    eprintln!("error: {}: {message}", path.display());
    ExitCode::FAILURE
}

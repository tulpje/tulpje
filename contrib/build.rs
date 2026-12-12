use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

trait RepositoryMetadata {
    fn rev(&self) -> Result<Option<String>, Box<dyn std::error::Error>> {
        Ok(None)
    }
    fn dirty(&self) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(false)
    }

    fn cargo_directives(&self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }
}

struct GitRepository {
    root: PathBuf,
}
impl RepositoryMetadata for GitRepository {
    fn rev(&self) -> Result<Option<String>, Box<dyn std::error::Error>> {
        Ok(Some(check_output("git", &["rev-parse", "HEAD"])?))
    }

    fn dirty(&self) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(!check_output("git", &["status", "--porcelain"])?.is_empty())
    }

    fn cargo_directives(&self) -> Result<(), Box<dyn std::error::Error>> {
        println!(
            "cargo::rerun-if-changed={}",
            self.root.join(".git/HEAD").display()
        );

        let head_ref = check_output("git", &["symbolic-ref", "HEAD"])?;
        println!(
            "cargo::rerun-if-changed={}",
            self.root.join(".git").join(head_ref).display()
        );

        Ok(())
    }
}

struct JujutsuRepository {
    root: PathBuf,
}
impl RepositoryMetadata for JujutsuRepository {
    fn rev(&self) -> Result<Option<String>, Box<dyn std::error::Error>> {
        Ok(Some(check_output(
            "jj",
            &[
                "log",
                "--no-graph",
                "--color=never",
                "--template=self.change_id()",
                "--revision=@",
            ],
        )?))
    }

    fn cargo_directives(&self) -> Result<(), Box<dyn std::error::Error>> {
        println!(
            "cargo::rerun-if-changed={}",
            self.root.join(".jj/working_copy/tree_state").display()
        );

        Ok(())
    }
}

struct UnknownRepository;
impl RepositoryMetadata for UnknownRepository {}

fn repository_from_path(path: &Path) -> Box<dyn RepositoryMetadata> {
    if let Ok(root) = check_output("jj", &["root", "--repository", &path.to_string_lossy()]) {
        Box::new(JujutsuRepository {
            root: PathBuf::from(root.trim()),
        })
    } else if let Ok(root) = check_output(
        "git",
        &[
            "-C",
            &path.to_string_lossy(),
            "rev-parse",
            "--show-toplevel",
        ],
    ) {
        Box::new(GitRepository {
            root: PathBuf::from(root.trim()),
        })
    } else {
        Box::new(UnknownRepository)
    }
}

fn check_output(prog: &str, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let result = Command::new(prog).args(args).output()?;
    if !result.status.success() {
        return Err(format!(
            "command `{args:?}` exited unsuccesfully ({})",
            result
                .status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "??".to_string()),
        )
        .into());
    }

    Ok(String::from_utf8(result.stdout)?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=../../contrib/build.rs");

    // sqlx migrations in tulpje-handler
    if env::var("CARGO_PKG_NAME").is_ok_and(|name| name == "tulpje-handler") {
        println!("cargo::rerun-if-changed=../../migrations");
    }

    let repo = repository_from_path(Path::new("../../"));
    repo.cargo_directives()?;

    if env::var("TULPJE_VERSION_EXTRA").is_err()
        && let Some(rev) = repo.rev()?
    {
        println!(
            "cargo::rustc-env=TULPJE_VERSION_EXTRA={}{}",
            &rev[..7],
            if repo.dirty()? { "-dirty" } else { "" }
        );
    }

    Ok(())
}

//! Finds identical files. It only reports them: which copy to keep is for the user to say.
use crate::plan::Control;
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

pub fn find(paths: &[PathBuf], control: &Control) -> Result<Vec<Vec<PathBuf>>> {
    let mut by_size: BTreeMap<u64, Vec<&PathBuf>> = BTreeMap::new();
    for path in paths {
        let size = path.metadata().with_context(|| format!("cannot read {}", path.display()))?.len();
        by_size.entry(size).or_default().push(path);
    }
    // only files of the same size can be identical: the others are never read
    let candidates: Vec<&PathBuf> = by_size.into_values().filter(|group| group.len() > 1).flatten().collect();
    let hashed: Vec<([u8; 16], &PathBuf)> = candidates
        .into_par_iter()
        .filter(|_| !control.is_cancelled())
        .map(|path| Ok((hash(path)?, path)))
        .collect::<Result<_>>()?;
    let mut groups: BTreeMap<[u8; 16], Vec<PathBuf>> = BTreeMap::new();
    for (hash, path) in hashed {
        groups.entry(hash).or_default().push(path.clone());
    }
    let mut groups: Vec<Vec<PathBuf>> = groups.into_values().filter(|group| group.len() > 1).collect();
    groups.sort();
    Ok(groups)
}

fn hash(path: &Path) -> Result<[u8; 16]> {
    let mut context = md5::Context::new();
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    io::copy(&mut BufReader::new(file), &mut context)?;
    Ok(context.finalize().0)
}

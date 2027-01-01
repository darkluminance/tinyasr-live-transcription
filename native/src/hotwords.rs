use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

fn path() -> Result<PathBuf, String> {
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing local app folder")?)
        .join("Soundline");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root.join("hotwords.txt"))
}

// The decoder opens this path for every clip, including when the list is empty.
pub fn worker_path() -> Result<PathBuf, String> {
    let file = path()?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(|e| format!("Cannot open hotwords: {e}"))?;
    Ok(file)
}

pub fn load() -> Result<String, String> {
    fs::read_to_string(worker_path()?).map_err(|e| format!("Cannot read hotwords: {e}"))
}

pub fn save(text: &str) -> Result<(), String> {
    write_list(&path()?, text)
}

pub fn write_list(file: &Path, text: &str) -> Result<(), String> {
    let mut words = Vec::new();
    for word in text.lines().map(str::trim).filter(|w| !w.is_empty()) {
        if word.chars().any(char::is_control) {
            return Err("Remove tabs and other control characters.".into());
        }
        if word.chars().count() > 64 {
            return Err("Keep each entry to 64 characters or fewer.".into());
        }
        if !words.contains(&word) {
            words.push(word);
        }
        if words.len() > 64 {
            return Err("Keep up to 64 entries.".into());
        }
    }
    // Replace in one operation so a running decoder never reads a partial save.
    let mut tmp =
        tempfile::NamedTempFile::new_in(file.parent().unwrap()).map_err(|e| e.to_string())?;
    tmp.write_all(words.join("\n").as_bytes())
        .map_err(|e| e.to_string())?;
    tmp.persist(file)
        .map_err(|e| format!("Cannot save hotwords: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_before_replacing_saved_words() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("words.txt");
        write_list(&file, " Renée \r\nNew York\r\n\r\nRenée").unwrap();
        assert!(write_list(&file, &"a".repeat(65)).is_err());
        assert!(write_list(&file, "a\tb").is_err());
        let many = (0..65)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(write_list(&file, &many).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "Renée\nNew York");
        write_list(&file, " ").unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), "");
    }
}

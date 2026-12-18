//! Release hygiene (from `scripts/build-setup.ps1`): nothing of this machine or of the closed-source research in a
//! setup. The scan looks for path-shaped strings and our own names, which compressed bytes can't produce by chance
//! (a bare `J:\` or `.pdb` can, so those aren't searched for), as Latin-1 and as UTF-16 at either alignment.

/// The strings no `<id>-setup.exe` may contain.
pub fn forbidden(setup_id: &str) -> Vec<String> {
    let mut words: Vec<String> = [
        r":\Users\",
        r":\Github\",
        r":\SteamLibrary\",
        r":\cargo-target\",
        "gscode-installer.pdb",
        "gscode_setup.pdb",
        "gscode-setup.pdb",
        "bo3mt_setup.pdb",
        "bo3mt-setup.pdb",
        "poseidon",
        "KingslayerKyle",
        "LinkerDump",
        "Bo3Tools",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    words.push(format!("{setup_id}-setup.pdb"));
    if let Ok(user) = std::env::var("USERNAME")
        && !user.is_empty()
    {
        words.push(format!(r"\{user}\"));
    }
    words
}

/// The words of `forbidden` found in `bytes`, ignoring ASCII case.
pub fn scan(bytes: &[u8], forbidden: &[String]) -> Vec<String> {
    let lower = bytes.to_ascii_lowercase();
    forbidden
        .iter()
        .filter(|word| {
            let latin1 = word.to_ascii_lowercase().into_bytes();
            let utf16: Vec<u8> = latin1.iter().flat_map(|b| [*b, 0]).collect();
            contains(&lower, &latin1) || contains(&lower, &utf16)
        })
        .cloned()
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, _)) = needle.split_first() else { return true };
    let mut at = 0;
    while let Some(i) = haystack[at..].iter().position(|b| *b == first) {
        let start = at + i;
        if haystack[start..].starts_with(needle) {
            return true;
        }
        at = start + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_path_is_found_in_either_encoding() {
        let words = forbidden("apex");
        assert_eq!(scan(br"panicked at C:\USERS\someone\.cargo\x.rs", &words), [r":\Users\"]);
        let wide: Vec<u8> = r"D:\GitHub\apex".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut odd = vec![0x41];
        odd.extend_from_slice(&wide);
        assert_eq!(scan(&odd, &words), [r":\Github\"]);
        assert_eq!(scan(b"apex-setup.pdb", &words), ["apex-setup.pdb"]);
    }

    #[test]
    fn clean_bytes_pass() {
        assert!(
            scan(b"MZ\x90\0 This program cannot be run in DOS mode. whoami.pdb J:\\", &forbidden("apex")).is_empty()
        );
    }
}

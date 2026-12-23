use std::io;

const SIGNATURE: u32 = 0x55aa1234;
const HEADER_LEN: usize = 28;
// The files are in the .vpk itself, instead of in numbered ones next to it
const SAME_FILE: u16 = 0x7fff;
const ENTRY_END: u16 = 0xffff;

pub struct NewFile {
    // Without the extension
    pub path: String,
    pub extension: String,
    pub contents: Vec<u8>,
}

// Adds files to a compiled CS2 map. None of the extensions can be in it yet.
pub fn add_files(vpk: &[u8], files: &[NewFile]) -> io::Result<Vec<u8>> {
    let broken = || io::Error::new(io::ErrorKind::InvalidData, "the compiled map isn't a .vpk that files can be added to");
    let number = |index: usize| vpk.get(index * 4..index * 4 + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    if number(0) != Some(SIGNATURE) || number(1) != Some(2) {
        return Err(broken());
    }
    let tree_len = number(2).ok_or_else(broken)? as usize;
    let data_len = number(3).ok_or_else(broken)? as usize;
    let tree = vpk.get(HEADER_LEN..HEADER_LEN + tree_len).ok_or_else(broken)?;
    let data = vpk.get(HEADER_LEN + tree_len..HEADER_LEN + tree_len + data_len).ok_or_else(broken)?;

    // The list of files is by extension, then folder, then name. An empty name ends each of them.
    let mut tree = tree.strip_suffix(&[0]).ok_or_else(broken)?.to_vec();
    let mut data = data.to_vec();
    for file in files {
        let (folder, name) = file.path.rsplit_once('/').ok_or_else(broken)?;
        for text in [&file.extension, folder, name] {
            tree.extend(text.as_bytes());
            tree.push(0);
        }
        tree.extend(crc32fast::hash(&file.contents).to_le_bytes());
        tree.extend(0u16.to_le_bytes());
        tree.extend(SAME_FILE.to_le_bytes());
        tree.extend((data.len() as u32).to_le_bytes());
        tree.extend((file.contents.len() as u32).to_le_bytes());
        tree.extend(ENTRY_END.to_le_bytes());
        tree.extend([0, 0]);
        data.extend(&file.contents);
    }
    tree.push(0);

    // The three zeros leave out the optional checksums and signature, which wouldn't match any more
    let header = [SIGNATURE, 2, tree.len() as u32, data.len() as u32, 0, 0, 0];
    let mut out: Vec<u8> = header.iter().flat_map(|n| n.to_le_bytes()).collect();
    out.extend(tree);
    out.extend(data);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_file(path: &str, extension: &str, contents: &[u8]) -> NewFile {
        NewFile { path: path.into(), extension: extension.into(), contents: contents.to_vec() }
    }

    fn empty_vpk() -> Vec<u8> {
        let header = [SIGNATURE, 2, 1, 0, 0, 0, 0];
        header.iter().flat_map(|n| n.to_le_bytes()).chain([0]).collect()
    }

    fn read(vpk: &[u8]) -> Vec<(String, Vec<u8>)> {
        let number = |at: usize| u32::from_le_bytes(vpk[at..at + 4].try_into().unwrap()) as usize;
        let data = HEADER_LEN + number(8);
        assert_eq!(vpk.len(), data + number(12));
        let mut at = HEADER_LEN;
        let mut text = |skip: usize| {
            at += skip;
            let start = at;
            at += vpk[at..].iter().position(|b| *b == 0).unwrap() + 1;
            (String::from_utf8(vpk[start..at - 1].to_vec()).unwrap(), at)
        };
        let mut files = vec![];
        loop {
            let (extension, end) = text(0);
            if extension.is_empty() {
                assert_eq!(end, data);
                return files;
            }
            loop {
                let (folder, _) = text(0);
                if folder.is_empty() { break }
                let (mut name, mut entry) = text(0);
                while !name.is_empty() {
                    let start = data + number(entry + 8);
                    let contents = vpk[start..start + number(entry + 12)].to_vec();
                    assert_eq!(number(entry), crc32fast::hash(&contents) as usize);
                    files.push((format!("{folder}/{name}.{extension}"), contents));
                    (name, entry) = text(18);
                }
            }
        }
    }

    #[test]
    fn added_files_come_after_the_ones_in_the_map() {
        let map = add_files(&empty_vpk(), &[new_file("maps/kz", "vmap_c", b"map")]).unwrap();
        let mut signed = map.clone();
        signed.extend(b"checksums");
        let vpk = add_files(&signed, &[new_file("maps/scripts/a", "vjs_c", b"script"), new_file("panorama/b", "vxml_c", b"")]).unwrap();
        let expected = [("maps/kz.vmap_c", &b"map"[..]), ("maps/scripts/a.vjs_c", b"script"), ("panorama/b.vxml_c", b"")];
        assert_eq!(read(&vpk), expected.map(|(path, contents)| (path.to_string(), contents.to_vec())));
    }

    #[test]
    fn broken_maps_are_errors() {
        let vpk = empty_vpk();
        for bad in [&b""[..], b"not a map at all, but long enough", &vpk[..HEADER_LEN]] {
            assert!(add_files(bad, &[]).is_err());
        }
    }
}

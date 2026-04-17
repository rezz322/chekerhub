use std::fs::File;
use std::io::{BufRead, BufReader};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImportMapping {
    pub login_index: usize,
    pub password_index: usize,
    pub other_indices: std::collections::HashMap<String, usize>,
}

pub struct Importer;

impl Importer {
    pub fn parse_file(
        path: &str,
        delimiter: &str,
        mapping: &ImportMapping,
    ) -> Result<Vec<(String, String)>> {
        use std::io::Read;
        let mut file = File::open(path)?;
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)?;

        if buffer.is_empty() {
            return Ok(Vec::new());
        }

        // --- Improved Encoding Detection ---
        
        // 1. Remove UTF-8 BOM if present
        let buffer_to_decode = if buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
            &buffer[3..]
        } else {
            &buffer[..]
        };

        // 2. Try UTF-8 first (strictly)
        let (utf8_res, _encoding, malformed) = encoding_rs::UTF_8.decode(buffer_to_decode);
        
        let content = if !malformed {
            // It's valid UTF-8, use it.
            utf8_res.into_owned()
        } else {
            // It's NOT valid UTF-8. Fallback to Windows-1251.
            let (res_1251, _, _) = encoding_rs::WINDOWS_1251.decode(buffer_to_decode);
            
            // Heuristic Check: Did we just decode UTF-8 bytes as 1251?
            // If the 1251 result has many 'Р' (capital R in Russian) but the original bytes 
            // had many 0xD0 (common UTF-8 Russian start byte), it's probably UTF-8 with some small error.
            let r_count = res_1251.chars().filter(|&c| c == 'Р').count();
            let d0_count = buffer_to_decode.iter().filter(|&&b| b == 0xD0).count();
            
            if r_count > 2 && d0_count >= r_count {
                // This looks like we mis-decoded UTF-8 bits as 1251
                // Use lossy UTF-8 instead
                String::from_utf8_lossy(buffer_to_decode).into_owned()
            } else {
                res_1251.into_owned()
            }
        };

        let mut results = Vec::new();

        for line in content.lines() {
            if line.trim().is_empty() { continue; }
            let parts: Vec<&str> = line.split(delimiter).collect();

            if parts.len() >= 2 {
                // Smart Split: Take the last two items and clean them
                let password = parts.last().unwrap().trim().to_string();
                let mut login = parts[parts.len() - 2].trim().to_string();
                
                if login.contains(' ') {
                    login = login.split_whitespace().last().unwrap_or("").to_string();
                }
                let login = login.trim_start_matches("http://")
                                 .trim_start_matches("https://")
                                 .trim_start_matches("//")
                                 .to_string();

                results.push((login, password));
            } else if parts.len() > mapping.login_index && parts.len() > mapping.password_index {
                // Fallback to index-based mapping if available
                let login = parts[mapping.login_index].trim().to_string();
                let password = parts[mapping.password_index].trim().to_string();
                results.push((login, password));
            }
        }

        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_parse_file() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "user1:pass1:email1").unwrap();
        writeln!(file, "user2:pass2:email2").unwrap();

        let mapping = ImportMapping {
            login_index: 0,
            password_index: 1,
            other_indices: std::collections::HashMap::new(),
        };

        let result = Importer::parse_file(file.path().to_str().unwrap(), ":", &mapping).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].0, "user1");
        assert_eq!(result[1].1, "pass2");
    }
}

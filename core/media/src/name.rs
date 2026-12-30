/// Longest file name, in characters, before the extension.
const MAX_CHARS: usize = 100;

/// A safe file name, without extension, from a page's title. The page
/// chooses the title, so only letters, digits and a few plain signs stay;
/// `None` when nothing is left.
pub fn file_stem(title: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = 0;
    for c in title.chars() {
        let c = if c.is_alphanumeric() || "-_()'".contains(c) {
            c
        } else {
            ' '
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if chars == MAX_CHARS {
            break;
        }
        out.push(c);
        chars += 1;
    }
    let out = out.trim_end();
    (!out.is_empty()).then(|| out.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_plain_name() {
        assert_eq!(
            file_stem("../../etc/pass\u{202E}wd | Site").as_deref(),
            Some("etc pass wd Site")
        );
        assert_eq!(
            file_stem("Hà Nội: phố cổ").as_deref(),
            Some("Hà Nội phố cổ")
        );
        assert_eq!(file_stem(" ./\\ "), None);
        assert_eq!(file_stem(&"a".repeat(500)).map(|s| s.len()), Some(100));
    }
}

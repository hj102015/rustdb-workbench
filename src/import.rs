//! Streaming CSV / Excel source for the data import wizard.
//!
//! CSV is read incrementally so large files can be sent to the JDBC bridge in
//! batches without holding the whole file in memory. Excel/ODS sheets are loaded
//! by `calamine` (necessarily in memory) but are still converted row by row, so
//! only one batch of strings is alive at a time instead of a second full copy of
//! the sheet.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use calamine::{Data, Range, Reader, open_workbook_auto};
use csv::{ByteRecord, ReaderBuilder};
use encoding_rs::{Encoding, GB18030, UTF_8};

pub type Row = Vec<Option<String>>;

enum Source {
    Csv {
        reader: csv::Reader<BufReader<File>>,
        encoding: &'static Encoding,
        strip_bom: bool,
    },
    /// A worksheet plus the next row to convert; cells are converted lazily so the
    /// sheet is not duplicated as owned strings.
    Sheet { range: Range<Data>, row: usize },
}

pub struct ImportSource {
    pub path: String,
    pub file_name: String,
    pub sheets: Vec<String>,
    pub sheet: String,
    pub delimiter: u8,
    pub has_header: bool,
    pub encoding_label: String,
    pub headers: Vec<String>,
    pub preview: Vec<Row>,
    buffer: VecDeque<Row>,
    source: Source,
    exhausted: bool,
    /// Number of physical rows consumed, used to point at the offending line.
    rows_read: u64,
}

impl ImportSource {
    pub fn load(path: &Path, has_header: bool, sheet: Option<&str>) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "import".into());
        if matches!(ext.as_str(), "xlsx" | "xls" | "xlsb" | "ods") {
            return Self::load_workbook(path, file_name, has_header, sheet);
        }
        Self::load_csv(path, file_name, has_header)
    }

    fn load_csv(path: &Path, file_name: String, has_header: bool) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("无法打开文件: {e}"))?;
        let mut prefix = Vec::new();
        (&mut file)
            .take(65536)
            .read_to_end(&mut prefix)
            .map_err(|e| format!("读取文件失败: {e}"))?;
        let encoding = detect_encoding(&prefix);
        let encoding_label = if encoding == UTF_8 {
            "UTF-8"
        } else {
            "GB18030"
        }
        .to_string();
        let delimiter = detect_delimiter(&prefix, encoding);
        let strip_bom = prefix.starts_with(&[0xef, 0xbb, 0xbf]);
        drop(file);

        let file = File::open(path).map_err(|e| format!("无法打开文件: {e}"))?;
        let reader = ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(BufReader::new(file));
        let mut src = Self {
            path: path.to_string_lossy().into_owned(),
            file_name,
            sheets: Vec::new(),
            sheet: String::new(),
            delimiter,
            has_header,
            encoding_label,
            headers: Vec::new(),
            preview: Vec::new(),
            buffer: VecDeque::new(),
            source: Source::Csv {
                reader,
                encoding,
                strip_bom,
            },
            exhausted: false,
            rows_read: 0,
        };
        src.init_headers()?;
        Ok(src)
    }

    fn load_workbook(
        path: &Path,
        file_name: String,
        has_header: bool,
        sheet: Option<&str>,
    ) -> Result<Self, String> {
        let mut workbook =
            open_workbook_auto(path).map_err(|e| format!("无法读取 Excel 文件: {e}"))?;
        let sheets = workbook.sheet_names();
        let selected = sheet
            .filter(|s| sheets.iter().any(|name| name == s))
            .map(|s| s.to_string())
            .or_else(|| sheets.first().cloned())
            .ok_or_else(|| crate::i18n::tr("s0141").to_string())?;
        let range = workbook
            .worksheet_range(&selected)
            .map_err(|e| format!("读取工作表 {selected} 失败: {e}"))?;
        let mut src = Self {
            path: path.to_string_lossy().into_owned(),
            file_name,
            sheets,
            sheet: selected,
            delimiter: b',',
            has_header,
            encoding_label: "Excel".into(),
            headers: Vec::new(),
            preview: Vec::new(),
            buffer: VecDeque::new(),
            source: Source::Sheet { range, row: 0 },
            exhausted: false,
            rows_read: 0,
        };
        src.init_headers()?;
        Ok(src)
    }

    fn init_headers(&mut self) -> Result<(), String> {
        let first = self.read_raw_row()?;
        let mut headers: Vec<String> = match first {
            Some(row) if self.has_header => {
                row.into_iter().map(|v| v.unwrap_or_default()).collect()
            }
            Some(row) => {
                self.buffer.push_back(row.clone());
                (1..=row.len().max(1)).map(|i| format!("列{i}")).collect()
            }
            None => Vec::new(),
        };
        if headers.is_empty() {
            headers.push(crate::i18n::tr("s0142"));
        }
        self.preview = Vec::new();
        while self.preview.len() < 8 {
            if let Some(row) = self.read_raw_row()? {
                self.preview.push(row.clone());
                self.buffer.push_back(row);
            } else {
                break;
            }
        }
        let width = self.preview.iter().map(|r| r.len()).max().unwrap_or(0);
        while headers.len() < width {
            headers.push(crate::i18n::tr_args(
                "s0852",
                &[("arg0", &(headers.len() + 1))],
            ));
        }
        self.headers = headers;
        Ok(())
    }

    fn read_raw_row(&mut self) -> Result<Option<Row>, String> {
        loop {
            let row: Option<Row> = match &mut self.source {
                Source::Csv {
                    reader,
                    encoding,
                    strip_bom,
                } => {
                    let mut rec = ByteRecord::new();
                    match reader.read_byte_record(&mut rec) {
                        Ok(true) => Some(
                            rec.iter()
                                .enumerate()
                                .map(|(i, bytes)| {
                                    let mut bytes = bytes;
                                    if i == 0 && *strip_bom {
                                        *strip_bom = false;
                                        if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
                                            bytes = &bytes[3..];
                                        }
                                    }
                                    let (text, _, _) = encoding.decode(bytes);
                                    Some(text.into_owned())
                                })
                                .collect(),
                        ),
                        Ok(false) => None,
                        // A malformed row must never look like the end of the file,
                        // otherwise the import stops early and still reports success.
                        Err(e) => {
                            return Err(format!(
                                "CSV 第 {} 行解析失败：{e}（请检查引号是否成对；当前按 {} 解码，如有乱码请另存为 UTF-8）",
                                self.rows_read + 1,
                                self.encoding_label
                            ));
                        }
                    }
                }
                Source::Sheet { range, row } => {
                    let (height, width) = range.get_size();
                    if *row >= height {
                        None
                    } else {
                        let r = *row;
                        *row += 1;
                        Some(
                            (0..width)
                                .map(|c| range.get((r, c)).and_then(excel_cell))
                                .collect(),
                        )
                    }
                }
            };
            match row {
                Some(r) => {
                    self.rows_read += 1;
                    if r.iter()
                        .any(|v| v.as_deref().is_some_and(|s| !s.trim().is_empty()))
                    {
                        return Ok(Some(r));
                    }
                }
                None => return Ok(None),
            }
        }
    }

    fn fill(&mut self, target: usize) -> Result<(), String> {
        while self.buffer.len() < target && !self.exhausted {
            match self.read_raw_row()? {
                Some(row) => self.buffer.push_back(row),
                None => self.exhausted = true,
            }
        }
        Ok(())
    }

    /// Pull the next batch of up to `n` data rows (excluding the header).
    pub fn next_batch(&mut self, n: usize) -> Result<Vec<Row>, String> {
        self.fill(n)?;
        Ok((0..n).filter_map(|_| self.buffer.pop_front()).collect())
    }

    pub fn is_done(&self) -> bool {
        self.exhausted && self.buffer.is_empty()
    }
}

fn excel_cell(d: &Data) -> Option<String> {
    match d {
        Data::Empty => None,
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => Some(s.clone()),
        Data::Int(i) => Some(i.to_string()),
        Data::Float(f) => Some(if f.fract() == 0.0 {
            format!("{f:.0}")
        } else {
            f.to_string()
        }),
        Data::Bool(b) => Some(b.to_string()),
        Data::DateTime(dt) => Some(dt.to_string()),
        Data::Error(e) => Some(format!("{e:?}")),
    }
}

fn detect_encoding(prefix: &[u8]) -> &'static Encoding {
    if prefix.starts_with(&[0xef, 0xbb, 0xbf]) {
        return UTF_8;
    }
    match std::str::from_utf8(prefix) {
        Ok(_) => UTF_8,
        Err(e) if e.valid_up_to() + 4 >= prefix.len() => UTF_8,
        Err(_) => GB18030,
    }
}

fn detect_delimiter(prefix: &[u8], encoding: &'static Encoding) -> u8 {
    let (text, _, _) = encoding.decode(prefix);
    let line = text.lines().next().unwrap_or("");
    let mut counts = [0usize; 3];
    let mut in_quote = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quote && chars.peek() == Some(&'"') {
                chars.next();
            } else {
                in_quote = !in_quote;
            }
            continue;
        }
        if in_quote {
            continue;
        }
        match c {
            ',' => counts[0] += 1,
            ';' => counts[1] += 1,
            '\t' => counts[2] += 1,
            _ => {}
        }
    }
    let best = counts.iter().enumerate().max_by_key(|(_, n)| *n);
    match best {
        Some((0, n)) if *n > 0 => b',',
        Some((1, n)) if *n > 0 => b';',
        Some((2, n)) if *n > 0 => b'\t',
        _ => b',',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_csv(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("rwb-import-{}-{name}", std::process::id()));
        let mut f = File::create(&path).unwrap();
        f.write_all(bytes).unwrap();
        path
    }

    #[test]
    fn parses_utf8_bom_csv_with_semicolon_delimiter() {
        let path = temp_csv(
            "semi.csv",
            b"\xef\xbb\xbfid;name;note\n1;Alice;\"a;b\"\n2;Bob;\n",
        );
        let mut src = ImportSource::load(&path, true, None).unwrap();
        assert_eq!(src.headers, vec!["id", "name", "note"]);
        assert_eq!(src.delimiter, b';');
        assert_eq!(src.encoding_label, "UTF-8");
        assert_eq!(src.preview.len(), 2);
        assert_eq!(src.preview[0][2].as_deref(), Some("a;b"));
        assert_eq!(src.next_batch(2).unwrap(), src.preview);
        assert!(src.next_batch(2).unwrap().is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn parses_gb18030_csv_and_generated_headers() {
        // GB18030 encoding of "姓名"
        let name_bytes = GB18030.encode("姓名").0;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"id,");
        bytes.extend_from_slice(&name_bytes);
        bytes.extend_from_slice(b"\n1,");
        bytes.extend_from_slice(&GB18030.encode("张三").0);
        bytes.extend_from_slice(b"\n");
        let path = temp_csv("gbk.csv", &bytes);
        let src = ImportSource::load(&path, true, None).unwrap();
        assert_eq!(src.encoding_label, "GB18030");
        assert_eq!(src.headers, vec!["id", "姓名"]);
        assert_eq!(src.preview[0][1].as_deref(), Some("张三"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn no_header_generates_column_names() {
        let path = temp_csv("nohdr.csv", b"10,foo\n20,bar\n");
        let mut src = ImportSource::load(&path, false, None).unwrap();
        assert_eq!(src.headers, vec!["列1", "列2"]);
        assert_eq!(src.next_batch(1).unwrap()[0][0].as_deref(), Some("10"));
        assert_eq!(src.next_batch(1).unwrap()[0][1].as_deref(), Some("bar"));
        let _ = std::fs::remove_file(&path);
    }
}

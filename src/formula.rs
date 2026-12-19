use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const DIRECTORY: &str = "Formula";
const EXTENSION: &str = "rb";
const TAG_KEY: &str = "tag";
const REVISION_KEY: &str = "revision";

pub struct Formula {
	path: PathBuf,
}

impl Formula {
	pub fn path(&self) -> &Path {
		&self.path
	}

	pub fn name(&self) -> String {
		format!("{DIRECTORY}/{}", self.path.file_name().unwrap_or_default().to_string_lossy())
	}

	pub fn ensure_pinnable(&self) -> Result<()> {
		pin(&self.read()?, "", "").map(drop).with_context(|| format!("{} cannot be pinned", self.name()))
	}

	pub fn pin(&self, tag: &str, revision: &str) -> Result<()> {
		let pinned = pin(&self.read()?, tag, revision).with_context(|| format!("{} cannot be pinned", self.name()))?;

		fs::write(&self.path, pinned).with_context(|| format!("failed to write {}", self.path.display()))
	}

	fn read(&self) -> Result<String> {
		fs::read_to_string(&self.path).with_context(|| format!("failed to read {}", self.path.display()))
	}
}

pub fn discover(directory: &Path) -> Vec<Formula> {
	let Ok(entries) = fs::read_dir(directory.join(DIRECTORY)) else { return Vec::new() };

	let mut formulas: Vec<_> = entries
		.filter_map(Result::ok)
		.map(|entry| entry.path())
		.filter(|path| path.is_file() && path.extension().is_some_and(|extension| extension == EXTENSION))
		.map(|path| Formula { path })
		.collect();
	formulas.sort_by(|left, right| left.path.cmp(&right.path));

	formulas
}

fn pin(source: &str, tag: &str, revision: &str) -> Result<String> {
	let mut fields = [(only_field(source, TAG_KEY)?, tag), (only_field(source, REVISION_KEY)?, revision)];
	fields.sort_by_key(|(span, _)| span.start);

	let mut pinned = source.to_owned();
	for (span, value) in fields.into_iter().rev() {
		pinned.replace_range(span, value);
	}

	Ok(pinned)
}

fn only_field(source: &str, key: &str) -> Result<Range<usize>> {
	match field_spans(source, key).as_slice() {
		[span] => Ok(span.clone()),
		[] => bail!("no `{key}:` with a quoted value — pin the url with both `tag:` and `revision:`"),
		_ => bail!("more than one `{key}:` — relkit pins a single git url"),
	}
}

fn field_spans(source: &str, key: &str) -> Vec<Range<usize>> {
	let needle = format!("{key}:");
	let mut line_start = 0;
	let mut spans = Vec::new();

	for line in source.split_inclusive('\n') {
		if !line.trim_start().starts_with('#')
			&& let Some(span) = quoted_value_after(line, &needle)
		{
			spans.push(line_start + span.start..line_start + span.end);
		}
		line_start += line.len();
	}

	spans
}

fn quoted_value_after(line: &str, needle: &str) -> Option<Range<usize>> {
	let key_start = line
		.match_indices(needle)
		.map(|(index, _)| index)
		.find(|&index| !line[..index].ends_with(|character: char| character.is_alphanumeric() || character == '_'))?;
	let after_key = key_start + needle.len();
	let value_start = after_key + line[after_key..].len() - line[after_key..].trim_start().len() + 1;
	let value_length = line[after_key..].trim_start().strip_prefix('"')?.find('"')?;

	Some(value_start..value_start + value_length)
}

#[cfg(test)]
mod tests {
	use super::*;

	const FORMULA: &str = r#"class Example < Formula
  desc "Example command-line tool"
  url "https://github.com/example/example.git",
      tag:      "v0.1.0",
      revision: "0000000000000000000000000000000000000000"
  license "GPL-3.0-only"
end
"#;

	#[test]
	fn pins_the_tag_and_revision_and_keeps_the_rest() {
		let pinned = pin(FORMULA, "v0.2.0", "4f1c2d9e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e").unwrap();

		assert_eq!(
			pinned,
			FORMULA
				.replace("v0.1.0", "v0.2.0")
				.replace("0000000000000000000000000000000000000000", "4f1c2d9e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e")
		);
	}

	#[test]
	fn refuses_a_formula_without_a_revision() {
		let source = "url \"https://github.com/example/example.git\", tag: \"v0.1.0\"\n";

		assert!(pin(source, "v0.2.0", "abc").unwrap_err().to_string().contains("no `revision:`"));
	}

	#[test]
	fn refuses_a_formula_with_several_tags() {
		let source = "tag: \"v0.1.0\"\nrevision: \"abc\"\ntag: \"v0.1.0\"\n";

		assert!(pin(source, "v0.2.0", "def").unwrap_err().to_string().contains("more than one `tag:`"));
	}

	#[test]
	fn ignores_commented_out_lines() {
		let source = "# tag: \"v0.0.1\"\ntag: \"v0.1.0\"\nrevision: \"abc\"\n";

		assert_eq!(pin(source, "v0.2.0", "def").unwrap(), "# tag: \"v0.0.1\"\ntag: \"v0.2.0\"\nrevision: \"def\"\n");
	}
}

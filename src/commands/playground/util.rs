use core::fmt::Write as _;
use std::borrow::Cow;
use std::fmt::Display;
use std::str::FromStr;
use tracing::Instrument as _;

use poise::serenity_prelude as serenity;
use serenity::ComponentInteraction;

use crate::Error;
use crate::types::Context;

use super::api::{self, ResultHandling};

// Small thing about multiline strings: while hacking on this file I was unsure how to handle
// trailing newlines in multiline strings:
// - should they have one ("hello\nworld\n")
// - or not? ("hello\nworld")
// After considering several use cases and intensely thinking about it, I arrived at the
// most mathematically sound and natural way: always have a trailing newline, except for the empty
// string. This means, that there'll always be exactly as many newlines as lines, which is
// mathematically sensible. It also means you can also naturally concat multiple multiline
// strings, and `is_empty` will still work.
// So that's how (hopefully) all semantically-multiline strings in this code work

/// Convenience macro for calling `pop_flag` several times, followed by calling `report_remaining_flags`.
macro_rules! parse_flags {
	($args:expr, $errors:expr, [
		$(($name:expr, $dest:expr)),* $(,)?
	]) => {{
		let mut __args__ = $args;
		let __error__ = &mut $errors;
		$(
			crate::commands::playground::util::pop_flag(&mut __args__, $name, &mut $dest, __error__);
		)*
		crate::commands::playground::util::report_remaining_flags(__args__, __error__);
	}};
}
pub(crate) use parse_flags;

/// Attempt to parse a flag. If the flag is missing or malformed, the value at `dest` is untouched;
/// in the latter case, the error is written to `err_dest` with a trailing newline.
pub fn pop_flag<T>(
	args: &mut poise::KeyValueArgs,
	flag_name: &str,
	dest: &mut T,
	err_dest: &mut String,
) where
	T: FromStr<Err: Display>,
{
	if let Some(flag) = args.0.remove(flag_name) {
		match flag.parse() {
			Ok(x) => *dest = x,
			Err(e) => writeln!(err_dest, "{e}").expect("Writing to a String should never fail"),
		}
	}
}

/// Consumes the remainder of args, writing an "unknown flag" message for each flag.
pub fn report_remaining_flags(args: poise::KeyValueArgs, err_dest: &mut String) {
	for (remaining_flag, _) in args.0 {
		writeln!(err_dest, "unknown flag `{remaining_flag}`")
			.expect("Writing to a String should never fail");
	}
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
pub struct GenericHelp<'a> {
	pub command: &'a str,
	pub desc: &'a str,
	pub example_code: &'a str,
	/// flags and their possible and default values
	pub flags: &'a [(&'a str, &'a str)],
}

impl<'a> Into<String> for GenericHelp<'a> {
	fn into(self) -> String {
		let mut reply = format!(
			"{}. All code is executed on https://play.rust-lang.org.\n",
			self.desc
		);

		reply += "```rust\n?";
		reply += self.command;
		for (flag, _) in self.flags {
			write!(reply, " {flag}={{}}").expect("Writing to a String should never fail");
		}

		reply += " ``\u{200B}`";
		reply += self.example_code;
		reply += "``\u{200B}`\n```\n";

		reply += "Optional arguments:";
		for (flag, values) in self.flags {
			write!(reply, "\n- {flag}: {values}").expect("Writing to a String should never fail");
		}

		reply
	}
}

pub mod flags {
	pub const EDITION: (&str, &str) = ("edition", "2015, 2018, 2021, 2024 (default: 2024)");
	pub const CHANNEL: (&str, &str) = ("channel", "stable, beta, nightly (default: nightly)");
	pub const MODE: (&str, &str) = ("mode", "debug, release (default: debug)");
	pub const WARN: (&str, &str) = ("warn", "true, false (default: false)");
	pub const ALIASING_MODEL: (&str, &str) = ("aliasing_model", "stacked, tree (default: stacked)");
	pub const RUN: (&str, &str) = ("run", "true, false (default: false)");
	pub const WRAP: (&str, &str) = ("wrap", "true, false (default: true)");
	pub const UNSAFE: (&str, &str) = ("unsafe", "true, false (default: false)");
	pub const FORMAT: (&str, &str) = (
		"format",
		"none, discard, display, debug, pretty (default: none)",
	);
}

/// Strip the input according to a list of start tokens and end tokens. Everything after the start
/// token up to the end token is stripped. Remaining trailing or loading empty lines are removed as
/// well.
///
/// If multiple potential tokens could be used as a stripping point, this function will make the
/// stripped output as compact as possible and choose from the matching tokens accordingly.
// Note to self: don't use "Finished dev" as a parameter to this, because that will break in release
// compilation mode
pub fn extract_relevant_lines<'a>(
	mut stderr: &'a str,
	strip_start_tokens: &[&str],
	strip_end_tokens: &[&str],
) -> &'a str {
	// Find best matching start token
	if let Some(start_token_pos) = strip_start_tokens
		.iter()
		.filter_map(|t| stderr.rfind(t))
		.max()
	{
		// Keep only lines after that
		stderr = match stderr[start_token_pos..].find('\n') {
			Some(line_end) => &stderr[(line_end + start_token_pos + 1)..],
			None => "",
		};
	}

	// Find best matching end token
	if let Some(end_token_pos) = strip_end_tokens
		.iter()
		.filter_map(|t| stderr.rfind(t))
		.min()
	{
		// Keep only lines before that
		stderr = match stderr[..end_token_pos].rfind('\n') {
			Some(prev_line_end) => &stderr[..=prev_line_end],
			None => "",
		};
	}

	// Strip trailing or leading empty lines
	stderr = stderr.trim_start_matches('\n');
	while stderr.ends_with("\n\n") {
		stderr = &stderr[..(stderr.len() - 1)];
	}

	stderr
}

pub fn split_attributes_from_code(code: &str) -> (&str, &str) {
	const LINE_SUBSTR_ERROR: &str = "Line borrowed from str should be a substr.";

	let mut lines = code.lines().peekable();

	let mut attrs_end_point = 0;
	let mut code_start_point = 0;

	while let Some(line) = lines.peek() {
		let trimmed = line.trim();
		if trimmed.starts_with("#![") && trimmed.ends_with(']') {
			attrs_end_point = code.substr_range(line).expect(LINE_SUBSTR_ERROR).end;
		} else if line.is_empty() {
			// do nothing, maybe more crate attributes are coming
		} else {
			code_start_point = code.substr_range(line).expect(LINE_SUBSTR_ERROR).start;
			break;
		}

		lines.next(); // advance iterator
	}

	let attrs = code.split_at(attrs_end_point).0;
	let rest = code.split_at(code_start_point).1;
	(attrs, rest)
}

pub fn hoise_crate_attributes(code: &str, after_crate_attrs: &str, after_code: &str) -> String {
	let mut lines = code.lines().peekable();

	let mut output = String::new();

	// First go through the input lines and extract the crate attributes at the start. Those will
	// be put right at the beginning of the generated code, else they won't work (crate attributes
	// need to be at the top of the file)
	while let Some(line) = lines.peek() {
		let line = line.trim();
		if line.starts_with("#![") {
			output.push_str(line);
			output.push('\n');
		} else if line.is_empty() {
			// do nothing, maybe more crate attributes are coming
		} else {
			break;
		}
		lines.next(); // Advance the iterator
	}

	output.push_str(after_crate_attrs);

	// Write the rest of the lines that don't contain crate attributes
	for line in lines {
		output.push_str(line);
		output.push('\n');
	}

	output.push_str(after_code);

	output
}

pub fn wrap(code: &str, result_handling: ResultHandling, unsf: bool) -> String {
	let (attrs, rest) = split_attributes_from_code(code);

	let attrs = if attrs.ends_with('\n') {
		format_args!("{attrs}")
	} else {
		format_args!("{attrs}\n")
	};

	let block = if unsf {
		format_args!("unsafe {{\n{rest}\n}}")
	} else {
		format_args!("{{\n{rest}\n}}")
	};

	#[rustfmt::skip]
	let body = match result_handling {
		ResultHandling::None if unsf =>  format_args!("{{ {block} }}"), // `fn main() { unsafe {\n...\n} }`
		ResultHandling::None =>          block,                         // `fn main() {\n...\n}`
		ResultHandling::Discard =>       format_args!("{{ let _ = {block}; }}"),
		ResultHandling::Display =>       format_args!("{{ println!(\"{{}}\", {block}); }}"),
		ResultHandling::Debug =>         format_args!("{{ println!(\"{{:?}}\", {block}); }}"),
		ResultHandling::Pretty =>        format_args!("{{ println!(\"{{:#?}}\", {block}); }}"),
	};

	format!(
		"\
		{attrs}\
		fn main() {body}"
	)
}

/// Utility used by the commands to wrap the given code in a `fn main` if not already wrapped.
/// To check, whether a wrap was done, check if the return type is `Cow::Borrowed` vs `Cow::Owned`
/// If a wrap was done, also hoists crate attributes to the top so they keep working
pub fn maybe_wrap(code: &str, result_handling: ResultHandling, unsf: bool) -> Cow<'_, str> {
	use syn::{File, Item, ItemFn, parse_str};

	// If there is a `fn main()`, return the input back unchanged

	fn item_is_main(item: &Item) -> bool {
		let Item::Fn(ItemFn { sig, .. }) = item else {
			return false;
		};
		sig.ident == "main"
		// && sig.inputs.is_empty()
		// I think it better to deliberately let the compiler error for this case
	}

	let should_wrap = match parse_str::<File>(code) {
		Err(_failed_to_parse) if code.contains("fn main()") => false,
		Err(_failed_with_no_main) => true,

		Ok(file) if file.items.iter().any(item_is_main) => false,
		Ok(_file_with_no_main) => false,
	};

	if should_wrap {
		Cow::Owned(wrap(code, result_handling, unsf))
	} else {
		Cow::Borrowed(code)
	}
}

/// Send a Discord reply with the formatted contents of a Playground result
pub async fn send_reply(
	ctx: Context<'_>,
	mut result: api::PlayResult,
	code: &str,
	flags: &api::CommandFlags,
	flag_parse_errors: &str,
) -> Result<(), Error> {
	result.sanitize_backticks();

	let result = crate::helpers::merge_output_and_errors(&result.stdout, &result.stderr);

	// Discord displays empty code blocks weirdly if they're not formatted in a specific style,
	// so we special-case empty code blocks
	if result.trim().is_empty() {
		ctx.say(format!("{flag_parse_errors}``` ```"))
			.instrument(crate::helpers::discord_operation_span("reply.send"))
			.await?;
		return Ok(());
	}

	let timeout =
		result.contains("Killed") && result.contains("timeout") && result.contains("--signal=KILL");

	let mut text_end = String::from("\n```");
	if timeout {
		text_end += "Playground timeout detected";
	}

	let text = crate::helpers::trim_text(
		&format!("{flag_parse_errors}```rust\n{result}"),
		&text_end,
		async {
			format!(
				"Output too large. Playground link: <{}>",
				api::url_from_gist(flags, &api::post_gist(ctx, code).await.unwrap_or_default()),
			)
		},
	)
	.await;

	let custom_id = ctx.id().to_string();

	let response = ctx
		.send({
			let mut b = poise::CreateReply::default().content(text);
			if timeout {
				b = b.components(vec![serenity::CreateActionRow::Buttons(vec![
					serenity::CreateButton::new(&custom_id)
						.label("Retry")
						.style(serenity::ButtonStyle::Primary),
				])]);
			}
			b
		})
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	// Only timeout replies have a Retry button; waiting otherwise keeps command spans open.
	if timeout {
		if let Some(retry_pressed) = response
			.message()
			.instrument(crate::helpers::discord_operation_span("reply.fetch"))
			.await?
			.await_component_interaction(ctx)
			.filter(move |mci: &ComponentInteraction| mci.data.custom_id == custom_id)
			.timeout(std::time::Duration::from_mins(10))
			.await
		{
			retry_pressed
				.defer(&ctx)
				.instrument(crate::helpers::discord_operation_span("interaction.defer"))
				.await?;
			ctx.rerun().await?;
		} else {
			// If timed out, just remove the button
			// Errors are ignored in case the reply was deleted
			let _ = response
				.edit(ctx, poise::CreateReply::default())
				.instrument(crate::helpers::discord_operation_span("reply.edit"))
				.await;
		}
	}

	Ok(())
}

// This function must not break when provided non-formatted text with messed up formatting: rustfmt
// may not be installed on the host's computer!
pub fn strip_fn_main_boilerplate_from_formatted(text: &str) -> String {
	// Remove the fn main boilerplate
	let prefix = "fn main() {";
	let postfix = "}";

	let text = match (text.find(prefix), text.rfind(postfix)) {
		(Some(prefix_pos), Some(postfix_pos)) => text
			.get((prefix_pos + prefix.len())..postfix_pos)
			.unwrap_or(text),
		_ => text,
	};
	let text = text.trim();

	// Revert the indent introduced by rustfmt
	let mut output = String::new();
	for line in text.lines() {
		output.push_str(line.strip_prefix("    ").unwrap_or(line));
		output.push('\n');
	}
	output
}

/// Split stderr into compiler output and program stderr output and format the two nicely
///
/// If the program doesn't compile, the compiler output is returned. If it did compile and run,
/// compiler output (i.e. warnings) is shown only when `show_compiler_warnings` is true.
pub fn format_play_eval_stderr(stderr: &str, show_compiler_warnings: bool) -> String {
	// Extract core compiler output and remove boilerplate lines from top and bottom
	let compiler_output = extract_relevant_lines(
		stderr,
		&["Compiling playground"],
		&[
			"warning emitted",
			"warnings emitted",
			"warning: `playground` (bin \"playground\") generated",
			"warning: `playground` (lib) generated",
			"error: could not compile",
			"error: aborting",
			"Finished ",
		],
	);

	// If the program actually ran, compose compiler output and program stderr
	// Using "Finished " here instead of "Running `target" because this method is also used by
	// e.g. -Zunpretty=XXX family commands which don't actually run anything
	if stderr.contains("Finished ") {
		// Program successfully compiled, so compiler output will be just warnings
		let program_stderr = extract_relevant_lines(stderr, &["Finished ", "Running `target"], &[]);

		if show_compiler_warnings {
			// Concatenate compiler output and program stderr with a newline
			match (compiler_output, program_stderr) {
				("", "") => String::new(),
				(warnings, "") => warnings.to_owned(),
				("", stderr) => stderr.to_owned(),
				(warnings, stderr) => format!("{warnings}\n{stderr}"),
			}
		} else {
			program_stderr.to_owned()
		}
	} else {
		// Program didn't get to run, so there must be an error, so we yield the compiler output
		// regardless of whether warn is enabled or not
		compiler_output.to_owned()
	}
}

pub fn stub_message(ctx: Context<'_>) -> String {
	let mut stub_message = String::from("_Running code on playground..._\n");

	if let Context::Prefix(ctx) = ctx
		&& let Some(edit_tracker) = &ctx.framework.options().prefix_options.edit_tracker
		&& let Some(existing_response) = edit_tracker.read().unwrap().find_bot_response(ctx.msg.id)
	{
		stub_message += &existing_response.content;
	}

	stub_message.truncate(2000);
	stub_message
}

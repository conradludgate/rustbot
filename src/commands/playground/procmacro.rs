use std::borrow::Cow;

use anyhow::Error;
use tracing::Instrument as _;

use crate::types::Context;

use super::{
	api::{
		Channel, CommandFlags, CrateType, Edition, Mode, PlayResult, PlaygroundRequest,
		ResultHandling,
	},
	util::{
		GenericHelp, flags, format_play_eval_stderr, parse_flags, send_reply, stub_message, wrap,
	},
};

/// Compile and use a procedural macro
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "procmacro_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.procmacro",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn procmacro(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	macro_code: poise::CodeBlock,
	usage_code: poise::CodeBlock,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	let mut flags = CommandFlags::default();
	let mut flag_parse_errors = String::new();
	let mut warn = false;
	let mut run = false;
	let mut should_wrap = true;
	let mut format = ResultHandling::None;
	let mut unsf = false;

	parse_flags! { args, flag_parse_errors, [
		("edition", flags.edition),
		("warn", warn),
		("run", run),
		("wrap", should_wrap),
		("format", format),
		("unsf", unsf),
	]}

	let macro_code = macro_code.code;
	let usage_code = if should_wrap {
		Cow::Owned(wrap(&usage_code.code, format, unsf))
	} else {
		Cow::Borrowed(&usage_code.code)
	};

	let mut generated_code = format!(
		stringify!(
			const MACRO_CODE: &str = r#####"{}"#####;
			const USAGE_CODE: &str = r#####"{}"#####;
		),
		macro_code, usage_code
	);
	generated_code += r#"
pub fn cmd_run(cmd: &str) {
    let status = std::process::Command::new("/bin/sh")
        .args(&["-c", cmd])
        .status()
        .unwrap();
    if !status.success() {
        std::process::exit(-1);
    }
}

pub fn cmd_stdout(cmd: &str) -> String {
    let output = std::process::Command::new("/bin/sh")
        .args(&["-c", cmd])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

fn main() -> std::io::Result<()> {
    use std::io::Write as _;
    std::env::set_current_dir(cmd_stdout("mktemp -d").trim())?;
    cmd_run("cargo init -q --name procmacro --lib");
    std::fs::write("src/lib.rs", MACRO_CODE)?;
    std::fs::write("src/main.rs", USAGE_CODE)?;
    std::fs::OpenOptions::new()
        .write(true)
        .append(true)
        .open("Cargo.toml")?
        .write_all(b"[lib]\nproc-macro = true")?;
    cmd_run("cargo"#;
	generated_code += if run { " r" } else { " c" };
	generated_code += r#" -q --bin procmacro");
    Ok(())
}"#;

	let mut result: PlayResult = ctx
		.data()
		.http
		.post(ctx.data().external_apis.playground_url("execute"))
		.json(&PlaygroundRequest {
			code: &generated_code,
			channel: Channel::Nightly, // so that inner proc macro gets nightly too
			// These flags only apply to the glue code
			crate_type: CrateType::Binary,
			edition: Edition::E2024,
			mode: Mode::Debug,
			tests: false,
		})
		.with_extension(crate::telemetry::ExternalOperation::new(
			"rust-playground.execute",
			"rust-playground",
		))
		.send()
		.await?
		.json()
		.await?;

	// funky
	result.stderr = format_play_eval_stderr(&format_play_eval_stderr(&result.stderr, warn), warn);

	send_reply(ctx, result, &generated_code, &flags, &flag_parse_errors).await
}

#[must_use]
pub fn procmacro_help() -> String {
	GenericHelp {
		command: "procmacro",
		desc: "\
Compiles a procedural macro by providing two snippets: one for the \
proc-macro code, and one for the usage code which can refer to the proc-macro crate as \
`procmacro`. By default, the code is only compiled, _not run_! To run the final code too, pass
`run=true`.",
		example_code: "
#[proc_macro]
pub fn foo(_: proc_macro::TokenStream) -> proc_macro::TokenStream {
    r#\"compile_error!(\"Fish is on fire\")\"#.parse().unwrap()
}
``\u{200B}` ``\u{200B}`
procmacro::foo!();
",
		flags: &[
			flags::EDITION,
			flags::WARN,
			flags::RUN,
			flags::WRAP,
			flags::FORMAT,
			flags::UNSAFE,
		],
	}
	.into()
}

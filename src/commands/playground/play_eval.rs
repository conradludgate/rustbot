use std::borrow::Cow;

use anyhow::Error;
use tracing::Instrument as _;

use crate::types::Context;

use super::{
	api::{CommandFlags, CrateType, PlayResult, PlaygroundRequest, ResultHandling},
	util::{
		GenericHelp, flags, format_play_eval_stderr, parse_flags, send_reply, stub_message, wrap,
	},
};

// play and eval work similarly, so this function abstracts over the two
async fn play_or_eval(
	ctx: Context<'_>,
	flags: CommandFlags,
	warn: bool,
	code: &str,
	errors: &str,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	let mut result: PlayResult = ctx
		.data()
		.http
		.post(ctx.data().external_apis.playground_url("execute"))
		.json(&PlaygroundRequest {
			code: &code,
			channel: flags.channel,
			crate_type: CrateType::Binary,
			edition: flags.edition,
			mode: flags.mode,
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

	result.stderr = format_play_eval_stderr(&result.stderr, warn);

	send_reply(ctx, result, &code, &flags, &errors).await
}

/// Compile and run Rust code in a playground
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "play_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.play",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn play(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	let mut flags = CommandFlags::default();
	let mut errors = String::new();
	let mut warn = false;
	let mut should_wrap = true;
	let mut format = ResultHandling::None;
	let mut unsf = false;

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
		("warn", warn),
		("wrap", should_wrap),
		("format", format),
		("unsafe", unsf),
	] };

	let code = if should_wrap {
		Cow::Owned(wrap(&code.code, ResultHandling::None, unsf))
	} else {
		Cow::Borrowed(&code.code)
	};

	play_or_eval(ctx, flags, warn, &code, &errors).await
}

#[must_use]
pub fn play_help() -> String {
	GenericHelp {
		command: "play",
		desc: "Compile and run Rust code",
		example_code: "code",
		flags: &[
			flags::EDITION,
			flags::MODE,
			flags::CHANNEL,
			flags::WARN,
			flags::WRAP,
			flags::FORMAT,
			flags::UNSAFE,
		],
	}
	.into()
}

/// Compile and run Rust code with warnings
#[poise::command(prefix_command,
track_edits,
hide_in_help, // don't clutter help menu with something that ?play can do too
help_text_fn = "playwarn_help",
category = "Playground"
)]
#[tracing::instrument(
	name = "command.playwarn",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn playwarn(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	let mut flags = CommandFlags::default();
	let mut errors = String::new();
	let mut should_wrap = true;
	let mut unsf = false;
	let mut format = ResultHandling::None;

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
		("wrap", should_wrap),
		("format", format),
		("unsafe", unsf),
	] };

	let code = if should_wrap {
		Cow::Owned(wrap(&code.code, format, unsf))
	} else {
		Cow::Borrowed(&code.code)
	};

	play_or_eval(ctx, flags, true, &code, &errors).await
}

#[must_use]
pub fn playwarn_help() -> String {
	GenericHelp {
		command: "playwarn",
		desc: "Compile and run Rust code with warnings. Equivalent to `?play warn=true`",
		example_code: "code",
		flags: &[
			flags::EDITION,
			flags::MODE,
			flags::CHANNEL,
			flags::WRAP,
			flags::FORMAT,
			flags::UNSAFE,
		],
	}
	.into()
}

/// Evaluate a single Rust expression
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "eval_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.eval",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn eval(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	let mut flags = CommandFlags::default();
	let mut errors = String::new();
	let mut warn = false;
	let mut unsf = false;

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
		("warn", warn),
		("unsafe", unsf),
	] };

	let format = if ctx.prefix().contains("Cat") {
		ResultHandling::Pretty
	} else if ctx.prefix().contains("OwO") {
		ResultHandling::Display
	} else {
		ResultHandling::Debug // boooo
	};

	let code = wrap(&code.code, format, unsf);

	play_or_eval(ctx, flags, warn, &code, &errors).await
}

#[must_use]
pub fn eval_help() -> String {
	GenericHelp {
		command: "eval",
		desc: "Compile and run Rust code. Equivalent to `?play format=debug`",
		example_code: "code",
		flags: &[
			flags::EDITION,
			flags::MODE,
			flags::CHANNEL,
			flags::WARN,
			flags::UNSAFE,
		],
	}
	.into()
}

use anyhow::Error;
use tracing::Instrument as _;

use crate::types::Context;

use super::{
	api::{CommandFlags, CrateType, PlayResult, PlaygroundRequest},
	util::{
		GenericHelp, ResultHandling, format_play_eval_stderr, generic_help, maybe_wrapped,
		parse_flags, send_reply, stub_message,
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

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
		("warn", warn),
	] };

	let code = maybe_wrapped(&code.code, ResultHandling::None, false);

	play_or_eval(ctx, flags, warn, &code, &errors).await
}

#[must_use]
pub fn play_help() -> String {
	generic_help(GenericHelp {
		command: "play",
		desc: "Compile and run Rust code",
		mode_and_channel: true,
		warn: true,
		run: false,
		aliasing_model: false,
		example_code: "code",
	})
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

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
	] };

	let code = maybe_wrapped(&code.code, ResultHandling::None, false);

	play_or_eval(ctx, flags, true, &code, &errors).await
}

#[must_use]
pub fn playwarn_help() -> String {
	generic_help(GenericHelp {
		command: "playwarn",
		desc: "Compile and run Rust code with warnings. Equivalent to `?play warn=true`",
		mode_and_channel: true,
		warn: false,
		run: false,
		aliasing_model: false,
		example_code: "code",
	})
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

	parse_flags! { args, errors, [
		("mode", flags.mode),
		("channel", flags.channel),
		("edition", flags.edition),
		("warn", warn),
	] };

	let code = maybe_wrapped(&code.code, ResultHandling::Print, false);

	play_or_eval(ctx, flags, warn, &code, &errors).await
}

#[must_use]
pub fn eval_help() -> String {
	generic_help(GenericHelp {
		command: "eval",
		desc: "Compile and run Rust code",
		mode_and_channel: true,
		warn: true,
		run: false,
		aliasing_model: false,
		example_code: "code",
	})
}
